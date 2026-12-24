//! The library of the server: sources, lists and the state of each device that is not personal.
//! Personal lists are in mine.rs, profiles in people.rs.
use super::{
    crypt::{sha_hex, uuid},
    http::{plain, Req, Res},
};
use crate::{
    db::{Db, Fail},
    desk::{self, js_text, lists, truthy},
    when,
};
use serde_json::{json, Map, Value};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};
use tauri::Url;
/// An error for the device.
#[derive(Debug)]
pub struct Fault {
    pub status: u16,
    pub code: &'static str,
    pub message: String,
    pub wait: Option<i64>,
}
pub type Q<T> = Result<T, Fault>;
pub fn fault(status: u16, code: &'static str, message: &str) -> Fault {
    Fault { status, code, message: message.into(), wait: None }
}
pub fn no<T>(status: u16, code: &'static str, message: &str) -> Q<T> {
    Err(fault(status, code, message))
}
impl From<Fail> for Fault {
    fn from(e: Fail) -> Self {
        if e.message.contains("locked") { fault(503, "storage_busy", "Storage is busy, try again.") } else { fault(500, "storage_error", "Storage request failed.") }
    }
}
impl From<Fault> for Fail {
    fn from(e: Fault) -> Self {
        e.message.into()
    }
}
impl From<Fault> for Res {
    fn from(e: Fault) -> Self {
        let mut r = Res::json(e.status, &json!({"message":e.message,"status":e.status,"code":e.code}));
        if let Some(s) = e.wait {
            r.set("Retry-After", s.to_string());
        }
        r
    }
}
pub fn done() -> Res {
    Res::json(200, &json!({"success":true}))
}
pub fn fresh(v: &Value) -> Res {
    Res::json(200, v).with("Cache-Control", "no-store")
}
/// The JSON body. Null when there is none.
pub fn body(r: &Req, limit: usize) -> Q<Value> {
    let kind = r.text("content-type").split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    if kind != "application/json" {
        return Ok(Value::Null);
    }
    let b = r.body(limit).ok_or_else(|| fault(413, "too_large", "The request is larger than the server allows."))?;
    if b.is_empty() {
        return Ok(Value::Null);
    }
    match serde_json::from_slice(&b) {
        Ok(v @ (Value::Object(_) | Value::Array(_))) => Ok(v),
        _ => no(400, "invalid_json", "The request body is not valid JSON."),
    }
}
pub fn matches(asked: Option<&str>, tag: &str) -> bool {
    let bare = |t: &str| t.trim().trim_start_matches("W/").to_string();
    asked.is_some_and(|a| a.split(',').any(|t| t.trim() == "*" || bare(t) == bare(tag)))
}
pub const NAMESPACES: [&str; 4] = ["xtream-favorites", "xtream-recent-items", "xtream-collection-items", "xtream-playback-positions"];
const PAYLOAD: [&str; 4] = ["playlist", "items", "header", "sourceRawM3u"];
const FIELDS: [&str; 15] = ["url", "serverUrl", "portalUrl", "username", "password", "macAddress", "userAgent", "referrer", "origin", "isFullStalkerPortal", "stalkerSerialNumber", "stalkerDeviceId1", "stalkerDeviceId2", "stalkerSignature1", "stalkerSignature2"];
const TABLES: &str = "CREATE TABLE IF NOT EXISTS server_user_state (
  namespace TEXT NOT NULL,
  playlist_id TEXT NOT NULL,
  value TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  PRIMARY KEY (namespace, playlist_id)
);
CREATE TABLE IF NOT EXISTS server_profiles (
  id TEXT NOT NULL,
  household_id TEXT NOT NULL DEFAULT 'default',
  name TEXT NOT NULL,
  colour TEXT NOT NULL,
  emoji TEXT,
  pin_hash TEXT,
  kids INTEGER NOT NULL DEFAULT 0,
  sort_order INTEGER NOT NULL,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  PRIMARY KEY (household_id, id)
);
CREATE TABLE IF NOT EXISTS server_profile_households (
  household_id TEXT PRIMARY KEY NOT NULL,
  enabled INTEGER NOT NULL DEFAULT 0,
  revision INTEGER NOT NULL DEFAULT 0,
  updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS server_playlist_meta (
  playlist_id TEXT PRIMARY KEY NOT NULL,
  document TEXT
);
INSERT INTO server_playlist_meta (playlist_id, document)
SELECT id, CASE
  WHEN json_valid(payload) THEN json_remove(payload, '$.playlist', '$.items', '$.header', '$.sourceRawM3u')
  ELSE NULL
END
FROM playlists
WHERE id NOT IN (SELECT playlist_id FROM server_playlist_meta);
CREATE TABLE IF NOT EXISTS activity_source_context (
  source_id TEXT PRIMARY KEY NOT NULL, fingerprint TEXT NOT NULL, incarnation TEXT NOT NULL
);
CREATE TRIGGER IF NOT EXISTS activity_source_deleted AFTER DELETE ON playlists
  BEGIN DELETE FROM activity_source_context WHERE source_id = OLD.id; END;";
#[derive(Default)]
struct Revisions {
    of: HashMap<String, u64>,
    generation: u64,
    all: u64,
}
pub struct Store {
    db: Mutex<Db>,
    pub id: String,
    pub path: PathBuf,
    began: String,
    boot: String,
    revisions: Mutex<Revisions>,
    pub pins: super::people::Pins,
    pub keys: super::people::Transfers,
}
fn size(p: &Path) -> u64 {
    p.metadata().map_or(0, |m| m.len())
}
/// The definition of a source inside a list.
pub fn source_of(p: &Value, payload: bool) -> Q<Value> {
    let kind = if truthy(&p["macAddress"]) { "stalker" } else if truthy(&p["serverUrl"]) { "xtream" } else if truthy(&p["url"]) { "m3u-url" } else { "m3u-text" };
    let mut s = json!({"id":p["_id"],"title":p["title"],"kind":kind});
    for k in FIELDS {
        if !p[k].is_null() {
            s[k] = p[k].clone();
        }
    }
    if kind == "stalker" {
        s["portalUrl"] = if p["portalUrl"].is_null() { p["url"].clone() } else { p["portalUrl"].clone() };
    }
    if kind == "m3u-text" && payload {
        s["rawM3u"] = if !p["sourceRawM3u"].is_null() {
            p["sourceRawM3u"].clone()
        } else {
            let one = |k: &str| if p["playlist"][k].is_null() { &p[k] } else { &p["playlist"][k] };
            let mut l = vec![one("header")["raw"].as_str().unwrap_or("#EXTM3U").to_string()];
            for i in one("items").as_array().into_iter().flatten() {
                l.push(entry(i)?);
            }
            json!(l.join("\n"))
        };
    }
    Ok(s)
}
fn entry(i: &Value) -> Q<String> {
    let url = i["url"].as_str().unwrap_or("");
    if let Some(raw) = i["raw"].as_str().filter(|r| !r.is_empty()) {
        let has = url.is_empty() || raw.split('\n').any(|l| l.trim() == url);
        return Ok(if has { raw.into() } else { format!("{raw}\n{url}") });
    }
    if url.is_empty() {
        return no(500, "storage_error", "Storage request failed.");
    }
    let clean = |v: &Value| js_text(v).replace(['\r', '\n', '"'], " ");
    let attrs: Vec<String> = [("tvg-id", &i["tvg"]["id"]), ("tvg-name", &i["tvg"]["name"]), ("tvg-logo", &i["tvg"]["logo"]), ("group-title", &i["group"]["title"])].into_iter().filter(|a| truthy(a.1)).map(|a| format!("{}=\"{}\"", a.0, clean(a.1))).collect();
    let attrs = attrs.join(" ");
    Ok(format!("#EXTINF:-1{}{attrs},{}\n{url}", if attrs.is_empty() { "" } else { " " }, clean(if i["name"].is_null() { &i["url"] } else { &i["name"] })))
}
/// The list that a definition makes, with what is already saved of it.
fn defined(s: &Value, current: Option<&Value>) -> Value {
    let now = when::iso_now();
    let mut n = json!({"importDate":now,"lastUsage":now,"count":0,"autoRefresh":false,"favorites":[],"recentlyViewed":[]});
    let o = n.as_object_mut().unwrap();
    if let Some(c) = current.and_then(Value::as_object) {
        o.extend(c.clone());
    }
    o.insert("_id".into(), s["id"].clone());
    o.insert("title".into(), s["title"].clone());
    for k in FIELDS {
        o.shift_remove(k);
        if let Some(v) = s.get(k) {
            o.insert(k.into(), v.clone());
        }
    }
    o.shift_remove("filePath");
    let raw = o.shift_remove("sourceRawM3u");
    if s["kind"] == "m3u-text" {
        if let Some(r) = s.get("rawM3u").cloned().or(raw) {
            o.insert("sourceRawM3u".into(), r);
        }
    }
    n
}
/// Whether a device sent a definition that can be saved.
pub fn valid(v: &Value) -> bool {
    let Some(o) = v.as_object() else { return false };
    let known = |k: &str| matches!(k, "id" | "title" | "kind" | "rawM3u") || FIELDS.contains(&k);
    if !o.iter().all(|(k, v)| known(k) && if k == "isFullStalkerPortal" { v.is_boolean() } else { v.is_string() }) {
        return false;
    }
    let t = |k: &str| v[k].as_str().unwrap_or("");
    let has = |k: &str| o.contains_key(k);
    let kind = t("kind");
    if kind != "xtream" && has("serverUrl") || kind != "stalker" && (has("macAddress") || has("portalUrl")) || kind != "m3u-text" && has("rawM3u") || kind == "m3u-text" && has("url") {
        return false;
    }
    let id = t("id");
    if id.trim().is_empty() || id != id.trim() || id.encode_utf16().count() > 200 || t("title").trim().is_empty() {
        return false;
    }
    let web = |u: &str| Url::parse(u).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.username().is_empty() && u.password().is_none());
    match kind {
        "m3u-text" => t("rawM3u").trim().starts_with("#EXTM3U"),
        "m3u-url" => web(t("url")),
        "xtream" => web(t("serverUrl")) && !t("username").trim().is_empty() && !t("password").is_empty(),
        "stalker" => web(t("portalUrl")) && !t("macAddress").trim().is_empty(),
        _ => false,
    }
}
/// Two sources with the same print are one.
fn print(s: &Value) -> Q<String> {
    let url = |k: &str| {
        let mut u = Url::parse(s[k].as_str().unwrap_or("")).map_err(|_| fault(500, "storage_error", "Storage request failed."))?;
        u.set_fragment(None);
        let t = u.to_string();
        Ok::<_, Fault>(json!(if u.query().is_some_and(|q| !q.is_empty()) { t } else { t.strip_suffix('/').map(String::from).unwrap_or(t) }))
    };
    let kind = &s["kind"];
    Ok(match kind.as_str().unwrap_or("") {
        "xtream" => json!([kind, url("serverUrl")?, s["username"]]),
        "stalker" => json!([kind, url("portalUrl")?, s["macAddress"].as_str().map(str::to_uppercase)]),
        "m3u-url" => json!([kind, url("url")?]),
        _ => json!([kind, s["rawM3u"].as_str().map(|t| t.replace("\r\n", "\n").replace('\r', "\n").trim().to_string())]),
    }
    .to_string())
}
/// Lists saved as text get their entries, with ids that stay the same.
fn unfolded(mut d: Value) -> Value {
    let Some(raw) = d["sourceRawM3u"].as_str() else { return d };
    let Ok(mut v) = desk::m3u::parse(raw).map_err(Fail::from).and_then(|l| desk::m3u::object(d["title"].clone(), l, "", false)) else { return d };
    let mut p = v["playlist"].take();
    let mut n = 0;
    for i in p["items"].as_array_mut().into_iter().flatten() {
        i["id"] = json!(sha_hex(json!([d["_id"], n, i["url"]]).to_string()));
        n += 1;
    }
    d["playlist"] = p;
    d["count"] = json!(n);
    d
}
fn tag_of(value: &str) -> String {
    sha_hex(value)[..16].into()
}
impl Store {
    pub fn open(path: &Path) -> Result<Self, Fail> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        if !path.exists() {
            desk::create(path)?;
        }
        let db = Db::open(path)?;
        desk::upgrade(&db)?;
        db.exec(TABLES)?;
        db.exec(super::mine::TABLES)?;
        db.exec(super::pair::TABLES)?;
        let mut id = db.one("SELECT value FROM app_state WHERE key='server:instance-id'", &[])?;
        if !truthy(&id) {
            id = json!(uuid());
            db.run("INSERT INTO app_state(key,value,updated_at) VALUES('server:instance-id',?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at", &[id.clone(), json!(when::iso_now())])?;
        }
        Ok(Store { db: Mutex::new(db), id: js_text(&id), path: path.into(), began: when::iso_now(), boot: uuid()[..8].into(), revisions: Default::default(), pins: Default::default(), keys: Default::default() })
    }
    pub fn db(&self) -> MutexGuard<'_, Db> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn status(&self) -> Q<Value> {
        let n = self.db().one("SELECT count(*) FROM playlists", &[])?;
        let wal = PathBuf::from(format!("{}-wal", self.path.display()));
        Ok(json!({"playlists":n,"databaseBytes":size(&self.path) + size(&wal),"databasePath":self.path.to_string_lossy(),"startedAt":self.began}))
    }
    fn etag(&self, id: &str) -> String {
        let r = self.revisions.lock().unwrap_or_else(|e| e.into_inner());
        format!("\"{}.{}.{}\"", self.boot, r.generation, r.of.get(id).unwrap_or(&0))
    }
    fn bump(&self, id: &str) -> String {
        {
            let mut r = self.revisions.lock().unwrap_or_else(|e| e.into_inner());
            r.all += 1;
            *r.of.entry(id.into()).or_default() += 1;
        }
        self.etag(id)
    }
    fn etag_all(&self) -> String {
        let r = self.revisions.lock().unwrap_or_else(|e| e.into_inner());
        format!("\"{}.{}.collection.{}\"", self.boot, r.generation, r.all)
    }
    pub fn exists(db: &Db, id: &str) -> Q<bool> {
        Ok(db.one("SELECT EXISTS(SELECT 1 FROM playlists WHERE id=?)", &[id.into()])? == 1)
    }
    fn save(db: &Db, id: &str, d: &Value) -> Q<()> {
        db.tx(|| {
            lists::upsert_whole(db, d)?;
            db.run(
                "INSERT INTO server_playlist_meta(playlist_id,document) SELECT id,CASE WHEN json_valid(payload) THEN json_remove(payload,'$.playlist','$.items','$.header','$.sourceRawM3u') END FROM playlists WHERE id=? ON CONFLICT(playlist_id) DO UPDATE SET document=excluded.document",
                &[id.into()],
            )?;
            // Another account behind the same source starts with new personal lists.
            let was = db.one("SELECT fingerprint FROM activity_source_context WHERE source_id=?", &[id.into()])?;
            if !was.is_null() {
                let now = source_of(&lists::one(db, id)?, true).and_then(|s| print(&s)).map(sha_hex).ok();
                if now.as_deref() != was.as_str() {
                    db.run("DELETE FROM activity_source_context WHERE source_id=?", &[id.into()])?;
                }
            }
            Ok(())
        })?;
        Ok(())
    }
    fn remove(&self, id: &str) -> Q<()> {
        let db = self.db();
        db.tx(|| {
            for t in ["playlists WHERE id", "server_playlist_meta WHERE playlist_id", "server_user_state WHERE playlist_id"] {
                db.run(&format!("DELETE FROM {t}=?"), &[id.into()])?;
            }
            Ok(())
        })?;
        self.bump(id);
        Ok(())
    }
    fn remove_all(&self) -> Q<()> {
        let db = self.db();
        db.tx(|| db.exec("DELETE FROM playlists;DELETE FROM server_playlist_meta;DELETE FROM server_user_state"))?;
        let mut r = self.revisions.lock().unwrap_or_else(|e| e.into_inner());
        r.all += 1;
        r.generation += 1;
        r.of.clear();
        Ok(())
    }
    pub fn read(db: &Db, id: &str) -> Q<Value> {
        let v = lists::one(db, id)?;
        if v.is_null() { no(404, "not_found", "Source not found.") } else { Ok(v) }
    }
    /// The present life of a source. It changes when another account takes its place.
    pub fn context(&self, db: &Db, id: &str, activity: bool) -> Q<Value> {
        let doc = lists::one_meta(db, id)?;
        if doc.is_null() {
            return no(404, "playlist_missing", "Source no longer exists.");
        }
        let mut s = source_of(&doc, false)?;
        let kind = js_text(&s["kind"]);
        let provider = if kind.starts_with("m3u-") { "m3u" } else { kind.as_str() };
        if activity && provider == "m3u" {
            return no(400, "unsupported_source", "This source does not support viewing activity.");
        }
        let old = db.get("SELECT fingerprint,incarnation FROM activity_source_context WHERE source_id=?", &[id.into()])?;
        let answer = |i: &Value| json!({"sourceId":id,"provider":provider,"sourceIncarnation":i});
        if kind == "m3u-text" {
            if let Some(o) = &old {
                return Ok(answer(&o["incarnation"]));
            }
            s = source_of(&lists::one(db, id)?, true)?;
        }
        let f = json!(sha_hex(print(&s)?));
        if let Some(o) = old.filter(|o| o["fingerprint"] == f) {
            return Ok(answer(&o["incarnation"]));
        }
        let i = json!(uuid());
        db.run("INSERT INTO activity_source_context(source_id,fingerprint,incarnation) VALUES(?,?,?) ON CONFLICT(source_id) DO UPDATE SET fingerprint=excluded.fingerprint,incarnation=excluded.incarnation", &[id.into(), f, i.clone()])?;
        Ok(answer(&i))
    }
    /// The instance a device believes to talk to.
    pub fn verified(&self, r: &Req, message: &str) -> Q<()> {
        if r.instance() == Some(&self.id) { Ok(()) } else { no(409, "instance_changed", message) }
    }
    /// None when nothing here has this address. `path` starts after /v1.
    pub fn answer(&self, r: &Req, path: &str, limit: usize) -> Option<Q<Res>> {
        let parts: Option<Vec<String>> = path.split('/').filter(|p| !p.is_empty()).map(plain).collect();
        let Some(parts) = parts else { return Some(no(400, "invalid_id", "Invalid address.")) };
        let p: Vec<&str> = parts.iter().map(String::as_str).collect();
        match *p.first()? {
            "tmdb-transfer" => self.transfer(r),
            "profiles" => self.profiles(r, &p[1..]),
            "activity" | "favorites" | "history" => self.personal(r, &p),
            "sources" => self.sources(r, &p[1..], limit),
            "playlists" => self.playlists(r, &p[1..], limit),
            "user-state" | "app-state" => self.state(r, &p),
            _ => None,
        }
    }
    fn sources(&self, r: &Req, p: &[&str], limit: usize) -> Option<Q<Res>> {
        let tagged = |status: u16, v: &Value, tag: &str| Res::json(status, v).with("ETag", tag).with("Cache-Control", "no-cache").with("Access-Control-Expose-Headers", "ETag");
        let check = |tag: &str| {
            let Some(m) = r.header("if-match") else { return no(428, "revision_required", "A source revision is required.") };
            if m.split(',').any(|t| t.trim() == "*") || !matches(Some(m), tag) {
                return no(412, "source_conflict", "The shared library changed. Refresh and retry.");
            }
            Ok(())
        };
        let parsed = || body(r, limit).and_then(|v| if valid(&v) { Ok(v) } else { no(400, "invalid_source", "Invalid source definition.") });
        Some((|| {
            if r.instance().is_some_and(|i| !i.is_empty() && i != self.id) {
                return no(409, "instance_changed", "The server identity changed. Reconnect before editing sources.");
            }
            match (r.method.as_str(), p) {
                ("GET" | "HEAD", []) => {
                    let db = self.db();
                    let tag = self.etag_all();
                    if matches(r.header("if-none-match"), &tag) {
                        let mut a = tagged(304, &Value::Null, &tag);
                        a.body = super::http::Body::Bytes(vec![]);
                        return Ok(a);
                    }
                    let l: Q<Vec<Value>> = lists::whole_metas(&db)?.iter().map(|d| Ok(json!({"source":source_of(d, false)?,"revision":self.etag(&js_text(&d["_id"]))}))).collect();
                    Ok(tagged(200, &json!({"entries":l?}), &tag))
                }
                ("GET" | "HEAD", [id]) => {
                    let db = self.db();
                    let v = source_of(&Store::read(&db, id)?, true)?;
                    Ok(tagged(200, &v, &self.etag(id)))
                }
                ("PUT", [id]) => {
                    let s = parsed()?;
                    if s["id"] != *id {
                        return no(400, "invalid_id", "Source id mismatch.");
                    }
                    if r.header("if-none-match") != Some("*") {
                        return no(428, "revision_required", "Create requires If-None-Match.");
                    }
                    let db = self.db();
                    if Store::exists(&db, id)? {
                        return no(412, "source_conflict", "Source already exists.");
                    }
                    let mine = print(&s)?;
                    for d in lists::whole_metas(&db)? {
                        let mut c = source_of(&d, false)?;
                        if c["kind"] != s["kind"] {
                            continue;
                        }
                        let other = js_text(&c["id"]);
                        if c["kind"] == "m3u-text" {
                            c = source_of(&Store::read(&db, &other)?, true)?;
                        }
                        if print(&c)? == mine {
                            return Ok(tagged(200, &source_of(&Store::read(&db, &other)?, true)?, &self.etag(&other)));
                        }
                    }
                    Store::save(&db, id, &defined(&s, None))?;
                    Ok(tagged(201, &s, &self.bump(id)))
                }
                ("PATCH", [id]) => {
                    let s = parsed();
                    let db = self.db();
                    let current = Store::read(&db, id)?;
                    check(&self.etag(id))?;
                    let s = s?;
                    if s["id"] != *id || s["kind"] != source_of(&current, false)?["kind"] {
                        return no(400, "invalid_id", "Source identity cannot change.");
                    }
                    let mut d = defined(&s, Some(&current));
                    if truthy(&current["filePath"]) {
                        d["filePath"] = current["filePath"].clone();
                    }
                    Store::save(&db, id, &d)?;
                    Ok(tagged(200, &s, &self.bump(id)))
                }
                ("DELETE", [id]) => {
                    Store::read(&self.db(), id)?;
                    check(&self.etag(id))?;
                    self.remove(id)?;
                    Ok(done())
                }
                ("DELETE", []) => {
                    check(&self.etag_all())?;
                    self.remove_all()?;
                    Ok(done())
                }
                _ => no(404, "not_found", "Not found."),
            }
        })())
    }
    fn playlists(&self, r: &Req, p: &[&str], limit: usize) -> Option<Q<Res>> {
        let tagged = |a: Res, tag: &str| a.with("ETag", tag).with("Access-Control-Expose-Headers", "ETag, X-Replaced-ETag").with("Cache-Control", "no-cache");
        let missing = || no(404, "not_found", "Playlist not found.");
        Some((|| {
            if p.first().is_some_and(|id| *id != id.trim()) {
                return no(400, "invalid_id", "A playlist id cannot be empty or start or end with whitespace.");
            }
            match (r.method.as_str(), p) {
                ("GET" | "HEAD", []) => {
                    let db = self.db();
                    if r.arg("view").as_deref() == Some("meta") {
                        return Ok(fresh(&json!(lists::whole_metas(&db)?)));
                    }
                    let mut all = lists::all(&db)?;
                    drop(db);
                    Ok(fresh(&json!(all.as_array_mut().into_iter().flatten().map(|d| unfolded(d.take())).collect::<Vec<_>>())))
                }
                ("GET" | "HEAD", [id]) => {
                    let db = self.db();
                    let tag = self.etag(id);
                    if !Store::exists(&db, id)? {
                        return missing();
                    }
                    if matches(r.header("if-none-match"), &tag) {
                        return Ok(tagged(Res::new(304), &tag));
                    }
                    let d = lists::one(&db, id)?;
                    drop(db);
                    Ok(tagged(Res::json(200, &unfolded(d)), &tag))
                }
                ("PUT", [id]) => {
                    let sent = body(r, limit);
                    let db = self.db();
                    let old = self.etag(id);
                    let changed = || no(412, "conflict", "The playlist changed since it was read.");
                    if r.header("if-match").is_some_and(|m| !matches(Some(m), &old)) {
                        return changed();
                    }
                    if r.text("if-none-match").trim() == "*" && Store::exists(&db, id)? {
                        return no(412, "conflict", "A playlist with this id exists already.");
                    }
                    let Value::Object(mut d) = sent? else { return no(400, "invalid_body", "Expected a playlist object.") };
                    d.insert("_id".into(), json!(id));
                    if r.arg("keepPayload").as_deref() == Some("1") {
                        let kept = db.one("SELECT coalesce(p.payload,m.payload) FROM playlists p LEFT JOIN playlist_payloads m ON m.playlist_id=p.id WHERE p.id=?", &[(*id).into()])?;
                        let Some(Value::Object(kept)) = kept.as_str().and_then(|t| serde_json::from_str(t).ok()) else { return no(409, "payload_missing", "The server has no stored payload for this playlist.") };
                        for k in PAYLOAD {
                            if let (None, Some(v)) = (d.get(k), kept.get(k)) {
                                d.insert(k.into(), v.clone());
                            }
                        }
                    }
                    Store::save(&db, id, &Value::Object(d))?;
                    Ok(tagged(done(), &self.bump(id)).with("X-Replaced-ETag", old))
                }
                ("DELETE", [id]) => self.remove(id).map(|_| done()),
                ("DELETE", []) => self.remove_all().map(|_| done()),
                _ => no(404, "not_found", "Not found."),
            }
        })())
    }
    fn state(&self, r: &Req, p: &[&str]) -> Option<Q<Res>> {
        const LIMIT: usize = 8 << 20;
        Some((|| match (r.method.as_str(), p) {
            ("GET" | "HEAD", ["user-state"]) => {
                let empty = || NAMESPACES.iter().map(|n| (n.to_string(), json!({}))).collect::<Map<_, _>>();
                let (mut entries, mut tags) = (empty(), empty());
                for row in self.db().all("SELECT namespace,playlist_id,value FROM server_user_state", &[])? {
                    let (n, id, v) = (js_text(&row["namespace"]), js_text(&row["playlist_id"]), js_text(&row["value"]));
                    if let (Some(e), Some(t)) = (entries.get_mut(&n), tags.get_mut(&n)) {
                        e[&id] = serde_json::from_str(&v).map_err(Fail::from)?;
                        t[&id] = json!(tag_of(&v));
                    }
                }
                Ok(fresh(&json!({"entries":entries,"tags":tags})))
            }
            ("PUT" | "DELETE", ["user-state", name, id]) => {
                let value = if r.method == "PUT" {
                    let v = body(r, LIMIT)?;
                    match v.get("value") {
                        Some(v) => Some(v.to_string()),
                        None => return no(400, "invalid_body", "Expected { value }."),
                    }
                } else {
                    None
                };
                if !NAMESPACES.contains(name) {
                    return no(400, "invalid_namespace", "Unknown user-state namespace.");
                }
                let db = self.db();
                if value.is_some() && !Store::exists(&db, id)? {
                    return no(404, "playlist_missing", "The playlist does not exist.");
                }
                let wanted = match r.text("if-match").trim() {
                    "" if r.text("if-none-match").trim() == "*" => Some(None),
                    "" => None,
                    t => Some(Some(t.trim_start_matches("W/").trim_matches('"').to_string())),
                };
                let key = [json!(name), json!(id)];
                if let Some(w) = wanted {
                    let had = db.one("SELECT value FROM server_user_state WHERE namespace=? AND playlist_id=?", &key)?;
                    let tag = had.as_str().map(tag_of);
                    if tag != w {
                        let current = match had.as_str() {
                            Some(v) => json!({"value":serde_json::from_str::<Value>(v).map_err(Fail::from)?,"tag":tag}),
                            None => json!({"tag":null}),
                        };
                        return Ok(Res::json(412, &json!({"message":"The entry changed since it was read.","status":412,"code":"conflict","current":current})));
                    }
                }
                let tag = match value {
                    Some(v) => {
                        let tag = tag_of(&v);
                        let [n, i] = key;
                        db.run("INSERT INTO server_user_state(namespace,playlist_id,value,updated_at) VALUES(?,?,?,?) ON CONFLICT(namespace,playlist_id) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at", &[n, i, json!(v), json!(when::iso_now())])?;
                        json!(tag)
                    }
                    None => {
                        db.run("DELETE FROM server_user_state WHERE namespace=? AND playlist_id=?", &key)?;
                        Value::Null
                    }
                };
                Ok(Res::json(200, &json!({"success":true,"tag":tag})))
            }
            ("GET" | "HEAD", ["app-state", key]) => Ok(fresh(&json!({"value":self.db().one("SELECT value FROM app_state WHERE key=?", &[json!(format!("client:{key}"))])?}))),
            ("PUT", ["app-state", key]) => {
                let v = body(r, LIMIT)?;
                if !v["value"].is_string() {
                    return no(400, "invalid_body", "Expected { value: string }.");
                }
                self.db().run("INSERT INTO app_state(key,value,updated_at) VALUES(?,?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at", &[json!(format!("client:{key}")), v["value"].clone(), json!(when::iso_now())])?;
                Ok(done())
            }
            _ => no(404, "not_found", "Not found."),
        })())
    }
}
