//! The web server for devices: who may ask, and which part answers.
use super::{
    crypt::{signed, unurl64},
    http::{self, Req, Res, Server, Wrap},
    media::Media,
    pair::{self, Pairing},
    provider::{packed, Provider},
    store::{body, fault, fresh, Store},
    tls::Identity,
    tv::Tv,
};
use crate::{
    db::R,
    net::{self, Ask},
    when,
    work::Client,
};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    net::Ipv4Addr,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
        Arc, Mutex,
    },
};
use tauri::Url;
pub const PORT: u16 = 4334;
pub const SECURE_PORT: u16 = 4335;
const LIMIT: usize = 64 << 20;
/// What the server asks of the program around it.
pub trait Door: Send + Sync {
    /// A command of the phone remote.
    fn remote(&self, name: &str, r: &Req) -> Res;
    /// Streams in use and offers between devices. None where the program has no such thing.
    fn link(&self, r: &Req, c: &Client, op: &str, args: &Value) -> Option<R<Value>>;
}
pub struct Host {
    pub store: Store,
    pub(super) pairing: Pairing,
    pub(super) access: Option<Access>,
    /// "lan", "https", "cloudflare", or nothing for the older way with an access code.
    pub mode: &'static str,
    pub(super) code: String,
    pub(super) web: PathBuf,
    pub(super) provider: Provider,
    pub(super) setup: Tv,
    pub media: Arc<Media>,
    door: Box<dyn Door>,
    origin: Mutex<String>,
    small: Mutex<HashMap<String, Option<Arc<Vec<u8>>>>>,
}
/// Cloudflare signs each request that its access rules let through.
pub struct Access {
    issuer: String,
    audience: String,
    keys: Mutex<Keys>,
}
#[derive(Default)]
struct Keys {
    list: HashMap<String, (Vec<u8>, Vec<u8>)>,
    until: i64,
    next: i64,
}
impl Access {
    pub fn new(team: &str, audience: &str) -> Option<Self> {
        let good = (1..=63).contains(&team.len()) && team.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') && audience.len() == 64 && audience.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        good.then(|| Access { issuer: format!("https://{team}.cloudflareaccess.com"), audience: audience.into(), keys: Default::default() })
    }
    fn key(&self, id: &str) -> Option<(Vec<u8>, Vec<u8>)> {
        let mut k = self.keys.lock().unwrap_or_else(|e| e.into_inner());
        let now = when::now();
        if k.until <= now || !k.list.contains_key(id) {
            if k.next > now {
                return None;
            }
            // The first keys may be followed at once by new ones.
            k.next = if k.next == 0 { 1 } else { now + 30_000 };
            let url = format!("{}/cdn-cgi/access/certs", self.issuer);
            let a = net::ask(&Ask { url: url.clone(), timeout: 3000, limit: 1 << 20, local: false, local_redirect: false, ..Default::default() }, &AtomicBool::new(false)).ok()?;
            if a.status != 200 || a.url.as_str() != url {
                return None;
            }
            let v: Value = serde_json::from_slice(&a.body).ok()?;
            let part = |v: &Value| v.as_str().and_then(unurl64);
            k.list = v["keys"].as_array()?.iter().filter(|k| k["kty"] == "RSA").filter_map(|k| Some((k["kid"].as_str()?.to_string(), (part(&k["n"])?, part(&k["e"])?)))).collect();
            k.until = now + 300_000;
        }
        k.list.get(id).cloned()
    }
    fn accepts(&self, token: &str) -> bool {
        let read = |t: &str| unurl64(t).and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        let mut p = token.split('.');
        let (Some(a), Some(b), Some(c), None) = (p.next(), p.next(), p.next(), p.next()) else { return false };
        let (true, Some(h), Some(v), Some(s)) = (token.len() <= 16_384, read(a), read(b), unurl64(c)) else { return false };
        let now = when::now() / 1000;
        let fits = h["alg"] == "RS256" && v["iss"] == self.issuer.as_str() && v["type"] == "app" && v["aud"].as_array().is_some_and(|l| l.iter().any(|x| x == self.audience.as_str())) && v["exp"].as_i64().is_some_and(|t| t > now) && (v.get("nbf").is_none() || v["nbf"].as_i64().is_some_and(|t| t <= now));
        let Some(id) = h["kid"].as_str().filter(|k| fits && !k.is_empty()) else { return false };
        self.key(id).is_some_and(|(n, e)| signed(&n, &e, format!("{a}.{b}").as_bytes(), &s))
    }
}
const SAFE: &str = "default-src 'none'; script-src 'self'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'";
const STYLED: &str = "default-src 'none'; script-src 'self'; connect-src 'self'; style-src 'unsafe-inline'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'";
fn page(kind: &str, text: &'static str, rules: &str) -> Res {
    let a = Res::text(200, kind, text).with("Cache-Control", "no-store").with("X-Content-Type-Options", "nosniff");
    if rules.is_empty() { a } else { a.with("Referrer-Policy", "no-referrer").with("Content-Security-Policy", rules) }
}
impl Host {
    pub fn origin(&self) -> Option<String> {
        Some(self.origin.lock().unwrap_or_else(|e| e.into_inner()).clone()).filter(|o| !o.is_empty())
    }
    pub fn set_origin(&self, o: &str) {
        *self.origin.lock().unwrap_or_else(|e| e.into_inner()) = o.into();
    }
    /// Whether Cloudflare Access let this request through.
    pub(super) fn passed(&self, r: &Req) -> bool {
        let Some(a) = &self.access else { return false };
        r.origin.is_some() && r.origin == self.origin() && r.header("cf-access-jwt-assertion").is_some_and(|t| a.accepts(t))
    }
    pub(super) fn cors(&self, r: &Req, a: Res) -> Res {
        let Some(o) = r.header("origin") else { return a };
        let vary = a.header("vary").map_or("Origin".into(), |v| format!("{v}, Origin"));
        a.with("Access-Control-Allow-Origin", o).with("Vary", vary)
    }
    fn preflight(&self, r: &Req) -> Res {
        let a = self.cors(r, Res::new(200)).with("Access-Control-Allow-Methods", "GET,HEAD,PUT,PATCH,POST,DELETE");
        match r.header("access-control-request-headers") {
            Some(h) => a.with("Access-Control-Allow-Headers", h).with("Vary", "Origin, Access-Control-Request-Headers"),
            None => a,
        }
    }
    pub(super) fn locked(&self) -> Res {
        Res::json(401, &json!({"message":"This IPTVCraft server requires an access token.","status":401,"code":"unauthorized"})).with("WWW-Authenticate", "Bearer realm=\"iptvnator\"").with("Access-Control-Expose-Headers", "WWW-Authenticate")
    }
    /// The web app and everything below it.
    pub fn web(self: &Arc<Self>, r: &mut Req) -> Res {
        if self.mode == "cloudflare" && !self.passed(r) {
            return Res::new(403);
        }
        if r.path == "/api" || r.path.starts_with("/api/") {
            let p = r.path.split_off(4);
            r.path = if p.is_empty() { "/".into() } else { p };
            return packed(r, self.api(r));
        }
        if !matches!(r.method.as_str(), "GET" | "HEAD") {
            return Res::new(404);
        }
        let (html, js) = ("text/html; charset=utf-8", "text/javascript; charset=utf-8");
        let p = r.path.as_str();
        match p {
            "/connect-device.html" if self.access.is_some() => return self.cloudflare_page(r, page(html, include_str!("pages/connect.html"), SAFE)),
            "/connect-device.js" if self.access.is_some() => return page(js, include_str!("pages/connect.js"), ""),
            "/pair-device" => return page(html, include_str!("pages/pair.html"), STYLED),
            "/pair-device.js" => return page(js, include_str!("pages/pair.js"), ""),
            "/approve-device.js" => return page(js, include_str!("pages/approve.js"), ""),
            "/assets/app-config.js" => return page(js, "window.__IPTVCRAFT_CONFIG__ = window.__IPTVNATOR_CONFIG__ = { BACKEND_URL: \"/api\" };", ""),
            "/remote" => return Res::new(302).with("Location", "/remote/"),
            _ => {}
        }
        if p == "/approve-device" || p.strip_prefix("/approve-device/").is_some_and(|x| !x.is_empty() && !x.contains('/')) {
            return page(html, include_str!("pages/approve.html"), STYLED);
        }
        if p.starts_with("/cdn-cgi") || p.starts_with("/.well-known") {
            return Res::new(404);
        }
        let public = |a: Res| a.with("Cache-Control", "public, max-age=0");
        if let Some(rest) = p.strip_prefix("/remote/") {
            let root = self.web.join("remote-control-web/browser");
            let f = http::inside(&root, if rest.is_empty() { "index.html" } else { rest });
            return f.and_then(|f| http::file(r, &f)).map_or_else(|| Res::new(404), public);
        }
        let root = self.web.join("web");
        let index = || http::file(r, &root.join("index.html")).unwrap_or_else(|| Res::new(404)).with("Cache-Control", "no-cache");
        if p == "/" || p == "/index.html" {
            return index();
        }
        if let Some(b) = self.small(r) {
            // The packed form has a mark of its own, so a device asks for unchanged files without loading them.
            let tag = format!("W/\"{}\"", &super::crypt::sha_hex(&b[..])[..32]);
            let a = if super::store::matches(r.header("if-none-match"), &tag) { Res::new(304) } else { Res::text(200, http::kind_of(p), b.to_vec()).with("Content-Encoding", "gzip") };
            return public(a.with("ETag", tag).with("Vary", "Accept-Encoding"));
        }
        if let Some(a) = http::inside(&root, p).and_then(|f| http::file(r, &f)) {
            return public(a);
        }
        if let Some(b) = shared(&self.web, p) {
            let tag = format!("W/\"{}\"", &super::crypt::sha_hex(&b[..])[..32]);
            let a = if super::store::matches(r.header("if-none-match"), &tag) { Res::new(304) } else { Res::text(200, http::kind_of(p), b) };
            return public(a.with("ETag", tag));
        }
        let named = p.rsplit('/').next().unwrap_or("").contains('.');
        let accept = r.header("accept").unwrap_or("*/*");
        if named || !["text/html", "text/*", "*/*"].iter().any(|t| accept.contains(t)) { Res::new(404) } else { index() }
    }
    /// A file of the web app, packed once and kept while the server runs.
    fn small(&self, r: &Req) -> Option<Arc<Vec<u8>>> {
        use std::io::Write;
        let p = &r.path;
        let fits = r.method == "GET" && r.header("range").is_none() && r.text("accept-encoding").contains("gzip") && [".js", ".css", ".json", ".svg", ".webmanifest"].iter().any(|e| p.ends_with(e)) && !p.contains("..") && p.bytes().all(|b| b.is_ascii_alphanumeric() || b"/_.-".contains(&b));
        if !fits {
            return None;
        }
        if let Some(b) = self.small.lock().unwrap_or_else(|e| e.into_inner()).get(p) {
            return b.clone();
        }
        let b = http::inside(&self.web.join("web"), p).and_then(|f| std::fs::read(f).ok()).or_else(|| shared(&self.web, p))?;
        let z = (b.len() >= 1024).then(|| {
            let mut z = flate2::write::GzEncoder::new(vec![], flate2::Compression::new(6));
            z.write_all(&b).and_then(|_| z.finish()).ok().map(Arc::new)
        });
        let z = z.flatten();
        self.small.lock().unwrap_or_else(|e| e.into_inner()).insert(p.clone(), z.clone());
        z
    }
    /// The program interface, for devices and for this program itself.
    pub fn api(self: &Arc<Self>, r: &Req) -> Res {
        let p = r.path.as_str();
        let get = matches!(r.method.as_str(), "GET" | "HEAD");
        match p {
            "/" if get => return Res::text(200, "text/html; charset=utf-8", "IPTVCraft web backend"),
            "/health" if get => return Res::json(200, &json!({"status":"ok","service":"iptvcraft"})),
            "/config.js" if get => return self.cors(r, Res::text(200, "application/javascript; charset=utf-8", "window.__IPTVCRAFT_CONFIG__ = Object.assign({}, window.__IPTVCRAFT_CONFIG__, {\"BACKEND_URL\":\"/api\"});\n")),
            _ => {}
        }
        if r.method == "OPTIONS" {
            return self.preflight(r);
        }
        if let Some(t) = p.strip_prefix("/tv/") {
            return self.tv(r, &format!("/{t}"));
        }
        let craft: Option<Vec<&str>> = p.strip_prefix("/craft/").map(|c| c.split('/').collect());
        // The address of a running conversion is a secret itself, because video elements send no token.
        if let (true, Some([id, name])) = (get, craft.as_deref()) {
            return self.media.send(r, id, name);
        }
        let a = self.guarded(r, p, craft.as_deref());
        self.cors(r, a)
    }
    fn guarded(self: &Arc<Self>, r: &Req, p: &str, craft: Option<&[&str]>) -> Res {
        let v1 = p.strip_prefix("/v1").filter(|v| v.is_empty() || v.starts_with('/'));
        if let Some(a) = v1.and_then(|v| self.pair(r, v)) {
            return a;
        }
        if !r.inside && p != "/v1/instance" {
            if self.mode == "cloudflare" {
                if !self.passed(r) {
                    return Res::new(403);
                }
                if let Some(a) = self.cloudflare_guard(r) {
                    return a;
                }
            } else {
                let code = |t: &str| self.mode.is_empty() && super::crypt::same(t.as_bytes(), self.code.as_bytes());
                if !pair::bearer(r).is_some_and(|t| code(t) || pair::accepts(&self.store.db(), t)) {
                    return self.locked();
                }
            }
        }
        if let Some(v) = v1 {
            return self.library(r, v);
        }
        if let Some(name) = p.strip_prefix("/remote-control/") {
            return self.door.remote(name, r).with("Cache-Control", "no-store");
        }
        match (r.method.as_str(), p, craft) {
            ("GET" | "HEAD" | "POST", "/screen-report", _) => return self.media.report(r),
            ("POST", "/craft", _) => return self.media.start(r),
            ("POST", _, Some([id])) => return self.media.touch(r, id),
            ("DELETE", _, Some([id])) => return self.media.close(id),
            ("POST", "/craft-link", _) => return self.link(r),
            _ => {}
        }
        self.provide(r).unwrap_or_else(|| Res::new(404))
    }
    fn library(&self, r: &Req, v: &str) -> Res {
        if v == "/instance" && matches!(r.method.as_str(), "GET" | "HEAD") {
            let mut l = vec!["sources-v1", "activity-v1", "favorites-v1", "history-v1"];
            match self.mode {
                "lan" | "https" => l.push("browser-pairing-v1"),
                "cloudflare" => l.push("cloudflare-device-v1"),
                _ => {}
            }
            l.push("profiles-v1");
            return fresh(&json!({"capabilities":l,"service":"iptvnator","apiVersion":1,"instanceId":self.store.id,"storage":"server","auth":"token"}));
        }
        if v == "/instance/status" {
            return if !r.inside && !self.mode.is_empty() { Res::new(403) } else { self.store.status().map_or_else(Res::from, |s| fresh(&s)) };
        }
        if !self.mode.is_empty() && r.instance().is_some_and(|i| !i.is_empty() && i != self.store.id) {
            return fault(409, "instance_changed", "The server identity changed. Reconnect before editing the library.").into();
        }
        self.store.answer(r, v, LIMIT).unwrap_or_else(|| Ok(Res::new(404))).unwrap_or_else(Res::from)
    }
    fn link(&self, r: &Req) -> Res {
        let b = match body(r, 24 << 10) {
            Ok(b) => b,
            Err(e) => return e.into(),
        };
        let (Some(op), true) = (b["op"].as_str(), b["client"].is_object()) else { return Res::new(400) };
        // A question may wait for an answer. A device cannot fill the server with them.
        static OPEN: AtomicUsize = AtomicUsize::new(0);
        struct Seat;
        impl Drop for Seat {
            fn drop(&mut self) {
                OPEN.fetch_sub(1, SeqCst);
            }
        }
        let before = OPEN.fetch_add(1, SeqCst);
        let _seat = Seat;
        if before >= 200 {
            return Res::new(429);
        }
        let out = match Client::read(&b["client"]) {
            Some(c) => self.door.link(r, &c, op, &b["args"]),
            None => Some(Err("Unknown device".into())),
        };
        match out {
            None => Res::new(404),
            Some(Ok(v)) => fresh(&if v.is_null() { json!({}) } else { v }),
            Some(Err(e)) => Res::json(409, &json!({"error":e.message})).with("Cache-Control", "no-store"),
        }
    }
    /// A request of this program itself, without the network.
    pub fn inside(self: &Arc<Self>, method: &str, path: &str, headers: Vec<(String, String)>, body: Option<&Value>) -> Value {
        let mut h = headers;
        let b = body.map(|b| b.to_string().into_bytes()).unwrap_or_default();
        if body.is_some() {
            h.push(("Content-Type".into(), "application/json".into()));
        }
        let a = self.api(&Req::inside(method, path, h, b));
        let mut v = json!({"status":a.status});
        if let Some(t) = a.header("etag") {
            v["etag"] = json!(t);
        }
        if let Some(n) = a.header("retry-after").and_then(|t| t.parse::<u64>().ok()) {
            v["retryAfter"] = json!(n);
        }
        let kind = a.header("content-type").is_some_and(|t| t.contains("application/json"));
        let b = a.bytes();
        v["body"] = if kind && !b.is_empty() { crate::desk::parse(&b).unwrap_or_default() } else { json!(String::from_utf8_lossy(&b)) };
        v
    }
}
/// How the server is reached.
#[derive(Default, Clone)]
pub struct Plan {
    pub mode: &'static str,
    /// An address of this computer in the local network, or nothing for this computer only.
    pub address: String,
    pub port: u16,
    pub origin: String,
    pub cert: PathBuf,
    pub key: PathBuf,
    pub team: String,
    pub audience: String,
    pub code: String,
    pub data: PathBuf,
    /// The folder with the files of the web app.
    pub web: PathBuf,
    /// Where conversions put their pieces.
    pub work: PathBuf,
}
pub struct Site {
    pub host: Arc<Host>,
    open: Mutex<Vec<Server>>,
    remote: Mutex<Option<Server>>,
}
/// IPv4 addresses of this computer with the size of their networks.
pub fn networks() -> Vec<(Ipv4Addr, u8)> {
    use windows_sys::Win32::{NetworkManagement::IpHelper::*, Networking::WinSock::{AF_INET, SOCKADDR_IN}};
    let mut size = 32u32 << 10;
    for _ in 0..4 {
        let mut b = vec![0u64; size as usize / 8 + 1];
        let first: *mut IP_ADAPTER_ADDRESSES_LH = b.as_mut_ptr().cast();
        let r = unsafe { GetAdaptersAddresses(AF_INET as u32, GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER, std::ptr::null(), first, &mut size) };
        if r == 111 {
            continue;
        }
        let mut l = vec![];
        let mut a = if r == 0 { first } else { std::ptr::null_mut() };
        // The list stands in the buffer above.
        unsafe {
            while !a.is_null() {
                let mut u = if (*a).OperStatus == 1 { (*a).FirstUnicastAddress } else { std::ptr::null_mut() };
                while !u.is_null() {
                    let s = (*u).Address.lpSockaddr;
                    if !s.is_null() && (*s).sa_family == AF_INET {
                        let ip = Ipv4Addr::from((*(s as *const SOCKADDR_IN)).sin_addr.S_un.S_addr.to_ne_bytes());
                        if !ip.is_loopback() {
                            l.push((ip, (*u).OnLinkPrefixLength));
                        }
                    }
                    u = (*u).Next;
                }
                a = (*a).Next;
            }
        }
        return l;
    }
    vec![]
}
/// Files of the web app that the desktop screens have too. They lie in this program only, once.
fn shared(web: &std::path::Path, path: &str) -> Option<Vec<u8>> {
    static SCREENS: std::sync::OnceLock<(String, Mutex<tauri::Context>)> = std::sync::OnceLock::new();
    let c = SCREENS.get_or_init(|| (std::fs::read_to_string(web.join("web/ngsw.json")).unwrap_or_default(), Mutex::new(crate::context())));
    // The web app lists its files. The others belong to the desktop.
    if path.contains('"') || !c.0.contains(&format!("\"{path}\":")) {
        return None;
    }
    let c = c.1.lock().unwrap_or_else(|e| e.into_inner());
    c.assets().get(&path.into()).map(|b| b.into_owned())
}
impl Site {
    /// The error is "port", "tls" or "startup".
    pub fn open(p: &Plan, door: Box<dyn Door>) -> Result<Self, &'static str> {
        let store = Store::open(&crate::profile::settle(&p.data)).map_err(|_| "startup")?;
        let access = if p.mode == "cloudflare" { Some(Access::new(&p.team, &p.audience).ok_or("startup")?) } else { None };
        let bin = p.web.parent().map(|d| d.join("FFmpeg")).unwrap_or_default();
        let host = Arc::new(Host {
            store,
            pairing: Default::default(),
            access,
            mode: p.mode,
            code: p.code.clone(),
            web: p.web.clone(),
            provider: Default::default(),
            setup: Default::default(),
            media: Media::new(bin, p.work.clone()),
            door,
            origin: Mutex::new(p.origin.clone()),
            small: Default::default(),
        });
        let site = Site { host, open: Default::default(), remote: Default::default() };
        let tls = || Identity::read(&p.cert, &p.key, &format!("IPTVCraft server {}", &super::crypt::sha_hex(p.data.to_string_lossy().as_bytes())[..16])).map_err(|_| "tls");
        let secure = Url::parse(&p.origin).ok();
        let port = secure.as_ref().and_then(Url::port_or_known_default).unwrap_or(443);
        let mut l = vec![];
        match p.mode {
            "cloudflare" => {
                let t = if p.cert.as_os_str().is_empty() { None } else { Some(tls()?) };
                l.push(site.listen("", SECURE_PORT, secure.as_ref(), t)?);
            }
            "https" => l.push(site.listen(&p.address, port, secure.as_ref(), Some(tls()?))?),
            "lan" => l.push(site.listen(&p.address, p.port, None, None)?),
            _ => {
                l.push(site.listen("", p.port, None, None)?);
                if !p.address.is_empty() {
                    l.push(site.listen(&p.address, p.port, None, None)?);
                }
            }
        }
        *site.open.lock().map_err(|_| "startup")? = l;
        Ok(site)
    }
    fn listen(&self, address: &str, port: u16, origin: Option<&Url>, tls: Option<Arc<Identity>>) -> Result<Server, &'static str> {
        let ip: Ipv4Addr = if address.is_empty() { Ipv4Addr::LOCALHOST } else { address.parse().map_err(|_| "startup")? };
        let near = if ip.is_loopback() || tls.is_some() { None } else {
            let bits = networks().into_iter().find(|n| n.0 == ip).ok_or("startup")?.1;
            let least = match ip.octets()[0] { 10 => 8, 172 => 12, _ => 16 };
            Some(u32::MAX.checked_shl(32 - bits as u32).filter(|_| (least..=32).contains(&bits)).ok_or("startup")?)
        };
        let origin = origin.map(|o| (o.origin().ascii_serialization(), o.origin().ascii_serialization().trim_start_matches("https://").to_string()));
        let (host, coded) = (self.host.clone(), tls.is_some());
        let app = move |r: &mut Req| {
            let own = format!("{ip}:{}", r.local.port());
            let (name, from) = (r.text("host"), r.header("origin"));
            let local = origin.is_none() && name == own && from.map_or(true, |o| o == format!("http://{own}"));
            let through = (coded || ip.is_loopback() && r.peer.is_loopback()) && origin.as_ref().is_some_and(|o| name == o.1 && from.map_or(true, |f| f == o.0));
            let neighbour = near.map_or(true, |m| matches!(r.peer, std::net::IpAddr::V4(a) if u32::from(a) & m == u32::from(ip) & m));
            if !neighbour || !local && !through {
                return Res::new(403);
            }
            if through {
                r.origin = origin.as_ref().map(|o| o.0.clone());
                let mut a = host.web(r);
                a.default("Cache-Control", "no-store");
                return a;
            }
            r.lan = Some(format!("http://{own}"));
            host.web(r)
        };
        let wrap = tls.map(|t| Arc::new(move |s| t.wrap(s)) as Arc<Wrap>);
        Server::open((ip, port).into(), wrap, Arc::new(app)).map_err(|e| if matches!(e.raw_os_error(), Some(10048 | 10013)) { "port" } else { "startup" })
    }
    /// HTTPS through a proxy of the user, for servers from before the modes.
    pub fn secure(&self, origin: &str) -> Result<(), &'static str> {
        let mut now = self.remote.lock().map_err(|_| "startup")?;
        if self.host.origin().unwrap_or_default() == origin && now.is_some() != origin.is_empty() {
            return Ok(());
        }
        now.take();
        self.host.set_origin("");
        if !origin.is_empty() {
            let u = Url::parse(origin).map_err(|_| "startup")?;
            *now = Some(self.listen("", SECURE_PORT, Some(&u), None)?);
            self.host.set_origin(origin);
        }
        Ok(())
    }
}
impl Drop for Site {
    fn drop(&mut self) {
        self.host.media.shutdown();
        if let Ok(mut l) = self.open.lock() {
            l.clear();
        }
        if let Ok(mut l) = self.remote.lock() {
            l.take();
        }
    }
}
/// An HTTPS origin without a path or credentials.
pub fn https_origin(v: &str) -> Option<String> {
    let u = Url::parse(v).ok()?;
    let low = v.to_ascii_lowercase();
    let rest = low.strip_prefix("https://")?;
    let bare = rest.strip_suffix('/').unwrap_or(rest);
    let good = !bare.is_empty() && !bare.contains(['/', '?', '#', '\\', '@']) && !bare.contains(char::is_whitespace) && u.username().is_empty() && u.password().is_none();
    good.then(|| u.origin().ascii_serialization())
}
