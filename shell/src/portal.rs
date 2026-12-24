//! Requests to Xtream providers and the guard for hosts that do not answer.
use crate::{
    db::{Fail, R},
    desk::{js_text, truthy, Desk},
    net::{self, Answer, Ask, Failure},
    when,
};
use serde_json::{json, value::RawValue, Value};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::SeqCst},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{async_runtime::Sender, Url};
/// How the pinned request code introduces itself.
pub const AGENT: &str = "axios/1.21.0";

pub type Reply = Result<Answer, Failure>;
struct Running {
    session: String,
    stop: Arc<AtomicBool>,
    to: Sender<Reply>,
}
#[derive(Default)]
struct Host {
    failures: u32,
    failed: Option<Instant>,
    until: Option<Instant>,
    trying: bool,
}
#[derive(Default)]
pub struct Portal {
    next: AtomicU64,
    running: Mutex<HashMap<String, Running>>,
    hosts: Mutex<HashMap<String, Host>>,
}
pub fn knows(channel: &str) -> bool {
    matches!(channel, "XTREAM_REQUEST" | "XTREAM_CANCEL_SESSION" | "CONNECTIVITY_GUARD_RESET" | "SOURCE_HEALTH_CANCEL") && !net::proxied()
}
fn origin(url: &str) -> Option<String> {
    let o = Url::parse(url).ok()?.origin();
    o.is_tuple().then(|| o.ascii_serialization())
}
pub fn resting(host: &str) -> Fail {
    Fail { name: "HostConnectivityGuardError", message: format!("Portal {host} is not responding; skipped after repeated connection failures") }
}
impl Portal {
    /// One request that can be cancelled by its key.
    pub async fn fetch(&self, key: Option<String>, session: String, url: String, headers: Vec<(String, String)>, timeout: u64) -> Reply {
        let key = key.unwrap_or_else(|| format!("own-{}", self.next.fetch_add(1, SeqCst)));
        let (to, mut from) = tauri::async_runtime::channel(2);
        let stop = Arc::new(AtomicBool::new(false));
        if let Ok(mut r) = self.running.lock() {
            r.insert(key.clone(), Running { session, stop: stop.clone(), to: to.clone() });
        }
        tauri::async_runtime::spawn_blocking(move || {
            let _ = to.blocking_send(net::ask(&Ask { url, headers, timeout, ..Default::default() }, &stop));
        });
        let out = from.recv().await.unwrap_or_else(|| Err(net::cancelled()));
        if let Ok(mut r) = self.running.lock() {
            r.remove(&key);
        }
        out
    }
    /// False while the host is left alone. Two failed connections in a row do that for 30 seconds.
    pub fn admit(&self, host: &str) -> bool {
        let mut h = self.hosts.lock().unwrap_or_else(|e| e.into_inner());
        if h.len() > 256 {
            h.retain(|_, s| s.trying || s.until.is_some_and(|t| t > Instant::now()));
        }
        let s = h.entry(host.into()).or_default();
        match s.until {
            Some(t) if t > Instant::now() || s.trying => false,
            Some(_) => {
                s.trying = true;
                true
            }
            None => true,
        }
    }
    pub fn reset(&self, host: &str) {
        self.hosts.lock().unwrap_or_else(|e| e.into_inner()).remove(host);
    }
    pub fn settle(&self, host: &str, out: &Reply) {
        let mut h = self.hosts.lock().unwrap_or_else(|e| e.into_inner());
        let s = h.entry(host.into()).or_default();
        let host_level = |e: &Failure| matches!(e.code, "ECONNABORTED" | "ECONNREFUSED" | "ENOTFOUND");
        match out {
            Err(e) if host_level(e) && !e.connected && !e.moved => {
                let now = Instant::now();
                if s.failed.is_some_and(|t| now - t > Duration::from_secs(120)) {
                    s.failures = 0;
                }
                s.failures += 1;
                s.failed = Some(now);
                if s.trying || s.failures >= 2 {
                    s.until = Some(now + Duration::from_secs(30));
                }
                s.trying = false;
            }
            Err(e) if !host_level(e) || e.connected => {
                s.trying = false;
                if e.connected {
                    s.failures = 0;
                }
            }
            _ => *s = Host::default(),
        }
    }
    fn cancel(&self, which: impl Fn(&str, &Running) -> bool) -> usize {
        let r = self.running.lock().unwrap_or_else(|e| e.into_inner());
        let hit: Vec<&Running> = r.iter().filter(|(k, v)| which(k, v)).map(|(_, v)| v).collect();
        for v in &hit {
            v.stop.store(true, SeqCst);
            let _ = v.to.try_send(Err(net::cancelled()));
        }
        hit.len()
    }
    pub async fn answer(&self, desk: &Desk, channel: &str, a: Value) -> R<Vec<u8>> {
        let done = match channel {
            "XTREAM_CANCEL_SESSION" => {
                let id = a.as_str().unwrap_or("");
                let n = if id.is_empty() { 0 } else { self.cancel(|_, r| r.session == id) };
                json!({"success":n > 0,"cancelled":n})
            }
            "SOURCE_HEALTH_CANCEL" => {
                let id = format!("probe:{}", js_text(&a));
                self.cancel(|k, _| k == id);
                json!({"\u{1}craft":"u"})
            }
            "CONNECTIVITY_GUARD_RESET" => {
                let host = a["url"].as_str().and_then(origin);
                if let Some(h) = &host {
                    self.reset(h);
                }
                json!({"success":host.is_some()})
            }
            _ => return self.request(desk, a).await,
        };
        Ok(done.to_string().into_bytes())
    }
    async fn request(&self, desk: &Desk, a: Value) -> R<Vec<u8>> {
        let params = a["params"].clone();
        let action = params["action"].clone();
        let probe = truthy(&a["probe"]);
        let url = address(a["url"].as_str().unwrap_or(""), &params);
        let failure = |v: Value| Ok(json!({"portalRequestFailure":v}).to_string().into_bytes());
        let test = |kind: &str, status: Option<u32>, http: bool| {
            let mut f = json!({"kind":kind});
            if let Some(s) = status {
                f["status"] = json!(s);
            }
            f["canTryHttp"] = json!(http);
            Ok(json!({"payload":null,"action":action,"connectionFailure":f}).to_string().into_bytes())
        };
        let testing = truthy(&a["connectionTest"]);
        let url = match url {
            Ok(u) => u,
            Err(e) if testing => return test(if e.name == "TypeError" { "connection" } else { "unknown" }, None, false),
            Err(e) => return Err(e),
        };
        let host = url.origin().ascii_serialization();
        if !self.admit(&host) {
            if testing {
                return test("unknown", None, false);
            }
            if desk.setting("PORTAL_CONNECTIVITY_GUARD") != false {
                return Err(resting(&host));
            }
        }
        let key = if probe {
            format!("probe:{}", js_text(&a["probe"]["requestId"]))
        } else {
            a["requestId"].as_str().map(String::from).unwrap_or_else(|| format!("own-{}", self.next.fetch_add(1, SeqCst)))
        };
        let timeout = match a["probe"]["deadlineAt"].as_i64() {
            Some(t) => (t - when::now()).clamp(0, 15_000) as u64,
            None => 30_000,
        };
        let agent = a["userAgent"].as_str().map(str::trim).filter(|t| !t.is_empty()).unwrap_or("VLC/3.0.18 LibVLC/3.0.18").to_string();
        let headers = vec![("User-Agent".to_string(), agent), ("Accept".to_string(), "application/json".to_string())];
        let (to, mut from) = tauri::async_runtime::channel(2);
        let stop = Arc::new(AtomicBool::new(false));
        if let Ok(mut r) = self.running.lock() {
            r.insert(key.clone(), Running { session: js_text(&a["sessionId"]), stop: stop.clone(), to: to.clone() });
        }
        let (u, h, s) = (url.to_string(), headers.clone(), stop.clone());
        tauri::async_runtime::spawn_blocking(move || {
            let _ = to.blocking_send(net::ask(&Ask { url: u, headers: h, timeout, ..Default::default() }, &s));
        });
        let mut out = from.recv().await.unwrap_or_else(|| Err(net::cancelled()));
        // The deadline of a probe counts as cancelled, not as a host without an answer.
        if probe && out.as_ref().is_err_and(|e| e.code == "ECONNABORTED") {
            out = Err(net::cancelled());
        }
        self.settle(&host, &out);
        let out = match out {
            Ok(r) if r.status < 400 => {
                let gaps = params["action"] == "get_vod_streams" && matches!(&params["category_id"], Value::Null) || params["category_id"] == "";
                let (p, base) = (params.clone(), a["url"].as_str().unwrap_or("").to_string());
                let body = tauri::async_runtime::spawn_blocking(move || payload(r.body, gaps && p["action"] == "get_vod_streams", &p, &base, &headers, &stop, true)).await;
                let mut v = br#"{"payload":"#.to_vec();
                v.extend(body.map_err(|_| "The request failed")?);
                if !action.is_null() {
                    v.extend(format!(",\"action\":{action}").bytes());
                }
                v.push(b'}');
                Ok(v)
            }
            Ok(r) if testing => test("http", Some(r.status), false),
            Ok(r) if matches!(r.status, 401 | 403) => failure(if r.text.is_empty() { json!({"kind":"http","status":r.status}) } else { json!({"kind":"http","status":r.status,"statusText":r.text}) }),
            Ok(r) if matches!(action.as_str(), Some("get_simple_date_table" | "get_simple_data_table")) => {
                let mut f = json!({"kind":"http","status":r.status});
                if r.status < 500 {
                    f["statusText"] = json!(r.text);
                }
                failure(f)
            }
            Ok(r) if probe => Err(format!("HTTP Error {}", r.status).into()),
            Ok(r) if r.status < 500 => Err(format!("HTTP Error: {}", r.text).into()),
            Ok(r) => {
                let said = serde_json::from_slice::<Value>(&r.body).ok().map(|v| v["message"].clone()).filter(truthy);
                Err(said.map(|v| js_text(&v)).unwrap_or_else(|| format!("Request failed with status code {}", r.status)).into())
            }
            Err(e) if testing => Ok(json!({"payload":null,"action":action,"connectionFailure":unreachable(&e)}).to_string().into_bytes()),
            Err(e) if probe && e.code == net::CUT => Err("HTTP Error 200".into()),
            Err(e) if e.code == net::CANCELLED => failure(json!({"kind":"cancelled"})),
            Err(e) if e.code == net::UNSAFE => Err(Fail { name: "UnsafeUrlError", message: e.message }),
            Err(e) => Err(e.message.into()),
        };
        if let Ok(mut r) = self.running.lock() {
            r.remove(&key);
        }
        out
    }
}
/// Why a provider could not be asked, for the test of a new source.
pub fn unreachable(e: &Failure) -> Value {
    let c = e.code;
    match c {
        net::CUT => json!({"kind":"http","status":200,"canTryHttp":false}),
        net::UNSAFE => json!({"kind":"connection","canTryHttp":false}),
        _ => json!({"kind":if c.contains("SSL") || c.contains("TLS") { "tls" } else { "connection" },"canTryHttp":matches!(c, "ECONNREFUSED" | "ERR_SSL_WRONG_VERSION_NUMBER") && !e.moved}),
    }
}
/// Address of the provider's program interface.
pub fn address(raw: &str, params: &Value) -> R<Url> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("Xtream URL is required".into());
    }
    let mut url = Url::parse(raw).map_err(|_| Fail { name: "TypeError", message: "Invalid URL".into() })?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Only http and https Xtream URLs are supported".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("URL credentials are not supported".into());
    }
    let path = url.path().trim_end_matches('/').to_string();
    let low = path.to_ascii_lowercase();
    let end = ["/get.php", "/player_api.php", "/panel_api.php"].iter().find(|e| low.ends_with(*e)).map_or(0, |e| e.len());
    url.set_path(&format!("{}/player_api.php", &path[..path.len() - end]));
    url.set_query(None);
    url.set_fragment(None);
    let mut q = url.query_pairs_mut();
    for (k, v) in params.as_object().into_iter().flatten() {
        let v = js_text(v);
        q.append_pair(k, if matches!(k.as_str(), "username" | "password") { v.trim() } else { &v });
    }
    drop(q);
    Ok(url)
}
fn plain(mut b: Vec<u8>) -> Vec<u8> {
    if b.starts_with(b"\xEF\xBB\xBF") {
        b.drain(..3);
    }
    match String::from_utf8(b) {
        Ok(t) => t.into_bytes(),
        Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned().into_bytes(),
    }
}
/// The answer as JSON. Anything else becomes a text, as in the original code.
pub fn payload(body: Vec<u8>, gaps: bool, params: &Value, base: &str, headers: &[(String, String)], stop: &AtomicBool, local: bool) -> Vec<u8> {
    let body = plain(body);
    if serde_json::from_slice::<&RawValue>(&body).is_err() {
        return json!(String::from_utf8_lossy(&body)).to_string().into_bytes();
    }
    if gaps {
        if let Some(l) = posters(&body, params, base, headers, stop, local) {
            return l;
        }
    }
    body
}
fn none(v: &Value) -> bool {
    v.is_null() || v == ""
}
/// Some providers leave posters and ratings out of the full movie list and send them only with the lists of the categories.
fn posters(body: &[u8], params: &Value, base: &str, headers: &[(String, String)], stop: &AtomicBool, local: bool) -> Option<Vec<u8>> {
    #[derive(serde::Deserialize)]
    struct Brief {
        #[serde(default)]
        stream_icon: Value,
        #[serde(default)]
        category_id: Value,
    }
    // Most lists are complete, so look before reading everything.
    let brief: Vec<Brief> = serde_json::from_slice(body).ok()?;
    let mut missing: HashMap<String, usize> = HashMap::new();
    for x in brief.iter().filter(|x| none(&x.stream_icon) && !none(&x.category_id)) {
        *missing.entry(js_text(&x.category_id)).or_default() += 1;
    }
    if missing.values().sum::<usize>() < 10 {
        return None;
    }
    drop(brief);
    let list: Mutex<Vec<Value>> = Mutex::new(crate::desk::parse(body).ok()?.as_array_mut().map(std::mem::take)?);
    let at: HashMap<String, usize> = list.lock().ok()?.iter().enumerate().filter(|(_, x)| none(&x["stream_icon"]) || none(&x["rating"])).map(|(i, x)| (js_text(&x["stream_id"]), i)).collect();
    // Largest gaps first. A provider without these posters is asked a few times only.
    let mut queue: Vec<(String, usize)> = missing.into_iter().collect();
    queue.sort_by_key(|q| std::cmp::Reverse(q.1));
    let (next, found, failed, end) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0), Instant::now() + Duration::from_secs(30));
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| loop {
                let n = next.fetch_add(1, SeqCst);
                if n >= queue.len() || Instant::now() > end || failed.load(SeqCst) > 2 || stop.load(SeqCst) || n >= 8 && found.load(SeqCst) == 0 {
                    return;
                }
                let mut p = params.clone();
                p["category_id"] = json!(queue[n].0);
                let part = address(base, &p).ok().and_then(|u| net::ask(&Ask { url: u.into(), headers: headers.to_vec(), timeout: 15_000, local, local_redirect: local, ..Default::default() }, stop).ok()).filter(|r| r.status < 300);
                let Some(part) = part.and_then(|r| crate::desk::parse(&plain(r.body)).ok()) else {
                    failed.fetch_add(1, SeqCst);
                    continue;
                };
                let Ok(mut l) = list.lock() else { return };
                for y in part.as_array().into_iter().flatten() {
                    let Some(x) = at.get(&js_text(&y["stream_id"])).map(|i| &mut l[*i]) else { continue };
                    if none(&x["stream_icon"]) && !none(&y["stream_icon"]) {
                        x["stream_icon"] = y["stream_icon"].clone();
                        found.fetch_add(1, SeqCst);
                    }
                    if none(&x["rating"]) && !none(&y["rating"]) {
                        x["rating"] = y["rating"].clone();
                    }
                }
            });
        }
    });
    serde_json::to_vec(&list.into_inner().ok()?).ok()
}
#[test]
fn addresses() {
    let p = json!({"username":" a b","password":"p&ss","action":"x","stream_id":5});
    let u = |s| address(s, &p).map(|u| u.to_string()).map_err(|e| e.message);
    assert_eq!(u("http://h:80/sub/get.php?x=1").unwrap(), "http://h/sub/player_api.php?username=a+b&password=p%26ss&action=x&stream_id=5");
    assert_eq!(u("https://h:8443//").unwrap(), "https://h:8443/player_api.php?username=a+b&password=p%26ss&action=x&stream_id=5");
    assert!(u("ftp://h").is_err() && u("http://a:b@h").is_err() && u("").is_err());
}
