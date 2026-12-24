//! Requests to Stalker portals, tests of addresses and the settings of the page.
use super::Work;
use crate::{
    db::{Fail, R},
    desk::{js_text, truthy},
    net::{self, Ask},
    when,
};
use serde_json::{json, Map, Value};
use std::{
    sync::{atomic::AtomicBool, Mutex},
    time::{Duration, Instant},
};
use tauri::Url;

const MAG: &str = "Mozilla/5.0 (QtEmbedded; U; Linux; C) AppleWebKit/533.3 (KHTML, like Gecko) MAG250";
pub type Head = Vec<(String, String)>;
struct Context {
    stream: String,
    origin: String,
    headers: Head,
    at: Instant,
}
/// Headers that the streams of a portal need.
#[derive(Default)]
pub struct Contexts(Mutex<Vec<Context>>);
pub fn knows(c: &str) -> bool {
    matches!(c, "STALKER_REQUEST" | "M3U_SOURCE_PROBE" | "STREAM_PROBE_URL" | "XTREAM_PROBE_URL" | "SETTINGS_UPDATE" | "get-app-version" | "get-local-ip-addresses" | "performance:read-counters" | "IPTVCRAFT_DEBUG_TRACE_EVENT" | "quit" | "set-user-agent" | "acknowledge-playlist-open-request" | "craft:open" | "announce-playlist-open-listener" | "PLAYBACK:SET_KEEP_AWAKE" | "REMOTE_CONTROL_STATUS_UPDATE" | "REMOTE_CONTROL_CHANNEL_UP" | "REMOTE_CONTROL_CHANNEL_DOWN")
}
/// As encodeURIComponent, or with more characters left as they are.
pub fn escape(t: &str, keep: &str) -> String {
    let mut o = String::new();
    for b in t.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) && (keep.is_empty() || b != b'\'') || keep.as_bytes().contains(&b) {
            o.push(b as char);
        } else {
            o += &format!("%{b:02X}");
        }
    }
    o
}
fn serial(v: &Value) -> Option<String> {
    v.as_str().map(str::trim).filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case("BEDACD4569BAF")).map(String::from)
}
fn cookie(mac: &str, serial: Option<&str>) -> String {
    let mut c = format!("mac={mac}; stb_lang=en_US@rg=dezzzz; timezone=Europe/Berlin");
    if let Some(s) = serial {
        let hex: String = s.to_lowercase().chars().filter(|c| matches!(c, 'a'..='f' | '0'..='9')).collect();
        c += &format!("; __cfduid={:0<32}", format!("{hex}e030245495acd6ebfc1").chars().take(32).collect::<String>());
    }
    c
}
pub fn identity(p: &Value) -> (Map<String, Value>, Head) {
    let (sn, mut q) = (serial(&p["serialNumber"]), p["params"].as_object().cloned().unwrap_or_default());
    let profile = p["params"]["type"] == "stb" && p["params"]["action"] == "get_profile";
    let place = |q: &mut Map<String, Value>| match (&sn, profile) {
        (Some(s), true) => drop(q.insert("sn".into(), json!(s))),
        _ => drop(q.shift_remove("sn")),
    };
    place(&mut q);
    if let (true, Some(Ok(m))) = (profile, q.get("metrics").and_then(Value::as_str).map(serde_json::from_str::<Value>)) {
        let mut m = m.as_object().cloned().unwrap_or_default();
        place(&mut m);
        q.insert("metrics".into(), json!(Value::Object(m).to_string()));
    }
    let h = |k: &str, v: String| (k.to_string(), v);
    let mut head = vec![h("Cookie", cookie(&js_text(&p["macAddress"]), sn.as_deref())), h("User-Agent", MAG.into()), h("X-User-Agent", MAG.into()), h("Accept", "*/*".into()), h("Accept-Language", "en-US,en;q=0.9".into())];
    if let Some(s) = sn {
        head.push(h("SN", s));
    }
    if truthy(&p["token"]) {
        head.push(h("Authorization", format!("Bearer {}", js_text(&p["token"]))));
    }
    (q, head)
}
pub fn address(base: &Url, q: &Map<String, Value>) -> String {
    let mut l: Vec<String> = q.iter().map(|(k, v)| format!("{k}={}", escape(&js_text(v), if k == "cmd" { "-_.~!*()/:?@$,+=[]%" } else { "" }))).collect();
    if !q.get("JsHttpRequest").is_some_and(truthy) {
        l.push("JsHttpRequest=1-xml".into());
    }
    format!("{}{}?{}", base.origin().ascii_serialization(), base.path(), l.join("&"))
}
/// The page of a portal in place of its data.
pub fn page(body: &str, url: &str) -> Option<Value> {
    let mut t = body.trim_start();
    while let Some(r) = t.strip_prefix("<!--") {
        t = r.split_once("-->")?.1.trim_start();
    }
    let low: String = t.chars().take(40).collect::<String>().to_lowercase();
    let html = low.strip_prefix("<!doctype").is_some_and(|r| r.starts_with(char::is_whitespace) && r.trim_start().starts_with("html"))
        || ["html", "head", "body", "title", "meta", "script"].iter().any(|n| low.strip_prefix('<').and_then(|r| r.strip_prefix(n)).is_some_and(|r| r.starts_with(|c: char| c.is_whitespace() || c == '/' || c == '>')));
    let u = Url::parse(url).ok()?;
    let p = u.path().to_lowercase();
    let end = ["/c", "/c/", "/c/index.htm", "/c/index.html"].iter().any(|e| p.ends_with(e));
    (html && end).then(|| json!({"stalkerPortalPage":format!("{}{}", u.origin().ascii_serialization(), u.path())}))
}
fn refused(t: &str) -> Option<&'static str> {
    let t = t.trim();
    if t.is_empty() || t.len() > 64 {
        return None;
    }
    let low = t.to_lowercase();
    let words: Vec<&str> = low.split_whitespace().collect();
    let bare = |w: &str| w.trim_end_matches(['.', '!']).to_string();
    match words[..] {
        ["authorization", f] | ["authorization", f, _] if bare(f) == "failed" && words.get(2).map_or(true, |n| n.bytes().all(|b| b.is_ascii_digit())) => Some("Authorization failed."),
        ["access", d] if bare(d) == "denied" => Some("Access denied."),
        ["unauthorized", r] if bare(r) == "request" => Some("Unauthorized request."),
        _ => None,
    }
}
/// The address behind a player command such as `ffmpeg http://…`.
fn unwrapped(t: &str) -> &str {
    let t = t.trim();
    t.split_once(' ').map_or(t, |(_, u)| u.trim())
}
fn short(u: &str) -> String {
    Url::parse(u).map_or_else(|_| u.split('?').next().unwrap_or("").into(), |u| format!("{}{}", u.origin().ascii_serialization(), u.path()))
}
fn origin(u: &str) -> String {
    Url::parse(u).map(|u| u.origin().ascii_serialization()).unwrap_or_default()
}
impl Work {
    /// Remembers what the stream of a portal must be asked with.
    fn remember_stream(&self, cmd: &str, p: &Value) {
        let url = unwrapped(cmd);
        if url.is_empty() || !truthy(&p["macAddress"]) {
            return;
        }
        let (portal, stream) = (Url::parse(p["url"].as_str().unwrap_or("")).ok(), Url::parse(url).ok());
        let host = |u: &Url| u.host_str().unwrap_or("").trim_end_matches('.').to_lowercase();
        // Never send the login of a portal to another server, nor without encryption when the portal has it.
        let safe = matches!((&portal, &stream), (Some(a), Some(b)) if matches!(b.scheme(), "http" | "https") && host(a) == host(b) && !(a.scheme() == "https" && b.scheme() == "http"));
        let h = |k: &str, v: String| (k.to_string(), v);
        let headers = if stream.is_some() && portal.is_some() && !safe {
            vec![h("User-Agent", "KSPlayer".into()), h("Accept", "*/*".into()), h("Icy-MetaData", "1".into()), h("Connection", "keep-alive".into())]
        } else {
            let sn = serial(&p["serialNumber"]);
            let mut l = vec![h("Cookie", cookie(&js_text(&p["macAddress"]), sn.as_deref())), h("User-Agent", MAG.into()), h("X-User-Agent", MAG.into())];
            if let Some(o) = portal.map(|u| u.origin().ascii_serialization()) {
                l.extend([h("Origin", o.clone()), h("Referer", o)]);
            }
            if let Some(s) = sn {
                l.push(h("SN", s));
            }
            if truthy(&p["token"]) {
                l.push(h("Authorization", format!("Bearer {}", js_text(&p["token"]))));
            }
            l
        };
        if let Ok(mut l) = self.stalker.0.lock() {
            let c = Context { stream: short(url), origin: origin(url), headers, at: Instant::now() };
            l.retain(|x| x.stream != c.stream && x.at.elapsed() < Duration::from_secs(900));
            l.push(c);
        }
    }
    pub fn portal_headers(&self, url: &str) -> Map<String, Value> {
        let url = unwrapped(url);
        let (s, o) = (short(url), origin(url));
        let Ok(l) = self.stalker.0.lock() else { return Map::new() };
        let live = || l.iter().rev().filter(|c| c.at.elapsed() < Duration::from_secs(900));
        let hit = live().find(|c| c.stream == s).or_else(|| live().find(|c| !o.is_empty() && c.origin == o));
        hit.map(|c| c.headers.iter().map(|(k, v)| (k.clone(), json!(v))).collect()).unwrap_or_default()
    }
    fn portal_request(&self, p: &Value) -> R<Value> {
        let base = net::checked(p["url"].as_str().unwrap_or(""), true).map_err(|e| Fail { name: "UnsafeUrlError", message: e.message })?;
        let (q, headers) = identity(p);
        let link = p["params"]["action"] == "create_link";
        let url = address(&base, &q);
        let probe = truthy(&p["probe"]);
        let mut timeout = if link { 30_000 } else { 15_000 };
        if let Some(t) = p["probe"]["deadlineAt"].as_i64() {
            timeout = timeout.min((t - when::now()).clamp(0, 15_000) as u64);
        }
        let host = base.origin().ascii_serialization();
        let counts = !truthy(&p["skipConnectionGuard"]);
        if counts && !self.portal.admit(&host) && self.desk.setting("PORTAL_CONNECTIVITY_GUARD") != false {
            return Err(crate::portal::resting(&host));
        }
        let key = probe.then(|| format!("probe:{}", js_text(&p["probe"]["requestId"])));
        let mut out = tauri::async_runtime::block_on(self.portal.fetch(key, String::new(), url, headers, timeout));
        if probe && out.as_ref().is_err_and(|e| e.code == "ECONNABORTED") {
            out = Err(net::cancelled());
        }
        if counts || out.as_ref().map_or_else(|e| e.connected, |_| true) {
            self.portal.settle(&host, &out);
        }
        let http = |status: u32, text: &str| {
            if matches!(status, 401 | 403) {
                let mut f = json!({"kind":"http","status":status});
                if !text.is_empty() {
                    f["statusText"] = json!(text);
                }
                return Ok(json!({"portalRequestFailure":f}));
            }
            Err(format!("HTTP Error {status}: {text}").into())
        };
        let r = match out {
            Ok(r) if r.status >= 400 => return http(r.status, &r.text),
            Ok(r) => r,
            Err(e) if e.code == net::CANCELLED => return Ok(json!({"portalRequestFailure":{"kind":"cancelled"}})),
            Err(e) if e.code == net::UNSAFE => return Err(Fail { name: "UnsafeUrlError", message: e.message }),
            Err(e) => return Err(e.message.into()),
        };
        let text = String::from_utf8_lossy(&r.body);
        let text = text.trim_start_matches('\u{feff}');
        let mut v = serde_json::from_str(text).unwrap_or_else(|_| json!(text));
        if let (true, Some(c)) = (link, v["js"]["cmd"].as_str()) {
            self.remember_stream(c, p);
        }
        if let Some(t) = v.as_str() {
            if let Some(b) = refused(t) {
                return Ok(json!({"stalkerAuthFailure":b}));
            }
            return Ok(page(t, r.url.as_str()).unwrap_or(v));
        }
        if let Some(o) = v.as_object_mut() {
            o.shift_remove("stalkerPortalPage");
        }
        Ok(v)
    }
    /// Whether an address still gives a playlist.
    fn probe_playlist(&self, p: &Value) -> Value {
        const LIMIT: usize = 65_536;
        let bad = |why: &str| json!({"state":"unavailable","reason":why,"confirmedInactive":false});
        let deadline = p["probe"]["deadlineAt"].as_i64().unwrap_or(0).min(when::now() + 15_000);
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let (p, inner) = (p.clone(), stop.clone());
        let work = move || {
            let stop = inner;
            for ranged in [true, false] {
                let mut headers = vec![];
                if let Some(a) = p["userAgent"].as_str().map(str::trim).filter(|a| !a.is_empty()) {
                    headers.push(("User-Agent".to_string(), a.to_string()));
                }
                if ranged {
                    headers.push(("Range".to_string(), format!("bytes=0-{}", LIMIT - 1)));
                }
                let trust: Vec<String> = p["trustedInsecureTlsHosts"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
                let mut s = match net::begin(&Ask { url: js_text(&p["url"]), headers, timeout: (deadline - when::now()).max(1) as u64, trust, ..Default::default() }) {
                    Ok(s) => s,
                    Err(e) => return bad(if e.code == "ECONNABORTED" { "timeout" } else { "network" }),
                };
                if ranged && matches!(s.status, 400 | 405 | 416) {
                    continue;
                }
                if s.status >= 400 {
                    let auth = matches!(s.status, 401 | 403);
                    return json!({"state":if auth { "inactive" } else { "unavailable" },"reason":if auth { "auth" } else { "http" },"confirmedInactive":false,"httpStatus":s.status});
                }
                let (mut body, mut b) = (vec![], vec![0; 16_384]);
                loop {
                    if stop.load(std::sync::atomic::Ordering::SeqCst) {
                        return bad("cancelled");
                    }
                    let n = match s.next(&mut b) {
                        Ok(0) => return bad("invalid"),
                        Ok(n) => n,
                        Err(e) => return bad(if e.code == "ECONNABORTED" { "timeout" } else { "network" }),
                    };
                    body.extend(&b[..n.min(LIMIT - body.len())]);
                    if playlist(&String::from_utf8_lossy(&body)) {
                        return json!({"state":"active","reason":"available","confirmedInactive":false});
                    }
                    if body.len() >= LIMIT {
                        return bad("unknown");
                    }
                }
            }
            bad("http")
        };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(work()));
        let end = when::now();
        let out = rx.recv_timeout(Duration::from_millis((deadline - end).max(1) as u64));
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        out.unwrap_or_else(|_| bad("timeout"))
    }
    /// Status of a stream address.
    pub fn probe_stream(p: &Value, trusted: bool) -> Value {
        let method = if p["method"] == "GET" { "GET" } else { "HEAD" };
        let own = |k: &str| p[k].as_str().map(str::trim).filter(|t| !t.is_empty()).map(String::from);
        let mut headers = vec![("User-Agent".to_string(), own("userAgent").unwrap_or_else(|| super::load::AGENT.into()))];
        headers.extend(own("referer").map(|v| ("Referer".to_string(), v)));
        headers.extend(own("origin").map(|v| ("Origin".to_string(), v)));
        if method == "GET" {
            headers.push(("Range".into(), "bytes=0-4095".into()));
        }
        let (url, began) = (js_text(&p["url"]), Instant::now());
        match net::begin(&Ask { url: url.clone(), headers, method, timeout: 10_000, local: trusted, ..Default::default() }) {
            Ok(s) => json!({"status":s.status,"url":s.url.as_str(),"latencyMs":began.elapsed().as_millis() as u64}),
            Err(e) if e.code == net::UNSAFE => json!({"status":0,"url":url,"error":e.message}),
            Err(_) => json!({"status":0,"url":url}),
        }
    }
    fn settings(&self, a: &Value) -> R<Value> {
        let has = |k: &str| a.get(k).filter(|v| v["\u{1}craft"] != "u");
        let mut set: Vec<(&str, Value)> = vec![];
        for (k, to) in [("mpvPlayerArguments", "MPV_PLAYER_ARGUMENTS"), ("vlcPlayerArguments", "VLC_PLAYER_ARGUMENTS")] {
            if let Some(v) = has(k) {
                set.push((to, json!(lines(v))));
            }
        }
        for (k, to) in [("mpvReuseInstance", "MPV_REUSE_INSTANCE"), ("vlcReuseInstance", "VLC_REUSE_INSTANCE")] {
            if let Some(v) = has(k) {
                set.push((to, v.clone()));
            }
        }
        if let Some(v) = has("portalConnectivityGuard") {
            set.push(("PORTAL_CONNECTIVITY_GUARD", json!(*v != false)));
        }
        if let Some(v) = has("parentalLockEnabled") {
            let (on, was) = (*v == true, self.desk.setting("PARENTAL_LOCK_ENABLED") == true);
            set.push(("PARENTAL_LOCK_ENABLED", json!(on)));
            if was && !on {
                let _ = self.desk.answer("PARENTAL_LOCK:SET_STATE", vec![json!(false)]);
            }
        }
        if let Some(v) = has("embeddedMpvFrameCopy") {
            set.push(("EMBEDDED_MPV_FRAME_COPY", json!(truthy(v))));
        }
        if let Some(v) = has("embeddedMpvExtraOptions") {
            let l: Vec<String> = lines(v).lines().map(|l| match l.split_once('=') {
                Some((k, x)) if !x.trim().is_empty() && {
                    let k = k.trim().strip_prefix("--").unwrap_or(k.trim());
                    k.starts_with(|c: char| c.is_ascii_alphanumeric()) && k.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
                } => format!("{}={}", k.trim().strip_prefix("--").unwrap_or(k.trim()), x.trim()),
                _ => l.into(),
            }).collect();
            set.push(("EMBEDDED_MPV_EXTRA_OPTIONS", json!(l.join("\n"))));
        }
        if let Some(v) = has("embeddedMpvAutoReconnect") {
            set.push(("EMBEDDED_MPV_AUTO_RECONNECT", json!(*v != false)));
        }
        if let Some(v) = has("startupWindowMode") {
            set.push(("STARTUP_WINDOW_MODE", if ["maximized", "fullscreen"].iter().any(|m| v == m) { v.clone() } else { json!("normal") }));
        }
        for k in ["remoteControl", "remoteControlPort"] {
            if let Some(v) = has(k) {
                set.push((k, v.clone()));
            }
        }
        let remote = set.iter().any(|s| s.0.starts_with("remoteControl"));
        self.desk.keep_all(set);
        if remote {
            let _ = self.phone_apply();
        }
        super::undefined()
    }
    pub fn request(&self, channel: &str, a: &[Value]) -> R<Value> {
        Ok(match channel {
            "STALKER_REQUEST" => return self.portal_request(&a[0]),
            "M3U_SOURCE_PROBE" => self.probe_playlist(&a[0]),
            "STREAM_PROBE_URL" | "XTREAM_PROBE_URL" => Work::probe_stream(&a[0], true),
            "SETTINGS_UPDATE" => return self.settings(&a[0]),
            "get-app-version" => json!(env!("CARGO_PKG_VERSION")),
            "get-local-ip-addresses" => json!(addresses()),
            "set-user-agent" => json!(true),
            "REMOTE_CONTROL_STATUS_UPDATE" => {
                self.phone_status(&a[0]);
                return super::undefined();
            }
            "REMOTE_CONTROL_CHANNEL_UP" | "REMOTE_CONTROL_CHANNEL_DOWN" => {
                self.channel_step(if channel.ends_with("UP") { "up" } else { "down" });
                return super::undefined();
            }
            // A playlist from Explorer, the tray or a second start.
            "craft:open" => {
                for p in a.iter().filter_map(Value::as_str).filter(|p| [".m3u", ".m3u8"].iter().any(|e| p.to_lowercase().ends_with(e))) {
                    let id = format!("playlist-open-{}", crate::serve::crypt::uuid());
                    self.desk.event("OPEN_FILE", json!({"fileName":p.rsplit(['\\', '/']).next(),"filePath":p,"requestId":id}));
                }
                return super::undefined();
            }
            "performance:read-counters" => Value::Null,
            "PLAYBACK:SET_KEEP_AWAKE" => {
                self.wake(a[0] == true);
                return super::undefined();
            }
            _ => return super::undefined(),
        })
    }
}
//// Addresses of this computer in its networks.
pub fn addresses() -> Vec<String> {
    use std::net::ToSocketAddrs;
    let l = (std::env::var("COMPUTERNAME").unwrap_or_default(), 0u16).to_socket_addrs();
    l.into_iter().flatten().filter(|a| a.is_ipv4() && !a.ip().is_loopback()).map(|a| a.ip().to_string()).collect()
}
/// One argument per line, without empty ones.
fn lines(v: &Value) -> String {
    let l: Vec<String> = match v {
        Value::Array(l) => l.iter().map(js_text).collect(),
        Value::String(t) => t.lines().map(String::from).collect(),
        _ => vec![],
    };
    l.iter().map(|t| t.trim()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n")
}
fn playlist(t: &str) -> bool {
    use std::sync::OnceLock;
    static ENTRY: OnceLock<regex::Regex> = OnceLock::new();
    let t = t.trim_start_matches('\u{feff}').trim_start();
    t.strip_prefix("#EXTM3U").is_some_and(|r| r.is_empty() || r.starts_with(char::is_whitespace)) || ENTRY.get_or_init(|| regex::Regex::new(r"^#EXTINF:[^\r\n]*\r?\n(?:#[^\r\n]*\r?\n)*[^#\s<][^\r\n]*").unwrap()).is_match(t)
}
#[test]
fn portals() {
    let p = json!({"macAddress":"00:1A","serialNumber":"AB12","params":{"type":"stb","action":"get_profile","metrics":"{\"a\":1}"},"token":"T"});
    let (q, h) = identity(&p);
    assert_eq!(q["sn"], "AB12");
    assert_eq!(q["metrics"], "{\"a\":1,\"sn\":\"AB12\"}");
    assert!(h[0].1.ends_with("__cfduid=ab12e030245495acd6ebfc1000000000"));
    let u = Url::parse("http://h:8080/c/portal.php?x").unwrap();
    let q = json!({"type":"itv","cmd":"ffmpeg http://a/b?c=1&d='"});
    assert_eq!(address(&u, q.as_object().unwrap()), "http://h:8080/c/portal.php?type=itv&cmd=ffmpeg%20http://a/b?c=1%26d=%27&JsHttpRequest=1-xml");
    assert_eq!(refused(" authorization failed. 12 "), Some("Authorization failed."));
    assert_eq!(refused("Access allowed"), None);
    assert!(page("<!-- x --><!DOCTYPE html>", "http://h/c/").is_some() && page("<html>", "http://h/x").is_none());
    assert!(playlist("\u{feff}#EXTM3U\n") && playlist("#EXTINF:-1,A\nhttp://x") && !playlist("<html>"));
}
