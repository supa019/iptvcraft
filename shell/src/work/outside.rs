//! Players in windows of their own: MPV, VLC and the programs of "Open in external player".
use super::Work;
use crate::{
    db::{num, R},
    desk::{js_text, truthy},
    when,
};
use serde_json::{json, Map, Value};
use std::{
    collections::HashMap,
    fs::File,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering::SeqCst},
        Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, TerminateProcess, WaitForSingleObject, INFINITE};

const CLOSING: &str = "Cannot launch player because the previous external player is still shutting down";
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Mpv,
    Vlc,
    App,
}
impl Kind {
    fn name(self) -> &'static str {
        if self == Kind::Vlc { "VLC" } else { "MPV" }
    }
    fn key(self, k: &str) -> String {
        format!("{}_{k}", self.name())
    }
}
/// How a running player takes commands.
#[derive(Clone)]
enum Line {
    Pipe(String),
    Port(u16),
    None,
}
struct Proc {
    kind: Kind,
    child: Child,
    line: Line,
    /// The session that plays in it.
    owner: Mutex<String>,
    closing: AtomicBool,
    /// Headers that it was started or last loaded with.
    http: Mutex<Vec<(String, String)>>,
}
impl Proc {
    fn ended(&self, wait: u32) -> bool {
        unsafe { WaitForSingleObject(self.child.as_raw_handle() as _, wait) == 0 }
    }
    fn code(&self) -> u32 {
        let mut n = 0;
        unsafe { GetExitCodeProcess(self.child.as_raw_handle() as _, &mut n) };
        n
    }
    fn end(&self) -> R<()> {
        self.closing.store(true, SeqCst);
        if !self.ended(0) {
            unsafe { TerminateProcess(self.child.as_raw_handle() as _, 0) };
        }
        if self.ended(3000) { Ok(()) } else { Err("The external player did not close".into()) }
    }
    fn owner(&self) -> String {
        self.owner.lock().map(|o| o.clone()).unwrap_or_default()
    }
    fn owns(&self, id: &str) -> bool {
        self.owner() == id && !self.closing.load(SeqCst) && !self.ended(0)
    }
}
struct Session {
    snap: Value,
    proc: Option<Arc<Proc>>,
    asked: bool,
}
#[derive(Clone)]
struct App {
    id: String,
    name: String,
    icon: Value,
    path: Option<String>,
    key: String,
    standard: bool,
}
#[derive(Default)]
pub struct Outside {
    all: Mutex<Vec<Session>>,
    count: AtomicU64,
    /// One launch after the other.
    turn: Mutex<()>,
    kept: Mutex<HashMap<&'static str, Arc<Proc>>>,
    known: Mutex<Vec<App>>,
    /// VLC as Windows lists it for videos.
    listed: Mutex<Option<String>>,
}
pub fn knows(c: &str) -> bool {
    matches!(
        c,
        "GET_EXTERNAL_PLAYER_AVAILABILITY" | "OPEN_MPV_PLAYER" | "OPEN_VLC_PLAYER" | "SET_MPV_PLAYER_PATH" | "SET_VLC_PLAYER_PATH" | "SET_MPV_REUSE_INSTANCE" | "SET_VLC_REUSE_INSTANCE" | "CLOSE_EXTERNAL_PLAYER_SESSION" | "LIST_EXTERNAL_PLAYER_SESSIONS" | "craft:apps" | "craft:app-remember" | "craft:app-browse" | "craft:app-open"
    )
}
pub fn uuid() -> String {
    let mut b = super::random::<16>();
    b[6] = b[6] & 15 | 64;
    b[8] = b[8] & 63 | 128;
    let h: String = b.iter().map(|b| format!("{b:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}
fn tag(code: &str, text: &str) -> String {
    format!("[iptvcraft:external-player:{code}] {text}")
}
/// The kind of an error message of a player (external-player-runtime).
fn classify(e: &str) -> Value {
    let has = |l: &[&str]| l.iter().any(|t| e.contains(t));
    json!(if has(&["Failed to open"]) {
        "stream-open-failed"
    } else if has(&["Protocol not found", "Unsupported protocol"]) {
        "unsupported-protocol"
    } else if has(&["Connection refused", "Could not connect"]) {
        "connection-failed"
    } else if has(&["403", "Forbidden"]) {
        "access-denied"
    } else if has(&["404", "Not Found"]) {
        "stream-not-found"
    } else if has(&["Timed out", "timeout"]) {
        "timed-out"
    } else {
        return Value::Null;
    })
}
/// One line per argument, as in the settings.
fn arguments(v: &Value) -> Vec<String> {
    let l: Vec<String> = match v {
        Value::Array(l) => l.iter().map(js_text).collect(),
        Value::String(t) => t.lines().map(String::from).collect(),
        _ => vec![],
    };
    l.into_iter().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect()
}
struct Http {
    agent: Option<String>,
    referer: Option<String>,
    origin: Option<String>,
    fields: Vec<String>,
}
/// Headers of a request (external-player-playback-request).
fn http(agent: &Value, referer: &Value, origin: &Value, own: &Value, portal: Map<String, Value>) -> Http {
    let direct = portal.get("User-Agent").is_some_and(|a| js_text(a).trim().eq_ignore_ascii_case("ksplayer"));
    let mut h = portal;
    if !direct {
        h.extend(own.as_object().cloned().unwrap_or_default());
    }
    let find = |v: &Value, k: &str| v.as_str().map(String::from).or_else(|| h.get(k).or_else(|| h.get(&k.to_lowercase())).filter(|v| !v.is_null()).map(js_text)).filter(|t| !t.is_empty());
    let (agent, referer, origin) = (find(agent, "User-Agent"), find(referer, "Referer"), find(origin, "Origin"));
    let mut fields = vec![];
    if let (Some(o), false) = (&origin, h.contains_key("Origin") || h.contains_key("origin")) {
        fields.push(format!("Origin: {o}"));
    }
    fields.extend(h.iter().filter(|(k, v)| !k.is_empty() && !v.is_null()).map(|(k, v)| (k, js_text(v))).filter(|(k, v)| !v.trim().is_empty() && !k.contains(['\r', '\n']) && !v.contains(['\r', '\n'])).map(|(k, v)| format!("{k}: {}", v.trim())));
    Http { agent, referer, origin, fields }
}
impl Http {
    fn mpv(&self) -> Vec<(String, String)> {
        let mut o = vec![];
        if let Some(a) = &self.agent {
            o.push(("user-agent".into(), a.clone()));
        }
        if let Some(r) = &self.referer {
            o.push(("referrer".into(), r.clone()));
        }
        if !self.fields.is_empty() {
            o.push(("http-header-fields".into(), self.fields.iter().map(|f| f.replace('\\', "\\\\").replace(',', "\\,")).collect::<Vec<_>>().join(",")));
        }
        o
    }
    fn vlc(&self, title: &str) -> Vec<String> {
        let mut o = vec![];
        if let Some(a) = &self.agent {
            o.push(format!(":http-user-agent={a}"));
        }
        if let Some(r) = self.referer.as_ref().or(self.origin.as_ref()) {
            o.push(format!(":http-referrer={r}"));
        }
        o.extend(self.fields.iter().map(|f| format!(":http-header={f}")));
        if !title.is_empty() {
            o.push(format!(":meta-title={title}"));
        }
        o
    }
}
/// Runs `f` on a thread and gives up after a while. A pipe has no time limit of its own.
fn within<T: Send + 'static>(ms: u64, f: impl FnOnce() -> Option<T> + Send + 'static) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(f()));
    rx.recv_timeout(Duration::from_millis(ms)).ok().flatten()
}
struct Mpv(BufReader<File>);
impl Mpv {
    fn open(pipe: &str) -> Option<Self> {
        File::options().read(true).write(true).open(pipe).ok().map(|f| Mpv(BufReader::new(f)))
    }
    fn line(&mut self) -> Option<Value> {
        loop {
            let mut l = vec![];
            if self.0.read_until(b'\n', &mut l).ok()? == 0 {
                return None;
            }
            if let Ok(v) = serde_json::from_slice(&l) {
                return Some(v);
            }
        }
    }
    fn send(&mut self, c: Value) -> Option<()> {
        self.0.get_mut().write_all(format!("{}\n", json!({"command":c,"request_id":7})).as_bytes()).ok()
    }
    /// The answer as {"error":"success","data":…}.
    fn ask(&mut self, c: Value) -> Option<Value> {
        self.send(c)?;
        loop {
            let v = self.line()?;
            if v["request_id"] == 7 && v["event"].is_null() {
                return Some(v);
            }
        }
    }
}
fn mpv(pipe: &str, c: Value) -> Option<Value> {
    let p = pipe.to_string();
    within(2000, move || Mpv::open(&p)?.ask(c)).filter(|v| v["error"] == "success").map(|v| v["data"].clone())
}
/// One command for the remote control of VLC. `done` tells when the answer is complete.
fn vlc(port: u16, c: &str, done: impl Fn(&str) -> bool) -> Option<String> {
    let mut s = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(2)).ok()?;
    s.write_all(format!("{c}\n").as_bytes()).ok()?;
    let (end, mut out, mut b) = (Instant::now() + Duration::from_secs(2), String::new(), [0; 4096]);
    loop {
        let left = end.saturating_duration_since(Instant::now());
        s.set_read_timeout(Some(left).filter(|l| !l.is_zero())).ok().filter(|_| !left.is_zero())?;
        let n = s.read(&mut b).ok().filter(|n| *n > 0)?;
        out += &String::from_utf8_lossy(&b[..n]);
        if done(&out) {
            return Some(out);
        }
    }
}
fn vlc_number(t: &str) -> Option<f64> {
    let whole = &t[..t.rfind('\n')?];
    whole.lines().find_map(|l| l.trim_start_matches(['>', ' ', '\t']).trim().parse::<f64>().ok())
}
fn vlc_state(t: &str) -> Option<&'static str> {
    let low = t.to_lowercase();
    let one = |w: &str| if w.contains("play") { "playing" } else if w.contains("pause") { "paused" } else if w.contains("stop") { "stopped" } else { "other" };
    low.lines().rev().find_map(|l| {
        let l = l.split('(').nth(1)?.trim();
        l.strip_prefix("state").map(|r| one(r)).or_else(|| l.contains(" state:").then(|| one(l)))
    })
}
fn vlc_at(port: u16) -> Option<(f64, Option<f64>)> {
    let ask = |c| vlc(port, c, |t| vlc_number(t).is_some()).and_then(|t| vlc_number(&t));
    let (at, all) = (ask("get_time")?, ask("get_length").filter(|d| *d > 0.));
    (at != 0. || all.is_some()).then_some((at, all))
}
fn exists(p: &Path) -> bool {
    p.symlink_metadata().is_ok_and(|m| !m.is_dir())
}
/// Some(true) when the program can be started, None when a disk does not answer.
fn available(p: String) -> Value {
    let r = within(1500, move || {
        let names = |b: PathBuf| ["", ".com", ".exe"].map(|e| PathBuf::from(format!("{}{e}", b.display())));
        if p.contains(['\\', '/']) {
            return Some(names(p.into()).iter().any(|f| f.is_file()));
        }
        Some(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).any(|d| names(d.join(&p)).iter().any(|f| f.is_file())))
    });
    r.map_or(Value::Null, Value::Bool)
}
fn vlc_registry() -> Option<String> {
    use windows_sys::Win32::System::Registry::*;
    static ONE: OnceLock<Option<String>> = OnceLock::new();
    let find = || {
        let w = |t: &str| t.encode_utf16().chain([0]).collect::<Vec<u16>>();
        for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
            for view in [RRF_SUBKEY_WOW6464KEY, RRF_SUBKEY_WOW6432KEY] {
                let (mut b, mut n) = ([0u16; 520], 1040u32);
                if unsafe { RegGetValueW(root, w("SOFTWARE\\VideoLAN\\VLC").as_ptr(), w("InstallDir").as_ptr(), RRF_RT_REG_SZ | view, std::ptr::null_mut(), b.as_mut_ptr().cast(), &mut n) } == 0 {
                    let d = String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)]);
                    let p = Path::new(&d).join("vlc.exe");
                    if !d.is_empty() && exists(&p) {
                        return Some(p.to_string_lossy().into_owned());
                    }
                }
            }
        }
        None
    };
    ONE.get_or_init(find).clone().filter(|p| exists(Path::new(p)))
}
fn runtime(p: &str) -> PathBuf {
    std::env::current_exe().unwrap_or_default().with_file_name("Runtime").join(p)
}
/// The environment of the user without the entries of this app.
fn outside_env(c: &mut Command) {
    for (k, _) in std::env::vars_os() {
        let n = k.to_string_lossy().to_uppercase();
        if ["CRAFT_OS_", "IPTVCRAFT_", "WEBVIEW2_", "NODE_", "ELECTRON_"].iter().any(|p| n.starts_with(p)) {
            c.env_remove(&k);
        }
    }
    for k in ["TEMP", "TMP", "APPDATA", "LOCALAPPDATA"] {
        if let Some(v) = std::env::var_os(format!("CRAFT_OS_{k}")) {
            c.env(k, v);
        }
    }
}
fn copy_new(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let t = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_new(&e.path(), &t)?;
        } else if !t.exists() {
            std::fs::copy(e.path(), t)?;
        }
    }
    Ok(())
}
fn restorable(s: &Value) -> bool {
    matches!(s["status"].as_str(), Some("launching" | "opened" | "playing")) || s["status"] == "error" && s["canClose"] == true
}
fn is_playlist(n: &str) -> bool {
    n.strip_prefix("iptvcraft-").and_then(|n| n.strip_suffix(".m3u8")).is_some_and(|n| n.len() == 16 && n.bytes().all(|b| b.is_ascii_hexdigit()))
}
fn base(p: &str) -> String {
    p.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase()
}
impl Work {
    fn outs(&self) -> std::sync::MutexGuard<'_, Vec<Session>> {
        self.outside.all.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Changes a session and tells the page. Null values remove a field.
    fn note(&self, id: &str, only: impl Fn(&Value) -> bool, set: Value) -> Value {
        let v = {
            let mut l = self.outs();
            let Some(s) = l.iter_mut().find(|s| s.snap["id"] == id) else { return Value::Null };
            if !only(&s.snap) {
                return s.snap.clone();
            }
            for (k, v) in set.as_object().into_iter().flatten() {
                if v.is_null() {
                    s.snap.as_object_mut().map(|o| o.shift_remove(k));
                } else {
                    s.snap[k] = v.clone();
                }
            }
            s.snap["updatedAt"] = json!(when::iso_now());
            s.snap.clone()
        };
        self.desk.event("EXTERNAL_PLAYER_SESSION_UPDATE", v.clone());
        v
    }
    fn external(&self, id: &str) -> Value {
        self.outs().iter().find(|s| s.snap["id"] == id).map_or(Value::Null, |s| s.snap.clone())
    }
    fn asked_to_close(&self, id: &str) -> bool {
        self.outs().iter().any(|s| s.snap["id"] == id && s.asked)
    }
    fn closed(&self, id: &str) -> Value {
        let asked = self.asked_to_close(id);
        self.note(id, |s| s["status"] != "closed", json!({"status":"closed","canClose":false,"closedByRequest":if asked { json!(true) } else { Value::Null }}))
    }
    fn failed(&self, id: &str, code: &str, text: &str) {
        self.note(id, |s| s["status"] != "closed", json!({"status":"error","error":text,"errorCode":code,"canClose":false}));
    }
    fn begin_session(&self, player: &str, o: &Value) -> String {
        let id = uuid();
        let now = when::iso_now();
        let mut s = json!({"id":id});
        for k in ["launchId", "requestId"] {
            if o[k].as_str().is_some_and(|t| t.len() <= 128) {
                s[k] = o[k].clone();
            }
        }
        for (k, v) in [("player", json!(player)), ("status", json!("launching")), ("title", o["title"].clone())] {
            s[k] = v;
        }
        s["thumbnail"] = o["thumbnail"].clone();
        s["streamUrl"] = o["url"].clone();
        if truthy(&o["contentInfo"]) {
            s["contentInfo"] = o["contentInfo"].clone();
        }
        s["startedAt"] = json!(now);
        s["updatedAt"] = json!(now);
        s["launchOrder"] = json!(self.outside.count.fetch_add(1, SeqCst) + 1);
        s["canClose"] = json!(false);
        {
            let mut l = self.outs();
            // Old sessions are of no use to anybody.
            while l.len() > 200 {
                let Some(i) = l.iter().position(|s| s.snap["status"] == "closed") else { break };
                l.remove(i);
            }
            l.push(Session { snap: s.clone(), proc: None, asked: false });
        }
        self.desk.event("EXTERNAL_PLAYER_SESSION_UPDATE", s);
        id
    }
    fn follow(&self, id: &str, p: &Arc<Proc>) {
        if let Some(s) = self.outs().iter_mut().find(|s| s.snap["id"] == id) {
            s.proc = Some(p.clone());
        }
        self.note(id, |_| true, json!({"canClose":true}));
    }
    /// Closes the player of a session. Used by the page and by streams.rs.
    pub fn close_outside(&self, id: &str) -> R<Value> {
        let p = {
            let mut l = self.outs();
            let Some(s) = l.iter_mut().find(|s| s.snap["id"] == id) else { return Ok(Value::Null) };
            if s.snap["status"] == "closed" {
                return Ok(s.snap.clone());
            }
            s.asked = true;
            s.proc.clone()
        };
        if let Some(p) = p.filter(|p| p.kind == Kind::App || p.owner() == id) {
            if let (Line::Port(n), true) = (&p.line, truthy(&self.external(id)["contentInfo"])) {
                if let Some((at, all)) = vlc_at(*n) {
                    self.position(id, at, all);
                }
            }
            if let Err(e) = p.end() {
                self.note(id, |_| true, json!({"status":"error","error":e.message,"canClose":true}));
                return Err(e);
            }
        }
        Ok(self.closed(id))
    }
    pub fn open_outside(&self) -> Vec<Value> {
        self.outs().iter().map(|s| &s.snap).filter(|s| restorable(s)).cloned().collect()
    }
    /// The end of the app also ends players that wait for the next stream.
    pub fn close_kept(&self) {
        let l: Vec<_> = self.outside.kept.lock().map(|mut k| k.drain().map(|(_, p)| p).collect()).unwrap_or_default();
        for p in l {
            if let Some(s) = self.outs().iter_mut().find(|s| s.snap["id"] == p.owner().as_str()) {
                s.asked = true;
            }
            let _ = p.end();
        }
    }
    fn position(&self, id: &str, at: f64, all: Option<f64>) {
        let s = self.note(id, |s| matches!(s["status"].as_str(), Some("launching" | "opened")), json!({"status":"playing"}));
        let mut v = json!({"sessionId":id,"positionSeconds":num(at.floor()),"durationSeconds":all.map(|d| num(d.floor()))});
        for (k, x) in s["contentInfo"].as_object().into_iter().flatten() {
            v[k] = x.clone();
        }
        self.desk.event("playback-position-update", v);
    }
    fn player_path(&self, k: Kind) -> String {
        if let Some(p) = self.desk.setting(&k.key("PLAYER_PATH")).as_str().map(str::trim).filter(|p| !p.is_empty()) {
            return p.into();
        }
        if k == Kind::Mpv {
            let p = runtime("MPV\\mpv.exe");
            return if exists(&p) { p.to_string_lossy().into_owned() } else { "mpv".into() };
        }
        let usual = ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(std::env::var_os).map(|d| PathBuf::from(d).join("VideoLAN\\VLC\\vlc.exe")).find(|p| exists(p)).map(|p| p.to_string_lossy().into_owned());
        usual.or_else(vlc_registry).or_else(|| self.outside.listed.lock().ok()?.clone()).unwrap_or_else(|| "vlc".into())
    }
    fn player_command(&self, k: Kind, file: &str, args: &[String]) -> Command {
        let mut c = Command::new(file);
        let ours = runtime("MPV\\mpv.exe");
        if k == Kind::Mpv && Path::new(file).to_string_lossy().eq_ignore_ascii_case(&ours.to_string_lossy()) {
            // The bundled MPV would write its cache and status beside its own verified files.
            let own = self.desk.data.join("MPV");
            if copy_new(&ours.with_file_name("portable_config"), &own).is_ok() {
                let (d, cache) = (own.display(), own.join("cache"));
                c.args([format!("--config-dir={d}"), format!("--gpu-shader-cache-dir={}", cache.display()), format!("--icc-cache-dir={}", cache.display()), format!("--watch-later-dir={}", own.join("watch_later").display())]);
            }
        }
        c.args(args);
        outside_env(&mut c);
        c
    }
    /// Starts a player and watches its end.
    fn run(&self, k: Kind, args: Vec<String>, line: Line, id: &str, keep: bool, http: Vec<(String, String)>) -> R<Arc<Proc>> {
        let file = self.player_path(k);
        let mut c = self.player_command(k, &file, &args);
        let pipes = k == Kind::Mpv;
        c.stdin(Stdio::null()).stdout(if pipes { Stdio::piped() } else { Stdio::null() }).stderr(if pipes { Stdio::piped() } else { Stdio::null() }).creation_flags(0x0800_0000);
        let mut child = match c.spawn() {
            Ok(c) => c,
            Err(e) => {
                let text = format!("Failed to start {} player: {e}", k.name());
                self.failed(id, "start-failed", &text);
                return Err(tag("start-failed", &format!("{text}. Make sure {} is installed and the path '{file}' is correct.", k.name())).into());
            }
        };
        let outs: Vec<Box<dyn Read + Send>> = child.stdout.take().map(|o| Box::new(o) as _).into_iter().chain(child.stderr.take().map(|o| Box::new(o) as _)).collect();
        for o in outs {
            let w = self.me();
            std::thread::spawn(move || {
                for l in BufReader::new(o).split(b'\n').map_while(Result::ok) {
                    let l = String::from_utf8_lossy(&l).trim().to_string();
                    let bad = ["Failed to open", "Error opening", "Protocol not found", "Connection refused", "error", "403", "404", "Errors when loading file"].iter().any(|t| l.contains(t));
                    if bad && !l.starts_with("AV:") && !l.starts_with("(Paused)") {
                        if let Some(w) = &w {
                            w.desk.event("player-error", json!({"player":"MPV","code":classify(&l),"error":l}));
                        }
                    }
                }
            });
        }
        let p = Arc::new(Proc { kind: k, child, line, owner: Mutex::new(id.into()), closing: AtomicBool::new(false), http: Mutex::new(http) });
        if keep {
            if let Ok(mut l) = self.outside.kept.lock() {
                l.insert(k.name(), p.clone());
            }
        }
        self.follow(id, &p);
        Ok(p)
    }
    fn forget(&self, p: &Arc<Proc>) {
        if let Ok(mut l) = self.outside.kept.lock() {
            l.retain(|_, x| !Arc::ptr_eq(x, p));
        }
    }
    /// Tells the page when the player ends.
    fn watch(&self, p: &Arc<Proc>) {
        let (Some(w), p) = (self.me(), p.clone()) else { return };
        std::thread::spawn(move || {
            p.ended(INFINITE);
            w.forget(&p);
            let (id, code) = (p.owner(), p.code());
            if code != 0 && !p.closing.load(SeqCst) && !w.asked_to_close(&id) && p.kind != Kind::App {
                let text = format!("{} player closed unexpectedly (exit code: {code})", p.kind.name());
                w.desk.event("player-error", json!({"player":p.kind.name(),"code":"closed-unexpectedly","error":text}));
                w.failed(&id, "closed-unexpectedly", &text);
            } else {
                w.closed(&id);
            }
        });
    }
    /// Position of a film, or whether a channel still plays.
    fn poll(&self, id: &str, p: &Arc<Proc>) {
        let (Some(w), id, p) = (self.me(), id.to_string(), p.clone()) else { return };
        let info = truthy(&self.external(&id)["contentInfo"]);
        if matches!(p.line, Line::None) {
            return;
        }
        std::thread::spawn(move || {
            let mut last = None;
            let step = match (&p.line, info) {
                (Line::Pipe(_), true) => 5000,
                _ => 2000,
            };
            loop {
                if p.ended(step) {
                    if let (Some((at, all)), true) = (last, p.kind == Kind::Vlc && p.owner() == id && w.external(&id)["status"] != "closed") {
                        w.position(&id, at, all);
                    }
                    return;
                }
                if !p.owns(&id) || !matches!(w.external(&id)["status"].as_str(), Some("launching" | "opened" | "playing")) {
                    return;
                }
                if info {
                    let now = match &p.line {
                        Line::Pipe(n) => mpv(n, json!(["get_property", "time-pos"])).and_then(|v| v.as_f64()).map(|at| (at, mpv(n, json!(["get_property", "duration"])).and_then(|v| v.as_f64()).filter(|d| *d > 0.))),
                        Line::Port(n) => {
                            let at = vlc_at(*n);
                            if at.is_none() && last.is_some() && vlc(*n, "status", |t| vlc_state(t).is_some()).as_deref().and_then(vlc_state) == Some("stopped") {
                                w.closed(&id);
                                return;
                            }
                            at
                        }
                        Line::None => None,
                    };
                    if let (Some((at, all)), true) = (now, p.owns(&id)) {
                        last = now;
                        w.position(&id, at, all);
                    }
                    continue;
                }
                let idle = match &p.line {
                    Line::Pipe(n) => mpv(n, json!(["get_property", "idle-active"])).and_then(|v| v.as_bool()),
                    Line::Port(n) => vlc(*n, "status", |t| vlc_state(t).is_some()).as_deref().and_then(vlc_state).map(|s| s == "stopped"),
                    Line::None => None,
                };
                if let (Some(i), true) = (idle, p.owns(&id)) {
                    w.note(&id, |s| s["playbackIdle"] != i, json!({"playbackIdle":i}));
                }
            }
        });
    }
    fn opened(&self, id: &str) -> Value {
        self.note(id, |s| s["status"] == "launching", json!({"status":"opened"}))
    }
    fn launch(&self, k: Kind, o: Value) -> R<Value> {
        let id = self.begin_session(if k == Kind::Vlc { "vlc" } else { "mpv" }, &o);
        let order = self.outside.count.load(SeqCst);
        let guide = o["launchId"].is_string() && !truthy(&o["contentInfo"]);
        let _turn = self.outside.turn.lock().unwrap_or_else(|e| e.into_inner());
        // A quick change of channels: only the newest one starts.
        if self.asked_to_close(&id) || guide && self.outs().iter().any(|s| s.snap["launchOrder"].as_u64() > Some(order) && s.snap["launchId"].is_string()) {
            return Ok(self.closed(&id));
        }
        let r = if k == Kind::Vlc { self.launch_vlc(&id, &o, guide) } else { self.launch_mpv(&id, &o, guide) };
        if let Err(e) = &r {
            let (code, text) = e.message.strip_prefix("[iptvcraft:external-player:").and_then(|t| t.split_once("] ")).unwrap_or(("start-failed", &e.message));
            self.note(&id, |s| s["status"] != "closed" && s["status"] != "error", json!({"status":"error","error":text,"errorCode":code,"canClose":false}));
        }
        r
    }
    fn kept(&self, k: Kind) -> R<Option<Arc<Proc>>> {
        let p = self.outside.kept.lock().ok().and_then(|l| l.get(k.name()).cloned());
        match p {
            Some(p) if p.closing.load(SeqCst) && !p.ended(3000) => Err(tag("previous-closing", CLOSING).into()),
            p => Ok(p.filter(|p| !p.ended(0))),
        }
    }
    /// The player now belongs to another session.
    fn hand_over(&self, p: &Arc<Proc>, id: &str) {
        let old = p.owner.lock().map(|mut o| std::mem::replace(&mut *o, id.into())).unwrap_or_default();
        if old != id {
            self.closed(&old);
        }
        self.follow(id, p);
    }
    fn launch_mpv(&self, id: &str, o: &Value, guide: bool) -> R<Value> {
        let url = js_text(&o["url"]);
        let h = http(&o["userAgent"], &o["referer"], &o["origin"], &o["headers"], self.portal_headers(&url));
        let own = arguments(&self.desk.setting("MPV_PLAYER_ARGUMENTS"));
        let reuse = self.desk.setting("MPV_REUSE_INSTANCE") == true;
        let start = o["startTime"].as_f64().filter(|t| *t > 0.);
        let title = o["title"].as_str().unwrap_or("");
        if let (true, Some(p)) = (reuse, self.kept(Kind::Mpv)?) {
            if let Line::Pipe(n) = &p.line {
                let mut f = Map::new();
                f.insert("start".into(), json!(start.map_or("0".into(), |t| num(t).to_string())));
                if !title.is_empty() {
                    f.insert("force-media-title".into(), json!(title));
                }
                let (http, before) = (h.mpv(), p.http.lock().map(|h| h.clone()).unwrap_or_default());
                f.extend(http.iter().map(|(k, v)| (k.clone(), json!(v))));
                // Headers of the previous stream must not reach another server.
                f.extend(before.iter().filter(|(k, _)| !http.iter().any(|(x, _)| x == k)).map(|(k, _)| (k.clone(), json!(""))));
                self.hand_over(&p, id);
                if guide {
                    self.note(id, |_| true, json!({"mediaLoaded":false,"reuseAvailable":true}));
                }
                if self.feed(id, &p, n, json!(["loadfile", url, "replace", -1, f]), guide) {
                    if let Ok(mut l) = p.http.lock() {
                        *l = http;
                    }
                    let v = self.opened(id);
                    self.poll(id, &p);
                    return Ok(v);
                }
                // It does not listen any more. A new one takes over.
                if let Ok(mut o) = p.owner.lock() {
                    o.clear();
                }
                p.end().map_err(|_| crate::db::Fail::from(tag("previous-closing", CLOSING)))?;
                self.forget(&p);
            }
        }
        let pipe = format!("\\\\.\\pipe\\iptvcraft-mpv-{}", uuid());
        let mut a = own.clone();
        a.extend([format!("--input-ipc-server={pipe}"), "--idle=yes".into(), "--ytdl=no".into()]);
        a.extend(self.style().mpv().into_iter().map(|(k, v)| format!("--{k}={v}")));
        if !own.iter().any(|x| x == "--force-window" || x == "--no-force-window" || x.starts_with("--force-window=")) {
            a.push("--force-window=yes".into());
        }
        // Sent through the pipe, headers can be changed for the next stream.
        let http = h.mpv();
        a.extend(http.iter().map(|(k, v)| format!("--{k}={v}")));
        if !title.is_empty() {
            a.push(format!("--force-media-title={title}"));
        }
        if let Some(t) = start {
            a.push(format!("--start={}", num(t)));
        }
        if !guide {
            a.push(url.clone());
        }
        let p = self.run(Kind::Mpv, a, Line::Pipe(pipe.clone()), id, reuse, http)?;
        self.watch(&p);
        if p.ended(100) {
            std::thread::sleep(Duration::from_millis(50));
            return Ok(self.external(id));
        }
        if guide {
            self.note(id, |s| s["status"] == "launching", json!({"mediaLoaded":false,"reuseAvailable":reuse}));
            if !self.feed(id, &p, &pipe, json!(["loadfile", url, "replace"]), true) {
                self.note(id, |s| s["mediaLoaded"] != true, json!({"playbackUnverified":true}));
            }
        }
        let v = self.opened(id);
        self.poll(id, &p);
        Ok(v)
    }
    /// Loads a stream over the pipe and, for the guide, notes whether it opened. False when nobody listens.
    fn feed(&self, id: &str, p: &Arc<Proc>, pipe: &str, c: Value, look: bool) -> bool {
        let (tx, rx) = std::sync::mpsc::channel();
        let (Some(w), id, p, pipe) = (self.me(), id.to_string(), p.clone(), pipe.to_string()) else { return false };
        std::thread::spawn(move || {
            let end = Instant::now() + Duration::from_secs(4);
            let mut m = loop {
                if let Some(m) = Mpv::open(&pipe) {
                    break m;
                }
                if Instant::now() > end || p.ended(50) {
                    return;
                }
            };
            if m.send(c).is_none() {
                return;
            }
            let (mut began, mut taken, mut old) = (Instant::now(), false, 0);
            while let Some(v) = m.line() {
                if v["request_id"] == 7 && v["event"].is_null() {
                    taken = v["error"] == "success";
                    old = v["data"]["playlist_entry_id"].as_i64().unwrap_or(0);
                    began = Instant::now();
                    let _ = tx.send(taken);
                    if !taken || !look {
                        return;
                    }
                    continue;
                }
                if !taken || !p.owns(&id) || began.elapsed() > Duration::from_secs(30) {
                    if !p.owns(&id) {
                        return;
                    }
                    continue;
                }
                match v["event"].as_str() {
                    Some("file-loaded") => {
                        w.note(&id, |s| !matches!(s["status"].as_str(), Some("closed" | "error")), json!({"mediaLoaded":true,"playbackIdle":false,"playbackUnverified":null}));
                        return;
                    }
                    Some("end-file") if v["reason"] != "redirect" && (old == 0 || v["playlist_entry_id"].as_i64().map_or(true, |n| n >= old)) => {
                        w.note(&id, |s| !matches!(s["status"].as_str(), Some("closed" | "error")), json!({"mediaLoaded":false,"playbackIdle":true}));
                        return;
                    }
                    _ => {}
                }
            }
        });
        rx.recv_timeout(Duration::from_secs(5)).unwrap_or(false)
    }
    fn launch_vlc(&self, id: &str, o: &Value, guide: bool) -> R<Value> {
        let url = js_text(&o["url"]);
        let mut h = http(&o["userAgent"], &o["referer"], &o["origin"], &o["headers"], self.portal_headers(&url));
        if guide && h.agent.as_ref().map_or(true, |a| a.trim().is_empty()) {
            h.agent = Some(super::load::AGENT.into());
        }
        let info = truthy(&o["contentInfo"]);
        let reuse = self.desk.setting("VLC_REUSE_INSTANCE") == true;
        let start = o["startTime"].as_f64().filter(|t| *t > 0.);
        let title = o["title"].as_str().unwrap_or("").replace(['\r', '\n'], " ");
        if let (true, Some(p)) = (reuse, self.kept(Kind::Vlc)?) {
            let taken = !guide && matches!(p.line, Line::Port(_)) && {
                let Line::Port(n) = p.line else { unreachable!() };
                let mut add = format!("add {url} :start-time={}", start.unwrap_or(0.).floor());
                for x in h.vlc(&title) {
                    add += " ";
                    add += &x;
                }
                let say = |c: &str| vlc(n, c, |t| t.contains('>')).is_some();
                !url.contains(char::is_whitespace) && say("clear") && {
                    self.hand_over(&p, id);
                    say(&add)
                } && start.map_or(true, |t| say(&format!("seek {}", t.floor())))
            };
            if taken {
                let v = self.opened(id);
                self.poll(id, &p);
                return Ok(v);
            }
            let old = p.owner();
            p.end().map_err(|_| crate::db::Fail::from(tag("previous-closing", CLOSING)))?;
            self.forget(&p);
            if old != id {
                self.closed(&old);
            }
        }
        // VLC for Windows has no private address for commands, so channels of the guide run without one.
        let port = if !guide && (info || reuse) { TcpListener::bind("127.0.0.1:0").ok().and_then(|l| l.local_addr().ok()).map(|a| a.port()) } else { None };
        let plain = || {
            let mut a = arguments(&self.desk.setting("VLC_PLAYER_ARGUMENTS"));
            a.extend(self.style().vlc());
            a.extend(["--ignore-config", "--no-media-library", "--no-qt-recentplay", "--no-qt-privacy-ask", "--no-one-instance", "--no-plugins-cache"].map(String::from));
            a
        };
        let tail = || {
            let mut a = vec![];
            if let Some(t) = start {
                a.push(format!("--start-time={}", num(t)));
            }
            a.push(url.clone());
            a.extend(h.vlc(&title));
            a
        };
        let mut a = plain();
        if let Some(n) = port {
            a.extend(["--extraintf=rc".into(), format!("--rc-host=127.0.0.1:{n}"), "--rc-quiet".into()]);
        }
        a.extend(tail());
        let mut p = self.run(Kind::Vlc, a, port.map_or(Line::None, Line::Port), id, reuse, vec![])?;
        // Some copies of VLC come without the remote control and end at once.
        if port.is_some() && p.ended(1500) && p.code() == 1 && !self.asked_to_close(id) {
            self.forget(&p);
            let mut a = plain();
            a.extend(tail());
            p = self.run(Kind::Vlc, a, Line::None, id, false, vec![])?;
            self.note(id, |_| true, json!({"playbackIdle":null,"reuseAvailable":false}));
        }
        self.watch(&p);
        if guide {
            self.note(id, |s| s["status"] == "launching", json!({"reuseAvailable":false,"mediaLoaded":false,"playbackUnverified":true,"mediaObservationUnavailable":true}));
        }
        let v = self.opened(id);
        self.poll(id, &p);
        Ok(v)
    }

    // The window behind "Open in external player"
    fn added(&self) -> Vec<String> {
        self.desk.setting("IPTVCRAFT_PLAYERS_ADDED").as_array().into_iter().flatten().filter_map(Value::as_str).filter(|p| Path::new(p).exists()).map(String::from).collect()
    }
    fn available(&self, given: &Value) -> Value {
        let of = |k: Kind, n: &str| {
            let p = given[n].as_str().map(str::trim).filter(|p| !p.is_empty()).map(String::from);
            available(p.unwrap_or_else(|| if given[n].is_string() && k == Kind::Mpv { runtime("MPV\\mpv.exe").to_string_lossy().into_owned() } else { self.player_path(k) }))
        };
        json!({"mpv":of(Kind::Mpv, "mpv"),"vlc":of(Kind::Vlc, "vlc")})
    }
    fn apps(&self) -> R<Value> {
        let extra = self.added();
        let mut have = self.available(&Value::Null);
        let mut paths = vec![self.player_path(Kind::Vlc), self.player_path(Kind::Mpv)];
        paths.extend(extra.iter().cloned());
        let found = crate::apps::list(&json!({"paths":paths}))?;
        let apps = found["apps"].as_array().cloned().unwrap_or_default();
        if have["vlc"] != true {
            if let Some(p) = apps.iter().filter_map(|a| a["path"].as_str()).find(|p| base(p) == "vlc.exe") {
                if let Ok(mut l) = self.outside.listed.lock() {
                    *l = Some(p.into());
                }
                have = self.available(&Value::Null);
            }
        }
        let mut next: Vec<App> = vec![];
        let mut add = |a: App| {
            if !next.iter().any(|x| x.id == a.id) {
                next.push(a);
            }
        };
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        // The first app is the one Windows opens videos with.
        for (i, a) in apps.iter().enumerate() {
            let path = a["path"].as_str();
            let b = base(path.unwrap_or(""));
            let own = if have["vlc"] == true && b == "vlc.exe" { Some("vlc") } else if have["mpv"] == true && b == "mpv.exe" { Some("mpv") } else { None };
            let id = own.map(String::from).unwrap_or_else(|| path.map_or_else(|| format!("app:{}", text(&a["key"])), |p| format!("exe:{}", p.to_lowercase())));
            add(App { id, name: if own == Some("mpv") { "MPV".into() } else { text(&a["name"]) }, icon: a["icon"].clone(), path: path.map(String::from), key: text(&a["key"]), standard: i == 0 });
        }
        for (k, name, i) in [("vlc", "VLC media player", 0), ("mpv", "MPV", 1)] {
            if have[k] == true {
                add(App { id: k.into(), name: name.into(), icon: found["icons"][i].clone(), path: None, key: String::new(), standard: false });
            }
        }
        for (i, p) in extra.iter().enumerate() {
            let n = p.rsplit(['\\', '/']).next().unwrap_or(p);
            add(App { id: format!("exe:{}", p.to_lowercase()), name: if n.to_lowercase().ends_with(".exe") { n[..n.len() - 4].into() } else { n.into() }, icon: found["icons"][i + 2].clone(), path: Some(p.clone()), key: String::new(), standard: false });
        }
        let has = |k: &str| Some(self.desk.setting(k)).filter(|id| next.iter().any(|a| *id == a.id.as_str())).unwrap_or_default();
        let out = json!({"apps":next.iter().map(|a| json!({"id":a.id,"name":a.name,"icon":a.icon,"standard":a.standard})).collect::<Vec<_>>(),"always":has("IPTVCRAFT_PLAYER_ALWAYS"),"last":has("IPTVCRAFT_PLAYER_LAST")});
        if let Ok(mut k) = self.outside.known.lock() {
            *k = next;
        }
        Ok(out)
    }
    fn app(&self, id: &str) -> Option<App> {
        self.outside.known.lock().ok()?.iter().find(|a| a.id == id).cloned()
    }
    fn browse(&self) -> R<Value> {
        let v = self.choose(json!({"title":"Choose a player","filters":[{"name":"Programs","extensions":["exe"]}]}));
        let Some(f) = v.as_str().filter(|f| f.to_lowercase().ends_with(".exe")) else { return Ok(Value::Null) };
        let own = match base(f).as_str() {
            "vlc.exe" => Some(("vlc", Kind::Vlc)),
            "mpv.exe" => Some(("mpv", Kind::Mpv)),
            _ => None,
        };
        // A VLC or MPV chosen by hand gets the full launch when there is none yet.
        if let Some((n, k)) = own.filter(|(n, _)| self.app(n).is_none()) {
            self.desk.keep(&k.key("PLAYER_PATH"), json!(f));
            self.apps()?;
            if self.app(n).is_some() {
                return Ok(json!(n));
            }
        }
        let mut l = vec![f.to_string()];
        l.extend(self.added().into_iter().filter(|p| !p.eq_ignore_ascii_case(f)));
        l.truncate(20);
        self.desk.keep("IPTVCRAFT_PLAYERS_ADDED", json!(l));
        self.apps()?;
        let known = self.outside.known.lock().map(|k| k.iter().find(|a| a.path.as_ref().is_some_and(|p| p.eq_ignore_ascii_case(f))).map(|a| a.id.clone())).unwrap_or(None);
        Ok(json!(known.or(own.map(|o| o.0.to_string()))))
    }
    fn open_app(&self, id: &str, o: Value) -> R<Value> {
        if self.app(id).is_none() {
            self.apps()?;
        }
        let a = self.app(id).filter(|a| a.path.is_some() || !a.key.is_empty()).ok_or("This player is no longer installed")?;
        let url = js_text(&o["url"]);
        let real = url.split_once("://").is_some_and(|(s, r)| ["http", "https", "rtsp", "rtsps", "rtmp", "rtmps", "rtp", "udp", "mms", "mmsh"].contains(&s.to_lowercase().as_str()) && !r.is_empty() && !r.contains(|c: char| c.is_whitespace() || c == '"'));
        if !real {
            return Err("This address cannot be opened in another app".into());
        }
        let sid = self.begin_session("mpv", &o);
        self.note(&sid, |_| true, json!({"app":a.name}));
        let go = || -> R<Value> {
            let Some(path) = &a.path else {
                let f = std::env::temp_dir().join(format!("iptvcraft-{}.m3u8", super::random::<8>().iter().map(|b| format!("{b:02x}")).collect::<String>()));
                let title = o["title"].as_str().filter(|t| !t.is_empty()).unwrap_or("IPTVCraft").replace(['\r', '\n'], " ");
                std::fs::write(&f, format!("#EXTM3U\r\n#EXTINF:-1,{title}\r\n{url}\r\n"))?;
                // It holds the address of the stream.
                let gone = f.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(60));
                    let _ = std::fs::remove_file(gone);
                });
                crate::apps::launch(&json!({"key":a.key,"file":f}))?;
                // Windows runs store apps itself, so there is no process to follow or to stop.
                self.opened(&sid);
                return Ok(self.closed(&sid));
            };
            // Two players take the position to continue from.
            let s = o["startTime"].as_f64().unwrap_or(0.).max(0.) as u64;
            let at = format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60);
            let exe = base(path);
            let mut c = Command::new(path);
            c.arg(&url);
            if s > 0 && exe.starts_with("mpc-") {
                c.args(["/startpos", &at]);
            } else if s > 0 && exe.starts_with("potplayer") {
                c.arg(format!("/seek={at}"));
            }
            outside_env(&mut c);
            c.current_dir(Path::new(path).parent().unwrap_or(Path::new("C:\\"))).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            let p = Arc::new(Proc { kind: Kind::App, child: c.spawn()?, line: Line::None, owner: Mutex::new(sid.clone()), closing: AtomicBool::new(false), http: Default::default() });
            self.follow(&sid, &p);
            self.watch(&p);
            Ok(self.opened(&sid))
        };
        go().inspect_err(|e| self.failed(&sid, "start-failed", &e.message))
    }
    /// Playlists that an earlier run left.
    pub fn tidy_outside() {
        for e in std::fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() {
            if is_playlist(&e.file_name().to_string_lossy()) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    pub fn outside(&self, channel: &str, a: &[Value]) -> R<Value> {
        let request = |a: &[Value]| {
            let k = ["url", "title", "thumbnail", "userAgent", "referer", "origin", "contentInfo", "startTime", "headers", "launchId", "requestId"];
            Value::Object(k.iter().enumerate().map(|(i, k)| (k.to_string(), a.get(i).cloned().unwrap_or_default())).collect())
        };
        let kind = if channel.contains("VLC") { Kind::Vlc } else { Kind::Mpv };
        match channel {
            "GET_EXTERNAL_PLAYER_AVAILABILITY" => return Ok(self.available(&a[0])),
            "OPEN_MPV_PLAYER" | "OPEN_VLC_PLAYER" => return self.launch(kind, request(a)),
            "SET_MPV_PLAYER_PATH" | "SET_VLC_PLAYER_PATH" => self.desk.keep(&kind.key("PLAYER_PATH"), json!(a[0].as_str().unwrap_or("").trim())),
            "SET_MPV_REUSE_INSTANCE" | "SET_VLC_REUSE_INSTANCE" => {
                self.desk.keep(&kind.key("REUSE_INSTANCE"), a[0].clone());
                if !truthy(&a[0]) {
                    if let Some(p) = self.kept(kind).ok().flatten() {
                        if let Some(s) = self.outs().iter_mut().find(|s| s.snap["id"] == p.owner().as_str()) {
                            s.asked = true;
                        }
                        p.end()?;
                    }
                }
            }
            "CLOSE_EXTERNAL_PLAYER_SESSION" => return self.close_outside(&js_text(&a[0])),
            "LIST_EXTERNAL_PLAYER_SESSIONS" => return Ok(json!(self.open_outside())),
            "craft:apps" => return self.apps(),
            "craft:app-remember" => {
                let id = a[0].as_str().unwrap_or("");
                if !a[0].is_null() && self.app(id).is_none() {
                    return Err("Unknown player".into());
                }
                if !id.is_empty() {
                    self.desk.keep("IPTVCRAFT_PLAYER_LAST", json!(id));
                }
                self.desk.keep("IPTVCRAFT_PLAYER_ALWAYS", json!(if truthy(&a[1]) { id } else { "" }));
            }
            "craft:app-browse" => return self.browse(),
            _ => return self.open_app(&js_text(&a[0]), request(&a[1..])),
        }
        super::undefined()
    }
}
#[test]
fn rules() {
    let h = http(&json!("A"), &Value::Null, &json!("http://o"), &json!({"X":"1,2","Referer":"r"}), Map::new());
    assert_eq!(h.mpv(), [("user-agent".into(), "A".into()), ("referrer".into(), "r".into()), ("http-header-fields".into(), "Origin: http://o,X: 1\\,2,Referer: r".to_string())]);
    assert_eq!(vlc_state("status change: ( state playing )\r\n> "), Some("playing"));
    assert_eq!(vlc_state("( new input: http://h/a )\n( state stopped )\n"), Some("stopped"));
    assert_eq!(vlc_number("> 15\r\n> "), Some(15.));
    assert!(is_playlist("iptvcraft-0123456789abcdef.m3u8") && !is_playlist("iptvcraft-x.m3u8"));
    assert_eq!(uuid().len(), 36);
    assert_eq!(classify("HTTP error 403 Forbidden"), "access-denied");
}
