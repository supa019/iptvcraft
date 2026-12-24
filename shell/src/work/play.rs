//! The embedded player sessions of the page: state, reconnects and recordings. The libmpv windows are in video.rs.
use super::{millis, Work};
use crate::{
    db::{Fail, R},
    desk::{js_text, truthy},
    when,
};
use serde_json::{json, Map, Value};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{mpsc::Sender, Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

const TRIES: u32 = 6;
const STABLE: Duration = Duration::from_secs(30);
/// Options that would take the player out of its window.
const FORBIDDEN: [&str; 9] = ["wid", "vo", "force-window", "input-ipc-server", "idle", "keep-open", "config", "include", "terminal"];

#[derive(Default)]
struct Rec {
    active: bool,
    path: Option<String>,
    began: Option<String>,
}
impl Rec {
    fn json(&self) -> Value {
        let mut v = json!({"active":self.active});
        if let Some(p) = &self.path {
            v["targetPath"] = json!(p);
        }
        if let (true, Some(b)) = (self.path.is_some(), &self.began) {
            v["startedAt"] = json!(b);
        }
        v
    }
}
#[derive(Default)]
struct Reconnect {
    on: bool,
    playback: Option<Value>,
    played: bool,
    attempts: u32,
    since: Option<Instant>,
    flying: bool,
    last: Option<f64>,
    reported: bool,
    resumed: Option<f64>,
    due: Option<Instant>,
    again: Option<Value>,
    pending: Option<Value>,
}
impl Reconnect {
    fn cancel(&mut self) {
        self.due = None;
        self.flying = false;
        self.pending = None;
    }
}
struct Session {
    // What the player reports.
    status: &'static str,
    error: String,
    props: Value,
    tracks: Vec<Value>,
    chapters: Vec<Value>,
    rejected: Value,
    loads: i32,
    volume: f64,
    url: String,
    name: String,
    live: bool,
    rec: Rec,
    from: String,
    sub_pos: i64,
    /// Stopped for another device. Only a new request of the page starts it again.
    held: bool,
    // What the page knows.
    title: String,
    began: String,
    key: String,
    last: Option<&'static str>,
    link: Reconnect,
    asked: Option<Value>,
    was_recording: bool,
    lost_recording: bool,
    restart_recording: bool,
    subtitle: Option<String>,
    restore_subtitle: bool,
}
/// One recording on its way into the library.
struct Entry {
    session: String,
    path: String,
    row: Arc<OnceLock<Option<i64>>>,
    seen: bool,
    interrupted: bool,
    stopping: bool,
    settle: Option<(Instant, &'static str)>,
    fallback: Option<Instant>,
}
type Job = Box<dyn FnOnce() + Send>;
#[derive(Default)]
pub struct Play {
    all: Mutex<State>,
    /// Changes of the recordings table, one after the other.
    jobs: Mutex<Option<Sender<Job>>>,
    /// Rows that are written right now.
    open: Mutex<Vec<Arc<OnceLock<Option<i64>>>>>,
}
#[derive(Default)]
struct State {
    next: u64,
    sessions: BTreeMap<String, Session>,
    entries: Vec<Entry>,
    ticking: bool,
}
pub fn knows(channel: &str) -> bool {
    channel.starts_with("EMBEDDED_MPV_") && !matches!(channel, "EMBEDDED_MPV_SUPPORT" | "EMBEDDED_MPV_PREPARE") || channel == "craft:media" || matches!(channel, "RECORDINGS_STOP" | "RECORDINGS_REMOVE" | "RECORDINGS_UPDATE_PROGRAMS" | "RECORDINGS_REVEAL_FILE" | "RECORDINGS_PLAY_FILE")
}
fn num(p: &Value, k: &str) -> Option<f64> {
    let t = p[k].as_str()?.trim();
    let n = t.bytes().take_while(|b| b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'+' | b'e' | b'E')).count();
    t[..n].parse::<f64>().ok().filter(|v| v.is_finite())
}
fn yes(p: &Value, k: &str) -> bool {
    p[k] == "yes"
}
fn text(v: f64) -> String {
    crate::db::num(v).to_string()
}
fn quote(v: &str) -> String {
    format!("%{}%{v}", v.len())
}
fn live(p: &Value) -> bool {
    p["isLive"].as_bool().unwrap_or(!truthy(&p["contentInfo"]))
}
/// mpv reports the ratio as a number. The player menu uses names.
fn aspect(p: &Value) -> String {
    const NAMES: [(&str, f64); 8] = [("16:9", 16. / 9.), ("4:3", 4. / 3.), ("21:9", 21. / 9.), ("16:10", 1.6), ("1:1", 1.), ("2.35:1", 2.35), ("2.39:1", 2.39), ("1.85:1", 1.85)];
    match num(p, "video-aspect-override") {
        Some(n) if n > 0. => NAMES.iter().find(|(_, r)| (r - n).abs() < 0.004).map_or_else(|| js_text(&p["video-aspect-override"]), |(t, _)| t.to_string()),
        _ => "no".into(),
    }
}
fn early_end(at: f64, all: Option<f64>) -> bool {
    all.is_some_and(|d| d > 0. && d - at > (d * 0.01).max(10.))
}
/// Options of the user, one per line, behind the network defaults.
fn extra(v: &Value) -> Vec<(String, String)> {
    let mut out = vec![("network-timeout".to_string(), "10".to_string()), ("demuxer-lavf-o".into(), "reconnect=1,reconnect_delay_max=5".into())];
    for line in v.as_str().unwrap_or("").lines() {
        let Some((k, v)) = line.trim().split_once('=') else { continue };
        let (k, v) = (k.trim().trim_start_matches("--"), v.trim());
        let good = k.starts_with(|c: char| c.is_ascii_alphanumeric()) && k.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
        if good && !v.is_empty() && !FORBIDDEN.contains(&k) {
            out.push((k.into(), v.into()));
        }
    }
    out
}
fn chapters(list: &[Value]) -> Vec<Value> {
    list.iter()
        .filter_map(|c| {
            let at = c["time"].as_f64().filter(|t| *t >= 0.)?;
            let t: String = c["title"].as_str().unwrap_or("").trim().chars().take(256).collect();
            Some(if t.trim().is_empty() { json!({"timeSeconds":at}) } else { json!({"timeSeconds":at,"title":t.trim()}) })
        })
        .take(256)
        .collect()
}
impl Session {
    fn tracks(&self, kind: &str) -> Vec<Value> {
        self.tracks
            .iter()
            .filter(|t| t["type"] == kind)
            .map(|t| {
                let mut o = json!({"id":t["id"],"selected":t["selected"],"defaultTrack":t["default"],"forced":t["forced"]});
                for (from, to) in [("title", "title"), ("lang", "language")] {
                    if truthy(&t[from]) {
                        o[to] = t[from].clone();
                    }
                }
                o
            })
            .collect()
    }
    fn position(&self) -> Option<f64> {
        num(&self.props, "time-pos")
    }
    fn payload(&self, id: &str) -> Value {
        let p = &self.props;
        let mut stats = Map::new();
        for (k, name) in [("fps", "estimated-vf-fps"), ("videoBitrateBps", "video-bitrate"), ("audioBitrateBps", "audio-bitrate"), ("audioSampleRateHz", "audio-params/samplerate"), ("bufferedAheadSeconds", "demuxer-cache-duration")] {
            if let Some(v) = num(p, name) {
                stats.insert(k.into(), crate::db::num(v));
            }
        }
        for (k, name) in [("videoCodec", "video-format"), ("audioCodec", "audio-codec-name"), ("audioChannels", "audio-params/channels"), ("container", "file-format")] {
            if truthy(&p[name]) {
                stats.insert(k.into(), p[name].clone());
            }
        }
        let drops: Vec<f64> = ["frame-drop-count", "decoder-frame-drop-count"].iter().filter_map(|k| num(p, k)).collect();
        if !drops.is_empty() {
            stats.insert("droppedFrames".into(), crate::db::num(drops.iter().sum()));
        }
        let (audio, subs) = (self.tracks("audio"), self.tracks("sub"));
        let chosen = |l: &[Value]| l.iter().find(|t| t["selected"] == true).map_or(Value::Null, |t| t["id"].clone());
        let whole = |v: f64| crate::db::num(v.floor().max(0.));
        let mut o = json!({
            "id":id,"title":self.title,"streamUrl":self.url,"status":self.status,
            "positionSeconds":whole(self.position().unwrap_or(0.)),"durationSeconds":num(p, "duration").map(whole),
            "volume":num(p, "volume").map_or(self.volume, |v| v / 100.),
            "selectedAudioTrackId":chosen(&audio),"audioTracks":audio,"selectedSubtitleTrackId":chosen(&subs),"subtitleTracks":subs,
            "chapters":chapters(&self.chapters),"playbackSpeed":num(p, "speed").unwrap_or(1.),"aspectOverride":aspect(p),
            "recording":self.rec.json(),"startedAt":self.began,
        });
        if !stats.is_empty() {
            o["stats"] = Value::Object(stats);
        }
        if !self.error.is_empty() {
            o["error"] = json!(self.error);
        }
        o
    }
    /// Watches for a lost stream. Some when a new attempt is planned.
    fn observe(&mut self, at: f64, all: Option<f64>, before: Option<&str>) -> Option<Value> {
        let (now, l, status) = (Instant::now(), &mut self.link, self.status);
        if matches!(status, "playing" | "paused") {
            if at > 0. {
                l.last = Some(at);
                l.reported = true;
            } else if l.reported {
                l.last = Some(0.);
            }
            if l.resumed.is_some_and(|r| at > r + 5.) {
                l.resumed = None;
            }
        }
        if status == "playing" {
            l.played = true;
            match l.since {
                None => l.since = Some(now),
                Some(t) if l.attempts > 0 && now - t >= STABLE => l.attempts = 0,
                _ => {}
            }
            l.cancel();
            return None;
        }
        l.since = None;
        if status == "loading" {
            return l.pending.clone();
        }
        let is_live = l.playback.as_ref().is_some_and(live);
        // A film that ends well before its end was cut off.
        let dropped = status == "ended" && l.playback.is_some() && {
            let p = if at > 0. { Some(at) } else { l.last };
            p.is_some_and(|p| early_end(p, all) && l.resumed.map_or(true, |r| p > r + 5.))
        };
        if status != "error" && !(status == "ended" && is_live) && !dropped {
            if status == "paused" {
                l.played = false;
            }
            l.cancel();
            return None;
        }
        if before == Some(status) && !l.flying || l.due.is_some() {
            return l.pending.clone();
        }
        l.flying = false;
        self.schedule()
    }
    fn schedule(&mut self) -> Option<Value> {
        let l = &mut self.link;
        let Some(p) = l.playback.clone().filter(|_| l.on && l.played && l.attempts < TRIES) else {
            l.pending = None;
            return None;
        };
        let wait = (2000u64 << l.attempts).min(30_000);
        let mut p = p;
        if let (false, Some(at)) = (live(&p), l.last) {
            p["startTime"] = crate::db::num(at);
        }
        l.again = Some(p);
        l.due = Some(Instant::now() + Duration::from_millis(wait));
        l.pending = Some(json!({"attempt":l.attempts + 1,"maxAttempts":TRIES,"nextAttemptAt":when::iso(when::now() + wait as i64)}));
        l.pending.clone()
    }
}
fn missing(id: &str) -> Fail {
    format!("Embedded MPV session \"{id}\" was not found.").into()
}
fn file_name(title: &str) -> String {
    let t: String = title.chars().map(|c| if "<>:\"/\\|?*".contains(c) || (c as u32) < 32 { '_' } else { c }).collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let t: String = t.chars().take(120).collect();
    if t.is_empty() { "IPTVCraft recording".into() } else { t }
}
enum Probe {
    Size(u64),
    Missing,
    Unknown,
}
/// A sleeping disk holds up nothing for longer than three seconds.
fn probe(path: &str) -> (Probe, Option<i64>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let p = PathBuf::from(path);
    std::thread::spawn(move || tx.send(p.metadata()));
    match rx.recv_timeout(Duration::from_secs(3)) {
        Ok(Ok(m)) if m.is_file() => (Probe::Size(m.len()), m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64)),
        Ok(Ok(_)) => (Probe::Missing, None),
        Ok(Err(e)) if matches!(e.raw_os_error(), Some(2 | 3 | 267)) => (Probe::Missing, None),
        _ => (Probe::Unknown, None),
    }
}
/// True when another running copy of this app wrote the row.
fn foreign(pid: i64, since: &str) -> bool {
    use windows_sys::Win32::{Foundation::*, System::Threading::*};
    if pid <= 0 || pid == std::process::id() as i64 {
        return false;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid as u32);
        if h.is_null() {
            return GetLastError() == ERROR_ACCESS_DENIED;
        }
        let (mut code, mut name, mut n) = (0, [0u16; 1024], 1024);
        GetExitCodeProcess(h, &mut code);
        let named = QueryFullProcessImageNameW(h, 0, name.as_mut_ptr(), &mut n) != 0;
        let mut t: [FILETIME; 4] = std::mem::zeroed();
        let timed = {
            let p = t.as_mut_ptr();
            GetProcessTimes(h, p, p.add(1), p.add(2), p.add(3)) != 0
        };
        CloseHandle(h);
        let file = String::from_utf16_lossy(&name[..n as usize]).to_lowercase();
        let base = file.rsplit('\\').next().unwrap_or("");
        let ours = !named || ["iptvcraft", "iptvnator", "electron", "node.exe"].iter().any(|k| base.contains(k));
        let began = (((t[0].dwHighDateTime as i64) << 32 | t[0].dwLowDateTime as i64) / 10_000) - 11_644_473_600_000;
        // The number was given to a younger process.
        let later = timed && when::parse(since).is_some_and(|s| began > s + 5000);
        code == STILL_ACTIVE as u32 && ours && !later
    }
}
impl Work {
    fn push(&self, op: &str, id: &str, mut v: Value) {
        v["op"] = json!(op);
        v["id"] = json!(id);
        self.video.push(v);
    }
    fn command(&self, id: &str, c: &[&str]) {
        self.push("command", id, json!({"command":c}));
    }
    fn set(&self, id: &str, k: &str, v: &str) {
        self.command(id, &["set", k, v]);
    }
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.play.all.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// The state that video.rs reads from the player.
    pub fn video_state(&self, id: &str, r: Result<Value, String>) {
        let mut st = self.state();
        let Some(s) = st.sessions.get_mut(id).filter(|s| !s.held) else { return };
        let mut v = match r {
            Ok(v) => v,
            Err(e) => {
                s.status = "error";
                s.error = e;
                return;
            }
        };
        for e in v["events"].as_array().into_iter().flatten() {
            match e["id"].as_i64() {
                Some(6) => (s.status, s.error) = ("loading", String::new()),
                Some(8) => (s.status, s.error) = ("playing", String::new()),
                Some(7) => {
                    match e["reason"].as_i64() {
                        Some(4) => {
                            s.status = "error";
                            s.error = e["error"].as_str().filter(|t| !t.is_empty()).unwrap_or("Embedded MPV playback ended with an error.").into();
                        }
                        Some(0) => s.status = "ended",
                        Some(5) => s.status = "loading",
                        _ if s.loads <= 1 => s.status = "idle",
                        _ => {}
                    }
                    s.loads = (s.loads - 1).max(0);
                }
                _ => {}
            }
        }
        s.props = v["props"].take();
        if yes(&s.props, "eof-reached") {
            s.status = "ended";
        } else if matches!(s.status, "playing" | "paused" | "ended") {
            s.status = if yes(&s.props, "pause") { "paused" } else { "playing" };
        }
        let list = |v: Value| if let Value::Array(l) = v { l } else { vec![] };
        s.tracks = list(v["tracks"].take());
        s.chapters = list(v["chapters"].take());
        s.rejected = v["rejected"].take();
    }
    fn play_load(&self, id: &str, s: &mut Session, p: &Value) -> R<()> {
        if s.held {
            return Err(s.error.clone().into());
        }
        let url = p["streamUrl"].as_str().filter(|u| !u.is_empty()).ok_or("Embedded MPV playback requires a stream URL.")?;
        if s.rec.active {
            self.end_recording(id, s);
        }
        let mut o: Vec<String> = vec![];
        for (k, name) in [("title", "force-media-title"), ("userAgent", "user-agent"), ("referer", "referrer")] {
            if let Some(t) = p[k].as_str().filter(|t| !t.is_empty()) {
                o.push(format!("{name}={}", quote(t)));
            }
        }
        if let Some(at) = p["startTime"].as_f64().filter(|t| *t >= 0.) {
            o.push(format!("start={}", quote(&text(at))));
        }
        let heads: Vec<String> = p["headers"].as_object().into_iter().flatten().filter(|(k, v)| !k.is_empty() && (v.is_number() || v.as_str().is_some_and(|t| !t.is_empty()))).map(|(k, v)| format!("{k}: {}", js_text(v)).replace(',', "\\,")).collect();
        if !heads.is_empty() {
            o.push(format!("http-header-fields={}", quote(&heads.join(","))));
        }
        s.url = url.into();
        s.name = js_text(&p["title"]);
        if p["title"].is_null() {
            s.name.clear();
        }
        s.live = live(p);
        s.status = "loading";
        s.error.clear();
        s.loads += 1;
        s.rec = Rec::default();
        s.tracks.clear();
        s.chapters.clear();
        s.props = json!({});
        self.command(id, &["loadfile", url, "replace", "-1", &o.join(",")]);
        Ok(())
    }
    /// Sends the state to the page when it changed. Follow-up work goes to `later`.
    fn refresh(&self, st: &mut State, id: &str) -> Value {
        let Some(s) = st.sessions.get_mut(id) else { return Value::Null };
        let mut p = s.payload(id);
        let before = s.last.replace(s.status);
        let again = s.observe(p["positionSeconds"].as_f64().unwrap_or(0.), p["durationSeconds"].as_f64(), before);
        let active = s.rec.active;
        if let Some(a) = again {
            p["reconnect"] = a;
            if s.asked.is_some() && !s.restart_recording && (active || s.was_recording && matches!(before, Some("playing" | "paused"))) {
                s.lost_recording = true;
            }
        } else if s.status == "playing" && before != Some("playing") {
            s.lost_recording = false;
            if std::mem::take(&mut s.restart_recording) {
                self.later(id, |w, id| {
                    let mut st = w.state();
                    if let Some(o) = st.sessions.get(id).and_then(|s| s.asked.clone()) {
                        let _ = w.record(&mut st, id, &o);
                    }
                });
            }
            if std::mem::take(&mut s.restore_subtitle) {
                self.later(id, |w, id| {
                    let mut st = w.state();
                    let Some(s) = st.sessions.get_mut(id) else { return };
                    match &s.subtitle {
                        Some(f) if Path::new(f).exists() => w.command(id, &["sub-add", f, "select"]),
                        _ => s.subtitle = None,
                    }
                });
            }
        }
        s.was_recording = active;
        let key = p.to_string();
        let news = s.key != key;
        p["updatedAt"] = json!(when::iso_now());
        if news {
            s.key = key;
            self.publish(st, &p);
        }
        self.wake(st.sessions.values().any(|s| s.last == Some("playing")));
        p
    }
    fn later(&self, id: &str, f: impl FnOnce(&Work, &str) + Send + 'static) {
        let (Some(w), id) = (self.me(), id.to_string()) else { return };
        std::thread::spawn(move || f(&w, &id));
    }
    fn publish(&self, st: &mut State, p: &Value) {
        self.watch_recording(st, p);
        self.desk.event("EMBEDDED_MPV_SESSION_UPDATE", p.clone());
    }
    /// Twice a second while something plays or a recording is not settled.
    fn tick(&self, st: &mut State) {
        if std::mem::replace(&mut st.ticking, true) {
            return;
        }
        let Some(w) = self.me() else { return };
        let _ = std::thread::Builder::new().name("players".into()).spawn(move || loop {
            std::thread::sleep(millis(500));
            let mut st = w.state();
            for id in st.sessions.keys().cloned().collect::<Vec<_>>() {
                w.reload(&mut st, &id);
                w.refresh(&mut st, &id);
            }
            w.settle(&mut st);
            if st.sessions.is_empty() && st.entries.is_empty() {
                st.ticking = false;
                return;
            }
        });
    }
    /// The planned attempt after a lost stream.
    fn reload(&self, st: &mut State, id: &str) {
        let Some(s) = st.sessions.get_mut(id).filter(|s| s.link.due.is_some_and(|d| Instant::now() >= d)) else { return };
        s.link.due = None;
        let Some(p) = s.link.again.take() else { return };
        s.link.attempts += 1;
        s.link.flying = true;
        let broke = s.lost_recording && s.asked.is_some();
        if broke {
            s.restart_recording = true;
            s.lost_recording = false;
        }
        s.restore_subtitle |= s.subtitle.is_some();
        match self.play_load(id, s, &p) {
            Ok(()) => {
                self.set(id, "pause", "no");
                s.link.resumed = p["startTime"].as_f64();
            }
            Err(_) => {
                s.link.flying = false;
                if !s.held {
                    s.schedule();
                }
            }
        }
        if broke {
            if let Some(e) = st.entries.iter_mut().rev().find(|e| e.session == id && !e.stopping) {
                e.interrupted = true;
                e.settle = Some((Instant::now() + millis(2500), "interrupted"));
            }
        }
    }

    // Recordings
    fn end_recording(&self, id: &str, s: &mut Session) {
        self.set(id, "stream-record", "");
        self.push("finish", id, json!({"file":s.rec.path,"start":s.from}));
        s.rec.active = false;
    }
    fn record(&self, st: &mut State, id: &str, o: &Value) -> R<()> {
        let s = st.sessions.get_mut(id).ok_or_else(|| missing(id))?;
        let dir = o["directory"].as_str().map(str::trim).filter(|d| !d.is_empty()).map_or_else(|| self.desk.data.join("Downloads"), PathBuf::from);
        std::fs::create_dir_all(&dir).map_err(|e| Fail::from(e.to_string()))?;
        let channel = [o["title"].as_str().unwrap_or(""), &s.title].into_iter().find(|t| !t.is_empty()).unwrap_or("IPTVCraft recording").to_string();
        if s.rec.active {
            return Err("A recording is already active.".into());
        }
        let base = format!("{}-{}", file_name(&channel), when::local_stamp());
        let mut n = 1;
        let path = loop {
            let p = dir.join(if n == 1 { format!("{base}.ts") } else { format!("{base}-{n}.ts") });
            match std::fs::File::create_new(&p) {
                Ok(_) => break p,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
                Err(e) => return Err(e.to_string().into()),
            }
        };
        let path = path.to_string_lossy().into_owned();
        self.set(id, "stream-record", &path);
        s.from = s.props["time-pos"].as_str().filter(|t| !t.is_empty()).unwrap_or("0").into();
        let began = when::iso_now();
        s.rec = Rec { active: true, path: Some(path.clone()), began: Some(began.clone()) };
        s.asked = Some(o.clone());
        // A recording that is replaced settles as usual.
        if let Some(e) = st.entries.iter_mut().rev().find(|e| e.session == id && e.settle.is_none()) {
            e.settle = Some((Instant::now() + millis(1500), if e.interrupted { "interrupted" } else { "completed" }));
        }
        let row: Arc<OnceLock<Option<i64>>> = Default::default();
        st.entries.push(Entry { session: id.into(), path: path.clone(), row: row.clone(), seen: false, interrupted: false, stopping: false, settle: None, fallback: None });
        if let Ok(mut l) = self.play.open.lock() {
            l.push(row.clone());
        }
        let m = &o["metadata"];
        let p = &m["currentProgram"];
        let name = m["channelName"].as_str().map(str::trim).filter(|t| !t.is_empty()).unwrap_or(&channel);
        let args = [json!(id), json!(std::process::id()), json!(path), json!(name), m["channelLogoUrl"].clone(), m["playlistId"].clone(), m["playlistName"].clone(), m["sourceType"].clone(), m["epgChannelId"].clone(), p["title"].clone(), p["description"].clone(), p["start"].clone(), p["stop"].clone(), json!(began)];
        self.job(move |w| {
            let done = w.desk.writer().and_then(|db| {
                db.run("INSERT INTO recordings(session_id,owner_pid,status,file_path,channel_name,channel_logo_url,playlist_id,playlist_name,source_type,epg_channel_id,program_title,program_description,program_start,program_stop,started_at) VALUES(?,?,'recording',?,?,?,?,?,?,?,?,?,?,?,?)", &args)?;
                Ok(db.last())
            });
            let _ = row.set(done.ok());
            w.desk.event("RECORDINGS_UPDATE_EVENT", Value::Null);
        });
        Ok(())
    }
    /// Runs changes of the recordings table in their order.
    fn job(&self, f: impl FnOnce(&Work) + Send + 'static) {
        let Some(w) = self.me() else { return };
        let mut slot = self.play.jobs.lock().unwrap_or_else(|e| e.into_inner());
        let tx = slot.get_or_insert_with(|| {
            let (tx, rx) = std::sync::mpsc::channel::<Job>();
            std::thread::spawn(move || rx.into_iter().for_each(|j| j()));
            tx
        });
        let _ = tx.send(Box::new(move || f(&w)));
    }
    fn watch_recording(&self, st: &mut State, p: &Value) {
        let id = p["id"].as_str().unwrap_or("");
        let Some(e) = st.entries.iter_mut().rev().find(|e| e.session == id) else { return };
        if p["status"] == "error" || p["status"] == "closed" {
            e.settle.get_or_insert((Instant::now() + millis(2500), "interrupted"));
            return;
        }
        let r = &p["recording"];
        if r["active"] == true {
            if r["targetPath"] == e.path.as_str() {
                e.seen = true;
                if !e.interrupted {
                    e.settle = None;
                }
            }
        } else if e.seen {
            e.settle.get_or_insert((Instant::now() + millis(1500), if e.interrupted { "interrupted" } else { "completed" }));
        }
    }
    /// Writes the end of recordings whose file had time to close.
    fn settle(&self, st: &mut State) {
        let now = Instant::now();
        let mut i = 0;
        while i < st.entries.len() {
            let e = &st.entries[i];
            let how = e.settle.filter(|(t, _)| now >= *t).map(|(_, s)| s).or(e.fallback.filter(|t| now >= *t).map(|_| "completed"));
            let Some(how) = how else {
                i += 1;
                continue;
            };
            let e = st.entries.remove(i);
            self.finish(e, how);
        }
    }
    fn finish(&self, e: Entry, how: &'static str) {
        self.job(move |w| {
            if let Some(Some(id)) = e.row.get() {
                let (file, _) = probe(&e.path);
                let (how, size) = match file {
                    Probe::Size(n) if n > 0 => (how, Some(n)),
                    Probe::Unknown => (how, None),
                    p => {
                        if matches!(p, Probe::Size(0)) && !e.seen {
                            let _ = std::fs::remove_file(&e.path);
                        }
                        ("failed", None)
                    }
                };
                let _ = w.desk.writer().and_then(|db| db.run("UPDATE recordings SET status=?,ended_at=?,file_size_bytes=?,updated_at=? WHERE id=? AND status='recording'", &[json!(how), json!(when::iso_now()), json!(size), json!(when::iso_now()), json!(id)]));
                w.desk.event("RECORDINGS_UPDATE_EVENT", Value::Null);
            }
            if let Ok(mut l) = w.play.open.lock() {
                l.retain(|r| !Arc::ptr_eq(r, &e.row));
            }
        });
    }
    /// Recordings that a run left open.
    pub fn repair_recordings(&self) -> R<()> {
        let rows = self.desk.reader()?.all("SELECT id,file_path,owner_pid,started_at,ended_at FROM recordings WHERE status='recording'", &[])?;
        let mine: Vec<i64> = self.play.open.lock().map(|l| l.iter().filter_map(|r| *r.get()?).collect()).unwrap_or_default();
        let mut news = false;
        for r in rows {
            if mine.contains(&r["id"].as_i64().unwrap_or(0)) || foreign(r["owner_pid"].as_i64().unwrap_or(0), r["started_at"].as_str().unwrap_or("")) {
                continue;
            }
            let (size, at) = match probe(&js_text(&r["file_path"])) {
                (Probe::Unknown, _) => continue,
                (Probe::Size(n), at) => (n, at),
                _ => (0, None),
            };
            let end = if r["ended_at"].is_null() { json!(when::iso(at.filter(|t| *t > 0).unwrap_or_else(when::now))) } else { r["ended_at"].clone() };
            self.desk.writer()?.run("UPDATE recordings SET status=?,file_size_bytes=?,ended_at=?,updated_at=? WHERE id=? AND status='recording'", &[json!(if size > 0 { "interrupted" } else { "failed" }), if size > 0 { json!(size) } else { Value::Null }, end, json!(when::iso_now()), r["id"].clone()])?;
            news = true;
        }
        if news {
            self.desk.event("RECORDINGS_UPDATE_EVENT", Value::Null);
        }
        Ok(())
    }
    fn stop_recording(&self, st: &mut State, id: &str) -> R<()> {
        let s = st.sessions.get_mut(id).ok_or_else(|| missing(id))?;
        self.end_recording(id, s);
        s.asked = None;
        s.lost_recording = false;
        s.restart_recording = false;
        if let Some(e) = st.entries.iter_mut().rev().find(|e| e.session == id && !e.stopping) {
            e.stopping = true;
            e.fallback = Some(Instant::now() + Duration::from_secs(10));
        }
        Ok(())
    }
    fn recording(&self, channel: &str, a: &[Value]) -> R<Value> {
        let no = |e: &str| Ok(json!({"error":e,"success":false}));
        let row = |k: &str| -> R<Option<crate::db::Row>> { self.desk.reader()?.get(&format!("SELECT * FROM recordings WHERE {k}=? ORDER BY id DESC LIMIT 1"), &a[..1]) };
        match channel {
            "RECORDINGS_STOP" => {
                let Some(r) = row("id")?.filter(|r| r["status"] == "recording" && truthy(&r["session_id"])) else { return no("Recording is not active") };
                if !r["owner_pid"].is_null() && r["owner_pid"] != std::process::id() {
                    return no("Recording belongs to another IPTVCraft instance");
                }
                let (mut st, id) = (self.state(), js_text(&r["session_id"]));
                if let Err(e) = self.stop_recording(&mut st, &id) {
                    return no(&e.message);
                }
                self.refresh(&mut st, &id);
            }
            "RECORDINGS_REMOVE" => {
                let Some(r) = row("id")? else { return no("Recording not found") };
                if r["status"] == "recording" {
                    return no("Stop the recording before removing it");
                }
                if r["status"] == "failed" && truthy(&r["file_path"]) && self.desk.reader()?.one("SELECT count(*) FROM recordings WHERE file_path=?", &[r["file_path"].clone()])? == 1 {
                    let _ = std::fs::remove_file(js_text(&r["file_path"]));
                }
                self.desk.writer()?.run("DELETE FROM recordings WHERE id=?", &a[..1])?;
                self.desk.event("RECORDINGS_UPDATE_EVENT", Value::Null);
            }
            "RECORDINGS_UPDATE_PROGRAMS" => {
                let Some(l) = a[1].as_array().filter(|l| l.len() <= 64 && truthy(&a[0])) else { return no("Invalid programs payload") };
                let l = crate::desk::quiet::clean_programs(l);
                // The row of a recording that just began may still be on its way.
                let (tx, rx) = std::sync::mpsc::channel();
                self.job(move |_| {
                    let _ = tx.send(());
                });
                let _ = rx.recv_timeout(Duration::from_secs(10));
                let Some(r) = row("file_path")? else { return no("Recording not found") };
                let db = self.desk.writer()?;
                db.run("UPDATE recordings SET programs_json=?,updated_at=? WHERE id=?", &[json!(Value::Array(l.clone()).to_string()), json!(when::iso_now()), r["id"].clone()])?;
                if let (false, Some(p)) = (truthy(&r["program_title"]), l.first()) {
                    db.run("UPDATE recordings SET program_title=?,program_description=coalesce(?,program_description),program_start=?,program_stop=? WHERE id=?", &[p["title"].clone(), p["description"].clone(), p["start"].clone(), p["stop"].clone(), r["id"].clone()])?;
                }
                drop(db);
                self.desk.event("RECORDINGS_UPDATE_EVENT", Value::Null);
            }
            _ => return self.show_file("recordings", channel.ends_with("PLAY_FILE"), &a[0]),
        }
        Ok(json!({"success":true}))
    }

    pub fn player(&self, channel: &str, a: &[Value]) -> R<Value> {
        if channel.starts_with("RECORDINGS") {
            return self.recording(channel, a);
        }
        let id = js_text(&a[0]);
        let id = id.as_str();
        match channel {
            "craft:media" => return self.media(id, &a[0], &a[1]),
            "EMBEDDED_MPV_CREATE_SESSION" => {
                let mut st = self.state();
                st.next += 1;
                let id = format!("shell-{}", st.next);
                let title = a[1].as_str().unwrap_or("").to_string();
                let volume = a[2].as_f64().unwrap_or(1.).clamp(0., 1.);
                let mut o = vec![("volume".to_string(), text(volume * 100.))];
                if !title.is_empty() {
                    o.push(("force-media-title".into(), title.clone()));
                }
                o.extend(extra(&self.desk.setting("EMBEDDED_MPV_EXTRA_OPTIONS")));
                if a[3] == true {
                    o.push(("sid".into(), "no".into()));
                }
                self.push("create", &id, json!({"bounds":a[0],"options":o}));
                let link = Reconnect { on: self.desk.setting("EMBEDDED_MPV_AUTO_RECONNECT") != false, ..Default::default() };
                st.sessions.insert(id.clone(), Session { status: "idle", error: String::new(), props: json!({}), tracks: vec![], chapters: vec![], rejected: Value::Null, loads: 0, volume, url: String::new(), name: String::new(), live: false, rec: Rec::default(), from: "0".into(), sub_pos: 100, held: false, title, began: when::iso_now(), key: String::new(), last: None, link, asked: None, was_recording: false, lost_recording: false, restart_recording: false, subtitle: None, restore_subtitle: false });
                self.tick(&mut st);
                return Ok(self.refresh(&mut st, &id));
            }
            "EMBEDDED_MPV_SELECT_SUBTITLE_FILE" => return Ok(self.choose(json!({"title":"Select Subtitle File","filters":[{"name":"Subtitle files","extensions":["srt","ass","ssa","vtt","sub"]}]}))),
            "EMBEDDED_MPV_SELECT_RECORDING_FOLDER" => return Ok(self.choose(json!({"title":"Select Recording Folder","folder":true,"initial":self.downloads_folder()}))),
            "EMBEDDED_MPV_GET_DEFAULT_RECORDING_FOLDER" => return Ok(json!(self.downloads_folder())),
            "EMBEDDED_MPV_GET_FRAME_SOURCE" => return Ok(Value::Null),
            _ => {}
        }
        let mut st = self.state();
        if channel == "EMBEDDED_MPV_DISPOSE_SESSION" {
            return Ok(self.dispose(&mut st, id));
        }
        let s = st.sessions.get_mut(id).ok_or_else(|| missing(id))?;
        let n = a[1].as_f64();
        match channel {
            "EMBEDDED_MPV_LOAD_PLAYBACK" => {
                let p = &a[1];
                if let Some(t) = p["title"].as_str() {
                    s.title = t.into();
                }
                s.link = Reconnect { on: s.link.on, playback: Some(p.clone()), last: p["startTime"].as_f64().filter(|t| *t >= 0.), ..Default::default() };
                s.asked = None;
                s.lost_recording = false;
                s.restart_recording = false;
                s.subtitle = None;
                s.restore_subtitle = false;
                self.play_load(id, s, p)?;
                self.refresh(&mut st, id);
                return super::undefined();
            }
            "EMBEDDED_MPV_SET_BOUNDS" => {
                let b = &a[1];
                self.push("bounds", id, json!({"bounds":b}));
                // Keep subtitles above the fullscreen controls.
                let at = b["clip"].as_f64().filter(|c| *c > 0.).map_or(100, |c| (c / b["height"].as_f64().unwrap_or(c).max(1.) * 100.).floor() as i64);
                if at != s.sub_pos {
                    s.sub_pos = at;
                    self.set(id, "sub-pos", &at.to_string());
                }
                return super::undefined();
            }
            "EMBEDDED_MPV_SET_PAUSED" => {
                let on = truthy(&a[1]);
                if on {
                    s.link.cancel();
                    s.link.played = false;
                }
                self.set(id, "pause", if on { "yes" } else { "no" });
            }
            "EMBEDDED_MPV_SEEK" | "EMBEDDED_MPV_SEEK_BY" => {
                if let Some(n) = n {
                    s.link.resumed = None;
                    self.command(id, &["seek", &text(n), if channel.ends_with("BY") { "relative+exact" } else { "absolute" }]);
                }
            }
            "EMBEDDED_MPV_SET_VOLUME" => {
                s.volume = n.unwrap_or(1.).clamp(0., 1.);
                self.set(id, "volume", &text(s.volume * 100.));
            }
            "EMBEDDED_MPV_SET_AUDIO_TRACK" | "EMBEDDED_MPV_SET_SUBTITLE_TRACK" => {
                let sub = channel.contains("SUBTITLE");
                let t = n.unwrap_or(-1.);
                self.set(id, if sub { "sid" } else { "aid" }, &if t < 0. { "no".to_string() } else { text(t) });
                if sub {
                    s.subtitle = None;
                    s.restore_subtitle = false;
                }
            }
            "EMBEDDED_MPV_ADD_SUBTITLE" => {
                let f = a[1].as_str().map(str::trim).filter(|f| !f.is_empty() && Path::new(f).exists()).ok_or("The selected subtitle file was not found.")?;
                self.command(id, &["sub-add", f, "select"]);
                s.subtitle = Some(f.into());
            }
            "EMBEDDED_MPV_SET_SUBTITLE_DELAY" => self.set(id, "sub-delay", &text((n.unwrap_or(0.).clamp(-60., 60.) * 1000.).round() / 1000.)),
            "EMBEDDED_MPV_SET_SUBTITLE_STYLE" => {
                let size = a[1]["sizePercent"].as_f64().map_or(100., |v| v.round().clamp(25., 400.));
                self.set(id, "sub-scale", &text(size / 100.));
                self.set(id, "sub-color", &color(&a[1]["color"]).unwrap_or_else(|| "#FFFFFF".into()));
            }
            "EMBEDDED_MPV_SET_SPEED" => self.set(id, "speed", &js_text(&a[1])),
            "EMBEDDED_MPV_SET_ASPECT" => self.set(id, "video-aspect-override", &js_text(&a[1])),
            "EMBEDDED_MPV_SET_VIDEO_FIT" => {
                let how = a[1].as_str().filter(|m| ["original", "crop", "stretch"].contains(m)).ok_or("Invalid video fit mode.")?;
                self.set(id, "keepaspect", if how == "stretch" { "no" } else { "yes" });
                self.set(id, "panscan", if how == "crop" { "1" } else { "0" });
            }
            "EMBEDDED_MPV_START_RECORDING" => self.record(&mut st, id, &a[1])?,
            "EMBEDDED_MPV_STOP_RECORDING" => self.stop_recording(&mut st, id)?,
            c => return Err(format!("No handler registered for '{c}'").into()),
        }
        Ok(self.refresh(&mut st, id))
    }
    fn dispose(&self, st: &mut State, id: &str) -> Value {
        let Some(s) = st.sessions.remove(id) else { return Value::Null };
        self.push("dispose", id, json!({}));
        let mut rec = json!({"active":false});
        if let Some(p) = &s.rec.path {
            rec["targetPath"] = json!(p);
        }
        let p = json!({"id":id,"title":s.title,"streamUrl":s.url,"status":"closed","positionSeconds":0,"durationSeconds":null,"volume":1,"audioTracks":[],"selectedAudioTrackId":null,"subtitleTracks":[],"selectedSubtitleTrackId":null,"playbackSpeed":1,"aspectOverride":"no","recording":rec,"startedAt":s.began,"updatedAt":when::iso_now()});
        self.publish(st, &p);
        self.wake(st.sessions.values().any(|s| s.last == Some("playing")));
        p
    }
    /// A reloaded page and the end of the app close all players.
    pub fn close_players(&self, wait: bool) {
        {
            let mut st = self.state();
            for id in st.sessions.keys().cloned().collect::<Vec<_>>() {
                self.dispose(&mut st, &id);
            }
            if wait {
                let l = std::mem::take(&mut st.entries);
                drop(st);
                if !l.is_empty() {
                    // The file closes with the player.
                    self.video.stop();
                    l.into_iter().for_each(|e| self.finish(e, "interrupted"));
                    let (tx, rx) = std::sync::mpsc::channel();
                    self.job(move |_| {
                    let _ = tx.send(());
                });
                    let _ = rx.recv_timeout(Duration::from_secs(4));
                }
            }
        }
    }
    fn media(&self, id: &str, at: &Value, v: &Value) -> R<Value> {
        if v["style"].is_object() {
            if let Ok(mut s) = self.style.lock() {
                *s = Style::new(&v["style"]);
            }
        }
        if !truthy(at) {
            return super::undefined();
        }
        let st = self.state();
        let Some(s) = st.sessions.get(id) else { return super::undefined() };
        if v["style"].is_object() {
            for (k, x) in self.style().mpv() {
                self.set(id, k, &if k == "sub-pos" { s.sub_pos.to_string() } else { x });
            }
        }
        if v["tune"].is_object() {
            for (k, x) in tune(&v["tune"]) {
                self.set(id, k, &x);
            }
        }
        if let Some(d) = v["delay"].as_f64() {
            self.set(id, "sub-delay", &text(d.clamp(-60., 60.)));
        }
        if !truthy(&v["tracks"]) && !v["video"].is_i64() {
            return super::undefined();
        }
        let l = s.tracks("video");
        if l.iter().any(|t| t["id"] == v["video"]) {
            self.set(id, "vid", &js_text(&v["video"]));
        }
        Ok(l.iter()
            .map(|t| {
                let label = [&t["title"], &t["language"]].into_iter().find(|v| truthy(v)).map_or_else(|| format!("Video {}", t["id"]), js_text);
                json!({"id":t["id"],"label":label,"selected":truthy(&t["selected"])})
            })
            .collect())
    }

    // For streams.rs
    pub fn playing(&self) -> Vec<Value> {
        let st = self.state();
        let busy = st.sessions.iter().filter(|(_, s)| !s.url.is_empty() && !s.held && !matches!(s.status, "idle" | "error" | "ended"));
        busy.map(|(id, s)| json!({"id":id,"url":s.url,"title":s.name,"live":s.live,"recording":s.rec.active,"position":s.position().unwrap_or(0.),"duration":num(&s.props, "duration").unwrap_or(0.)})).collect()
    }
    pub fn allow(&self, id: &str) {
        if let Some(s) = self.state().sessions.get_mut(id) {
            s.held = false;
        }
    }
    pub fn halt_player(&self, id: &str, by: &str) {
        let mut st = self.state();
        if let Some(s) = st.sessions.get_mut(id) {
            if s.rec.active {
                self.end_recording(id, s);
            }
            self.command(id, &["stop"]);
            s.held = true;
            s.status = "error";
            s.error = by.into();
        }
    }
}
fn color(v: &Value) -> Option<String> {
    v.as_str().filter(|c| c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit())).map(str::to_lowercase)
}
/// Subtitle style of all players (src/caption-model.cjs).
#[derive(Clone)]
pub struct Style(HashMap<&'static str, Value>);
impl Default for Style {
    fn default() -> Self {
        Style::new(&Value::Null)
    }
}
impl Style {
    fn new(v: &Value) -> Self {
        let mut o = HashMap::new();
        let fonts = ["Arial", "Verdana", "Trebuchet MS", "Georgia", "Times New Roman", "Courier New"];
        for (k, list, d) in [("font", &fonts[..], "Arial"), ("position", &["top", "center", "bottom"][..], "bottom"), ("align", &["left", "center", "right"][..], "center")] {
            o.insert(k, json!(v[k].as_str().filter(|t| list.contains(t)).unwrap_or(d)));
        }
        for k in ["bold", "italic"] {
            o.insert(k, json!(v[k] == true));
        }
        for (k, d) in [("color", "#ffffff"), ("background", "#000000"), ("edge", "#000000"), ("shade", "#000000")] {
            o.insert(k, json!(color(&v[k]).map_or_else(|| d.to_string(), |_| js_text(&v[k]))));
        }
        for (k, min, max, d) in [("size", 50., 200., 100.), ("offset", 0., 40., 7.), ("opacity", 0., 100., 55.), ("outline", 0., 5., 1.), ("shadow", 0., 6., 2.)] {
            o.insert(k, json!(v[k].as_f64().map_or(d, |n| n.round().clamp(min, max)) as i64));
        }
        Style(o)
    }
    fn t(&self, k: &str) -> String {
        js_text(&self.0[k])
    }
    fn n(&self, k: &str) -> f64 {
        self.0[k].as_f64().unwrap_or(0.)
    }
    pub fn mpv(&self) -> Vec<(&'static str, String)> {
        let (yes, on) = (|b: &Value| if *b == true { "yes" } else { "no" }.to_string(), self.n("opacity") > 0.);
        let alpha = (self.n("opacity") * 2.55).round() as u8;
        vec![
            ("sub-ass-override", "strip".into()),
            ("sub-font", self.t("font")),
            ("sub-scale", text(self.n("size") / 100.)),
            ("sub-color", self.t("color")),
            ("sub-bold", yes(&self.0["bold"])),
            ("sub-italic", yes(&self.0["italic"])),
            ("sub-align-x", self.t("align")),
            ("sub-align-y", self.t("position")),
            ("sub-pos", "100".into()),
            ("sub-margin-y", text((self.n("offset") * 7.2).round())),
            ("sub-border-style", if on { "background-box" } else { "outline-and-shadow" }.into()),
            ("sub-back-color", if on { format!("#{alpha:02x}{}", &self.t("background")[1..]) } else { self.t("shade") }),
            ("sub-outline-color", self.t("edge")),
            ("sub-outline-size", self.t("outline")),
            ("sub-shadow-offset", self.t("shadow")),
        ]
    }
    pub fn vlc(&self) -> Vec<String> {
        let rgb = |k: &str| i64::from_str_radix(&self.t(k)[1..], 16).unwrap_or(0);
        vec![
            format!("--freetype-font={}", self.t("font")),
            format!("--freetype-color={}", rgb("color")),
            format!("--freetype-background-color={}", rgb("background")),
            format!("--freetype-background-opacity={}", (self.n("opacity") * 2.55).round()),
            format!("--freetype-outline-color={}", rgb("edge")),
            format!("--freetype-shadow-color={}", rgb("shade")),
            format!("--freetype-rel-fontsize={}", (1600. / self.n("size")).round()),
            if self.0["bold"] == true { "--freetype-bold" } else { "--no-freetype-bold" }.into(),
        ]
    }
}
/// Picture and sound options as libmpv properties. Only these fixed values reach the player.
pub fn tune(v: &Value) -> [(&'static str, String); 4] {
    let delay = v["delay"].as_f64().map_or(0., |d| ((d * 100.).round() / 100.).clamp(-5., 5.));
    let mut sound = vec![];
    if v["speech"] == true {
        sound.push("highpass=f=90,equalizer=f=220:t=q:w=1:g=-4,equalizer=f=2600:t=q:w=0.9:g=7");
    }
    if v["night"] == true {
        sound.push("acompressor=threshold=0.02:ratio=8:attack=10:release=350:makeup=5");
    }
    // The limiter keeps the raised parts below full scale.
    let af = if sound.is_empty() { String::new() } else { format!("lavfi=[{},alimiter=limit=0.95:level=false]", sound.join(",")) };
    [
        ("audio-delay", text(delay)),
        ("af", af),
        ("deinterlace", v["deinterlace"].as_str().filter(|d| ["auto", "yes"].contains(d)).unwrap_or("no").into()),
        // The built-in value of the bundled player and a sharper one.
        ("scale", if v["sharp"] == true { "ewa_lanczossharp" } else { "lanczos" }.into()),
    ]
}
#[test]
fn options() {
    let t = tune(&json!({"delay":9,"speech":true,"deinterlace":"evil"}));
    assert_eq!((t[0].1.as_str(), t[2].1.as_str()), ("5", "no"));
    assert!(t[1].1.ends_with(",alimiter=limit=0.95:level=false]"));
    let o = extra(&json!("--vo=null\nhwdec=no\nbad\n=x"));
    assert_eq!(o.len(), 3);
    assert_eq!(o[2], ("hwdec".into(), "no".into()));
    let s = Style::new(&json!({"size":500,"color":"#FF0000","opacity":0}));
    assert!(s.mpv().contains(&("sub-scale", "2".into())) && s.vlc().contains(&"--freetype-color=16711680".into()));
    assert!(early_end(10., Some(100.)) && !early_end(95., Some(100.)));
}
