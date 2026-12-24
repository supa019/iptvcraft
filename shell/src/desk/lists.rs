//! Sources and the saved state of the application.
use super::{bool_field, js_text, truthy, Step};
use crate::{
    db::{num, Db, Row, R},
    when,
};
use serde_json::{json, Value};

/// A trimmed text, None when it is empty or something else.
fn word(v: &Value) -> Option<&str> {
    v.as_str().map(str::trim).filter(|t| !t.is_empty())
}
fn number(v: &Value) -> Option<Value> {
    match v {
        Value::Number(_) => Some(v.clone()),
        Value::String(s) if !s.trim().is_empty() => s.trim().parse::<f64>().ok().filter(|n| n.is_finite()).map(num),
        _ => None,
    }
}
fn words(v: &Value) -> Vec<Value> {
    v.as_array().into_iter().flatten().filter_map(word).map(Value::from).collect()
}
const KINDS: [&str; 5] = ["xtream", "stalker", "m3u-file", "m3u-text", "m3u-url"];
pub fn external(kind: &str) -> bool {
    kind.starts_with("m3u-")
}
type Col = (&'static str, Value);
/// Column values of a source document. Undefined values are Null.
fn row(p: &Value) -> Option<Vec<Col>> {
    let id = word(&p["_id"]).or(word(&p["id"]))?;
    let has = |k: &str| word(&p[k]).is_some();
    let kind = match word(&p["type"]).filter(|k| KINDS.contains(k)) {
        Some(k) => k,
        None if has("serverUrl") => "xtream",
        None if has("macAddress") => "stalker",
        None if has("filePath") => "m3u-file",
        None if has("url") => "m3u-url",
        None => "m3u-text",
    };
    let t = |k: &str| json!(word(&p[k]));
    let n = |k: &str| number(&p[k]).unwrap_or(Value::Null);
    let list = |k: &str| p.get(k).map_or(Value::Null, |v| json!(Value::Array(words(v)).to_string()));
    let raw = |k: &str| p.get(k).map_or(Value::Null, |v| json!(v.to_string()));
    let portal = t("portalUrl");
    let updated = n("updateDate");
    Some(vec![
        ("id", json!(id)),
        ("name", json!(word(&p["title"]).or(word(&p["name"])).unwrap_or(id))),
        ("serverUrl", t("serverUrl")),
        ("username", t("username")),
        ("password", t("password")),
        ("last_updated", updated.as_f64().map_or_else(|| t("lastUpdated"), |ms| json!(when::iso(ms as i64)))),
        ("type", json!(kind)),
        ("userAgent", t("userAgent")),
        ("origin", t("origin")),
        ("referrer", t("referrer")),
        ("filePath", t("filePath")),
        ("epg_urls", list("epgUrls")),
        ("detected_epg_urls", list("detectedEpgUrls")),
        ("manual_epg_urls", list("manualEpgUrls")),
        ("disabled_epg_urls", list("disabledEpgUrls")),
        ("auto_import_epg", if p["autoImportEpg"].is_boolean() { p["autoImportEpg"].clone() } else { Value::Null }),
        ("autoRefresh", json!(truthy(&p["autoRefresh"]))),
        ("macAddress", t("macAddress")),
        ("url", if kind == "stalker" && !portal.is_null() { portal.clone() } else { t("url") }),
        ("portal_url", portal),
        ("count", n("count")),
        ("import_date", t("importDate")),
        ("update_date", updated),
        ("position", n("position")),
        ("favorites", raw("favorites")),
        ("recently_viewed", raw("recentlyViewed")),
        ("payload", json!(p.to_string())),
        ("last_usage", json!(word(&p["lastUsage"]).map_or_else(when::iso_now, String::from))),
    ])
}
/// `apart` keeps the entries of a list in their own table, as the desktop does and the server does not.
fn write(db: &Db, cols: &[Col], keep_zone: bool, apart: bool) -> R<()> {
    let of = |k: &str| cols.iter().find(|c| c.0 == k).map_or(Value::Null, |c| c.1.clone());
    let out = apart && external(of("type").as_str().unwrap_or(""));
    let names: Vec<&str> = cols.iter().map(|c| c.0).collect();
    let set: Vec<String> = names
        .iter()
        .map(|n| {
            if *n == "payload" && keep_zone && !out {
                // The time zone that a panel once reported stays while the account is the same.
                "payload=CASE WHEN json_valid(playlists.payload) THEN CASE WHEN json_type(playlists.payload,'$.serverTimezone')='text' AND playlists.serverUrl IS excluded.serverUrl AND playlists.username IS excluded.username AND playlists.password IS excluded.password THEN json_set(excluded.payload,'$.serverTimezone',json_extract(playlists.payload,'$.serverTimezone')) ELSE excluded.payload END ELSE excluded.payload END".into()
            } else {
                format!("{n}=excluded.{n}")
            }
        })
        .collect();
    let values: Vec<Value> = cols.iter().map(|c| if out && c.0 == "payload" { Value::Null } else { c.1.clone() }).collect();
    db.run(
        &format!("INSERT INTO playlists({}) VALUES({}) ON CONFLICT(id) DO UPDATE SET {}", names.join(","), crate::db::marks(names.len()), set.join(",")),
        &values,
    )?;
    if out {
        db.run(
            "INSERT INTO playlist_payloads(playlist_id,payload) VALUES(?,?) ON CONFLICT(playlist_id) DO UPDATE SET payload=excluded.payload",
            &[of("id"), of("payload")],
        )?;
    } else {
        db.run("DELETE FROM playlist_payloads WHERE playlist_id=?", &[of("id")])?;
    }
    Ok(())
}
pub fn upsert(db: &Db, p: &Value) -> R<Value> {
    let cols = row(p).ok_or("Playlist ID is required for upsert")?;
    db.tx(|| write(db, &cols, word(&p["serverTimezone"]).is_none(), true))?;
    Ok(json!({"success":true}))
}
/// The same for the library of the server.
pub fn upsert_whole(db: &Db, p: &Value) -> R<()> {
    let cols = row(p).ok_or("Playlist ID is required for upsert")?;
    db.tx(|| write(db, &cols, word(&p["serverTimezone"]).is_none(), false))
}
const WHOLE: &str = "m.document AS payload FROM playlists p LEFT JOIN server_playlist_meta m ON m.playlist_id=p.id";
pub fn whole_metas(db: &Db) -> R<Vec<Value>> {
    Ok(db.all(&format!("SELECT {COLUMNS},{WHOLE}"), &[])?.into_iter().map(document).collect())
}
pub fn one_meta(db: &Db, id: &str) -> R<Value> {
    Ok(db.get(&format!("SELECT {COLUMNS},{WHOLE} WHERE p.id=?"), &[id.into()])?.map_or(Value::Null, document))
}
pub fn upsert_all(db: &Db, list: &Value) -> R<Value> {
    let all: Vec<_> = list.as_array().into_iter().flatten().filter_map(|p| Some((p, row(p)?))).collect();
    if all.is_empty() {
        return Ok(json!({"success":true,"count":0}));
    }
    db.tx(|| {
        for (p, cols) in &all {
            write(db, cols, word(&p["serverTimezone"]).is_none(), true)?;
        }
        Ok(())
    })?;
    Ok(json!({"success":true,"count":all.len()}))
}
pub fn migrate(db: &Db, list: &Value) -> R<Value> {
    const KEY: &str = "m3u-playlists-indexeddb-to-sqlite-v1";
    let work = || {
        if db.one("SELECT value FROM app_state WHERE key=?", &[KEY.into()])? == "1" {
            return Ok(json!({"success":true,"count":0}));
        }
        let mut ids: Vec<Value> = vec![];
        let mut count = 0;
        for p in list.as_array().ok_or("Invalid legacy playlists")? {
            let mut cols = row(p).ok_or("Invalid legacy playlist")?;
            let id = cols[0].1.clone();
            if ids.contains(&id) {
                return Err("Invalid legacy playlist".into());
            }
            let old = db.get("SELECT coalesce(p.payload,m.payload) AS payload,p.last_updated AS last FROM playlists p LEFT JOIN playlist_payloads m ON m.playlist_id=p.id WHERE p.id=?", &[id.clone()])?;
            ids.push(id);
            if let Some(old) = old {
                if truthy(&old["payload"]) {
                    continue;
                }
                let last = cols.iter_mut().find(|c| c.0 == "last_updated").unwrap();
                if last.1.is_null() {
                    last.1 = old["last"].clone();
                }
            }
            write(db, &cols, false, true)?;
            count += 1;
        }
        db.run("INSERT INTO app_state(key,value) VALUES(?,'1') ON CONFLICT(key) DO UPDATE SET value='1'", &[KEY.into()])?;
        Ok(json!({"success":true,"count":count}))
    };
    db.tx(work).map_err(|_| "Legacy playlist migration failed; original data was retained".into())
}
const COLUMNS: &str = "p.id AS id,p.name AS name,p.serverUrl AS serverUrl,p.username AS username,p.password AS password,p.date_created AS dateCreated,p.last_updated AS lastUpdated,p.type AS type,p.userAgent AS userAgent,p.origin AS origin,p.referrer AS referrer,p.filePath AS filePath,p.epg_urls AS epgUrls,p.detected_epg_urls AS detectedEpgUrls,p.manual_epg_urls AS manualEpgUrls,p.disabled_epg_urls AS disabledEpgUrls,p.auto_import_epg AS autoImportEpg,p.autoRefresh AS autoRefresh,p.macAddress AS macAddress,p.url AS url,p.portal_url AS portalUrl,p.count AS count,p.import_date AS importDate,p.update_date AS updateDate,p.position AS position,p.favorites AS favorites,p.recently_viewed AS recentlyViewed,p.last_usage AS lastUsage";
fn parsed(v: &Value) -> Value {
    v.as_str().and_then(|t| serde_json::from_str(t).ok()).unwrap_or(Value::Null)
}
/// The document the page works with: the saved columns win over the saved document.
fn document(mut r: Row) -> Value {
    bool_field(&mut r, "autoImportEpg");
    bool_field(&mut r, "autoRefresh");
    let mut base = match parsed(&r["payload"]) {
        Value::Object(o) => Value::Object(o),
        _ => json!({}),
    };
    let own = |k: &str| r[k].clone();
    let or = |a: Value, b: Option<Value>| if a.is_null() { b.unwrap_or(Value::Null) } else { a };
    let said = |k: &str| word(&base[k]).map(Value::from);
    let list = |k: &str| {
        let v = own(k);
        Value::Array(words(&if truthy(&v) { parsed(&v) } else { base[k].clone() }))
    };
    let saved = |k: &str| {
        let v = own(k);
        if truthy(&v) { v.as_str().and_then(|t| serde_json::from_str(t).ok()).unwrap_or(json!([])) } else { json!([]) }
    };
    let import = or(or(own("importDate"), Some(own("dateCreated"))), Some(json!(when::iso_now())));
    let kind = js_text(&r["type"]);
    let portal = or(own("portalUrl"), (kind == "stalker").then(|| own("url")));
    let updated = or(own("updateDate"), own("lastUpdated").as_str().and_then(when::parse).map(|n| json!(n)));
    let mut set = vec![
        ("_id", own("id")),
        ("title", or(or(json!(said("title")), said("name")), Some(own("name")))),
        ("count", or(or(own("count"), number(&base["count"])), Some(json!(0)))),
        ("importDate", or(json!(said("importDate")), Some(import.clone()))),
        ("lastUsage", or(or(or(own("lastUsage"), said("lastUsage")), said("importDate")), Some(import))),
        ("favorites", saved("favorites")),
        ("recentlyViewed", saved("recentlyViewed")),
        ("autoRefresh", or(own("autoRefresh"), Some(json!(truthy(&base["autoRefresh"]))))),
        ("url", if kind == "m3u-url" { or(own("url"), said("url")) } else { json!(said("url")) }),
        ("epgUrls", list("epgUrls")),
        ("detectedEpgUrls", list("detectedEpgUrls")),
        ("manualEpgUrls", list("manualEpgUrls")),
        ("disabledEpgUrls", list("disabledEpgUrls")),
        ("updateDate", updated),
        ("position", or(own("position"), number(&base["position"]))),
        ("portalUrl", or(portal, said("portalUrl"))),
    ];
    for k in ["filePath", "userAgent", "referrer", "origin", "serverUrl", "username", "password", "macAddress"] {
        set.push((k, or(own(k), said(k))));
    }
    if !own("autoImportEpg").is_null() {
        set.push(("autoImportEpg", own("autoImportEpg")));
    }
    let o = base.as_object_mut().unwrap();
    for (k, v) in set {
        // A value nobody knows is left out, as in a document of the page.
        if v.is_null() {
            o.shift_remove(k);
        } else {
            o.insert(k.into(), v);
        }
    }
    base
}
const FULL: &str = "coalesce(p.payload,m.payload) AS payload FROM playlists p LEFT JOIN playlist_payloads m ON m.playlist_id=p.id";
pub fn all(db: &Db) -> R<Value> {
    Ok(json!(db.all(&format!("SELECT {COLUMNS},{FULL}"), &[])?.into_iter().map(document).collect::<Vec<_>>()))
}
pub fn one(db: &Db, id: &str) -> R<Value> {
    Ok(db.get(&format!("SELECT {COLUMNS},{FULL} WHERE p.id=?"), &[id.into()])?.map_or(Value::Null, document))
}
pub fn kinds(v: &Value) -> Vec<&'static str> {
    let all = ["movie", "live", "series"];
    match v.as_array() {
        Some(l) => all.into_iter().filter(|k| l.iter().any(|x| x == k)).collect(),
        None => all.into(),
    }
}
fn hidden_groups(v: &Value) -> bool {
    let fine = |l: &Value| l.as_array().is_some_and(|l| l.iter().all(|i| word(i).is_some_and(|t| t != "*")));
    v.as_object().is_some_and(|o| o.iter().all(|(k, l)| matches!(k.as_str(), "itv" | "radio" | "vod" | "series") && fine(l)))
}
/// All sources without their documents.
pub fn metas(db: &Db) -> R<Value> {
    let part = |k: &str, kind: &str, of: &str| {
        format!("CASE WHEN p.type='{kind}' THEN CASE WHEN json_valid(p.payload) THEN CASE WHEN json_type(p.payload,'$.{k}')='{of}' THEN json_extract(p.payload,'$.{k}') END END END AS {k}")
    };
    let rows = db.all(
        &format!("SELECT {COLUMNS},NULL AS payload,{},{} FROM playlists p", part("hiddenStalkerCategories", "stalker", "object"), part("xtreamContentTypes", "xtream", "array")),
        &[],
    )?;
    Ok(rows
        .into_iter()
        .map(|mut r| {
            let hidden = r.remove("hiddenStalkerCategories").map_or(Value::Null, |v| parsed(&v));
            let types = r.remove("xtreamContentTypes").unwrap_or(Value::Null);
            let mut d = document(r);
            if hidden_groups(&hidden) {
                d["hiddenStalkerCategories"] = hidden;
            }
            if !types.is_null() {
                d["xtreamContentTypes"] = json!(kinds(&parsed(&types)));
            }
            d
        })
        .collect())
}
/// Favorite channels of an M3U source in the order of the favorites.
pub fn favorite_channels(db: &Db, id: &str) -> R<Value> {
    let Some(r) = db.get(&format!("SELECT p.favorites AS favorites,{FULL} WHERE p.id=?"), &[id.into()])? else {
        return Ok(json!([]));
    };
    let mut at = std::collections::HashMap::new();
    for (i, f) in parsed(&r["favorites"]).as_array().into_iter().flatten().filter_map(Value::as_str).filter(|t| !t.trim().is_empty()).enumerate() {
        at.entry(f.to_string()).or_insert(i);
    }
    let doc = if at.is_empty() { Value::Null } else { parsed(&r["payload"]) };
    let mut out = vec![];
    for c in doc["playlist"]["items"].as_array().into_iter().flatten() {
        if at.is_empty() {
            break;
        }
        let key = |k: &str| if c[k].is_null() { String::new() } else { js_text(&c[k]).trim().to_string() };
        let (id, url) = (key("id"), key("url"));
        let best = match (at.get(&id), at.get(&url)) {
            (Some(a), Some(b)) if a > b => Some(url),
            (Some(_), _) => Some(id),
            (None, Some(_)) => Some(url),
            _ => None,
        };
        if let Some(f) = best {
            let i = at.remove(&f).unwrap();
            out.push((i, json!({"favoriteId":f,"favoriteIndex":i,"channel":c})));
        }
    }
    out.sort_by_key(|x| x.0);
    Ok(out.into_iter().map(|x| x.1).collect())
}
pub fn raw(db: &Db, id: &str) -> R<Value> {
    let Some(mut r) = db.get(&format!("SELECT {COLUMNS},p.payload AS payload FROM playlists p WHERE p.id=?"), &[id.into()])? else {
        return Ok(Value::Null);
    };
    bool_field(&mut r, "autoImportEpg");
    bool_field(&mut r, "autoRefresh");
    let doc = parsed(&r["payload"]);
    if let Some(z) = word(&doc["serverTimezone"]) {
        r.insert("serverTimezone".into(), json!(z));
    }
    if let Some(t) = doc.get("xtreamContentTypes") {
        r.insert("xtreamContentTypes".into(), json!(kinds(t)));
    }
    Ok(Value::Object(r))
}
pub fn create(db: &Db, p: &Value) -> R<Value> {
    let portal = if p["type"] == "stalker" { p["url"].clone() } else { Value::Null };
    let mut a: Vec<Value> = ["id", "name", "serverUrl", "username", "password", "macAddress", "url"].iter().map(|k| p[*k].clone()).collect();
    a.extend([portal, p["type"].clone()]);
    db.run("INSERT INTO playlists(id,name,serverUrl,username,password,macAddress,url,portal_url,type) VALUES(?,?,?,?,?,?,?,?,?)", &a)?;
    Ok(json!({"success":true}))
}
pub fn set_zone(db: &Db, id: &str, c: &Value, zone: &Value) -> R<Value> {
    let n = db.run(
        "UPDATE playlists SET payload=CASE WHEN payload IS NULL THEN json_object('serverTimezone',?1) ELSE json_set(payload,'$.serverTimezone',?1) END WHERE id=?2 AND serverUrl IS ?3 AND username IS ?4 AND password IS ?5 AND CASE WHEN payload IS NULL THEN 1 WHEN json_valid(payload) THEN json_extract(payload,'$.serverTimezone') IS NOT ?1 ELSE 0 END",
        &[zone.clone(), id.into(), c["serverUrl"].clone(), c["username"].clone(), c["password"].clone()],
    )?;
    Ok(json!({"updated":n>0}))
}
/// None when the update needs a column this function does not know.
pub fn update(db: &Db, id: &str, u: &Value) -> R<Value> {
    let mut set = vec![];
    let mut a = vec![];
    for (k, v) in u.as_object().into_iter().flatten() {
        let col = match k.as_str() {
            "name" | "serverUrl" | "username" | "password" | "type" | "userAgent" | "origin" | "referrer" | "filePath" | "autoRefresh" | "macAddress" | "url" | "count" | "position" | "favorites" => k.as_str(),
            "lastUpdated" => "last_updated",
            "updateDate" => "update_date",
            "importDate" => "import_date",
            "portalUrl" => "portal_url",
            "lastUsage" => "last_usage",
            "recentlyViewed" => "recently_viewed",
            "autoImportEpg" => "auto_import_epg",
            _ => continue,
        };
        set.push(format!("{col}=?"));
        a.push(v.clone());
    }
    let mut payload = "payload".to_string();
    let mut more = vec![];
    if let Some(url) = u.get("serverUrl") {
        payload = "CASE WHEN serverUrl IS NOT ? AND json_valid(payload) THEN json_remove(payload,'$.serverTimezone') ELSE payload END".into();
        more.push(url.clone());
    }
    if let Some(t) = u.get("xtreamContentTypes") {
        payload = format!("json_set(CASE WHEN json_valid({payload}) THEN {payload} ELSE '{{}}' END,'$.xtreamContentTypes',json(?))");
        more.extend(more.clone());
        more.push(json!(json!(kinds(t)).to_string()));
    }
    if !more.is_empty() {
        set.push(format!("payload={payload}"));
        a.extend(more);
    }
    if set.is_empty() {
        return Err(if u.as_object().is_none_or(|o| o.is_empty()) { "No values to set" } else { "near \"where\": syntax error" }.into());
    }
    a.push(id.into());
    db.run(&format!("UPDATE playlists SET {} WHERE id=?", set.join(",")), &a)?;
    Ok(json!({"success":true}))
}

pub fn state(db: &Db, key: &str) -> R<Value> {
    db.one("SELECT value FROM app_state WHERE key=?", &[key.into()])
}
pub fn write_state(db: &Db, key: &str, value: &str) -> R<()> {
    db.run(
        "INSERT INTO app_state(key,value,updated_at) VALUES(?,?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at",
        &[key.into(), value.into(), json!(when::iso_now())],
    )?;
    Ok(())
}
const IMPORT: &str = "xtream-import-status:";
pub fn set_state(db: &Db, key: &str, value: &Value, condition: &Value) -> R<Value> {
    let text = value.as_str().ok_or("NOT NULL constraint failed: app_state.value")?;
    if !condition.is_null() {
        let p = valid(condition)?;
        let own = key.strip_prefix(&format!("{IMPORT}{p}:"));
        if !(key == super::personal::recovery_key(p) && text.is_empty() || text == "completed" && matches!(own, Some("live" | "movie" | "series"))) {
            return Err("Invalid conditional catalog state write.".into());
        }
        let done = db.tx(|| {
            let v = connection(db, condition)?;
            if v["success"] == true {
                write_state(db, key, text)?;
            }
            Ok(v)
        })?;
        if done["success"] == true {
            completed(db, key, text)?;
        }
        return Ok(done);
    }
    if let Some(p) = key.strip_prefix(super::personal::RECOVERY).filter(|_| !text.is_empty()) {
        super::personal::begin_recovery(db, p, text)?;
        return Ok(json!({"success":true}));
    }
    write_state(db, key, text)?;
    completed(db, key, text)?;
    Ok(json!({"success":true}))
}
/// A finished import connects the favorites with the new list.
fn completed(db: &Db, key: &str, value: &str) -> R<()> {
    if value != "completed" {
        return Ok(());
    }
    if let Some((p, k)) = key.strip_prefix(IMPORT).and_then(|r| r.rsplit_once(':')) {
        if !p.is_empty() && matches!(k, "live" | "movie" | "series") {
            return db.tx(|| super::personal::reconcile(db, p, k));
        }
    }
    Ok(())
}
fn valid(c: &Value) -> R<&str> {
    if ["playlistId", "serverUrl", "username", "password"].iter().any(|k| !c[*k].is_string()) || !(c["userAgent"].is_null() || c["userAgent"].is_string()) {
        return Err("Invalid catalog state condition.".into());
    }
    Ok(c["playlistId"].as_str().unwrap())
}
/// Address of a panel without the name of its interface.
fn panel(v: &str) -> Option<String> {
    let u: tauri::Url = v.trim().parse().ok()?;
    if !matches!(u.scheme(), "http" | "https") || !u.username().is_empty() || u.password().is_some() {
        return None;
    }
    let path = u.path().trim_end_matches('/');
    let low = path.to_ascii_lowercase();
    let cut = ["/get.php", "/player_api.php", "/panel_api.php"].iter().find(|s| low.ends_with(**s)).map_or(path.len(), |s| path.len() - s.len());
    Some(format!("{}{}", u.origin().ascii_serialization(), &path[..cut]))
}
pub fn connection(db: &Db, c: &Value) -> R<Value> {
    let p = valid(c)?;
    let r = db.get("SELECT type,serverUrl,username,password,userAgent,payload FROM playlists WHERE id=?", &[p.into()])?;
    let same = r.is_some_and(|r| {
        let t = |v: &Value| v.as_str().map(|t| t.trim().to_string()).unwrap_or_default();
        let doc = if truthy(&r["payload"]) { parsed(&r["payload"]) } else { json!({}) };
        let agent = if r["userAgent"].is_null() { t(&doc["userAgent"]) } else { t(&r["userAgent"]) };
        let (a, b) = (panel(&t(&r["serverUrl"])), panel(&t(&c["serverUrl"])));
        r["type"] == "xtream" && doc.is_object() && a.is_some() && a == b && t(&r["username"]) == t(&c["username"]) && t(&r["password"]) == t(&c["password"]) && agent == t(&c["userAgent"])
    });
    Ok(if same { json!({"success":true,"conditionChecked":true}) } else { json!({"success":false,"conditionChecked":true,"connectionChanged":true}) })
}
pub fn startup_refresh(db: &Db, c: &Value) -> R<bool> {
    if connection(db, c)?["success"] != true {
        return Ok(false);
    }
    let Some(r) = db.get("SELECT payload,update_date,last_updated,autoRefresh FROM playlists WHERE id=?", &[c["playlistId"].clone()])? else {
        return Ok(false);
    };
    let doc = parsed(&r["payload"]);
    let before = if r["update_date"].is_null() { json!(r["last_updated"].as_str().and_then(when::parse)) } else { r["update_date"].clone() };
    let auto = if r["autoRefresh"].is_null() { truthy(&doc["autoRefresh"]) } else { truthy(&r["autoRefresh"]) };
    Ok(auto && kinds(&doc["xtreamContentTypes"]).contains(&"live") && before == c["previousUpdateDate"])
}
pub fn finish_startup(db: &Db, at: &Value, c: &Value) -> R<Value> {
    let ms = at.as_i64().ok_or("Invalid Xtream refresh timestamp.")?;
    db.tx(|| {
        if !startup_refresh(db, c)? {
            return Ok(json!({"success":false}));
        }
        let p = js_text(&c["playlistId"]);
        db.run("UPDATE playlists SET update_date=?,last_updated=? WHERE id=?", &[at.clone(), json!(when::iso(ms)), json!(p)])?;
        write_state(db, &format!("{IMPORT}{p}:live"), "completed")?;
        super::personal::reconcile(db, &p, "live")?;
        Ok(json!({"success":true}))
    })
}
/// Removes a source and everything that belongs to it.
pub fn delete(db: &Db, p: &str, step: &Step) -> R<Value> {
    let n = |t: &str| Ok::<_, crate::db::Fail>(db.one(&format!("SELECT count(*) FROM {t} WHERE playlist_id=?"), &[p.into()])?.as_i64().unwrap_or(0) as usize);
    let personal = [("deleting-favorites", n("favorites")?), ("deleting-recently-viewed", n("recently_viewed")?), ("deleting-playback-positions", n("playback_positions")?)];
    if n("categories")? > 0 {
        step.check()?;
        db.tx(|| {
            super::personal::confirm_favorites(db, "favorites.playlist_id=?", &[p.into()])?;
            for t in db.list("SELECT DISTINCT type FROM categories WHERE playlist_id=?", &[p.into()])? {
                let kind = if t == "movies" { "movie".into() } else { js_text(&t) };
                write_state(db, &format!("{IMPORT}{p}:{kind}"), "importing")?;
            }
            Ok(())
        })?;
        super::shelf::delete_kind(db, p, &["live", "movie", "series"], step)?;
    }
    step.check()?;
    db.tx(|| {
        for t in ["favorites", "recently_viewed", "playback_positions"] {
            db.run(&format!("DELETE FROM {t} WHERE playlist_id=?"), &[p.into()])?;
        }
        db.run("DELETE FROM playlists WHERE id=?", &[p.into()])?;
        db.run("DELETE FROM app_state WHERE key IN (?,?)", &[json!(super::personal::recovery_key(p)), json!(format!("xtream-category-visibility:{p}"))])
    })?;
    for (phase, total) in personal.into_iter().chain([("deleting-playlist", 1)]) {
        if total > 0 {
            step.progress(phase, total, total, total);
        }
    }
    Ok(json!({"success":true}))
}
pub fn delete_all(db: &Db, step: &Step) -> R<Value> {
    let all = [("favorites", "favorites"), ("recently-viewed", "recently_viewed"), ("playback-positions", "playback_positions"), ("content", "content"), ("categories", "categories"), ("playlists", "playlists")];
    for (i, (phase, table)) in all.iter().enumerate() {
        db.run(&format!("DELETE FROM {table}"), &[])?;
        step.progress(&format!("deleting-{phase}"), i + 1, all.len(), 1);
    }
    db.run("DELETE FROM app_state WHERE key LIKE ? OR key LIKE 'xtream-category-visibility:%'", &[json!(format!("{}%", super::personal::RECOVERY))])?;
    Ok(json!({"success":true}))
}

fn m3u(db: &Db, id: &Value, column: &str) -> R<(Value, Vec<Value>)> {
    if word(id).is_none() {
        return Err("Invalid M3U source".into());
    }
    let r = db.get(&format!("SELECT type,{column} AS v FROM playlists WHERE id=?"), &[id.clone()])?.ok_or("M3U source no longer exists")?;
    if !external(&js_text(&r["type"])) {
        return Err("Source is not M3U".into());
    }
    match if truthy(&r["v"]) { parsed(&r["v"]) } else { json!([]) } {
        Value::Array(l) => Ok((r["v"].clone(), l)),
        Value::Null => Ok((r["v"].clone(), vec![])),
        _ => Err("Invalid M3U favorite state".into()),
    }
}
pub fn m3u_favorites(db: &Db, id: &Value, m: &Value) -> R<Value> {
    let kind = m["kind"].as_str().unwrap_or("");
    let ids = m["channelIds"].as_array().filter(|l| l.iter().all(Value::is_string));
    let fine = match kind {
        "reorder" => ids.is_some(),
        "add" | "remove" => m["url"].as_str().is_some_and(|u| !u.is_empty()) && (m["channelId"].is_null() || m["channelId"].is_string()),
        _ => false,
    };
    if !fine {
        return Err("Invalid M3U favorite mutation".into());
    }
    db.tx(|| {
        let (old, now) = m3u(db, id, "favorites")?;
        let next: Vec<Value> = if kind == "reorder" {
            let placed: Vec<Value> = ids.unwrap().iter().filter(|i| now.contains(i)).cloned().collect();
            let rest = now.into_iter().filter(|i| !i.is_string() || !placed.contains(i)).collect::<Vec<_>>();
            placed.into_iter().chain(rest).collect()
        } else {
            let mut l: Vec<Value> = now.into_iter().filter(|i| *i != m["url"] && (m["channelId"].is_null() || *i != m["channelId"])).collect();
            if kind == "add" {
                l.push(m["url"].clone());
            }
            l
        };
        let text = json!(Value::from(next.clone()).to_string());
        if text != old {
            db.run("UPDATE playlists SET favorites=? WHERE id=?", &[text, id.clone()])?;
        }
        Ok(json!({"_id":id,"favorites":next}))
    })
}
pub fn m3u_history(db: &Db, id: &Value, item: &Value) -> R<Value> {
    let live = |v: &Value| v["source"] == "m3u" && word(&v["url"]).is_some();
    let text = ["channel_id", "poster_url", "tvg_id", "tvg_name", "group_title"].iter().all(|k| item.get(*k).is_none_or(Value::is_string));
    if !(live(item) && item["id"].is_string() && item["title"].is_string() && item["category_id"] == "live" && text) {
        return Err("Invalid M3U history item".into());
    }
    let say = |v: &Value| if v.is_null() { String::new() } else { js_text(v).trim().to_string() };
    let key = |v: &Value| say(if v["url"].is_null() { &v["id"] } else { &v["url"] });
    let head = |t: String| t.split(':').next().unwrap_or("").to_string();
    let me = key(item);
    db.tx(|| {
        let (_, mut now) = m3u(db, id, "recently_viewed")?;
        let at = now.iter().position(|v| {
            if live(v) {
                return key(v) == me;
            }
            let other = ["id", "stream_id", "series_id", "movie_id"].iter().map(|k| &v[*k]).find(|v| !v.is_null()).map(say).filter(|t| !t.is_empty());
            head(other.unwrap_or("-0".into())) == head(me.clone())
        });
        let mut next = at.map(|i| now.remove(i)).filter(Value::is_object).unwrap_or(json!({}));
        for (k, v) in item.as_object().unwrap() {
            next[k] = v.clone();
        }
        next["added_at"] = json!(when::iso_now());
        now.insert(0, next);
        db.run("UPDATE playlists SET recently_viewed=? WHERE id=?", &[json!(Value::from(now.clone()).to_string()), id.clone()])?;
        Ok(json!({"_id":id,"recentlyViewed":now}))
    })
}
