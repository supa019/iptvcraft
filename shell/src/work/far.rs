//! This program as a device of a server: its own, or that of another computer (source-server.json).
use super::{ask::escape, undefined, Work};
use crate::{
    db::{Fail, R},
    desk::{js_text, truthy},
    net::{self, Ask},
    serve::{crypt, mine, store::valid},
};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{atomic::AtomicBool, Mutex},
};
use tauri::Url;
/// What was said about the selected server, and the token of this run.
#[derive(Default)]
pub struct Far {
    state: Mutex<State>,
}
#[derive(Default)]
struct State {
    selection: String,
    generation: u64,
    verified: bool,
    token: Option<String>,
}
pub fn knows(c: &str) -> bool {
    c.starts_with("SOURCE_SYNC:")
}
const OFFLINE: &str = "SOURCE_SYNC.OFFLINE";
const ODD: &str = "SOURCE_SYNC.INCOMPATIBLE";
pub const OWN: &str = "http://127.0.0.1:4334/api";
fn file(data: &Path) -> PathBuf {
    data.join("source-server.json")
}
fn stored(data: &Path) -> R<Option<Value>> {
    let b = match std::fs::read(file(data)) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(ODD.into()),
    };
    let v: Value = serde_json::from_slice(&b).map_err(|_| ODD)?;
    let u = v["apiUrl"].as_str().and_then(|u| Url::parse(u).ok());
    let fine = u.is_some_and(|u| plain(&u)) && v["instanceId"].as_str().is_some_and(|i| !i.is_empty()) && (v.get("disconnected").is_none() || v["disconnected"] == true);
    if fine { Ok(Some(v)) } else { Err(ODD.into()) }
}
fn plain(u: &Url) -> bool {
    matches!(u.scheme(), "http" | "https") && u.username().is_empty() && u.password().is_none() && u.query().unwrap_or("").is_empty() && u.fragment().unwrap_or("").is_empty()
}
/// The server that this program works with.
fn selected(data: &Path) -> R<Option<Value>> {
    Ok(stored(data)?.filter(|v| v["disconnected"] != true))
}
fn former(data: &Path) -> Option<Value> {
    stored(data).ok().flatten().filter(|v| v["disconnected"] == true)
}
/// The instance whose library this program shows. An unreadable connection opens an empty library of its own, so that
/// neither the local one nor that of a server changes by mistake.
pub fn instance(data: &Path) -> Option<String> {
    match selected(data) {
        Ok(v) => v.map(|v| js_text(&v["instanceId"])),
        Err(_) => Some("iptvcraft:source-config-recovery".into()),
    }
}
fn normal(v: &str) -> R<String> {
    let mut u = Url::parse(v).map_err(|_| "Invalid URL")?;
    if !plain(&u) {
        return Err("Invalid server URL".into());
    }
    let p = u.path().trim_end_matches('/').to_string();
    u.set_path(&if p.ends_with("/api") { p } else { format!("{p}/api") });
    Ok(u.to_string().trim_end_matches('/').into())
}
/// Secrets of the settings, readable only for this Windows account.
pub fn seal(data: &Path, text: &str) -> R<Vec<u8>> {
    let key: [u8; 32] = crate::backend::key(data)?.try_into().map_err(|_| "key")?;
    let iv: [u8; 12] = super::random();
    let (body, tag) = crypt::seal(&key, &iv, b"", text.as_bytes()).ok_or("key")?;
    Ok([b"ic1", &iv[..], &tag, &body].concat())
}
pub fn unseal(data: &Path, b: &[u8]) -> Option<String> {
    let old = b.starts_with(b"v10");
    if b.len() < 31 || !old && !b.starts_with(b"ic1") {
        return None;
    }
    let key: [u8; 32] = if old { crate::backend::legacy(data)? } else { crate::backend::key(data).ok()? }.try_into().ok()?;
    let iv = b[3..15].try_into().ok()?;
    let (body, tag) = if old { (&b[15..b.len() - 16], &b[b.len() - 16..]) } else { (&b[31..], &b[15..31]) };
    String::from_utf8(crypt::unseal(&key, &iv, b"", body, tag.try_into().ok()?)?).ok()
}
struct Way {
    method: &'static str,
    path: String,
    headers: Vec<(String, String)>,
    body: Option<Value>,
}
fn invalid<T>() -> R<T> {
    Err("Invalid source request".into())
}
fn way(q: &Value) -> R<Way> {
    let op = q["operation"].as_str().unwrap_or("");
    let id = escape(q["id"].as_str().unwrap_or(""), "");
    let scope = || -> R<Vec<String>> {
        match q.get("scope").filter(|s| !s.is_null()) {
            Some(s) => Ok(vec![format!("scope={}", escape(&js_text(&mine::scope(s).ok_or("Invalid personal scope")?), ""))]),
            None => Ok(vec![]),
        }
    };
    let query = |l: Vec<String>| if l.is_empty() { String::new() } else { format!("?{}", l.join("&")) };
    let items = |area: &str| -> R<String> {
        let mut l = q["cursor"].as_str().filter(|c| !c.is_empty()).map(|c| format!("cursor={}", escape(c, ""))).into_iter().collect::<Vec<_>>();
        l.extend(scope()?);
        Ok(format!("/v1/{area}/sources/{id}/items{}", query(l)))
    };
    let revision = q["revision"].as_str().filter(|r| !r.is_empty());
    let mut headers = vec![];
    if op.starts_with("profile") {
        let own = matches!(op, "profile-update" | "profile-delete" | "profile-unlock");
        let known = q["id"].as_str().is_some_and(|i| i == "default" || mine::profile_id(i));
        let strange = ["source", "history", "favorite", "activity", "tmdbTransfer", "cursor", "scope"].iter().any(|k| !q[*k].is_null());
        let body = q.get("profile").filter(|b| !b.is_null());
        if strange || own != known || !own && !q["id"].is_null() || body.is_some_and(|b| !b.is_object()) || body.is_none() && !matches!(op, "profiles-list" | "profile-delete") {
            return invalid();
        }
        if let Some(r) = revision {
            if op != "profiles-list" || r.len() > 15 || !r.bytes().all(|b| b.is_ascii_digit()) {
                return invalid();
            }
            headers.push(("If-None-Match".into(), format!("\"profiles-{r}\"")));
        }
        let (method, path) = match op {
            "profiles-list" => ("GET", "/v1/profiles".into()),
            "profiles-set-enabled" => ("PATCH", "/v1/profiles".into()),
            "profiles-order" => ("PUT", "/v1/profiles/order".into()),
            "profile-create" => ("POST", "/v1/profiles".into()),
            "profile-update" => ("PATCH", format!("/v1/profiles/{id}")),
            "profile-delete" => ("DELETE", format!("/v1/profiles/{id}")),
            "profile-unlock" => ("POST", format!("/v1/profiles/{id}/unlock")),
            _ => return Err("Invalid source operation".into()),
        };
        return Ok(Way { method, path, headers, body: body.cloned() });
    }
    let (method, path): (_, String) = match op {
        "tmdb-transfer" => ("POST", "/v1/tmdb-transfer".into()),
        "instance" => ("GET", "/v1/instance".into()),
        "list" => ("GET", "/v1/sources".into()),
        "get" => ("GET", format!("/v1/sources/{id}")),
        "create" => ("PUT", format!("/v1/sources/{id}")),
        "update" => ("PATCH", format!("/v1/sources/{id}")),
        "delete" => ("DELETE", format!("/v1/sources/{id}")),
        "clear" => ("DELETE", "/v1/sources".into()),
        "history-read" => ("GET", format!("/v1/history/sources/{id}{}", query(scope()?))),
        "history-apply" => ("POST", "/v1/history/operations".into()),
        "favorites-context" => ("GET", format!("/v1/favorites/sources/{id}")),
        "favorites-list" => ("GET", items("favorites")?),
        "favorites-read" => ("POST", "/v1/favorites/read".into()),
        "favorites-apply" => ("POST", "/v1/favorites/operations".into()),
        "activity-context" => ("GET", format!("/v1/activity/sources/{id}")),
        "activity-list" => ("GET", items("activity")?),
        "activity-read" => ("POST", "/v1/activity/read".into()),
        "activity-apply" => ("POST", "/v1/activity/operations".into()),
        _ => return Err("Invalid source operation".into()),
    };
    if !q["source"].is_null() && !valid(&q["source"]) {
        return Err("Invalid source".into());
    }
    let body = if op == "tmdb-transfer" { q["tmdbTransfer"].get("request") } else { ["history", "favorite", "activity", "source"].iter().map(|k| &q[*k]).find(|v| !v.is_null()) };
    if op == "create" {
        headers.push(("If-None-Match".into(), "*".into()));
    }
    if let Some(r) = revision {
        headers.push((if op == "list" { "If-None-Match" } else { "If-Match" }.into(), r.into()));
    }
    Ok(Way { method, path, headers, body: body.filter(|b| !b.is_null()).cloned() })
}
impl Work {
    fn far(&self) -> std::sync::MutexGuard<'_, State> {
        self.far.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// The access code of the own server, when the connection means it.
    fn own_code(&self, c: &Value) -> Option<String> {
        self.host().filter(|h| c["apiUrl"] == OWN && c["instanceId"] == h.store.id.as_str()).map(|_| self.server_code())
    }
    fn server_token(&self, c: &Value) -> R<String> {
        if c["disconnected"] != true {
            if let Some(t) = self.far().token.clone() {
                return Ok(t);
            }
        }
        if let Some(t) = self.own_code(c) {
            return Ok(t);
        }
        let Some(t) = c["encryptedToken"].as_str().filter(|t| !t.is_empty()) else { return Ok(String::new()) };
        crate::backend::decode(t).and_then(|b| unseal(&self.desk.data, &b)).ok_or_else(|| "SOURCE_SYNC.LOCKED".into())
    }
    fn ask_server(&self, api: &str, token: &str, q: &Value, instance: Option<&str>, own: bool) -> R<Value> {
        let w = way(q)?;
        let mut headers = w.headers;
        if let Some(i) = instance {
            // Servers of earlier versions know the former name only.
            headers.push(("X-IPTVCraft-Instance-Id".into(), i.into()));
            headers.push(("X-IPTVnator-Instance-Id".into(), i.into()));
        }
        if api == OWN && (own || instance.is_some_and(|i| self.desk.setting("HOSTED_SERVER_INSTANCE_ID") == i)) {
            let h = self.host().filter(|h| !h.mode.is_empty()).ok_or(OFFLINE)?;
            if instance.is_some_and(|i| i != h.store.id) {
                return Err("SOURCE_SYNC.INSTANCE_CHANGED".into());
            }
            return Ok(h.inside(w.method, &w.path, headers, w.body.as_ref()));
        }
        let b = w.body.map(|b| b.to_string().into_bytes()).unwrap_or_default();
        if !b.is_empty() {
            headers.push(("Content-Type".into(), "application/json".into()));
        }
        if !token.is_empty() && q["operation"] != "instance" {
            headers.push(("Authorization".into(), format!("Bearer {token}")));
        }
        let long = matches!(q["operation"].as_str(), Some("get" | "create" | "update"));
        let a = net::ask(&Ask { url: format!("{api}{}", w.path), headers, method: w.method, body: &b, timeout: if long { 120_000 } else { 15_000 }, limit: 64 << 20, local: true, local_redirect: false, ..Default::default() }, &AtomicBool::new(false)).map_err(|_| OFFLINE)?;
        let mut v = json!({"status":a.status});
        if let Some(t) = a.header("etag") {
            v["etag"] = json!(t);
        }
        if let Some(n) = a.header("retry-after").and_then(|t| t.parse::<u64>().ok()) {
            v["retryAfter"] = json!(n);
        }
        v["body"] = crate::desk::parse(&a.body).unwrap_or_else(|_| json!(String::from_utf8_lossy(&a.body)));
        Ok(v)
    }
    /// Asks who the server is before anything else goes there.
    fn probe(&self, c: &Value, generation: u64) -> R<Value> {
        let r = self.ask_server(c["apiUrl"].as_str().unwrap_or(""), "", &json!({"operation":"instance"}), c["instanceId"].as_str(), c["hosted"] == true)?;
        let mut s = self.far();
        if s.generation != generation {
            return Err(OFFLINE.into());
        }
        s.verified = r["status"] == 200 && known(&r["body"]) && r["body"]["instanceId"] == c["instanceId"];
        if !s.verified {
            s.generation += 1;
        }
        Ok(r)
    }
    fn revoke(&self, generation: u64) {
        let mut s = self.far();
        if s.generation == generation {
            s.verified = false;
            s.generation += 1;
        }
    }
    fn server_request(&self, q: &Value) -> R<Value> {
        way(q)?;
        let c = selected(&self.desk.data)?.ok_or(OFFLINE)?;
        if q["operation"] == "tmdb-transfer" {
            let e = &q["tmdbTransfer"]["connection"];
            if e["apiUrl"] != c["apiUrl"] || e["instanceId"] != c["instanceId"] {
                return Ok(json!({"status":409,"body":{"code":"instance_changed"}}));
            }
        }
        let key = json!([c["apiUrl"], c["instanceId"], c["hosted"]]).to_string();
        let (generation, verified) = {
            let mut s = self.far();
            if s.selection != key {
                s.selection = key;
                s.verified = false;
                s.generation += 1;
            }
            (s.generation, s.verified)
        };
        let out = (|| {
            if q["operation"] == "instance" {
                return self.probe(&c, generation);
            }
            if !verified {
                let p = self.probe(&c, generation)?;
                if !self.far().verified {
                    let s = p["status"].as_u64().unwrap_or(500);
                    let i = &p["body"]["instanceId"];
                    return Err(if s == 200 && i.is_string() && *i != c["instanceId"] { "SOURCE_SYNC.INSTANCE_CHANGED" } else if s == 401 || s == 403 { "SOURCE_SYNC.LOCKED" } else if s >= 500 { OFFLINE } else { ODD }.into());
                }
            }
            if self.far().generation != generation {
                return Err(OFFLINE.into());
            }
            let r = self.ask_server(c["apiUrl"].as_str().unwrap_or(""), &self.server_token(&c)?, q, c["instanceId"].as_str(), c["hosted"] == true)?;
            let s = r["status"].as_u64().unwrap_or(500);
            let pin = js_text(&q["operation"]).starts_with("profile") && matches!(r["body"]["code"].as_str(), Some("pin_required" | "wrong_pin"));
            let empty = !r["body"].is_object() && !r["body"].is_array();
            if s == 401 || s == 403 && !pin || s >= 500 || s == 409 && r["body"]["code"] == "instance_changed" || s != 304 && s != 204 && empty {
                self.revoke(generation);
            }
            Ok(r)
        })();
        if out.is_err() {
            self.revoke(generation);
        }
        out
    }
    fn configure(&self, a: &[Value]) -> R<Value> {
        let data = &self.desk.data;
        let restart = truthy(&a[2]);
        let (own, want) = (a[3] == true, a[3].as_str());
        let configured = match selected(data) {
            Ok(c) => c,
            Err(e) if !restart => return Err(e),
            Err(_) => None,
        };
        let saved = if configured.is_none() && restart { former(data) } else { None };
        let given = a[0].as_str().ok_or("Invalid URL")?;
        let input = given.strip_suffix('/').unwrap_or(given);
        let same = |c: &Option<Value>, u: &str| c.as_ref().is_some_and(|c| c["apiUrl"] == u);
        let api = if same(&configured, input) || same(&saved, input) { input.to_string() } else { normal(given)? };
        let mut token = a[1].as_str().filter(|t| t.len() <= 8192).ok_or("Invalid access token")?.to_string();
        let host = self.host().filter(|h| !h.mode.is_empty());
        if own && (api != OWN || host.is_none()) {
            return Err(OFFLINE.into());
        }
        let previous = configured.as_ref().filter(|c| c["apiUrl"] == api.as_str()).map(|c| js_text(&c["instanceId"]));
        let hosted = own
            || api == OWN && (previous.as_ref().is_some_and(|p| configured.as_ref().is_some_and(|c| c["hosted"] == true) || self.desk.setting("HOSTED_SERVER_INSTANCE_ID") == p.as_str()) || want.is_some() && same(&saved, &api) && saved.as_ref().is_some_and(|s| s["hosted"] == true));
        let expect = if own || hosted && want.is_some() { host.map(|h| h.store.id.clone()) } else { previous };
        let p = self.ask_server(&api, &token, &json!({"operation":"instance"}), expect.as_deref(), hosted)?;
        let s = p["status"].as_u64().unwrap_or(500);
        if s == 401 || s == 403 {
            return Err("SOURCE_SYNC.LOCKED".into());
        }
        if s >= 500 {
            return Err("SOURCE_SYNC.CONNECTION_FAILED".into());
        }
        let id = js_text(&p["body"]["instanceId"]);
        if s != 200 || !known(&p["body"]) {
            return Err(ODD.into());
        }
        if !restart && configured.as_ref().is_some_and(|c| c["instanceId"] != id.as_str()) {
            return Err("SOURCE_SYNC.INSTANCE_CHANGED".into());
        }
        let changed = || Fail::from("SOURCE_SYNC.SAVED_INSTANCE_CHANGED");
        if let Some(w) = want {
            let s = saved.as_ref().filter(|s| s["apiUrl"] == api.as_str() && s["instanceId"] == w && id == w).ok_or_else(changed)?;
            token = self.server_token(s)?;
        }
        let l = self.ask_server(&api, &token, &json!({"operation":"list"}), Some(&id), hosted)?;
        if l["status"] != 200 {
            return Err(if l["status"] == 401 { "SOURCE_SYNC.LOCKED" } else { "SOURCE_SYNC.REQUEST_FAILED" }.into());
        }
        if want.is_some() && former(data) != saved {
            return Err(changed());
        }
        let mut new = json!({"apiUrl":api,"instanceId":id});
        if hosted {
            new["hosted"] = json!(true);
        }
        if !token.is_empty() {
            new["encryptedToken"] = json!(crate::backend::encode(&seal(data, &token)?));
        }
        crate::profile::replace(&file(data), new.to_string().as_bytes())?;
        self.far().token = Some(token);
        let other = configured.is_none_or(|c| c["apiUrl"] != api.as_str() || c["instanceId"] != id.as_str());
        if restart && other {
            self.start_over();
        }
        Ok(json!({"apiUrl":api,"instanceId":id,"tokenPersisted":true}))
    }
    /// Starts the program anew, with its server if that ran.
    fn start_over(&self) {
        self.desk.keep("IPTVCRAFT_RESUME_SERVER", json!(self.host().is_some()));
        self.server_down();
        use tauri::Manager;
        std::env::set_var("IPTVCRAFT_AGAIN", "1");
        self.window.app_handle().request_restart();
    }
    pub fn far_request(&self, channel: &str, a: &[Value]) -> R<Value> {
        let data = &self.desk.data;
        match channel {
            "SOURCE_SYNC:CONNECTION" => Ok(match selected(data) {
                Ok(c) => c.map_or(Value::Null, |c| json!({"apiUrl":c["apiUrl"],"instanceId":c["instanceId"]})),
                Err(_) => json!({"error":ODD}),
            }),
            "SOURCE_SYNC:SAVED_CONNECTION" => Ok(former(data).map_or(Value::Null, |c| json!({"apiUrl":c["apiUrl"],"instanceId":c["instanceId"],"hasToken":truthy(&c["encryptedToken"]) || self.own_code(&c).is_some()}))),
            "SOURCE_SYNC:REQUEST" => self.server_request(&a[0]),
            "SOURCE_SYNC:CONFIGURE" => self.configure(a),
            "SOURCE_SYNC:DISCONNECT" => {
                match stored(data) {
                    Ok(Some(mut c)) if c["disconnected"] != true => {
                        c["disconnected"] = json!(true);
                        crate::profile::replace(&file(data), c.to_string().as_bytes())?;
                    }
                    Err(_) => self.forget_server()?,
                    _ => {}
                }
                self.far().token = None;
                self.start_over();
                undefined()
            }
            "SOURCE_SYNC:FORGET" => {
                if former(data).is_some() {
                    self.forget_server()?;
                }
                undefined()
            }
            _ => Err(format!("No handler registered for '{channel}'").into()),
        }
    }
    fn forget_server(&self) -> R<()> {
        self.far().token = None;
        match std::fs::remove_file(file(&self.desk.data)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err("SOURCE_SYNC.REQUEST_FAILED".into()),
            _ => Ok(()),
        }
    }
}
/// Whether an answer comes from a server that this program understands.
fn known(b: &Value) -> bool {
    b["service"] == "iptvnator" && b["apiVersion"] == 1 && b["storage"] == "server" && truthy(&b["instanceId"]) && b["capabilities"].as_array().is_some_and(|l| l.iter().any(|c| c == "sources-v1"))
}
#[test]
fn ways() {
    assert_eq!(normal("http://h:1/x/").unwrap(), "http://h:1/x/api");
    assert!(normal("http://u:p@h").is_err() && normal("ftp://h").is_err());
    let w = way(&json!({"operation":"favorites-list","id":"a b","cursor":"c"})).unwrap();
    assert_eq!((w.method, w.path.as_str()), ("GET", "/v1/favorites/sources/a%20b/items?cursor=c"));
    assert!(way(&json!({"operation":"profile-update","id":"x","profile":{}})).is_err());
    assert_eq!(way(&json!({"operation":"profiles-list","revision":"4"})).unwrap().headers[0].1, "\"profiles-4\"");
}
