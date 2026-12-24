//! Everything that uses a stream of a source: the players, recordings and downloads of this computer and each connected
//! device. Three features read this list: the connection guard, "Continue on another device" and the source health report.
//! Nothing runs while nobody asks. Addresses, user names and passwords stay in this process.
use super::{millis, Work};
use crate::{
    db::R,
    desk::{js_text, truthy},
    net::{self, Ask},
    when,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{atomic::AtomicBool, Condvar, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use tauri::Url;

const LEASE: i64 = 35_000;
const DAY: i64 = 86_400_000;
/// A browser tab of a device, or the page of this computer.
#[derive(Clone, Debug)]
pub struct Client {
    pub id: String,
    pub device: String,
    pub name: String,
}
impl Client {
    fn pc() -> Self {
        Client { id: "pc".into(), device: "pc".into(), name: String::new() }
    }
    /// `device:tab` as the web app sends it.
    pub fn read(v: &Value) -> Option<Self> {
        let id = clean(&v["id"], 80);
        let (d, t) = id.split_once(':')?;
        let ok = |t: &str, a: usize, b: usize| (a..=b).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b));
        (ok(d, 8, 40) && ok(t, 4, 20)).then(|| Client { device: d.into(), name: clean(&v["name"], 40), id: id.clone() })
    }
}
#[derive(Clone)]
struct Lease {
    client: String,
    device: String,
    url: String,
    title: String,
    live: bool,
    position: f64,
    paused: bool,
    at: i64,
}
#[derive(Clone)]
struct Device {
    name: String,
    seen: i64,
    now: i64,
}
#[derive(Clone)]
struct Offer {
    id: String,
    title: String,
    item: Value,
    url: String,
    position: f64,
    live: bool,
    from: String,
    stream: String,
    at: i64,
}
#[derive(Clone, Copy, Default)]
struct Limit {
    max: i64,
    active: i64,
    at: i64,
}
#[derive(Default)]
struct State {
    leases: HashMap<String, Lease>,
    devices: Option<HashMap<String, Device>>,
    limits: HashMap<String, Limit>,
    offers: HashMap<String, Offer>,
    /// The newest request of a tab that waits for news.
    waiting: HashMap<String, u64>,
    mail: HashMap<String, Vec<Value>>,
    left: HashMap<String, (f64, i64)>,
    places: HashMap<String, (f64, String, i64)>,
    next: u64,
}
type Drop = Box<dyn Fn(&str) + Send + Sync>;
#[derive(Default)]
pub struct Streams {
    state: Mutex<State>,
    news: Condvar,
    /// Ends the media that the server converts for a tab.
    dropped: Mutex<Option<Drop>>,
}
fn clean(v: &Value, n: usize) -> String {
    v.as_str().map(|t| t.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().chars().take(n).collect()).unwrap_or_default()
}
fn number(v: &Value) -> f64 {
    v.as_f64().filter(|n| *n >= 0.).unwrap_or(0.)
}
struct Account {
    key: String,
    origin: String,
    user: String,
    pass: String,
    kind: String,
    id: u64,
}
fn key_of(user: &str, pass: &str) -> String {
    Sha256::digest(format!("{user}\0{pass}")).iter().take(12).map(|b| format!("{b:02x}")).collect()
}
fn plain(t: &str) -> Option<String> {
    let (b, mut o, mut i) = (t.as_bytes(), vec![], 0);
    while i < b.len() {
        if b[i] == b'%' {
            o.push(u8::from_str_radix(t.get(i + 1..i + 3)?, 16).ok()?);
            i += 3;
        } else {
            o.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(o).ok()
}
/// An Xtream address names the account. Two servers of one provider count as one.
fn account(url: &str) -> Option<Account> {
    let u = Url::parse(url).ok().filter(|u| matches!(u.scheme(), "http" | "https"))?;
    let q = |k: &str| u.query_pairs().find(|(n, v)| n == k && !v.is_empty()).map(|(_, v)| v.into_owned());
    let mut l: Vec<&str> = u.path().strip_prefix('/')?.split('/').collect();
    let kind = if l.len() > 3 && ["live", "movie", "series", "timeshift"].contains(&l[0]) { l.remove(0) } else { "" };
    let m = (l.len() >= 3 && l.iter().all(|p| !p.is_empty())).then(|| {
        let last = l[l.len() - 1];
        let stem = last.rsplit_once('.').filter(|(s, e)| !s.is_empty() && !e.is_empty() && e.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')).map_or(last, |(s, _)| s);
        (l[0], l[1], stem)
    });
    let (user, pass) = match (q("username"), q("password"), m) {
        (Some(a), Some(b), _) => (a, b),
        (_, _, Some(m)) => (plain(m.0)?, plain(m.1)?),
        _ => return None,
    };
    let id = m.filter(|m| m.2.bytes().all(|b| b.is_ascii_digit())).and_then(|m| m.2.parse().ok()).unwrap_or(0);
    Some(Account { key: key_of(&user, &pass), origin: u.origin().ascii_serialization(), user, pass, kind: if kind.is_empty() { "live".into() } else { kind.into() }, id })
}
fn title_of(url: &str) -> String {
    account(url).filter(|a| a.id > 0).map_or_else(|| url.into(), |a| format!("{}{}{}", a.key, a.kind, a.id))
}
fn card(o: &Offer, from: String) -> Value {
    json!({"offer":{"id":o.id,"title":o.title,"position":crate::db::num(o.position),"live":o.live,"from":from}})
}
fn reason(e: &net::Failure) -> &'static str {
    if matches!(e.code, "ECONNABORTED" | "ETIMEDOUT") { "timeout" } else { "network" }
}
fn type_of(m: &Value) -> &'static str {
    if truthy(&m["macAddress"]) {
        "Stalker portal"
    } else if truthy(&m["serverUrl"]) {
        "Xtream account"
    } else if truthy(&m["url"]) {
        "M3U address"
    } else {
        "M3U file"
    }
}
fn stamp(v: &Value) -> i64 {
    v.as_i64().or_else(|| v.as_f64().map(|n| n as i64)).or_else(|| when::parse(v.as_str()?)).filter(|t| *t > 0).unwrap_or(0)
}
enum Bad {
    Status(u32),
    Invalid,
    Lost(&'static str),
}
fn info(a: &Account, agent: &str, ms: u64) -> Result<Value, Bad> {
    let mut u = Url::parse(&a.origin).map_err(|_| Bad::Invalid)?;
    u.set_path("/player_api.php");
    u.query_pairs_mut().append_pair("username", &a.user).append_pair("password", &a.pass);
    let headers = vec![("User-Agent".to_string(), agent.to_string()), ("Accept".to_string(), "application/json".to_string())];
    let r = net::ask(&Ask { url: u.into(), headers, timeout: ms, limit: 1_000_000, ..Default::default() }, &AtomicBool::new(false)).map_err(|e| if e.code == "ERR_BAD_RESPONSE" { Bad::Invalid } else { Bad::Lost(reason(&e)) })?;
    if !(200..300).contains(&r.status) {
        return Err(Bad::Status(r.status));
    }
    serde_json::from_slice(&r.body).map_err(|_| Bad::Invalid)
}
fn whole(v: &Value) -> i64 {
    v.as_i64().or_else(|| v.as_str()?.trim().parse().ok()).filter(|n| *n > 0).unwrap_or(0)
}
/// Several sources are checked at once and share one saved report.
static HEALTH: Mutex<()> = Mutex::new(());
impl Work {
    fn flow(&self) -> MutexGuard<'_, State> {
        self.streams.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn on_drop(&self, f: Option<Drop>) {
        if let Ok(mut d) = self.streams.dropped.lock() {
            *d = f;
        }
    }
    fn known<'a>(&self, st: &'a mut State) -> &'a mut HashMap<String, Device> {
        st.devices.get_or_insert_with(|| {
            let all = self.desk.setting("IPTVCRAFT_DEVICES");
            all.as_array().into_iter().flatten().filter(|d| when::now() - stamp(&d["seen"]) < 30 * DAY).map(|d| (js_text(&d["id"]), Device { name: js_text(&d["name"]), seen: stamp(&d["seen"]), now: 0 })).collect()
        })
    }
    fn meet(&self, c: &Client) {
        if c.id == "pc" {
            return;
        }
        let (name, now) = (if c.name.is_empty() { "Device" } else { &c.name }, when::now());
        let list = {
            let mut st = self.flow();
            let all = self.known(&mut st);
            if let Some(d) = all.get_mut(&c.device).filter(|d| d.name == name && now - d.seen < DAY) {
                d.now = now;
                return;
            }
            all.insert(c.device.clone(), Device { name: name.into(), seen: now, now });
            let mut l: Vec<_> = all.iter().map(|(id, d)| (d.seen, json!({"id":id,"name":d.name,"seen":d.seen}))).collect();
            l.sort_by_key(|d| std::cmp::Reverse(d.0));
            l.into_iter().take(8).map(|d| d.1).collect::<Vec<_>>()
        };
        self.desk.keep("IPTVCRAFT_DEVICES", json!(list));
    }
    fn label(&self, st: &mut State, id: &str) -> String {
        if id == "pc" {
            return "the PC".into();
        }
        let all = self.known(st);
        let Some(d) = all.get(id) else { return "A device".into() };
        let mut same: Vec<&String> = all.iter().filter(|(_, x)| x.name == d.name).map(|(i, _)| i).collect();
        same.sort();
        if same.len() > 1 { format!("{} {}", d.name, same.iter().position(|i| *i == id).unwrap_or(0) + 1) } else { d.name.clone() }
    }
    fn seen(&self, r: &Value, c: &Client) -> String {
        if r["device"] != c.device.as_str() {
            self.label(&mut self.flow(), r["device"].as_str().unwrap_or(""))
        } else if c.id == "pc" {
            "This PC".into()
        } else {
            "This device".into()
        }
    }
    /// Messages for one browser tab. A tab that waits gets them at once.
    fn tell_client(&self, client: &str, m: Value) {
        if client == "pc" {
            return self.desk.event("craft:streams", m);
        }
        let mut st = self.flow();
        let b = st.mail.entry(client.into()).or_default();
        b.push(m);
        if b.len() > 10 {
            b.remove(0);
        }
        self.streams.news.notify_all();
    }
    fn drop_lease(&self, id: &str) {
        let l = self.flow().leases.remove(id);
        if let Some(l) = l.filter(|l| l.client != "pc") {
            if let Some(f) = self.streams.dropped.lock().ok().as_ref().and_then(|f| f.as_ref()) {
                f(&l.client);
            }
        }
    }
    fn uses(&self, sweep: bool) -> Vec<Value> {
        let now = when::now();
        let old: Vec<String> = self.flow().leases.iter().filter(|(_, l)| now - l.at > LEASE).map(|(k, _)| k.clone()).collect();
        for id in old {
            if sweep {
                self.drop_lease(&id);
            } else {
                self.flow().leases.remove(&id);
            }
        }
        let mut rows: Vec<Value> = self.flow().leases.iter().map(|(id, l)| {
            let at = l.position + if l.live || l.paused { 0. } else { (now - l.at) as f64 / 1000. };
            json!({"id":id,"client":l.client,"device":l.device,"url":l.url,"title":l.title,"live":l.live,"position":at})
        }).collect();
        for mut s in self.playing() {
            s["client"] = json!("pc");
            s["device"] = json!("pc");
            s["player"] = json!(true);
            rows.push(s);
        }
        for s in self.open_outside() {
            rows.push(json!({"id":s["id"],"url":s["streamUrl"],"title":clean(&s["title"], 200),"client":"pc","device":"pc","kind":"external","position":0}));
        }
        if let Some(id) = self.current_load() {
            if let Ok(Some(r)) = self.desk.reader().and_then(|db| db.get("SELECT url,title FROM downloads WHERE id=?", &[json!(id)])) {
                rows.push(json!({"id":format!("download:{id}"),"url":r["url"],"title":clean(&r["title"], 200),"client":"pc","device":"pc","kind":"download","position":0}));
            }
        }
        for r in &mut rows {
            r["key"] = json!(r["url"].as_str().and_then(account).map(|a| a.key));
        }
        rows
    }
    /// Notes the limit of an account. Any answer that names it will do.
    pub fn learn(&self, user: &str, pass: &str, info: &Value) -> (i64, i64) {
        let l = Limit { max: whole(&info["max_connections"]), active: whole(&info["active_cons"]), at: when::now() };
        self.flow().limits.insert(key_of(user, pass), l);
        (l.max, l.active)
    }
    fn limit(&self, a: &Account, fresh: bool) -> Limit {
        let old = self.flow().limits.get(&a.key).copied();
        if let Some(l) = old.filter(|l| !fresh && when::now() - l.at < 600_000) {
            return l;
        }
        match info(a, "IPTVCraft/1.0", 4000) {
            Ok(v) => {
                let (max, active) = self.learn(&a.user, &a.pass, &v["user_info"]);
                Limit { max, active, at: 0 }
            }
            Err(_) => old.unwrap_or_default(),
        }
    }
    /// Stops one use and returns where it stood.
    fn halt(&self, id: &str, to: &str) -> R<Option<f64>> {
        let Some(row) = self.uses(false).into_iter().find(|r| r["id"] == id) else { return Ok(None) };
        let by = if row["device"] == to { "Stopped for the other stream.".into() } else { format!("Playback continues on {}.", self.label(&mut self.flow(), to)) };
        if let Some(n) = id.strip_prefix("download:").and_then(|n| n.parse::<i64>().ok()) {
            self.load("DOWNLOADS_PAUSE", &[json!(n)])?;
        } else if row["kind"] == "external" {
            self.close_outside(id)?;
        } else if row["player"] == true {
            let plays = || self.playing().iter().any(|s| s["id"] == id);
            self.desk.event("craft:streams", json!({"stop":id,"by":by}));
            for _ in 0..20 {
                if !plays() {
                    break;
                }
                std::thread::sleep(millis(100));
            }
            if plays() {
                self.halt_player(id, &by);
            }
        } else {
            self.tell_client(row["client"].as_str().unwrap_or(""), json!({"stop":id,"by":by}));
            for _ in 0..30 {
                if !self.flow().leases.contains_key(id) {
                    break;
                }
                std::thread::sleep(millis(100));
            }
            self.drop_lease(id);
        }
        let at = self.flow().left.get(id).filter(|l| when::now() - l.1 < 20_000).map(|l| l.0).unwrap_or(number(&row["position"]));
        if row["live"] != true {
            self.note_place(&js_text(&row["url"]), at, &js_text(&row["device"]));
        }
        Ok(Some(at))
    }
    /// Where a title was last watched, so a player that was stopped goes on there.
    fn note_place(&self, url: &str, at: f64, device: &str) {
        if at <= 0. {
            return;
        }
        let mut st = self.flow();
        st.places.insert(title_of(url), (at, device.into(), when::now()));
        while st.places.len() > 50 {
            let Some(k) = st.places.iter().min_by_key(|p| p.1 .2).map(|p| p.0.clone()) else { return };
            st.places.remove(&k);
        }
    }
    /// The provider needs a moment to notice. Without an answer, start after a short pause.
    fn free(&self, a: Option<&Account>) {
        let Some(a) = a else { return };
        std::thread::sleep(millis(300));
        let end = Instant::now() + millis(8000);
        while Instant::now() < end {
            let l = self.limit(a, true);
            if l.max == 0 || l.active < l.max {
                return;
            }
            std::thread::sleep(millis(600));
        }
    }
    fn ask_stream(&self, c: &Client, w: &Value) -> R<Value> {
        let url = js_text(&w["url"]);
        let a = account(&url);
        let slot = w["session"].as_str().map(String::from).unwrap_or_else(|| if c.id == "pc" { "pc:page".into() } else { c.id.clone() });
        if let Some(a) = &a {
            let others = || self.uses(true).into_iter().filter(|r| r["key"] == a.key.as_str() && r["id"] != slot.as_str()).collect::<Vec<_>>();
            let mut rows = others();
            if !rows.is_empty() {
                let max = self.limit(a, false).max as usize;
                if max > 0 {
                    // A player that is just closing on the same device.
                    for _ in 0..8 {
                        if rows.len() < max || !rows.iter().all(|r| r["client"] == c.id.as_str() && (r["player"] == true || r["kind"].is_null())) {
                            break;
                        }
                        std::thread::sleep(millis(200));
                        rows = others();
                    }
                    if rows.len() >= max {
                        let wanted = |r: &Value| w["take"].as_array().is_some_and(|t| t.contains(&r["id"]));
                        let take: Vec<_> = rows.iter().filter(|r| wanted(r)).collect();
                        if rows.len() - take.len() >= max {
                            let outside = (self.limit(a, true).active - rows.len() as i64).max(0);
                            let list: Vec<_> = rows.iter().map(|r| json!({"id":r["id"],"name":self.seen(r, c),"title":r["title"],"kind":kind(r)})).collect();
                            return Ok(json!({"ok":false,"limit":max,"outside":outside,"others":list}));
                        }
                        for r in take {
                            self.halt(&js_text(&r["id"]), &c.device)?;
                        }
                        self.free(Some(a));
                    }
                }
            }
        }
        if let Some(id) = w["session"].as_str() {
            self.allow(id);
        } else if w["once"] != true {
            let l = Lease { client: c.id.clone(), device: c.device.clone(), url: url.clone(), title: clean(&w["title"], 200), live: truthy(&w["live"]), position: number(&w["position"]), paused: false, at: when::now() };
            self.flow().leases.insert(slot, l);
        }
        let since = number(&w["since"]) as i64;
        // The title plays here now, so a card that offers it is done.
        if since > 0 {
            let done = {
                let mut st = self.flow();
                let hit = st.offers.get(&c.device).is_some_and(|o| title_of(&o.url) == title_of(&url));
                if hit { st.offers.remove(&c.device) } else { None }
            };
            if let Some(o) = done {
                self.tell_client(&c.id, json!({"done":o.id}));
            }
        }
        let mut out = json!({"ok":true});
        if since > 0 && !truthy(&w["live"]) {
            if let Some(p) = self.flow().places.get(&title_of(&url)).filter(|p| p.1 != c.device && p.2 >= when::now() - since) {
                out["at"] = json!(p.0.floor() as i64);
            }
        }
        Ok(out)
    }
    /// One source has different ids here and on the server.
    fn place_for(&self, item: &Value, url: &str, to: &str) -> Option<Value> {
        let (map, a) = (self.shared_ids(), account(url));
        let metas = self.metas().unwrap_or_default();
        let hit = a.as_ref().and_then(|a| metas.iter().find(|m| truthy(&m["username"]) && truthy(&m["serverUrl"]) && key_of(&js_text(&m["username"]), m["password"].as_str().unwrap_or("")) == a.key));
        let xtream = hit.is_some();
        let pc = hit.map(|m| js_text(&m["_id"])).or_else(|| {
            let p = item["playlist"].as_str().unwrap_or("");
            if metas.iter().any(|m| m["_id"] == p) { Some(p.into()) } else { map.iter().find(|(_, v)| *v == p).map(|(k, _)| k.clone()) }
        })?;
        let playlist = if to == "pc" { pc } else { map.get(&pc)?.clone() };
        if !xtream {
            return Some(json!({"kind":"m3u","playlist":playlist,"url":url}));
        }
        if item["type"] == "episode" && truthy(&item["series"]) {
            return Some(json!({"kind":"episode","playlist":playlist,"id":item["id"],"series":item["series"],"season":crate::db::num(number(&item["season"])),"episode":crate::db::num(number(&item["episode"]))}));
        }
        let a = a.filter(|a| a.id > 0)?;
        let vod = item["type"] == "vod";
        Some(json!({"kind":if vod { "vod" } else { "live" },"playlist":playlist,"id":if vod { item["id"].clone() } else { json!(a.id) }}))
    }
    fn offer(&self, c: &Client, a: &Value) -> R<Value> {
        let to = a["to"].as_str().unwrap_or("");
        if to != "pc" && !self.known(&mut self.flow()).contains_key(to) {
            return Err("That device is not known any more.".into());
        }
        let url = js_text(&a["url"]);
        let item = self.place_for(&a["item"], &url, to).ok_or(if to == "pc" { "This source is not on the PC." } else { "This source is not shared with that device. Switch on \"Share this computer’s sources\" in the server settings." })?;
        let title = Some(clean(&a["title"], 200)).filter(|t| !t.is_empty()).unwrap_or_else(|| "this".into());
        let o = Offer { id: super::outside::uuid(), title, item, url, position: number(&a["position"]), live: truthy(&a["live"]), from: c.device.clone(), stream: js_text(&a["from"]), at: when::now() };
        let (m, tabs) = {
            let mut st = self.flow();
            let m = card(&o, self.label(&mut st, &c.device));
            st.offers.insert(to.into(), o);
            (m, st.waiting.keys().filter(|k| k.split(':').next() == Some(to)).cloned().collect::<Vec<_>>())
        };
        if to == "pc" {
            self.tell_client("pc", m);
        } else {
            for t in tabs {
                self.tell_client(&t, m.clone());
            }
        }
        Ok(json!({"sent":true}))
    }
    fn offered(&self, device: &str) -> Option<Value> {
        let mut st = self.flow();
        let o = st.offers.get(device).filter(|o| when::now() - o.at < DAY / 2)?.clone();
        Some(card(&o, self.label(&mut st, &o.from)))
    }
    fn metas(&self) -> R<Vec<Value>> {
        let b = self.desk.answer("DB_GET_APP_PLAYLIST_METAS", vec![])?;
        Ok(crate::desk::parse(&b)?.as_array().into_iter().flatten().filter(|m| truthy(&m["_id"])).cloned().collect())
    }
    /// The health report. Saved without address or login, so it is there before the next check.
    fn report(&self) -> R<Vec<Value>> {
        let one_at_a_time = HEALTH.lock();
        let (all, saved, rows) = (self.metas()?, self.desk.setting("IPTVCRAFT_HEALTH"), self.uses(false));
        let counts: HashMap<String, Value> = self.desk.reader().and_then(|db| db.all("SELECT c.playlist_id AS id,COUNT(*) AS n FROM content x JOIN categories c ON x.category_id=c.id GROUP BY c.playlist_id", &[])).unwrap_or_default().into_iter().map(|r| (js_text(&r["id"]), r["n"].clone())).collect();
        if let Some(o) = saved.as_object() {
            let keep: serde_json::Map<_, _> = o.iter().filter(|(id, _)| all.iter().any(|m| m["_id"] == id.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
            if keep.len() != o.len() {
                self.desk.keep("IPTVCRAFT_HEALTH", Value::Object(keep));
            }
        }
        drop(one_at_a_time);
        Ok(all.iter().map(|m| {
            let id = js_text(&m["_id"]);
            let mut v = saved[&id].as_object().cloned().unwrap_or_default();
            let key = truthy(&m["username"]).then(|| key_of(&js_text(&m["username"]), m["password"].as_str().unwrap_or("")));
            let title = Some(clean(&m["title"], 200)).filter(|t| !t.is_empty()).unwrap_or_else(|| "Untitled".into());
            let fresh = Some(stamp(&m["updateDate"])).filter(|t| *t > 0).unwrap_or_else(|| stamp(&m["importDate"]));
            let more = json!({"id":id,"title":title,"type":type_of(m),"refreshed":fresh,"items":counts.get(&id).cloned().unwrap_or_else(|| crate::db::num(number(&m["count"]))),"here":rows.iter().filter(|r| key.as_ref().is_some_and(|k| r["key"] == k.as_str())).count()});
            v.extend(more.as_object().cloned().unwrap_or_default());
            Value::Object(v)
        }).collect())
    }
    fn check_source(&self, id: &str) -> R<Value> {
        let all = self.metas()?;
        let m = all.iter().find(|m| m["_id"] == id).ok_or("This source was removed.")?;
        let (began, at) = (Instant::now(), when::now());
        let mut v = json!({"at":at,"max":0,"active":0,"expires":0});
        let agent = m["userAgent"].as_str().filter(|a| !a.is_empty()).unwrap_or("IPTVCraft/1.0");
        let mac = truthy(&m["macAddress"]);
        let mut look = || -> Result<&'static str, Bad> {
            if truthy(&m["serverUrl"]) && !mac {
                let u = Url::parse(&js_text(&m["serverUrl"])).map_err(|_| Bad::Lost("network"))?;
                let a = Account { key: String::new(), origin: u.origin().ascii_serialization(), user: m["username"].as_str().unwrap_or("").into(), pass: m["password"].as_str().unwrap_or("").into(), kind: String::new(), id: 0 };
                let r = info(&a, agent, 12_000)?;
                let u = &r["user_info"];
                if !u.is_object() && !u.is_array() {
                    return Ok("invalid");
                }
                let (max, active) = self.learn(&a.user, &a.pass, u);
                let end = whole(&u["exp_date"]) * 1000;
                v["max"] = json!(max);
                v["active"] = json!(active);
                v["expires"] = json!(end);
                let s = js_text(&u["status"]).to_lowercase();
                return Ok(if u["auth"] == 0 || u["auth"] == "0" {
                    "auth"
                } else if s == "expired" || end > 0 && end < when::now() {
                    "expired"
                } else if !u["status"].is_null() && !matches!(s.as_str(), "" | "active" | "trial") {
                    "disabled"
                } else {
                    "ok"
                });
            }
            let url = [&m["portalUrl"], &m["url"]].into_iter().find(|u| truthy(u)).map(js_text);
            let Some(url) = url else { return Ok("file") };
            let mut headers = vec![("User-Agent".to_string(), agent.to_string())];
            if !mac {
                headers.push(("Range".into(), "bytes=0-1023".into()));
            }
            let mut s = net::begin(&Ask { url, headers, timeout: 12_000, ..Default::default() }).map_err(|e| Bad::Lost(reason(&e)))?;
            if !(200..300).contains(&s.status) {
                return Err(Bad::Status(s.status));
            }
            if mac {
                return Ok("ok");
            }
            let mut b = vec![0; 4096];
            let n = s.next(&mut b).map_err(|e| Bad::Lost(reason(&e)))?;
            Ok(if String::from_utf8_lossy(&b[..n]).trim_start_matches('\u{feff}').trim_start().starts_with("#EXTM3U") { "ok" } else { "invalid" })
        };
        let state = match look() {
            Ok(s) => s,
            Err(Bad::Status(401 | 403)) => "auth",
            Err(Bad::Status(n)) => {
                v["status"] = json!(n);
                "http"
            }
            Err(Bad::Invalid) => "invalid",
            Err(Bad::Lost(w)) => w,
        };
        v["state"] = json!(state);
        if state != "file" {
            v["ms"] = json!(began.elapsed().as_millis() as u64);
        }
        if state == "ok" {
            v["ok"] = json!(at);
        } else if state != "file" {
            v["failed"] = json!(at);
            v["error"] = json!(state);
            if v["expires"] == 0 {
                v.as_object_mut().map(|o| o.shift_remove("expires"));
            }
        }
        let one_at_a_time = HEALTH.lock();
        let mut saved = self.desk.setting("IPTVCRAFT_HEALTH");
        if !saved.is_object() {
            saved = json!({});
        }
        let mut one = saved[id].as_object().cloned().unwrap_or_default();
        one.extend(v.as_object().cloned().unwrap_or_default());
        saved[id] = Value::Object(one);
        self.desk.keep("IPTVCRAFT_HEALTH", saved);
        drop(one_at_a_time);
        Ok(self.report()?.into_iter().find(|r| r["id"] == id).unwrap_or_default())
    }
    /// A request of the page or of a paired device.
    pub fn stream(&self, c: &Client, op: &str, a: &Value) -> R<Value> {
        self.meet(c);
        let id = a["id"].as_str().unwrap_or("");
        Ok(match op {
            "ask" => return self.ask_stream(c, a),
            // Every ten seconds while something plays.
            "beat" => {
                let place = {
                    let mut st = self.flow();
                    let Some(l) = st.leases.get_mut(id).filter(|l| l.client == c.id) else { return Ok(json!({"gone":true})) };
                    l.position = number(&a["position"]);
                    l.paused = truthy(&a["paused"]);
                    l.at = when::now();
                    (!l.live).then(|| (l.url.clone(), l.position, l.device.clone()))
                };
                if let Some((u, p, d)) = place {
                    self.note_place(&u, p, &d);
                }
                json!({})
            }
            "release" => {
                let at = number(&a["position"]);
                if let Some(u) = a["url"].as_str().filter(|u| !u.is_empty()) {
                    if c.id == "pc" {
                        self.note_place(u, at, "pc");
                    }
                    return Ok(json!({}));
                }
                let l = self.flow().leases.get(id).cloned();
                if l.as_ref().map_or(c.id != "pc", |l| l.client != c.id) {
                    return Ok(json!({}));
                }
                if let Some(l) = l.as_ref().filter(|l| !l.live) {
                    self.note_place(&l.url, at, &l.device);
                }
                if at > 0. {
                    let (mut st, now) = (self.flow(), when::now());
                    st.left.retain(|_, l| now - l.1 < 20_000);
                    st.left.insert(id.into(), (at, now));
                }
                if l.is_some() {
                    self.drop_lease(id);
                }
                json!({})
            }
            "targets" => {
                let mut st = self.flow();
                let now = when::now();
                let ids: Vec<(String, i64)> = self.known(&mut st).iter().map(|(k, d)| (k.clone(), d.now)).collect();
                let mut l: Vec<Value> = ids.into_iter().map(|(id, seen)| {
                    let on = now - seen < 30_000 || st.waiting.keys().any(|k| k.split(':').next() == Some(&id));
                    json!({"name":self.label(&mut st, &id),"id":id,"online":on})
                }).collect();
                if c.id != "pc" {
                    l.insert(0, json!({"id":"pc","name":"PC","online":true}));
                }
                l.retain(|r| r["id"] != c.device.as_str());
                l.sort_by_key(|r| r["online"] != true);
                json!(l)
            }
            "offer" => return self.offer(c, a),
            "offered" => self.offered(&c.device).unwrap_or_else(|| json!({})),
            "accept" => {
                let o = {
                    let mut st = self.flow();
                    let o = st.offers.get(&c.device).filter(|o| o.id == id && when::now() - o.at < DAY / 2).cloned().ok_or("This is not available any more.")?;
                    st.offers.remove(&c.device);
                    o
                };
                if truthy(&a["no"]) {
                    return Ok(json!({}));
                }
                let at = self.halt(&o.stream, &c.device)?;
                if at.is_some() {
                    self.free(account(&o.url).as_ref());
                }
                let at = at.or_else(|| self.flow().left.get(&o.stream).filter(|l| when::now() - l.1 < 20_000).map(|l| l.0)).unwrap_or(o.position);
                json!({"item":o.item,"title":o.title,"position":if o.live { 0 } else { at.floor() as i64 }})
            }
            "uses" => json!(self.uses(false).iter().map(|r| json!({"name":self.seen(r, c),"title":r["title"],"kind":kind(r)})).collect::<Vec<_>>()),
            "health" => json!(self.report()?),
            "check" => return self.check_source(id),
            "notices" => {
                let (now, all) = (when::now(), self.desk.setting("IPTVCRAFT_HEALTH"));
                json!(all.as_object().into_iter().flatten().filter_map(|(id, h)| h["expires"].as_i64().filter(|e| *e > now && *e - now < 7 * DAY).map(|e| json!({"id":id,"expires":e}))).collect::<Vec<_>>())
            }
            _ => return Err("Unknown request".into()),
        })
    }
    pub fn page_stream(&self, a: &[Value]) -> R<Value> {
        self.stream(&Client::pc(), a[0].as_str().unwrap_or(""), if a[1].is_object() { &a[1] } else { &Value::Null })
    }
    /// News for a tab. Holds the request until there are some. `gone` tells when the tab closed it.
    pub fn wait_news(&self, c: &Client, known: bool, gone: impl Fn() -> bool) -> Value {
        self.meet(c);
        if !known {
            if let Some(m) = self.offered(&c.device) {
                self.tell_client(&c.id, m);
            }
        }
        let mut st = self.flow();
        st.next += 1;
        let n = st.next;
        st.waiting.insert(c.id.clone(), n);
        // A newer request of the same tab ends this one.
        self.streams.news.notify_all();
        let end = Instant::now() + Duration::from_secs(25);
        loop {
            let newer = st.waiting.get(&c.id) != Some(&n);
            let now = Instant::now();
            if newer || now >= end || gone() || st.mail.get(&c.id).is_some_and(|m| !m.is_empty()) {
                if !newer {
                    st.waiting.remove(&c.id);
                }
                if let Some(d) = self.known(&mut st).get_mut(&c.device) {
                    d.now = when::now();
                }
                return if newer { json!([]) } else { json!(st.mail.remove(&c.id).unwrap_or_default()) };
            }
            st = self.streams.news.wait_timeout(st, (end - now).min(millis(1000))).unwrap_or_else(|e| e.into_inner()).0;
        }
    }
    /// The server stopped.
    pub fn streams_closed(&self) {
        let mut st = self.flow();
        st.leases.retain(|_, l| l.client == "pc");
        st.waiting.clear();
        st.mail.clear();
        self.streams.news.notify_all();
    }
}
fn kind(r: &Value) -> Value {
    if r["recording"] == true { json!("recording") } else if r["kind"].is_string() { r["kind"].clone() } else { json!("watching") }
}
#[test]
fn accounts() {
    let a = account("http://h:80/movie/us%40er/p%26s/12.mkv").unwrap();
    assert_eq!((a.user.as_str(), a.pass.as_str(), a.kind.as_str(), a.id), ("us@er", "p&s", "movie", 12));
    let b = account("https://other/live/us%40er/p%26s/7.ts").unwrap();
    assert_eq!(a.key, b.key);
    assert_eq!(account("http://h/u/p/9").unwrap().kind, "live");
    assert_eq!(account("http://h/x.php?username=u&password=p").unwrap().id, 0);
    assert!(account("http://h/list.m3u").is_none() && account("rtsp://h/a/b/c").is_none());
    assert_eq!(title_of("http://h/a.mp4"), "http://h/a.mp4");
    assert!(Client::read(&json!({"id":"abcdefgh:tab1","name":" A\n"})).is_some_and(|c| c.device == "abcdefgh" && c.name == "A"));
}
