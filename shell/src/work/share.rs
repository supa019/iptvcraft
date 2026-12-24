//! Copies this computer's library to its own running server, so connected devices get the sources, favorites, recently
//! viewed and playback progress without manual imports. Runs after a change only and never writes to the local library.
//! The ledger holds what was sent last. Only differences go out, so choices made on a device stay.
use super::Work;
use crate::{
    db::R,
    desk::{js_text, truthy},
    serve::{
        app::Host,
        crypt::{sha_hex, uuid},
        store::{source_of, valid},
    },
    when,
};
use serde_json::{json, Map, Value};
use std::{
    collections::HashSet,
    sync::{Arc, Condvar, Mutex, MutexGuard},
    time::{Duration, Instant},
};
#[derive(Default)]
struct State {
    host: Option<Arc<Host>>,
    /// Counts the sessions, so a thread of an older one ends.
    turn: u64,
    due: Option<Instant>,
    failures: u32,
    /// Switched on again: sources that were removed on a device return.
    restore: bool,
}
#[derive(Default)]
pub struct Share {
    state: Mutex<State>,
    bell: Condvar,
    /// One run at a time.
    run: Mutex<()>,
}
type Items = Map<String, Value>;
fn time(v: &Value) -> i64 {
    let t = js_text(v);
    let t = t.trim();
    if v.is_null() || t.is_empty() {
        return 0;
    }
    if let Some(n) = v.as_f64().or_else(|| if t.bytes().all(|b| b.is_ascii_digit()) { t.parse().ok() } else { None }) {
        return if n > 1e10 { n as i64 } else { (n * 1000.) as i64 };
    }
    let plain = t.len() >= 19 && t.as_bytes()[10] == b' ' && t[11..].bytes().all(|b| b.is_ascii_digit() || b":.".contains(&b));
    when::parse(&if plain { format!("{}Z", t.replacen(' ', "T", 1)) } else { t.into() }).unwrap_or(0)
}
/// An object without the values that nobody knows.
fn clean(l: Vec<(&str, Value)>) -> Value {
    Value::Object(l.into_iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k.into(), v)).collect())
}
fn title(v: &Value) -> Value {
    let Some(t) = v.as_str() else { return Value::Null };
    let t: Vec<u16> = t.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().encode_utf16().take(512).collect();
    json!(String::from_utf16_lossy(&t).trim_end_matches('\u{fffd}').trim())
}
fn digits(v: &Value) -> Value {
    let t = js_text(v);
    if !v.is_null() && !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()) { json!(t) } else { Value::Null }
}
fn whole(v: &Value) -> Option<i64> {
    let n = v.as_f64().or_else(|| v.as_str()?.trim().parse().ok())?;
    (n.fract() == 0. && n.abs() <= 9_007_199_254_740_991.).then_some(n as i64)
}
fn key(r: &Value) -> String {
    sha_hex(json!(r.as_object().into_iter().flatten().map(|(_, v)| v).collect::<Vec<_>>()).to_string())
}
fn xtream(i: &Value) -> Option<Value> {
    let kind = if i["type"] == "vod" { "movie" } else { i["type"].as_str()? };
    let id = whole(&i["xtream_id"]).filter(|n| *n > 0 && matches!(kind, "live" | "movie" | "series"))?;
    let conflict = if i["catalog_missing_reason"] == "identity_conflict" { json!(true) } else { Value::Null };
    Some(json!({"ref":{"provider":"xtream","kind":kind,"id":id.to_string()},"snapshot":clean(vec![("title", title(&i["title"])), ("tmdbId", digits(&i["tmdb_id"])), ("releaseYear", digits(&i["release_year"])), ("identityConflict", conflict)])}))
}
fn stalker(i: &Value) -> Option<Value> {
    if !i.is_object() {
        return None;
    }
    let id = ["id", "stream_id", "series_id", "movie_id"].iter().map(|k| &i[*k]).filter(|v| !v.is_null()).map(|v| js_text(v).trim().to_string()).find(|t| !t.is_empty())?;
    if id.contains(['/', '?', '#', '@']) || id.contains(char::is_whitespace) {
        return None;
    }
    let of = |k: &str| if i[k].is_null() { String::new() } else { js_text(&i[k]) };
    let on = |k: &str| matches!(&i[k], Value::Bool(true)) || i[k] == 1 || i[k] == "1";
    let category = if i["favoriteContentType"].is_null() { of("category_id") } else { of("favoriteContentType") };
    let parts = i["series"].as_array().filter(|l| !l.is_empty());
    let series = category == "series" || !i["series_id"].is_null() || on("is_series") || parts.is_some();
    let radio = matches!(of("radio").trim().to_lowercase().as_str(), "true" | "1") || category.to_lowercase() == "radio";
    let kind = if series { "series" } else if radio { "radio" } else if category == "itv" || i["stream_type"] == "live" { "live" } else if category == "vod" || !i["movie_id"].is_null() || i["stream_type"] == "movie" { "movie" } else { return None };
    let mode = if parts.is_some() { "embedded" } else if on("is_series") { "lazy" } else { "regular" };
    let mut episodes = Value::Null;
    if let Some(l) = parts {
        let l: Vec<i64> = l.iter().filter_map(whole).filter(|n| *n > 0).collect();
        if l.is_empty() || l.len() > 2000 {
            return None;
        }
        episodes = json!(l);
    }
    let mut r = json!({"provider":"stalker","kind":kind,"id":id});
    if series {
        r["mode"] = json!(mode);
    }
    let name = if i["title"].is_null() { &i["name"] } else { &i["title"] };
    let catalog = if i["favoriteContentType"] == "series" && mode != "regular" { json!("series") } else { Value::Null };
    let group = if category.is_empty() { Value::Null } else { json!(category) };
    Some(json!({"ref":r,"snapshot":clean(vec![("title", title(name)), ("categoryId", group), ("stalkerSeriesCatalog", catalog), ("episodes", episodes)])}))
}
fn m3u(v: &Value, channels: &[Value]) -> Option<Value> {
    let v = v.as_str()?;
    let url = if v.contains("://") { v } else {
        let l: HashSet<&str> = channels.iter().filter(|c| c["id"] == v || c["channel_id"] == v).filter_map(|c| c["url"].as_str()).filter(|u| !u.is_empty()).collect();
        if l.len() != 1 {
            return None;
        }
        l.into_iter().next()?
    };
    let name = channels.iter().find(|c| c["url"] == url).map_or(Value::Null, |c| title(&c["name"]));
    Some(json!({"ref":{"provider":"m3u","version":1,"urlHash":sha_hex(url)},"snapshot":clean(vec![("title", name)])}))
}
fn seen(x: Option<Value>, at: &Value) -> Option<Value> {
    x.map(|mut x| {
        x["at"] = json!(time(at));
        x
    })
}
fn by_key(l: impl IntoIterator<Item = Value>) -> Items {
    l.into_iter().map(|x| (key(&x["ref"]), x)).collect()
}
/// Changes that devices should see.
fn watched(c: &str) -> bool {
    let Some(r) = c.strip_prefix("DB_") else { return false };
    let Some((verb, what)) = r.split_once('_') else { return false };
    matches!(verb, "ADD" | "REMOVE" | "CLEAR" | "SAVE" | "REPLACE" | "RESTORE" | "UPSERT" | "MUTATE" | "TOUCH" | "CREATE" | "UPDATE" | "DELETE" | "MIGRATE") && ["PLAYLIST", "FAVORITE", "RECENT", "POSITION", "M3U"].iter().any(|w| what.contains(w))
}
struct Run<'a> {
    work: &'a Work,
    host: Arc<Host>,
    turn: u64,
    ledger: Value,
}
impl Run<'_> {
    fn api(&self, method: &str, route: &str, body: Option<&Value>, more: &[(&str, &str)], fine: &[u64]) -> R<Value> {
        if !self.work.sharing(Some(self.turn)) {
            return Err("stopped".into());
        }
        let mut h = vec![("X-IPTVCraft-Instance-Id".to_string(), self.host.store.id.clone())];
        h.extend(more.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        let r = self.host.inside(method, route, h, body);
        let s = r["status"].as_u64().unwrap_or(500);
        if s >= 400 && !fine.contains(&s) {
            return Err(format!("{method} {} {s}", route.split('/').nth(2).unwrap_or("")).into());
        }
        Ok(r)
    }
    fn local(&self, channel: &str, args: Vec<Value>) -> R<Value> {
        crate::desk::parse(&self.work.desk.answer(channel, args)?)
    }
    fn op(&self) -> Value {
        json!({"operationId":uuid(),"deviceId":self.ledger["device"]})
    }
    fn save(&self) -> R<()> {
        let f = self.work.desk.data.join("hosted-server/share.json");
        Ok(crate::profile::replace(&f, self.ledger.to_string().as_bytes())?)
    }
    /// Revisions of what the server holds of one source.
    fn states(&self, area: &str, id: &str) -> R<Items> {
        let mut all = Items::new();
        let mut cursor = String::new();
        loop {
            let b = self.api("GET", &format!("/v1/{area}/sources/{id}/items{cursor}"), None, &[], &[])?["body"].take();
            for e in b["entries"].as_array().into_iter().flatten() {
                all.insert(key(&e["address"]["content"]), e["state"].clone());
            }
            match b["cursor"].as_str() {
                Some(c) if !c.is_empty() => cursor = format!("?cursor={}", crate::work::ask::escape(c, "")),
                _ => return Ok(all),
            }
        }
    }
    fn history(&self, scope: &mut Value, more: Value) -> R<()> {
        let mut o = self.op();
        o["baseRevision"] = scope["state"]["revision"].clone();
        o.as_object_mut().into_iter().for_each(|o| o.extend(more.as_object().cloned().unwrap_or_default()));
        scope["state"] = self.api("POST", "/v1/history/operations", Some(&json!({"scope":scope["scope"],"operation":o})), &[], &[])?["body"]["state"].take();
        Ok(())
    }
    fn push(&mut self) -> R<()> {
        let metas = self.local("DB_GET_APP_PLAYLIST_METAS", vec![])?;
        let metas = metas.as_array().ok_or("library")?;
        let l = self.api("GET", "/v1/sources", None, &[], &[])?;
        let mut shared: HashSet<String> = l["body"]["entries"].as_array().into_iter().flatten().map(|e| js_text(&e["source"]["id"])).collect();
        let again = self.work.share.lock().restore;
        if again {
            if let Some(o) = self.ledger["sources"].as_object_mut() {
                o.retain(|_, e| shared.contains(e["id"].as_str().unwrap_or("")));
            }
            self.work.share.lock().restore = false;
        }
        // Recently viewed of all sources: source, new, gone. The server stamps the order, so they are sent together.
        let mut views: Vec<(String, Items, Vec<(String, Value)>)> = vec![];
        let mut lists: Vec<(String, String)> = vec![];
        for m in metas {
            let id = js_text(&m["_id"]);
            let mut entry = self.ledger["sources"][&id].take();
            let out = self.one(m, &id, &mut entry, &mut shared, &mut views, &mut lists);
            match (entry.is_null(), self.ledger["sources"].as_object_mut()) {
                (true, Some(o)) => drop(o.shift_remove(&id)),
                (_, Some(o)) => drop(o.insert(id, entry)),
                _ => {}
            }
            self.save()?;
            out?;
        }
        let out = self.viewed(views).map(|_| {
            for (id, sum) in lists {
                self.ledger["sources"][&id]["m3u"] = json!(sum);
            }
        });
        self.save()?;
        out?;
        // A source deleted here goes from the server too, if this feature added it.
        let present: HashSet<String> = metas.iter().map(|m| js_text(&m["_id"])).collect();
        let gone: Vec<(String, Value)> = self.ledger["sources"].as_object().into_iter().flatten().filter(|(k, _)| !present.contains(*k)).map(|(k, v)| (k.clone(), v.clone())).collect();
        for (id, e) in gone {
            let far = js_text(&e["id"]);
            if truthy(&e["made"]) && shared.contains(&far) {
                let now = self.api("GET", &format!("/v1/sources/{far}"), None, &[], &[404])?;
                if now["status"].as_u64() < Some(400) {
                    self.api("DELETE", &format!("/v1/sources/{far}"), None, &[("If-Match", now["etag"].as_str().unwrap_or(""))], &[])?;
                }
            }
            if let Some(o) = self.ledger["sources"].as_object_mut() {
                o.shift_remove(&id);
            }
            self.save()?;
        }
        Ok(())
    }
    fn viewed(&mut self, views: Vec<(String, Items, Vec<(String, Value)>)>) -> R<()> {
        let mut kept = Items::new();
        let mut add: Vec<(&str, &String, &Value)> = views.iter().flat_map(|(id, a, _)| a.iter().map(move |(k, v)| (id.as_str(), k, v))).collect();
        add.sort_by_key(|x| x.2["at"].as_i64());
        let take = |me: &Self, kept: &mut Items, id: &str| -> R<Value> {
            if let Some(s) = kept.remove(id) {
                return Ok(s);
            }
            let far = js_text(&me.ledger["sources"][id]["id"]);
            Ok(me.api("GET", &format!("/v1/history/sources/{far}"), None, &[], &[])?["body"].take())
        };
        for (id, k, v) in add {
            let mut s = take(self, &mut kept, id)?;
            let known = !self.ledger["sources"][id]["views"][k].is_null();
            if known || !s["state"]["items"].as_array().is_some_and(|l| l.iter().any(|i| key(&i["reference"]) == *k)) {
                self.history(&mut s, json!({"kind":"touch","viewedAt":v["at"],"reference":v["ref"],"snapshot":v["snapshot"]}))?;
            }
            self.ledger["sources"][id]["views"][k] = json!({"at":v["at"],"ref":v["ref"]});
            kept.insert(id.into(), s);
        }
        for (id, _, gone) in &views {
            for (k, v) in gone {
                let mut s = take(self, &mut kept, id)?;
                self.history(&mut s, json!({"kind":"remove","viewedAt":when::now(),"reference":v["ref"]}))?;
                self.ledger["sources"][id]["views"][k]["on"] = json!(0);
                kept.insert(id.clone(), s);
            }
        }
        Ok(())
    }
    fn one(&self, meta: &Value, id: &str, entry: &mut Value, shared: &mut HashSet<String>, views: &mut Vec<(String, Items, Vec<(String, Value)>)>, lists: &mut Vec<(String, String)>) -> R<()> {
        // A source without a form that the server accepts stays here.
        let Ok(plain) = source_of(meta, false) else { return Ok(()) };
        let text = plain["kind"] == "m3u-text";
        let mut about = plain.clone();
        about["id"] = json!("");
        let hash = json!(sha_hex(json!([about, if text { json!([meta["updateDate"], meta["count"]]) } else { json!(0) }]).to_string()));
        let complete = |target: &str| -> R<Option<Value>> {
            let mut s = if text {
                let d = self.local("DB_GET_APP_PLAYLIST", vec![json!(id)])?;
                let Ok(s) = source_of(&d, true) else { return Ok(None) };
                s
            } else {
                plain.clone()
            };
            s["id"] = json!(target);
            Ok(valid(&s).then_some(s))
        };
        if entry.is_null() {
            let Some(b) = complete(&uuid())? else { return Ok(()) };
            let r = self.api("PUT", &format!("/v1/sources/{}", js_text(&b["id"])), Some(&b), &[("If-None-Match", "*")], &[])?;
            *entry = json!({"id":r["body"]["id"],"made":r["status"] == 201,"hash":hash});
            shared.insert(js_text(&entry["id"]));
        }
        let far = js_text(&entry["id"]);
        if !shared.contains(&far) {
            // Removed on a device.
            return Ok(());
        }
        if entry["hash"] != hash {
            let now = self.api("GET", &format!("/v1/sources/{far}"), None, &[], &[])?;
            if now["body"]["kind"] == plain["kind"] {
                let Some(b) = complete(&far)? else { return Ok(()) };
                self.api("PATCH", &format!("/v1/sources/{far}"), Some(&b), &[("If-Match", now["etag"].as_str().unwrap_or(""))], &[])?;
            }
            entry["hash"] = hash;
        }
        let context = self.api("GET", &format!("/v1/favorites/sources/{far}"), None, &[], &[])?["body"].take();
        if entry["incarnation"] != context["sourceIncarnation"] || !entry["favorites"].is_object() {
            entry["incarnation"] = context["sourceIncarnation"].clone();
            for k in ["favorites", "views", "positions"] {
                entry[k] = json!({});
            }
        }
        let place = |content: &Value| json!({"instanceId":self.host.store.id,"scope":"shared","sourceId":far,"sourceIncarnation":context["sourceIncarnation"],"content":content});
        let array = |v: Value| if let Value::Array(l) = v { l } else { vec![] };
        // Favorites. Entries hidden by the parental lock stay as they are.
        let provider = js_text(&context["provider"]);
        let mut hidden = HashSet::new();
        let mut recent: Option<Vec<Value>> = None;
        let favorites: Option<Vec<Value>> = match provider.as_str() {
            "xtream" => {
                let l: Vec<Value> = array(self.local("DB_GET_FAVORITES", vec![json!(id)])?).iter().filter_map(xtream).collect();
                let open: HashSet<String> = l.iter().map(|f| key(&f["ref"])).collect();
                hidden = array(self.local("DB_GET_FAVORITES_FOR_BACKUP", vec![json!(id)])?).iter().filter_map(xtream).map(|f| key(&f["ref"])).filter(|k| !open.contains(k)).collect();
                recent = Some(array(self.local("DB_GET_RECENT_ITEMS", vec![json!(id), json!({"all":true})])?).iter().filter_map(|i| seen(xtream(i), &i["viewed_at"])).collect());
                Some(l)
            }
            "stalker" => {
                let of = |k: &str| meta[k].as_array().cloned().unwrap_or_default();
                recent = Some(of("recentlyViewed").iter().filter_map(|i| seen(stalker(i), &i["added_at"])).collect());
                Some(of("favorites").iter().filter_map(stalker).collect())
            }
            _ => {
                let of = |k: &str| meta[k].as_array().cloned().unwrap_or_default();
                let (list, last) = (of("favorites"), of("recentlyViewed"));
                let sum = sha_hex(json!([list, last]).to_string());
                let new = (!list.is_empty() || !last.is_empty()) && entry["m3u"] != sum.as_str();
                let mut doc = if new { self.local("DB_GET_APP_PLAYLIST", vec![json!(id)])? } else { Value::Null };
                let channels = array(if doc["playlist"]["items"].is_array() { doc["playlist"]["items"].take() } else { doc["items"].take() });
                lists.push((id.into(), sum));
                (new || list.is_empty()).then(|| {
                    recent = Some(last.iter().filter_map(|v| seen(m3u(&v["url"], &channels), &v["added_at"])).collect());
                    list.iter().filter_map(|v| m3u(v, &channels)).collect()
                })
            }
        };
        if let Some(l) = favorites {
            let want = by_key(l);
            let add: Vec<(&String, &Value, bool)> = want.iter().filter(|(k, _)| entry["favorites"][*k]["on"] != 1).map(|(k, f)| (k, f, true)).collect();
            let old = entry["favorites"].clone();
            let gone: Vec<(&String, &Value, bool)> = old.as_object().into_iter().flatten().filter(|(k, v)| v["on"] == 1 && !want.contains_key(*k) && !hidden.contains(*k)).map(|(k, v)| (k, v, false)).collect();
            if !add.is_empty() || !gone.is_empty() {
                let now = self.states("favorites", &far)?;
                // Older favorites first, as the server lists them by change.
                for (k, f, member) in add.into_iter().chain(gone) {
                    let s = now.get(k);
                    let revision = s.and_then(|s| s["revision"].as_i64()).unwrap_or(0);
                    // Without a record here, a removal on a device wins.
                    if s.is_some_and(|s| s["member"] == true) != member && (!entry["favorites"][k].is_null() || revision == 0) {
                        let mut o = self.op();
                        o["expectedRevision"] = json!(revision);
                        o["member"] = json!(member);
                        if member {
                            o["snapshot"] = f["snapshot"].clone();
                        }
                        self.api("POST", "/v1/favorites/operations", Some(&json!({"address":place(&f["ref"]),"operation":o})), &[], &[400])?;
                    }
                    entry["favorites"][k] = json!({"on":member as i32,"ref":f["ref"]});
                }
            }
        }
        if let Some(l) = recent {
            let want = by_key(l);
            let oldest = want.values().filter_map(|v| v["at"].as_i64()).min();
            let old = |k: &str| entry["views"][k]["at"].as_i64();
            let gone: Vec<(String, Value)> = entry["views"].as_object().into_iter().flatten().filter(|(k, v)| v["on"] != 0 && !want.contains_key(*k) && oldest.map_or(true, |o| v["at"].as_i64() > Some(o))).map(|(k, v)| (k.clone(), v.clone())).collect();
            let add: Items = want.iter().filter(|(k, v)| !old(k).is_some_and(|a| Some(a) >= v["at"].as_i64())).map(|(k, v)| (k.clone(), v.clone())).collect();
            if !add.is_empty() || !gone.is_empty() {
                views.push((id.into(), add, gone));
            }
        }
        // Playback progress of movies and episodes.
        if provider != "m3u" {
            let mut want = Items::new();
            for p in array(self.local("DB_GET_ALL_PLAYBACK_POSITIONS", vec![json!(id)])?) {
                let Some(n) = whole(&p["contentXtreamId"]).filter(|n| *n >= 0) else { continue };
                let content = match p["contentType"].as_str() {
                    Some("vod") => json!({"provider":provider,"kind":"vod","id":n.to_string()}),
                    Some("episode") if provider == "xtream" && !p["seriesXtreamId"].is_null() => json!({"provider":provider,"kind":"episode","id":n.to_string(),"seriesId":js_text(&p["seriesXtreamId"])}),
                    _ => continue,
                };
                let (duration, at) = (p["durationSeconds"].as_f64().unwrap_or(0.).floor() as i64, (p["positionSeconds"].as_f64().unwrap_or(0.).floor() as i64).max(0));
                let done = duration > 0 && (at as f64 / duration as f64 * 100.).round() >= 90.;
                let mut resume = json!({"positionSeconds":at});
                if duration > 0 {
                    resume["durationSeconds"] = json!(duration);
                }
                let mut about = json!({"contentXtreamId":n});
                for k in ["seriesXtreamId", "seasonNumber", "episodeNumber"] {
                    if let Some(v) = p[k].as_i64().filter(|v| *v >= 0) {
                        about[k] = json!(v);
                    }
                }
                let t = time(&p["updatedAt"]);
                if t != 0 {
                    about["playedAt"] = json!(when::iso(t));
                }
                let operation = json!({"kind":"import","watched":done,"resume":if done { Value::Null } else { resume },"positionMetadata":about});
                want.insert(key(&content), json!({"content":content,"sum":format!("{at}/{duration}"),"operation":operation}));
            }
            let old = entry["positions"].clone();
            let gone: Vec<(String, Value)> = old.as_object().into_iter().flatten().filter(|(k, v)| truthy(&v["sum"]) && !want.contains_key(*k)).map(|(k, v)| (k.clone(), json!({"content":v["content"],"sum":"","operation":{"kind":"reset"}}))).collect();
            let add: Vec<(String, Value)> = want.into_iter().filter(|(k, v)| old[k]["sum"] != v["sum"]).collect();
            if !add.is_empty() || !gone.is_empty() {
                let now = self.states("activity", &far)?;
                for (k, v) in add.into_iter().chain(gone) {
                    let revision = now.get(&k).and_then(|s| s["revision"].as_i64()).unwrap_or(0);
                    if !old[&k].is_null() || revision == 0 {
                        let mut o = self.op();
                        o["expectedRevision"] = json!(revision);
                        o.as_object_mut().into_iter().for_each(|o| o.extend(v["operation"].as_object().cloned().unwrap_or_default()));
                        self.api("POST", "/v1/activity/operations", Some(&json!({"address":place(&v["content"]),"operation":o})), &[], &[400])?;
                    }
                    entry["positions"][&k] = json!({"sum":v["sum"],"content":v["content"]});
                }
            }
        }
        Ok(())
    }
}
impl Share {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}
impl Work {
    pub fn share_on(&self) -> bool {
        !truthy(&self.desk.setting("IPTVCRAFT_NO_SHARE"))
    }
    /// Whether the library goes to the server now. With a number: whether that session still lasts.
    fn sharing(&self, turn: Option<u64>) -> bool {
        let s = self.share.lock();
        s.host.is_some() && turn.map_or(true, |t| t == s.turn) && self.desk.paired().is_none() && self.share_on()
    }
    fn share_soon(&self, wait: u64) {
        let mut s = self.share.lock();
        let at = Instant::now() + Duration::from_millis(wait);
        if s.host.is_some() && s.due.map_or(true, |d| at < d) {
            s.due = Some(at);
            self.share.bell.notify_all();
        }
    }
    /// The server started or ended.
    pub fn share_with(&self, host: Option<Arc<Host>>) {
        let on = host.is_some();
        let turn = {
            let mut s = self.share.lock();
            *s = State { host, turn: s.turn + 1, restore: s.restore, ..Default::default() };
            self.share.bell.notify_all();
            s.turn
        };
        if !on || self.desk.paired().is_some() {
            return;
        }
        self.share_soon(1000);
        let me = self.me.clone();
        let _ = std::thread::Builder::new().name("share".into()).spawn(move || while me.upgrade().is_some_and(|w| w.share_wait(turn)) {});
    }
    /// Waits for work and does it. False when the session is over.
    fn share_wait(&self, turn: u64) -> bool {
        {
            let mut s = self.share.lock();
            // Woken now and then, so that the end of the program is noticed.
            let end = Instant::now() + Duration::from_secs(60);
            loop {
                let now = Instant::now();
                if s.turn != turn {
                    return false;
                }
                if s.due.is_some_and(|d| d <= now) {
                    s.due = None;
                    break;
                }
                if now >= end {
                    return true;
                }
                let wait = s.due.unwrap_or(end).min(end) - now;
                s = self.share.bell.wait_timeout(s, wait).unwrap_or_else(|e| e.into_inner()).0;
            }
        }
        let _ = self.share_now(turn);
        true
    }
    fn share_now(&self, turn: u64) -> R<()> {
        let _one = self.share.run.lock().unwrap_or_else(|e| e.into_inner());
        if !self.sharing(Some(turn)) {
            return Ok(());
        }
        let Some(host) = self.share.lock().host.clone() else { return Ok(()) };
        let saved = std::fs::read(self.desk.data.join("hosted-server/share.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).filter(|l| l["instance"] == host.store.id.as_str() && l["sources"].is_object());
        let ledger = saved.unwrap_or_else(|| json!({"instance":host.store.id,"device":uuid(),"sources":{}}));
        let out = Run { work: self, host, turn, ledger }.push();
        let mut s = self.share.lock();
        if s.turn != turn {
            return Ok(());
        }
        match &out {
            Ok(_) => s.failures = 0,
            Err(e) => {
                #[cfg(debug_assertions)]
                eprintln!("share {}", e.message);
                let _ = e;
                s.failures += 1;
                if s.failures < 6 {
                    let at = Instant::now() + Duration::from_secs(15 * s.failures as u64);
                    s.due = Some(s.due.map_or(at, |d| d.max(at)));
                }
            }
        }
        out
    }
    /// The library changed.
    pub fn share_change(&self, channel: &str) {
        if watched(channel) && self.sharing(None) {
            self.share.lock().failures = 0;
            self.share_soon(if channel.contains("POSITION") { 10_000 } else { 1500 });
        }
    }
    /// Everything is on the server before this program moves to it.
    pub fn share_all(&self) -> R<()> {
        if !self.sharing(None) {
            return Ok(());
        }
        let turn = self.share.lock().turn;
        self.share_now(turn).map_err(|_| "The library could not be shared".into())
    }
    pub fn share_set(&self, on: bool) {
        self.desk.keep("IPTVCRAFT_NO_SHARE", json!(!on));
        {
            let mut s = self.share.lock();
            s.failures = 0;
            s.restore |= on;
            if !on {
                s.due = None;
            }
        }
        if on {
            self.share_soon(100);
        }
    }
}
#[test]
fn references() {
    assert_eq!(time(&json!("2024-01-02 03:04:05")), 1_704_164_645_000);
    assert_eq!((time(&json!(1_704_164_645)), time(&json!("1704164645000")), time(&json!("x")), time(&Value::Null)), (1_704_164_645_000, 1_704_164_645_000, 0, 0));
    let x = xtream(&json!({"type":"vod","xtream_id":"17","title":"A\nB","tmdb_id":5})).unwrap();
    assert_eq!(x, json!({"ref":{"provider":"xtream","kind":"movie","id":"17"},"snapshot":{"title":"A B","tmdbId":"5"}}));
    assert_eq!(key(&x["ref"]), sha_hex(r#"["xtream","movie","17"]"#));
    assert_eq!(stalker(&json!({"id":3,"series":[1,"2",0],"name":"S"})).unwrap()["snapshot"]["episodes"], json!([1, 2]));
    assert!(stalker(&json!({"id":"a/b","category_id":"vod"})).is_none());
    let l = [json!({"id":"c","url":"http://h/1","name":"One"})];
    assert_eq!(m3u(&json!("c"), &l), m3u(&json!("http://h/1"), &l));
    assert!(watched("DB_SAVE_PLAYBACK_POSITION") && watched("DB_UPSERT_APP_PLAYLIST") && !watched("DB_GET_APP_PLAYLIST") && !watched("DB_SAVE_CONTENT"));
}
