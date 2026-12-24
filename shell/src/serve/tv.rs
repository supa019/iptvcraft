//! Setting up a TV with a phone: the TV shows a link, the phone fills in a source or the settings.
use super::{
    app::Host,
    crypt::{same, token},
    http::{self, plain, Req, Res},
    people::{place, Limit},
    store::body,
};
use crate::{desk::js_text, when};
use serde_json::{json, Map, Value};
use std::{collections::HashMap, sync::Mutex};
struct Setup {
    tv: String,
    phone: String,
    until: i64,
    status: String,
    settings: bool,
    defaults: Value,
    given: Value,
}
#[derive(Default)]
pub struct Tv {
    open: Mutex<HashMap<String, Setup>>,
    starts: Limit,
    pages: Limit,
}
type T<X> = Result<X, (u16, String)>;
fn no<X>(s: u16, t: &str) -> T<X> {
    Err((s, t.into()))
}
fn source(v: &Value) -> T<Value> {
    if !v.is_object() {
        return no(400, "Enter source details.");
    }
    let field = |k: &str, trim: bool| match &v[k] {
        Value::Null if v.get(k).is_none() => Ok(String::new()),
        Value::String(t) if t.encode_utf16().count() > if k == "url" { 4096 } else { 512 } => no(400, "Source field is too long."),
        Value::String(t) => Ok(if trim { t.trim().into() } else { t.clone() }),
        _ => no(400, "Invalid source field."),
    };
    let kind = field("provider", true)?;
    if !matches!(kind.as_str(), "xtream" | "stalker" | "m3u") {
        return no(400, "Choose a source type.");
    }
    let name = field("name", true)?;
    if name.is_empty() || name.encode_utf16().count() > 100 {
        return no(400, "Enter a name (up to 100 characters).");
    }
    let url = tauri::Url::parse(&field("url", true)?).map_err(|_| (400, "Invalid URL".to_string()))?;
    if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() || url.password().is_some() {
        return no(400, "Enter an HTTP or HTTPS URL without embedded login credentials.");
    }
    let mut o = json!({"name":name,"provider":kind,"url":url.as_str()});
    if kind != "m3u" {
        o["username"] = json!(field("username", true)?);
        o["password"] = json!(field("password", kind != "stalker")?);
        if kind == "xtream" && (o["username"] == "" || o["password"] == "") {
            return no(400, "Enter the Xtream username and password.");
        }
    }
    if kind == "stalker" {
        let mac: String = field("macAddress", true)?.chars().filter(|c| !matches!(c, ':' | '-' | '.') && !c.is_whitespace()).collect::<String>().to_uppercase();
        if mac.len() != 12 || !mac.bytes().all(|b| b.is_ascii_hexdigit()) {
            return no(400, "Enter a valid MAG MAC address.");
        }
        o["macAddress"] = json!((0..6).map(|i| &mac[i * 2..i * 2 + 2]).collect::<Vec<_>>().join(":"));
        for k in ["serialNumber", "deviceId1", "deviceId2", "signature1", "signature2"] {
            o[k] = json!(field(k, false)?);
        }
    }
    Ok(o)
}
fn settings(v: &Value) -> Option<Value> {
    let t = &v["tmdb"];
    let key = match t.get("apiKey") {
        None => "",
        Some(k) => k.as_str().filter(|k| k.encode_utf16().count() <= 4096)?.trim(),
    };
    let more = ["seriesAutoplay", "playerUpNextCard"];
    let good = matches!(v["layout"].as_str(), Some("cinema" | "shelf")) && v["epg"].is_boolean() && t["enabled"].is_boolean() && matches!(t["language"].as_str(), Some("en" | "ru" | "de" | "uk" | "fr" | "es" | "it")) && more.iter().all(|k| v.get(*k).map_or(true, Value::is_boolean));
    good.then(|| {
        let mut o = Map::new();
        for k in ["layout", "epg"].into_iter().chain(more) {
            if let Some(x) = v.get(k) {
                o.insert(k.into(), x.clone());
            }
        }
        let mut n = json!({"enabled":t["enabled"],"language":t["language"]});
        if !key.is_empty() {
            n["apiKey"] = json!(key);
        }
        o.insert("tmdb".into(), n);
        Value::Object(o)
    })
}
impl Host {
    pub fn tv(&self, r: &Req, path: &str) -> Res {
        let a = self.tv_answer(r, path).unwrap_or_else(|(s, t)| Res::json(s, &json!({"message":t})));
        let a = if path.starts_with("/pairing") && !path.ends_with("/phone") || path == "/connection/check" { self.cors(r, a) } else { a };
        a.with("Cache-Control", "no-store").with("Referrer-Policy", "no-referrer").with("X-Content-Type-Options", "nosniff").with("Content-Security-Policy", "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'")
    }
    fn tv_answer(&self, r: &Req, path: &str) -> T<Res> {
        let get = matches!(r.method.as_str(), "GET" | "HEAD");
        let owner = || super::pair::bearer(r).is_some_and(|t| same(t.as_bytes(), self.code.as_bytes()));
        match path {
            "/connection" if get => return Ok(Res::json(200, &json!({"service":"iptvnator","protocol":1,"pairing":true,"auth":"token"})).with("Access-Control-Allow-Origin", "*")),
            "/connection/check" if get => return Ok(if owner() { Res::json(200, &json!({"service":"iptvnator","connected":true})) } else { self.locked() }),
            "/setup" | "/setup.css" | "/setup.js" if get => {
                if let Some(a) = self.setup.pages.check(r, 60, json!({"message":"Too many setup requests. Try again shortly."})) {
                    return Ok(a);
                }
                let name = if path == "/setup" { "index.html" } else { &path[1..] };
                return Ok(http::file(r, &self.web.join("hosted-backend/tv-setup").join(name)).unwrap_or_else(|| Res::new(404)));
            }
            _ => {}
        }
        let parts: Vec<String> = path.split('/').skip(1).map(|p| plain(p).unwrap_or_default()).collect();
        let p: Vec<&str> = parts.iter().map(String::as_str).collect();
        if p.first() != Some(&"pairing") {
            return Ok(Res::new(404));
        }
        if p.len() == 1 && r.method == "POST" && !owner() {
            return Ok(self.locked());
        }
        let b = body(r, 16 << 10).map_err(|_| (400, "Invalid setup request.".to_string()))?;
        let mut open = self.setup.open.lock().unwrap_or_else(|e| e.into_inner());
        open.retain(|_, s| s.until > when::now());
        if let (["pairing"], "POST") = (&p[..], r.method.as_str()) {
            let purpose = if b["purpose"].is_null() { "source" } else { b["purpose"].as_str().unwrap_or("") };
            let defaults = match purpose {
                "source" => Value::Null,
                "settings" => {
                    let Some(mut d) = settings(&b["defaults"]) else { return no(400, "Invalid settings defaults.") };
                    if let Some(t) = d["tmdb"].as_object_mut() {
                        t.shift_remove("apiKey");
                        t.insert("hasKey".into(), json!(b["defaults"]["tmdb"]["hasKey"] == true));
                    }
                    d
                }
                _ => return no(400, "Invalid setup purpose."),
            };
            if self.setup.starts.over(&place(r.peer), 6) || open.len() >= 32 {
                return no(429, "Too many setup attempts. Try again shortly.");
            }
            let (id, s) = (token(24), Setup { tv: token(24), phone: token(24), until: when::now() + 300_000, status: "waiting".into(), settings: purpose == "settings", defaults, given: Value::Null });
            let v = json!({"id":id,"tvToken":s.tv,"phoneToken":s.phone,"expiresAt":s.until});
            open.insert(id, s);
            return Ok(Res::json(201, &v));
        }
        let (["pairing", id, role @ ("tv" | "phone")], "GET" | "HEAD" | "POST") = (&p[..], r.method.as_str()) else { return Ok(Res::new(404)) };
        let tv = *role == "tv";
        let Some(s) = open.get_mut(*id) else { return no(410, "This setup link expired. Open a new QR code on the TV.") };
        if !same(r.text("x-tv-pairing").as_bytes(), if tv { s.tv.as_bytes() } else { s.phone.as_bytes() }) {
            return no(403, "This setup link is not valid.");
        }
        let kind = if s.settings { "settings" } else { "source" };
        if get {
            let mut v = json!({"status":s.status,"purpose":kind});
            if !s.defaults.is_null() {
                v["defaults"] = s.defaults.clone();
            }
            v["expiresAt"] = json!(s.until);
            if tv && !s.given.is_null() {
                v[kind] = s.given.clone();
            }
            return Ok(Res::json(200, &v));
        }
        if tv {
            let end = js_text(&b["outcome"]);
            if !matches!(end.as_str(), "saved" | "rejected" | "cancelled") {
                return no(400, "Invalid result.");
            }
            if s.status != end {
                if end != "cancelled" && s.status != "pending" || matches!(s.status.as_str(), "saved" | "rejected" | "cancelled") {
                    return no(409, "This setup session is already closed.");
                }
                s.status = end;
                s.given = Value::Null;
            }
        } else {
            if s.status != "waiting" {
                return no(409, "This link has already been used.");
            }
            s.given = if s.settings { settings(&b).ok_or((400, "Check the TV settings fields.".to_string()))? } else { source(&b)? };
            s.status = "pending".into();
        }
        Ok(Res::json(200, &json!({"status":s.status})))
    }
}
