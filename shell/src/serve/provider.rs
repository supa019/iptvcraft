//! What devices ask of the providers: only addresses that were registered before, never the local network.
use super::{
    app::Host,
    crypt::sha_hex,
    http::{Body, Req, Res},
    store::body,
};
use crate::{
    desk::m3u,
    net::{self, Answer, Ask, Failure},
    portal::{self, Portal, AGENT},
    when,
    work::ask,
    xml::{Token, Xml},
};
use serde_json::{json, value::RawValue, Map, Value};
use std::{
    collections::HashMap,
    io::Read,
    sync::{atomic::AtomicBool, mpsc, Arc, Mutex},
    time::Duration,
};
use tauri::Url;
type Args = Vec<(String, String)>;
#[derive(Default)]
pub struct Provider {
    targets: Mutex<HashMap<String, (Url, i64)>>,
    portal: Portal,
}
fn on(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| v == "1" || v == "true")
}
/// The local network is open to devices only when the owner of the server says so.
fn local() -> bool {
    on("IPTVCRAFT_PROXY_ALLOW_PRIVATE_NETWORKS")
}
fn limit() -> usize {
    let set = std::env::var("IPTVCRAFT_MAX_PROVIDER_RESPONSE_MB");
    set.ok().and_then(|v| v.trim().parse::<f64>().ok()).filter(|n| *n > 0. && *n < 4096.).map_or(64 << 20, |n| (n * 1048576.) as usize)
}
fn failure(status: u32, message: &str, code: Option<&str>) -> Value {
    let mut v = json!({"message":message,"status":status});
    if let Some(c) = code {
        v["code"] = json!(c);
    }
    v
}
/// The rule that an address breaks, in the words of the server.
fn policy(e: &Failure) -> Option<Value> {
    if e.code != net::UNSAFE {
        return None;
    }
    let (s, t) = match e.message.as_str() {
        "Invalid URL" => (400, "Provider URL is not a valid URL"),
        "Only http and https URLs are supported" => (400, "Only http and https provider URLs are supported"),
        "URL credentials are not supported" => (400, "Provider URL credentials are not supported"),
        "URL host could not be resolved" => (400, "Provider URL host could not be resolved"),
        "URL points to a private or local network address" => (400, "Provider URL points to a private or local network address"),
        t => (502, t),
    };
    Some(failure(s, t, None))
}
fn too_large(e: &Failure) -> bool {
    e.code == net::CUT && e.message.starts_with("maxContentLength")
}
fn failed(e: &Failure) -> Value {
    if too_large(e) {
        return failure(413, "Provider response exceeds the configured size limit", Some("PROVIDER_RESPONSE_TOO_LARGE"));
    }
    policy(e).unwrap_or_else(|| if e.code == net::CUT { failure(502, "Bad Gateway", None) } else { failure(502, &format!("Bad Gateway ({})", e.code), Some(e.code)) })
}
fn arg<'a>(q: &'a Args, k: &str) -> Option<&'a str> {
    q.iter().find(|a| a.0 == k).map(|a| a.1.trim()).filter(|v| !v.is_empty())
}
fn params(q: &Args, out: &[&str]) -> Map<String, Value> {
    let mut m = Map::new();
    for (k, _) in q {
        if let (false, Some(v)) = (out.contains(&k.as_str()) || m.contains_key(k), arg(q, k)) {
            m.insert(k.clone(), json!(v));
        }
    }
    m
}
fn status(v: &Value) -> u16 {
    v["status"].as_u64().unwrap_or(502) as u16
}
fn raw(v: Vec<u8>) -> Res {
    Res::text(200, "application/json; charset=utf-8", v)
}
fn get(url: String, headers: Vec<(String, String)>, timeout: u64) -> Result<Answer, Failure> {
    let own = local();
    net::ask(&Ask { url, headers, timeout, limit: limit(), local: own, local_redirect: own, ..Default::default() }, &AtomicBool::new(false))
}
fn head(agent: Option<&str>) -> Vec<(String, String)> {
    vec![("User-Agent".into(), agent.unwrap_or(AGENT).into()), ("Accept".into(), "application/json, text/plain, */*".into())]
}
/// A time of a guide as a date, null when it has another form.
fn time(t: &str) -> Value {
    let d = |a: usize, b: usize| t.get(a..b).filter(|t| t.bytes().all(|b| b.is_ascii_digit()));
    let text = match t.len() {
        6 => d(0, 6).map(|_| format!("{}-{}-01T00:00:00.000Z", &t[..4], &t[4..6])),
        8 => d(0, 8).map(|_| format!("{}-{}-{}T00:00:00.000Z", &t[..4], &t[4..6], &t[6..8])),
        _ => d(0, 14).and_then(|_| {
            let z = t.get(14..)?.trim();
            let shift = if z == "Z" { 0 } else {
                let (sign, n) = (if z.starts_with('-') { -1 } else { 1 }, z.strip_prefix(['+', '-'])?.replace(':', ""));
                (n.len() == 4).then_some(())?;
                sign * (n.get(..2)?.parse::<i64>().ok()? * 60 + n.get(2..)?.parse::<i64>().ok()?)
            };
            let at = when::parse(&format!("{}-{}-{}T{}:{}:{}.000Z", &t[..4], &t[4..6], &t[6..8], &t[8..10], &t[10..12], &t[12..14]))?;
            Some(when::iso(at - shift * 60_000))
        }),
    };
    text.filter(|t| when::parse(t).is_some()).map_or(Value::Null, Value::from)
}
#[derive(Default)]
struct Node {
    name: String,
    own: Vec<(String, String)>,
    text: Option<String>,
    inner: Vec<Node>,
}
impl Node {
    fn value(&self) -> Value {
        let mut o: Map<String, Value> = self.own.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
        if let Some(t) = self.text.as_ref().or_else(|| self.inner.iter().find(|n| n.name == "value").and_then(|n| n.text.as_ref())) {
            o.insert("value".into(), json!(t));
        }
        for n in self.inner.iter().filter(|n| n.name != "value") {
            if let Some(l) = o.entry(n.name.clone()).or_insert_with(|| json!([])).as_array_mut() {
                l.push(n.value());
            }
        }
        Value::Object(o)
    }
    fn all(&self, name: &str) -> Value {
        json!(self.inner.iter().filter(|n| n.name == name).map(Node::value).collect::<Vec<_>>())
    }
    fn one(&self, name: &str) -> Option<&Node> {
        self.inner.iter().find(|n| n.name == name)
    }
    fn attr(&self, name: &str) -> Option<&str> {
        self.own.iter().find(|a| a.0 == name).map(|a| a.1.as_str())
    }
    fn flat(&self, name: &str) -> Value {
        let v = self.one(name).map(Node::value).unwrap_or_default();
        Value::Object(v.as_object().into_iter().flatten().filter_map(|(k, v)| Some((k.clone(), v[0].get("value")?.clone()))).collect())
    }
    fn channel(&self) -> Value {
        json!({"id":self.attr("id"),"displayName":self.all("display-name"),"icon":self.all("icon"),"url":self.all("url"),"lcn":self.all("lcn")})
    }
    fn program(&self) -> Value {
        let mut v = json!({"start":self.attr("start").map(time),"stop":self.attr("stop").map(time),"channel":self.attr("channel")});
        for (k, n) in [("title", "title"), ("subTitle", "sub-title"), ("desc", "desc"), ("category", "category"), ("date", ""), ("episodeNum", "episode-num"), ("previouslyShown", "previously-shown"), ("icon", "icon"), ("image", "image"), ("url", "url"), ("review", "review"), ("premiere", "premiere"), ("country", "country"), ("origLanguage", "orig-language"), ("language", "language"), ("length", "length"), ("lastChance", "last-chance"), ("keyword", "keyword"), ("rating", "rating"), ("starRating", "star-rating"), ("subtitles", "subtitles")] {
            v[k] = if n.is_empty() { self.one("date").and_then(|n| n.text.as_deref()).map_or(Value::Null, time) } else { self.all(n) };
        }
        v["video"] = self.flat("video");
        v["audio"] = self.flat("audio");
        v["credits"] = self.one("credits").map_or(json!({}), Node::value);
        v["new"] = json!(self.one("new").is_some());
        v
    }
}
/// Doubles each & while reading: texts stay as they stand in the guide.
struct Marks<R> {
    from: R,
    held: Vec<u8>,
    at: usize,
}
impl<R: Read> Read for Marks<R> {
    fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
        if self.at == self.held.len() {
            let mut b = [0; 16 << 10];
            let n = self.from.read(&mut b)?;
            self.held.clear();
            self.at = 0;
            for c in &b[..n] {
                self.held.push(*c);
                if *c == b'&' {
                    self.held.extend_from_slice(b"amp;");
                }
            }
        }
        let n = to.len().min(self.held.len() - self.at);
        to[..n].copy_from_slice(&self.held[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}
fn guide(from: impl Read) -> Result<Vec<u8>, String> {
    let mut x = Xml::new(Marks { from, held: vec![], at: 0 });
    let (mut channels, mut programs, mut about) = (vec![], vec![], Value::Null);
    let mut open: Vec<Node> = vec![];
    let mut tv = false;
    while let Some(t) = x.next()? {
        match t {
            Token::Open(name, own) => {
                if open.is_empty() && !tv && name == "tv" {
                    tv = true;
                    let a = Node { own, ..Default::default() };
                    about = json!({"date":a.attr("date").map(time),"sourceInfoName":a.attr("source-info-name"),"sourceInfoUrl":a.attr("source-info-url"),"sourceDataUrl":a.attr("source-data-url"),"generatorInfoName":a.attr("generator-info-name"),"generatorInfoUrl":a.attr("generator-info-url")});
                    continue;
                }
                if open.len() > 32 {
                    return Err("The guide is nested too deeply.".into());
                }
                open.push(Node { name, own, ..Default::default() });
            }
            Token::Text(t) => {
                if let Some(n) = open.last_mut().filter(|n| n.text.is_none() && !t.trim().is_empty()) {
                    n.text = Some(t.trim().into());
                }
            }
            Token::Close(_) => {
                let Some(n) = open.pop() else { continue };
                if let Some(up) = open.last_mut() {
                    up.inner.push(n);
                    continue;
                }
                let to: &mut Vec<u8> = match n.name.as_str() {
                    "channel" if tv => &mut channels,
                    "programme" if tv => &mut programs,
                    _ => continue,
                };
                if !to.is_empty() {
                    to.push(b',');
                }
                let mut v = if n.name == "channel" { n.channel() } else { n.program() };
                if let (Value::Null, Some(o)) = (v["id"].clone(), v.as_object_mut()) {
                    o.shift_remove("id");
                }
                to.extend(v.to_string().into_bytes());
            }
        }
    }
    let mut out = br#"{"channels":["#.to_vec();
    out.append(&mut channels);
    out.extend(br#"],"programs":["#);
    out.append(&mut programs);
    out.push(b']');
    for (k, v) in about.as_object().into_iter().flatten().filter(|(_, v)| !v.is_null()) {
        out.extend(format!(",{}:{v}", json!(k)).into_bytes());
    }
    out.push(b'}');
    Ok(out)
}
impl Host {
    fn target(&self, q: &Args) -> Result<Url, Res> {
        let id = arg(q, "targetId").ok_or_else(|| Res::json(400, &failure(400, "Missing targetId", None)))?;
        let (mut t, now) = (self.provider.targets.lock().unwrap_or_else(|e| e.into_inner()), when::now());
        match t.get_mut(id).filter(|t| now - t.1 < 1_800_000) {
            Some(u) => {
                u.1 = now;
                Ok(u.0.clone())
            }
            None => Err(Res::json(404, &failure(404, "Provider target not found", Some("PROVIDER_TARGET_NOT_FOUND")))),
        }
    }
    fn keep_target(&self, url: Url) -> String {
        let id = sha_hex(url.as_str());
        let (mut t, now) = (self.provider.targets.lock().unwrap_or_else(|e| e.into_inner()), when::now());
        t.retain(|_, v| now - v.1 < 1_800_000);
        if t.len() >= 1024 && !t.contains_key(&id) {
            if let Some(old) = t.iter().min_by_key(|e| e.1 .1).map(|e| e.0.clone()) {
                t.remove(&old);
            }
        }
        t.insert(id.clone(), (url, now));
        id
    }
    /// Blank lines keep a slow answer alive on its way through a tunnel.
    fn slow(self: &Arc<Self>, wait: bool, work: impl FnOnce(&Host) -> Res + Send + 'static) -> Res {
        if !wait {
            return work(self);
        }
        let (to, from) = mpsc::sync_channel(1);
        let me = self.clone();
        std::thread::spawn(move || drop(to.send(work(&me))));
        match from.recv_timeout(Duration::from_secs(10)) {
            Ok(r) => r,
            Err(mpsc::RecvTimeoutError::Disconnected) => Res::new(500),
            Err(_) => Res::flow(200, move |out| {
                use std::io::Write;
                loop {
                    out.write_all(b"\n")?;
                    out.flush()?;
                    match from.recv_timeout(Duration::from_secs(10)) {
                        Ok(r) => {
                            let t = String::from_utf8_lossy(&r.bytes()).replace('<', "\\u003c").replace('>', "\\u003e").replace('&', "\\u0026");
                            return out.write_all(t.as_bytes());
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(_) => return Ok(()),
                    }
                }
            })
            .with("Content-Type", "application/json; charset=utf-8")
            .with("Cache-Control", "no-store, no-transform")
            .with("X-Content-Type-Options", "nosniff")
            .with("X-IPTVCraft-JSON-Heartbeat", "1"),
        }
    }
    /// None when the path belongs to something else.
    pub fn provide(self: &Arc<Self>, r: &Req) -> Option<Res> {
        let q = r.args();
        let tunnel = self.mode == "cloudflare" && r.method == "GET";
        let sent = |size: usize| match body(r, size) {
            Ok(b) => b["url"].as_str().filter(|u| !u.is_empty()).map(String::from).ok_or_else(|| Res::json(400, &failure(400, "Missing url", None))),
            Err(e) => Err(e.into()),
        };
        let with = |f: fn(&Host, &Url, &Args) -> Res, wait: bool| match self.target(&q) {
            Ok(u) => {
                let q = q.clone();
                self.slow(wait, move |h| f(h, &u, &q))
            }
            Err(e) => e,
        };
        Some(match (r.method.as_str(), r.path.as_str()) {
            ("POST", "/provider-targets") => match sent(16 << 10) {
                Ok(u) => match net::checked(&u, local()) {
                    Ok(u) => Res::json(200, &json!({"targetId":self.keep_target(u)})),
                    Err(e) => {
                        let v = failed(&e);
                        Res::json(status(&v), &v)
                    }
                },
                Err(e) => e,
            },
            ("POST", "/connectivity-guard/reset") => match sent(4 << 10) {
                Ok(u) => {
                    let host = Url::parse(&u).ok().map(|u| u.origin()).filter(|o| o.is_tuple());
                    if let Some(h) = &host {
                        self.provider.portal.reset(&h.ascii_serialization());
                    }
                    Res::json(200, &json!({"reset":host.is_some()}))
                }
                Err(e) => e,
            },
            ("GET" | "HEAD", "/parse") => with(Host::playlist, tunnel && arg(&q, "keepAlive") == Some("1")).with("X-Content-Type-Options", "nosniff").with("Content-Security-Policy", "sandbox; default-src 'none'"),
            ("GET" | "HEAD", "/parse-xml") => with(Host::guide, false),
            ("GET" | "HEAD", "/xtream") => with(Host::xtream, tunnel),
            ("GET" | "HEAD", "/stalker") => with(Host::stalker, false),
            _ => return None,
        })
    }
    fn playlist(&self, url: &Url, q: &Args) -> Res {
        let agent = arg(q, "userAgent");
        let time = if arg(q, "background") == Some("1") { 30_000 } else { 120_000 };
        let bad = |e: Value| Res::json(status(&e), &e);
        let a = match get(url.to_string(), head(agent), time) {
            Ok(a) if a.status / 100 == 2 => a,
            Ok(a) => return bad(failure(a.status, &a.text, None)),
            Err(e) if too_large(&e) || e.code == net::UNSAFE => return bad(failed(&e)),
            Err(e) => return bad(failure(500, &format!("Error, something went wrong ({})", e.code), Some(e.code))),
        };
        let link = url.as_str();
        let name = link.rsplit('/').next().unwrap_or("").trim();
        let title = json!(if name.is_empty() { "Playlist without title" } else { name });
        let list = m3u::parse(&String::from_utf8_lossy(&a.body)).ok().and_then(|l| m3u::object(title, l, link, false).ok());
        let Some(mut v) = list else { return bad(failure(500, "Error, something went wrong", None)) };
        v["id"] = v["_id"].clone();
        if let Some(a) = agent {
            v["userAgent"] = json!(a);
        }
        Res::json(200, &v)
    }
    fn guide(&self, url: &Url, _: &Args) -> Res {
        let a = match get(url.to_string(), head(None), 30_000) {
            Ok(a) if a.status / 100 == 2 => a,
            Ok(a) => return Res::json(a.status as u16, &failure(a.status, &a.text, None)),
            Err(e) => {
                let v = failed(&e);
                return Res::json(status(&v), &v);
            }
        };
        // Some providers pack guides whose name does not say so.
        let most = limit() as u64;
        let r = if a.body.starts_with(&[0x1f, 0x8b]) { guide(flate2::read::MultiGzDecoder::new(&a.body[..]).take(most)) } else { guide(&a.body[..]) };
        r.map_or_else(|_| Res::json(502, &failure(502, "Bad Gateway", None)), raw)
    }
    fn xtream(&self, url: &Url, q: &Args) -> Res {
        let p = Value::Object(params(q, &["targetId", "connectionTest", "userAgent"]));
        let action = arg(q, "action").map(|a| json!(a));
        let testing = arg(q, "connectionTest") == Some("true");
        let test = |v: Value| Res::json(200, &json!({"connectionFailure":v}));
        let host = url.origin().ascii_serialization();
        if !self.provider.portal.admit(&host) {
            return Res::json(200, &failure(502, &portal::resting(&host).message, None));
        }
        let headers = head(arg(q, "userAgent"));
        let to = match portal::address(url.as_str(), &p) {
            Ok(u) => u,
            Err(e) => return Res::json(200, &failure(502, &e.message, None)),
        };
        let out = get(to.to_string(), headers.clone(), 30_000);
        self.provider.portal.settle(&host, &out);
        match out {
            Ok(a) if a.status / 100 == 2 => {
                let gaps = action.as_ref().is_some_and(|a| a == "get_vod_streams") && p["category_id"].is_null();
                let own = local();
                let b = portal::payload(a.body, gaps, &p, url.as_str(), &headers, &AtomicBool::new(false), own);
                let mut v = br#"{"#.to_vec();
                if let Some(a) = action {
                    v.extend(format!("\"action\":{a},").into_bytes());
                }
                v.extend(br#""payload":"#);
                v.extend(b);
                v.push(b'}');
                raw(v)
            }
            Ok(a) if testing => test(json!({"kind":"http","status":a.status,"canTryHttp":false})),
            Ok(a) => Res::json(200, &failure(a.status, &a.text, None)),
            Err(e) if testing => test(portal::unreachable(&e)),
            Err(e) => Res::json(200, &failed(&e)),
        }
    }
    fn stalker(&self, url: &Url, q: &Args) -> Res {
        let action = arg(q, "action");
        let (mac, token) = (arg(q, "macAddress"), arg(q, "token"));
        let mut p = params(q, &["targetId", "macAddress", "token", "serialNumber", "skipConnectionGuard"]);
        if let (Some("handshake"), Some(t)) = (action, token) {
            p.insert("token".into(), json!(t));
        }
        let (p, mut headers) = ask::identity(&json!({"macAddress":mac.unwrap_or(""),"token":token,"serialNumber":arg(q, "serialNumber"),"params":p}));
        if mac.is_none() {
            headers.retain(|h| h.0 != "Cookie");
        }
        let guarded = arg(q, "skipConnectionGuard") != Some("true");
        let host = url.origin().ascii_serialization();
        let portal = &self.provider.portal;
        if guarded && !portal.admit(&host) {
            return Res::json(200, &failure(502, &portal::resting(&host).message, None));
        }
        let out = get(ask::address(url, &p), headers, if action == Some("create_link") { 30_000 } else { 15_000 });
        if guarded || out.is_ok() {
            portal.settle(&host, &out);
        }
        match out {
            Ok(a) if a.status / 100 == 2 => {
                let text = String::from_utf8_lossy(&a.body);
                let text = text.trim_start_matches('\u{feff}');
                let mut v = json!({});
                if let Some(a) = action {
                    v["action"] = json!(a);
                }
                if serde_json::from_str::<&RawValue>(text).is_err() {
                    v["payload"] = ask::page(text, a.url.as_str()).unwrap_or_else(|| json!(text));
                    return Res::json(200, &v);
                }
                let mut o = v.to_string();
                o.pop();
                raw(format!("{o}{}\"payload\":{text}}}", if o.len() > 1 { "," } else { "" }).into_bytes())
            }
            Ok(a) => Res::json(200, &failure(a.status, &a.text, None)),
            Err(e) => Res::json(200, &failed(&e)),
        }
    }
}
/// Packed for a device that can unpack it.
pub fn packed(r: &Req, mut a: Res) -> Res {
    use std::io::Write;
    let fits = r.method == "GET" && !r.inside && r.header("range").is_none() && r.text("accept-encoding").contains("gzip") && a.header("content-encoding").is_none() && a.header("content-type").is_some_and(|t| t.contains("json"));
    if let (true, Body::Bytes(b)) = (fits, &a.body) {
        if b.len() >= 2048 {
            let mut z = flate2::write::GzEncoder::new(Vec::with_capacity(b.len() / 4), flate2::Compression::fast());
            if let Ok(b) = z.write_all(b).and_then(|_| z.finish()) {
                a.body = Body::Bytes(b);
                a.set("Content-Encoding", "gzip");
                a.set("Vary", "Accept-Encoding");
            }
        }
    }
    a
}
#[test]
fn guides() {
    use crate::desk::js_text;
    let g = guide(&br#"<?xml version="1.0"?><!DOCTYPE tv SYSTEM "x"><tv date="20240102" source-info-name="A &amp; B"><channel id="a"><display-name lang="de">Eins &amp; zwei</display-name><icon src="u"/></channel><programme start="20240102030405 +0100" stop="20240102040405 +0000" channel="a"><title>T</title><rating system="x"><value>PG</value></rating><credits><actor>P</actor></credits><video><present>yes</present></video><new/></programme></tv>"#[..]).unwrap();
    let v: Value = serde_json::from_slice(&g).unwrap();
    assert_eq!(v["channels"], json!([{"id":"a","displayName":[{"lang":"de","value":"Eins &amp; zwei"}],"icon":[{"src":"u"}],"url":[],"lcn":[]}]));
    let p = &v["programs"][0];
    assert_eq!((js_text(&p["start"]), js_text(&p["stop"])), ("2024-01-02T02:04:05.000Z".into(), "2024-01-02T04:04:05.000Z".into()));
    assert_eq!((&p["rating"], &p["credits"], &p["video"], &p["new"]), (&json!([{"system":"x","value":"PG"}]), &json!({"actor":[{"value":"P"}]}), &json!({"present":"yes"}), &json!(true)));
    assert_eq!((&v["date"], &v["sourceInfoName"]), (&json!("2024-01-02T00:00:00.000Z"), &json!("A &amp; B")));
}
