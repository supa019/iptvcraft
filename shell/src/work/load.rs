//! Downloads: one transfer after the other, resumed where it stopped, and the pictures beside finished films.
use super::{
    files::{here, is_media, look, missing, part, promote, remove, remove_same, space, Ident},
    snapshot::{self, art_url, Snapshot},
    Work,
};
use crate::{
    db::{Db, Fail, Row, R},
    desk::{js_text, truthy},
    net, when,
};
use serde_json::{json, Map, Value};
use std::{
    collections::{HashMap, VecDeque},
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU8, Ordering::SeqCst},
        mpsc::{sync_channel, Receiver, RecvTimeoutError},
        Arc, Condvar, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::Url;

pub const AGENT: &str = "VLC/3.0.18 LibVLC/3.0.18";
const OVERLAP: u64 = 262_144;
const PAUSE: u8 = 1;
const CANCEL: u8 = 2;
pub fn knows(c: &str) -> bool {
    matches!(c, "DOWNLOADS_START" | "DOWNLOADS_PAUSE" | "DOWNLOADS_CANCEL" | "DOWNLOADS_RESUME" | "DOWNLOADS_RETRY" | "DOWNLOADS_REDOWNLOAD_MISSING" | "DOWNLOADS_REMOVE" | "DOWNLOADS_CLEAR_COMPLETED" | "DOWNLOADS_UPDATE_METADATA" | "DOWNLOADS_SELECT_FOLDER" | "DOWNLOADS_REVEAL_FILE" | "DOWNLOADS_PLAY_FILE")
}
#[derive(Default)]
struct Ctl {
    ask: AtomicU8,
    /// The archive has its final name. Too late to stop.
    sealed: AtomicBool,
}
#[derive(Default, Clone)]
struct Task {
    id: i64,
    url: String,
    headers: Vec<(String, String)>,
    dir: String,
    name: String,
    file: Option<String>,
    validator: Option<String>,
    total: Option<u64>,
    /// Seconds of an archive programme.
    archive: Option<u64>,
    part: Option<Ident>,
    restarts: u32,
    probe: bool,
}
#[derive(Default)]
struct Queue {
    list: VecDeque<Task>,
    active: Option<(i64, Arc<Ctl>, bool)>,
}
#[derive(Default)]
pub struct Loads {
    queue: Mutex<Queue>,
    settled: Condvar,
    art: Mutex<Art>,
}
#[derive(Default)]
struct Art {
    running: bool,
    again: bool,
    last: Option<Instant>,
    failed: HashMap<String, Instant>,
}
enum Bad {
    Stopped,
    /// The bytes on disk are good. A new attempt continues there.
    Kept { have: u64, total: Option<u64>, why: String },
    /// The partial file belongs to somebody else now.
    Replaced,
    Other(String),
}
fn other(e: impl ToString) -> Bad {
    Bad::Other(e.to_string())
}
impl Bad {
    fn text(&self) -> String {
        match self {
            Bad::Stopped => "canceled".into(),
            Bad::Kept { why, .. } => why.clone(),
            Bad::Replaced => "Archive partial changed before opening".into(),
            Bad::Other(t) => t.clone(),
        }
    }
}
const SHORT: &str = "Transfer ended before the advertised size";
const NO_TASK: &str = "Download not found in queue";
enum Msg {
    Head { status: u32, headers: Vec<(String, String)> },
    Data(Vec<u8>),
    End,
    Lost(net::Failure),
}
/// Reads on another thread, so a stopped transfer ends at once even when the server is silent.
fn fetch(url: &str, headers: Vec<(String, String)>) -> Receiver<Msg> {
    let (tx, rx) = sync_channel(8);
    let url = url.to_string();
    std::thread::spawn(move || {
        let mut s = match net::begin(&net::Ask { url, headers, steps: true, raw: true, ..Default::default() }) {
            Ok(s) => s,
            Err(e) => return drop(tx.send(Msg::Lost(e))),
        };
        if tx.send(Msg::Head { status: s.status, headers: s.headers.clone() }).is_err() {
            return;
        }
        loop {
            let mut b = vec![0; 128 << 10];
            let m = match s.next(&mut b) {
                Ok(0) => Msg::End,
                Ok(n) => {
                    b.truncate(n);
                    Msg::Data(b)
                }
                Err(mut e) => {
                    e.code = match e.code {
                        "ECONNABORTED" => "ETIMEDOUT",
                        net::CUT => "ECONNRESET",
                        c => c,
                    };
                    Msg::Lost(e)
                }
            };
            let last = !matches!(m, Msg::Data(_));
            if tx.send(m).is_err() || last {
                return;
            }
        }
    });
    rx
}
fn next(rx: &Receiver<Msg>, ctl: &Ctl) -> Result<Msg, Bad> {
    loop {
        if ctl.ask.load(SeqCst) != 0 {
            return Err(Bad::Stopped);
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(m) => return Ok(m),
            Err(RecvTimeoutError::Timeout) => {}
            Err(_) => return Ok(Msg::End),
        }
    }
}
fn head<'a>(h: &'a [(String, String)], name: &str) -> Option<&'a str> {
    h.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
}
/// A strong mark of this version of the file.
fn validator(h: &[(String, String)]) -> Option<String> {
    head(h, "etag").filter(|e| !e.is_empty() && !e.starts_with("W/")).or_else(|| head(h, "last-modified")).map(String::from)
}
/// `bytes 5-9/10` as start, end and total.
fn range(h: &[(String, String)]) -> Option<(Option<u64>, Option<u64>, Option<u64>)> {
    let r = head(h, "content-range")?.trim();
    let r = r.get(..5).filter(|b| b.eq_ignore_ascii_case("bytes")).map(|_| r[5..].trim())?;
    let (span, total) = r.split_once('/')?;
    let (a, b) = span.split_once('-').map_or((None, None), |(a, b)| (a.parse().ok(), b.parse().ok()));
    Some((a, b, total.parse().ok()))
}
fn total_of(h: &[(String, String)], from: u64) -> Option<u64> {
    if head(h, "content-range").is_some() {
        return range(h)?.2;
    }
    Some(from + head(h, "content-length")?.parse::<u64>().ok()?)
}
fn part_size(file: &str) -> std::io::Result<u64> {
    match part(file).symlink_metadata() {
        Ok(m) if m.is_file() => Ok(m.len()),
        Ok(_) => Err(std::io::Error::other(format!("Partial download is not a regular file: {file}"))),
        Err(e) if missing(&e) => Ok(0),
        Err(e) => Err(e),
    }
}
fn lost(e: &net::Failure, file: &str, least: u64, total: Option<u64>) -> Bad {
    const KEEP: [&str; 12] = ["EAI_AGAIN", "ECONNABORTED", "ECONNREFUSED", "ECONNRESET", "EHOSTUNREACH", "ENETUNREACH", "ENOTFOUND", "EPIPE", "ETIMEDOUT", "ENETWORK", "ERR_HTTP2_STREAM_ERROR", "ERR_STREAM_PREMATURE_CLOSE"];
    match part_size(file) {
        Ok(have) if have > 0 && have >= least && KEEP.contains(&e.code) => Bad::Kept { have, total: total.filter(|t| have < *t), why: format!("DOWNLOAD_NETWORK_INTERRUPTED ({}): Retry to continue from the saved partial file", e.code) },
        _ => other(e),
    }
}
/// A name that Windows accepts.
fn clean_name(t: &str) -> String {
    let t: String = t.chars().map(|c| if "<>:\"/\\|?*\u{7f}".contains(c) || (c as u32) < 32 { '_' } else { c }).collect();
    let mut out = String::new();
    for c in t.trim().chars() {
        if out.len() + c.len_utf8() > 200 {
            break;
        }
        out.push(c);
    }
    let t = out.trim().trim_end_matches('.').trim();
    if t.is_empty() {
        return "download".into();
    }
    let stem = t.split('.').next().unwrap_or("").trim().to_lowercase();
    let numbered = |p: &str| stem.strip_prefix(p).is_some_and(|n| n.chars().count() == 1 && n.chars().all(|c| c.is_ascii_digit() || "¹²³".contains(c)));
    if ["con", "prn", "aux", "nul"].contains(&stem.as_str()) || numbered("com") || numbered("lpt") { format!("_{t}") } else { t.into() }
}
/// The kind of file behind an address (playback-media-extension.util).
fn extension(url: &str) -> R<String> {
    const KNOWN: [&str; 28] = ["avi", "asf", "divx", "flv", "m2ts", "m4v", "mkv", "mov", "mpeg", "mpg", "rm", "rmvb", "ts", "vob", "wmv", "aac", "flac", "m3u", "m3u8", "m4s", "mp3", "mp4", "mpd", "oga", "ogg", "ogv", "webm", "opus"];
    let u = Url::parse(url).map_err(|_| Fail::from("Invalid URL"))?;
    let token = |t: &str| {
        let t = t.trim().trim_start_matches('.').to_lowercase();
        match t.as_str() {
            "hls" => "m3u8".into(),
            "mpegts" | "mpeg-ts" => "ts".into(),
            _ => t,
        }
    };
    let ask = |keys: [&str; 2]| keys.iter().find_map(|k| u.query_pairs().find(|(n, _)| n.eq_ignore_ascii_case(k)).map(|(_, v)| token(&v)).filter(|v| KNOWN.contains(&v.as_str())));
    let last = u.path().rsplit('/').next().unwrap_or("").to_string();
    let own = last.rsplit_once('.').map(|(_, e)| token(e)).unwrap_or_default();
    if let Some(e) = ask(["extension", "ext"]) {
        return Ok(e);
    }
    if KNOWN.contains(&own.as_str()) {
        return Ok(own);
    }
    Ok(ask(["format", "container"]).unwrap_or_else(|| if own.is_empty() || ["asp", "aspx", "cgi", "jsp", "mpv", "php", "pl"].contains(&own.as_str()) { "mp4".into() } else { own }))
}
fn file_name(title: &str, url: &str) -> R<String> {
    let n = format!("{}.{}", clean_name(title), extension(url)?);
    if !is_media(&n) {
        return Err("Unsupported download media type".into());
    }
    Ok(n)
}
/// Length of an archive programme that can be downloaded.
fn archive(kind: &Value, c: &Value, url: &str) -> R<Option<u64>> {
    if kind != "catchup" {
        return Ok(None);
    }
    let now = when::now() / 1000;
    let (a, b) = (c["startTimestamp"].as_i64().unwrap_or(0), c["stopTimestamp"].as_i64().unwrap_or(0));
    if !c["channelName"].is_string() || a <= 0 || b <= a || b > now {
        return Err("Only completed archive programmes can be downloaded".into());
    }
    if !c["expiresAt"].is_null() && c["expiresAt"].as_i64().map_or(true, |e| e <= now) {
        return Err("This programme is no longer available in the archive".into());
    }
    let u = Url::parse(url).map_err(|_| Fail::from("Invalid archive URL"))?;
    if !matches!(u.scheme(), "http" | "https") || u.path().to_lowercase().ends_with(".m3u8") || u.query_pairs().any(|(_, v)| v.eq_ignore_ascii_case("m3u8")) {
        return Err("Archive downloads currently require a TS stream".into());
    }
    Ok(Some((b - a) as u64))
}
fn stored(v: &Value) -> Value {
    v.as_str().and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default()
}
fn put(db: &Db, id: i64, set: &str, a: &[Value]) -> R<i64> {
    let mut a = a.to_vec();
    a.push(json!(id));
    db.run(&format!("UPDATE downloads SET {set},updated_at=CURRENT_TIMESTAMP WHERE id=?"), &a)
}
fn proof(db: &Db, id: i64) -> R<Option<Value>> {
    let v = stored(&db.one("SELECT proof FROM download_archive_finalizations WHERE download_id=?", &[json!(id)])?);
    let full = v["phase"] == "transfer" || v["size"].as_u64().is_some_and(|n| n > 0) && Ident::read(&v["finalIdentity"]).is_some();
    Ok(Some(v).filter(|v| v["version"] == 1 && v["filePath"].as_str().is_some_and(|p| Path::new(p).is_absolute()) && Ident::read(&v["partialIdentity"]).is_some() && full))
}
fn prove(db: &Db, id: i64, v: Value) -> R<()> {
    db.run("INSERT INTO download_archive_finalizations(download_id,proof) VALUES(?,?) ON CONFLICT(download_id) DO UPDATE SET proof=excluded.proof", &[json!(id), json!(v.to_string())])?;
    Ok(())
}
/// Size of a finished archive that is still the file it was.
fn proven(p: Option<&Value>, file: &str) -> Option<u64> {
    let p = p.filter(|p| p["phase"] != "transfer" && p["filePath"] == file)?;
    let (n, id) = look(Path::new(file)).ok()?;
    (Some(n) == p["size"].as_u64() && Some(id) == Ident::read(&p["finalIdentity"])).then_some(n)
}
/// Removes what an archive transfer left, but nothing that another program put there.
fn sweep(p: Option<&Value>, file: &str, whole: bool) -> std::io::Result<()> {
    let Some(p) = p.filter(|p| p["filePath"] == file) else { return Ok(()) };
    // Folders of an earlier version of this program.
    for (k, id) in [("partialCleanupPath", "partialIdentity"), ("finalCleanupPath", "finalIdentity")] {
        if let (Some(c), Some(id)) = (p[k].as_str().map(Path::new), Ident::read(&p[id])) {
            if c.is_absolute() && remove_same(c, &id)? {
                let _ = c.parent().map(std::fs::remove_dir);
            }
        }
    }
    if let (true, Some(id)) = (whole && p["phase"] != "transfer", Ident::read(&p["finalIdentity"])) {
        remove_same(Path::new(file), &id)?;
    }
    if let Some(id) = Ident::read(&p["partialIdentity"]) {
        remove_same(&part(file), &id)?;
    }
    Ok(())
}
/// Removes the partial file of a row. `whole` also takes an unfinished archive.
fn discard(db: &Db, id: i64, file: Option<&str>, archive: bool, whole: bool) -> bool {
    let Some(f) = file.filter(|f| !f.is_empty()) else { return true };
    if archive {
        return proof(db, id).is_ok_and(|p| sweep(p.as_ref(), f, whole).is_ok());
    }
    remove(&part(f)).is_ok()
}
fn names(dir: &str, name: &str) -> impl Iterator<Item = (String, String)> {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    let (dir, first) = (PathBuf::from(dir), name.to_string());
    (0..).map(move |i| {
        let n = if i == 0 { first.clone() } else { format!("{stem} ({i}){ext}") };
        let p = dir.join(&n).to_string_lossy().into_owned();
        (n, p)
    })
}
/// A free name, held by an empty partial file.
fn reserve(dir: &str, name: &str) -> std::io::Result<(String, String, Ident)> {
    for (n, p) in names(dir, name) {
        if Path::new(&p).exists() {
            continue;
        }
        match File::create_new(part(&p)) {
            Ok(f) => return Ok((n, p, Ident::of(&f)?)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}
fn parent(p: &str) -> String {
    Path::new(p).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default()
}
fn base(p: &str) -> String {
    Path::new(p).file_name().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default()
}
fn same_dir(a: &Path, b: &Path) -> bool {
    let k = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.into()).to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase();
    k(a) == k(b)
}
impl Work {
    fn news(&self) {
        self.desk.event("DOWNLOADS_UPDATE_EVENT", Value::Null);
    }
    fn queue(&self) -> std::sync::MutexGuard<'_, Queue> {
        self.loads.queue.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn has(&self, id: i64) -> bool {
        let q = self.queue();
        q.active.as_ref().is_some_and(|a| a.0 == id) || q.list.iter().any(|t| t.id == id)
    }
    pub fn downloads_folder(&self) -> String {
        let f = std::fs::read(self.desk.data.join("Profile/download-directory-authorization.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        let d = f.as_ref().and_then(|v| v["directory"].as_str()).map(str::trim).filter(|d| !d.is_empty()).map_or_else(|| self.desk.data.join("Downloads"), PathBuf::from);
        std::path::absolute(&d).unwrap_or(d).to_string_lossy().into_owned()
    }
    /// Only the own folder and the one chosen in the Windows dialog.
    fn folder(&self, v: &Value) -> R<String> {
        let d = v.as_str().map(str::trim).filter(|d| !d.is_empty()).ok_or("Download directory is required")?;
        if !same_dir(Path::new(d), &self.desk.data.join("Downloads")) && !same_dir(Path::new(d), Path::new(&self.downloads_folder())) {
            return Err("Download directory was not authorized by a native folder dialog".into());
        }
        Ok(std::path::absolute(d)?.to_string_lossy().into_owned())
    }
    fn enqueue(&self, t: Task) {
        {
            let mut q = self.queue();
            if q.active.as_ref().is_some_and(|a| a.0 == t.id) || q.list.iter().any(|x| x.id == t.id) {
                return;
            }
            q.list.push_back(t);
        }
        self.news();
        self.start_next();
    }
    fn start_next(&self) {
        let Some(w) = self.me() else { return };
        let (t, ctl) = {
            let mut q = self.queue();
            if q.active.is_some() {
                return;
            }
            let Some(t) = q.list.pop_front() else { return };
            let ctl: Arc<Ctl> = Default::default();
            q.active = Some((t.id, ctl.clone(), t.archive.is_some()));
            (t, ctl)
        };
        let _ = std::thread::Builder::new().name("download".into()).spawn(move || {
            let mut t = t;
            w.transfer_all(&mut t, &ctl);
            w.queue().active = None;
            w.loads.settled.notify_all();
            w.news();
            w.start_next();
        });
    }
    pub fn current_load(&self) -> Option<i64> {
        self.queue().active.as_ref().map(|a| a.0)
    }
    fn stop_active(&self, id: i64, how: u8) -> Option<bool> {
        let q = self.queue();
        let a = q.active.as_ref().filter(|a| a.0 == id)?;
        if a.1.sealed.load(SeqCst) {
            return Some(false);
        }
        a.1.ask.fetch_max(how, SeqCst);
        Some(true)
    }
    fn unqueue(&self, id: i64) -> Option<Task> {
        let mut q = self.queue();
        let i = q.list.iter().position(|t| t.id == id)?;
        q.list.remove(i)
    }
    /// The end of the app. The rows say where to go on.
    pub fn stop_loads(&self) {
        let mut q = self.queue();
        for t in std::mem::take(&mut q.list) {
            let _ = self.desk.writer().and_then(|db| put(&db, t.id, "status='paused',error_message=NULL", &[]));
        }
        if let Some(a) = &q.active {
            a.1.ask.fetch_max(PAUSE, SeqCst);
            drop(self.loads.settled.wait_timeout_while(q, Duration::from_secs(4), |q| q.active.is_some()));
        }
    }

    fn save_stop(&self, t: &Task, ctl: &Ctl) -> R<()> {
        let db = self.desk.writer()?;
        if ctl.ask.load(SeqCst) == CANCEL {
            let gone = discard(&db, t.id, t.file.as_deref(), t.archive.is_some(), true);
            put(&db, t.id, "bytes_downloaded=0,error_message=NULL,file_path=?,resume_validator=NULL,status='canceled',total_bytes=NULL", &[json!(t.file.as_ref().filter(|_| !gone))])?;
        } else {
            let have = t.file.as_deref().map_or(0, |f| part_size(f).unwrap_or(0));
            put(&db, t.id, "bytes_downloaded=?,error_message=NULL,file_name=?,file_path=?,resume_validator=?,status='paused',total_bytes=?", &[json!(have), json!(t.name), json!(t.file), json!(t.validator), json!(t.total)])?;
        }
        Ok(())
    }
    fn transfer_all(&self, t: &mut Task, ctl: &Ctl) {
        let r = self.attempt(t, ctl);
        let stopped = ctl.ask.load(SeqCst) != 0 && !ctl.sealed.load(SeqCst);
        let saved = match r {
            Ok(()) => Ok(()),
            Err(_) if stopped => self.save_stop(t, ctl),
            Err(e) => self.save_failure(t, e),
        };
        if saved.is_err() {
            let _ = self.desk.writer().and_then(|db| put(&db, t.id, "status='failed',error_message='The download could not be saved'", &[]));
        }
    }
    fn attempt(&self, t: &mut Task, ctl: &Ctl) -> Result<(), Bad> {
        let fail = |e: Fail| Bad::Other(e.message);
        let stopped = || if ctl.ask.load(SeqCst) != 0 { Err(Bad::Stopped) } else { Ok(()) };
        put(&*self.desk.writer().map_err(fail)?, t.id, "error_message=NULL,status='downloading'", &[]).map_err(fail)?;
        self.news();
        stopped()?;
        self.target(t)?;
        put(&*self.desk.writer().map_err(fail)?, t.id, "error_message=NULL,file_name=?,file_path=?", &[json!(t.name), json!(t.file)]).map_err(fail)?;
        stopped()?;
        let file = t.file.clone().unwrap_or_default();
        let whole = t.total.filter(|n| t.archive.is_none() && *n > 0 && part_size(&file).is_ok_and(|p| p == *n));
        let (have, total) = match whole {
            Some(n) => (n, Some(n)),
            None if t.archive.is_some() => self.archive_transfer(t, ctl, &file)?,
            None => self.patient(t, ctl, &file)?,
        };
        stopped()?;
        let done = if let (Some(id), true) = (&t.part, t.archive.is_some()) {
            let same = look(&part(&file)).is_ok_and(|(n, i)| n == have && i == *id);
            if !same {
                return Err(Bad::Replaced);
            }
            // The proof comes first, so a crash after the last step still counts as finished.
            prove(&*self.desk.writer().map_err(fail)?, t.id, json!({"version":1,"filePath":file,"size":have,"partialIdentity":id.json(),"finalIdentity":id.json()})).map_err(fail)?;
            stopped()?;
            ctl.sealed.store(true, SeqCst);
            promote(&part(&file), Path::new(&file))
        } else {
            promote(&part(&file), Path::new(&file))
        };
        if let Err(e) = done {
            ctl.sealed.store(false, SeqCst);
            t.total = total.or(Some(have));
            return Err(Bad::Kept { have, total: t.total, why: e.to_string() });
        }
        put(&*self.desk.writer().map_err(fail)?, t.id, "bytes_downloaded=?,error_message=NULL,file_name=?,file_path=?,resume_validator=NULL,status='completed',total_bytes=?", &[json!(have), json!(t.name), json!(file), json!(total.unwrap_or(have))]).map_err(fail)?;
        self.refresh_art();
        Ok(())
    }
    fn save_failure(&self, t: &mut Task, e: Bad) -> R<()> {
        let db = self.desk.writer()?;
        let keep = |have: u64, total: Option<u64>, why: &str| put(&db, t.id, "bytes_downloaded=?,error_message=?,file_name=?,file_path=?,resume_validator=?,status='failed',total_bytes=?", &[json!(have), json!(why), json!(t.name), json!(t.file), json!(t.validator), json!(total)]);
        if let Bad::Kept { have, total, why } = &e {
            keep(*have, *total, why)?;
            return Ok(());
        }
        let file = t.file.clone().unwrap_or_default();
        if t.archive.is_none() {
            if let Some(n) = t.total.filter(|n| *n > 0 && !file.is_empty()) {
                if Path::new(&file).metadata().is_ok_and(|m| m.len() == n) {
                    let _ = remove(&part(&file));
                    put(&db, t.id, "bytes_downloaded=?,error_message=NULL,resume_validator=NULL,status='completed',total_bytes=?", &[json!(n), json!(n)])?;
                    return Ok(());
                }
                if part_size(&file).is_ok_and(|p| p == n) {
                    keep(n, Some(n), &e.text())?;
                    return Ok(());
                }
            }
        }
        let gone = discard(&db, t.id, Some(&file), t.archive.is_some(), true);
        let left = t.archive.is_some() && !gone && !matches!(e, Bad::Replaced);
        put(&db, t.id, "error_message=?,file_path=?,resume_validator=NULL,status='failed'", &[json!(e.text()), json!(t.file.as_ref().filter(|_| left))])?;
        Ok(())
    }
    /// Decides on the file of this transfer.
    fn target(&self, t: &mut Task) -> Result<(), Bad> {
        let fail = |e: Fail| Bad::Other(e.message);
        if t.archive.is_some() {
            // An archive always starts from the beginning, in a file of its own.
            let db = self.desk.writer().map_err(fail)?;
            let p = proof(&db, t.id).map_err(fail)?;
            if let (Some(f), Some(p)) = (&t.file, &p) {
                let id = Ident::read(&p["partialIdentity"]);
                if p["filePath"] == f.as_str() && look(&part(f)).is_ok_and(|(_, i)| Some(i) != id) {
                    return Err(Bad::Replaced);
                }
                sweep(Some(p), f, proven(Some(p), f).is_none()).map_err(other)?;
            }
            db.run("DELETE FROM download_archive_finalizations WHERE download_id=?", &[json!(t.id)]).map_err(fail)?;
            let (name, path, id) = reserve(&t.dir, &t.name).map_err(other)?;
            let kept = db.tx(|| {
                if put(&db, t.id, "file_path=?,file_name=?", &[json!(path), json!(name)])? != 1 {
                    return Err("Archive reservation row is unavailable".into());
                }
                prove(&db, t.id, json!({"version":1,"phase":"transfer","filePath":path,"partialIdentity":id.json()}))
            });
            if let Err(e) = kept {
                let _ = remove_same(&part(&path), &id);
                return Err(fail(e));
            }
            (t.name, t.file, t.part) = (name, Some(path), Some(id));
            return Ok(());
        }
        let Some(f) = t.file.clone() else {
            let (name, path, _) = reserve(&t.dir, &t.name).map_err(other)?;
            (t.name, t.file) = (name, Some(path));
            return Ok(());
        };
        if Path::new(&f).exists() {
            // Another file took the name meanwhile.
            let free = names(&parent(&f), &base(&f)).skip(1).find(|(_, p)| !Path::new(p).exists() && !part(p).exists());
            let Some((name, path)) = free else { return Err(other("No free name")) };
            if part(&f).exists() {
                promote(&part(&f), &part(&path)).map_err(other)?;
            }
            (t.name, t.file) = (name, Some(path));
        }
        Ok(())
    }
    fn progress(&self, t: &Task, have: u64, total: Option<u64>) {
        let _ = self.desk.writer().and_then(|db| put(&db, t.id, "bytes_downloaded=?,total_bytes=?", &[json!(have), json!(total)]));
        self.news();
    }
    fn begun(&self, t: &Task, have: u64, total: Option<u64>) {
        let _ = self.desk.writer().and_then(|db| put(&db, t.id, "bytes_downloaded=?,resume_validator=?,total_bytes=?", &[json!(have), json!(t.validator), json!(total)]));
        self.news();
    }
    /// Connects again after an interruption, as long as that gets anywhere.
    fn patient(&self, t: &mut Task, ctl: &Ctl, file: &str) -> Result<(u64, Option<u64>), Bad> {
        let (mut last, mut stalled, mut credits, mut seen) = (None::<u64>, 0, 2, t.restarts);
        loop {
            let (have, total, why) = match self.transfer(t, ctl, file, true) {
                Err(Bad::Kept { have, total, why }) => (have, total, why),
                r => return r,
            };
            let kept = || Bad::Kept { have, total, why: why.clone() };
            if t.restarts > seen {
                seen = t.restarts;
                if credits == 0 {
                    return Err(kept());
                }
                credits -= 1;
                stalled = 0;
                last = None;
            }
            stalled = if last.map_or(true, |l| have >= l + 65_536) { 0 } else { stalled + 1 };
            if stalled >= 3 {
                return Err(kept());
            }
            last = Some(have);
            for _ in 0..10 {
                if ctl.ask.load(SeqCst) != 0 {
                    return Err(Bad::Stopped);
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
    fn again(&self, t: &mut Task, ctl: &Ctl, file: &str) -> Result<(u64, Option<u64>), Bad> {
        t.restarts += 1;
        File::options().write(true).open(part(file)).and_then(|f| f.set_len(0)).map_err(other)?;
        self.transfer(t, ctl, file, false)
    }
    /// One connection. Without a mark of the server's version the last bytes are loaded twice and compared.
    fn transfer(&self, t: &mut Task, ctl: &Ctl, file: &str, compare: bool) -> Result<(u64, Option<u64>), Bad> {
        let kept = part_size(file).map_err(other)?;
        if t.total.is_some_and(|n| kept > n) {
            return Err(other("Partial download is larger than expected"));
        }
        let probing = std::mem::take(&mut t.probe) && kept > 0;
        let mut overlap = 0;
        let from = if kept == 0 || t.validator.is_some() || probing && compare {
            kept
        } else if compare {
            overlap = kept.min(OVERLAP);
            kept - overlap
        } else {
            0
        };
        let mut headers = t.headers.clone();
        headers.push(("Accept-Encoding".into(), "identity".into()));
        if from > 0 {
            headers.push(("Range".into(), format!("bytes={from}-")));
            if let Some(v) = &t.validator {
                headers.push(("If-Range".into(), v.clone()));
            }
        }
        let rx = fetch(&t.url, headers);
        let (status, h) = match next(&rx, ctl)? {
            Msg::Head { status, headers } => (status, headers),
            Msg::Lost(e) => return Err(lost(&e, file, 0, t.total)),
            _ => return Err(other("socket hang up")),
        };
        if status == 416 && from > 0 && compare {
            let end = range(&h).and_then(|r| r.2);
            if from == kept && (probing || t.validator.is_some()) && end == Some(kept) {
                return Ok((kept, end));
            }
            if end.is_some_and(|e| e < from || e == from && from != kept) {
                return self.again(t, ctl, file);
            }
            t.total = None;
            return Err(Bad::Kept { have: kept, total: None, why: SHORT.into() });
        }
        if !(200..300).contains(&status) {
            return Err(other(format!("Request failed with status code {status}")));
        }
        let at = if from == 0 || status != 206 {
            0
        } else if range(&h).and_then(|r| r.0) == Some(from) {
            from
        } else {
            return Err(other("Server returned an invalid resume range"));
        };
        let verify = overlap > 0 && at == from;
        let mut expected = vec![0; if verify { overlap as usize } else { 0 }];
        if verify {
            let mut f = File::open(part(file)).map_err(other)?;
            f.seek(SeekFrom::Start(at)).and_then(|_| f.read_exact(&mut expected)).map_err(|_| other("Partial download shrank during resume"))?;
        }
        if probing && at == from {
            t.total = total_of(&h, at);
            return Err(Bad::Kept { have: kept, total: t.total, why: SHORT.into() });
        }
        let append = at > 0 || verify;
        if !append && kept > 0 {
            t.restarts += 1;
        }
        let said = total_of(&h, at);
        // `bytes 5-9/*` ends somewhere, but nobody says that the file ends there.
        let open_end = range(&h).filter(|r| r.2.is_none()).and_then(|r| Some(r.1? + 1));
        let carried = t.total.filter(|n| append && kept < *n && open_end.map_or(true, |e| e < *n));
        let total = said.or(carried);
        let boundary = said.or(open_end).or(carried);
        if at == 0 && !verify {
            t.validator = validator(&h);
        }
        let (mut seen, mut got) = (0usize, at);
        let sure = |seen: usize| if seen < expected.len() { carried } else { total };
        t.total = sure(seen);
        let floor = if append { kept } else { 0 };
        self.begun(t, at.max(floor), t.total);
        let mut out = File::options().write(true).create(true).append(append).truncate(!append).open(part(file)).map_err(other)?;
        let mut told = Instant::now();
        let end = loop {
            match next(&rx, ctl)? {
                Msg::Data(b) => {
                    let mut b = &b[..];
                    got += b.len() as u64;
                    if seen < expected.len() {
                        let n = b.len().min(expected.len() - seen);
                        if b[..n] != expected[seen..seen + n] {
                            return if compare { self.again(t, ctl, file) } else { Err(other("Retained partial does not match the server content")) };
                        }
                        seen += n;
                        b = &b[n..];
                    }
                    out.write_all(b).map_err(other)?;
                    if told.elapsed() >= Duration::from_millis(500) {
                        told = Instant::now();
                        self.progress(t, got.max(floor), sure(seen));
                    }
                }
                Msg::Lost(e) => break Some(e),
                _ => break None,
            }
        };
        drop(out);
        let whole = seen >= expected.len();
        if verify && whole {
            t.validator = validator(&h);
            t.total = total;
            // Nothing new behind an open end: ask next time whether this already is the end.
            t.probe = got == kept && said.is_none() && open_end.is_some() && (end.is_none() || t.validator.is_none());
        }
        if !whole && compare && said.is_some_and(|n| got >= n) {
            // The file on the server is shorter by now.
            return self.again(t, ctl, file);
        }
        let have = got.max(floor);
        if let Some(e) = end {
            if whole && said.is_some_and(|n| part_size(file).is_ok_and(|p| p == n)) {
                // Lost after the last byte.
                return Ok((said.unwrap_or(0), said));
            }
            let bad = lost(&e, file, at, sure(seen));
            if let Bad::Kept { have, total, .. } = &bad {
                t.total = *total;
                self.progress(t, *have, *total);
            }
            return Err(bad);
        }
        if !whole {
            self.progress(t, have, carried);
            return Err(Bad::Kept { have, total: carried, why: SHORT.into() });
        }
        t.total = total.filter(|n| have <= *n);
        self.progress(t, have, t.total);
        if boundary.is_some_and(|b| got < b) || said.is_none() && open_end.is_some() {
            return Err(Bad::Kept { have, total: t.total, why: SHORT.into() });
        }
        Ok((got, t.total))
    }
    fn archive_transfer(&self, t: &mut Task, ctl: &Ctl, file: &str) -> Result<(u64, Option<u64>), Bad> {
        const RESERVE: u64 = 1 << 30;
        let begin = Instant::now();
        let secs = t.archive.unwrap_or(0);
        let longest = Duration::from_secs((secs * 2 + 600).min(24 * 3600));
        let dir = PathBuf::from(&t.dir);
        let free = |used: u64| space(&dir).is_ok_and(|n| n.saturating_sub(RESERVE) >= used);
        let mut go = || -> Result<(u64, Option<u64>), Option<Bad>> {
            let mut headers = t.headers.clone();
            headers.push(("Accept-Encoding".into(), "identity".into()));
            let rx = fetch(&t.url, headers);
            let Msg::Head { status, headers: h } = next(&rx, ctl).map_err(Some)? else { return Err(None) };
            let kind = head(&h, "content-type").unwrap_or("").to_lowercase();
            if status != 200 || ["mpegurl", "html", "json", "xml", "text/plain"].iter().any(|k| kind.contains(k)) || head(&h, "content-encoding").is_some_and(|e| !e.is_empty() && e != "identity") {
                return Err(None);
            }
            let total = head(&h, "content-length").and_then(|v| v.parse::<u64>().ok()).filter(|n| *n > 0);
            let limit = ((secs + 60) * 12_500_000).min(64 << 30).min(space(Path::new(&t.dir)).map_err(|_| None)?.saturating_sub(RESERVE) / 2);
            if limit < 188 * 3 || total.is_some_and(|n| n > limit) {
                return Err(None);
            }
            let mut out = File::options().write(true).open(part(file)).map_err(|_| None)?;
            if Ident::of(&out).ok() != t.part {
                return Err(Some(Bad::Replaced));
            }
            t.total = total;
            self.begun(t, 0, total);
            let (mut got, mut told, mut checked) = (0u64, Instant::now(), 0u64);
            loop {
                let b = match next(&rx, ctl).map_err(Some)? {
                    Msg::Data(b) => b,
                    Msg::End => break,
                    _ => return Err(None),
                };
                // Every packet of a transport stream starts with this byte.
                let first = ((188 - got % 188) % 188) as usize;
                if (first..b.len()).step_by(188).any(|i| b[i] != 0x47) {
                    return Err(None);
                }
                got += b.len() as u64;
                if got > limit || begin.elapsed() > longest || got - checked >= 16 << 20 && !free(b.len() as u64) {
                    return Err(None);
                }
                if got - checked >= 16 << 20 {
                    checked = got;
                }
                out.write_all(&b).map_err(|_| None)?;
                if told.elapsed() >= Duration::from_millis(500) {
                    told = Instant::now();
                    self.progress(t, got, total);
                }
            }
            if got < 188 * 3 || got % 188 != 0 || total.is_some_and(|n| n != got) {
                return Err(None);
            }
            Ok((got, Some(got)))
        };
        go().map_err(|e| e.unwrap_or_else(|| other("Archive download failed: the stream was interrupted, expired, exceeded the size or free-space limit, or is not a complete TS response. Retry starts from the beginning.")))
    }

    // Requests of the page
    fn row(&self, id: i64) -> R<Option<Row>> {
        self.desk.reader()?.get("SELECT * FROM downloads WHERE id=?", &[json!(id)])
    }
    /// An archive that was finished just before the program ended.
    fn finished(&self, r: &Row) -> R<bool> {
        let (id, file) = (r["id"].as_i64().unwrap_or(0), js_text(&r["file_path"]));
        if r["content_type"] != "catchup" || r["file_path"].is_null() {
            return Ok(false);
        }
        if self.has(id) {
            return Err("Download already in progress".into());
        }
        let db = self.desk.writer()?;
        let p = proof(&db, id)?;
        let Some(n) = proven(p.as_ref(), &file) else { return Ok(false) };
        let _ = sweep(p.as_ref(), &file, false);
        if db.run("UPDATE downloads SET status='completed',bytes_downloaded=?,total_bytes=?,error_message=NULL,resume_validator=NULL,updated_at=CURRENT_TIMESTAMP WHERE id=? AND status=? AND file_path=?", &[json!(n), json!(n), json!(id), r["status"].clone(), json!(file)])? == 0 {
            return Err("Download changed during completion recovery".into());
        }
        drop(db);
        self.news();
        Ok(true)
    }
    fn saved_headers(&self, r: &Row) -> R<Vec<(String, String)>> {
        let v = stored(&r["request_headers"]);
        let mut h: Vec<(String, String)> = ["User-Agent", "Origin", "Referer"].iter().filter_map(|k| Some((k.to_string(), v[*k].as_str()?.to_string()))).collect();
        if !h.iter().any(|(k, v)| k == "User-Agent" && !v.trim().is_empty()) {
            let kind = self.desk.reader()?.one("SELECT type FROM playlists WHERE id=?", &[r["playlist_id"].clone()])?;
            if kind.is_null() || kind == "xtream" {
                h.retain(|(k, _)| k != "User-Agent");
                h.push(("User-Agent".into(), AGENT.into()));
            }
        }
        Ok(h)
    }
    fn task(&self, r: &Row, dir: String, name: String, file: Option<String>) -> R<Task> {
        if !is_media(&name) {
            return Err("Unsupported download media type".into());
        }
        net::allowed(&js_text(&r["url"])).map_err(|e| Fail { name: "UnsafeUrlError", message: e.message })?;
        Ok(Task { id: r["id"].as_i64().unwrap_or(0), url: js_text(&r["url"]), headers: self.saved_headers(r)?, archive: archive(&r["content_type"], &stored(&r["catchup"]), &js_text(&r["url"]))?, dir, name, file, ..Default::default() })
    }
    fn new_name(r: &Row) -> R<String> {
        if r["content_type"] == "catchup" { Ok(clean_name(&js_text(&r["title"])) + ".ts") } else { file_name(&js_text(&r["title"]), &js_text(&r["url"])) }
    }
    pub fn load(&self, channel: &str, a: &[Value]) -> R<Value> {
        let yes = || Ok(json!({"success":true}));
        let no = |e: &str| Ok(json!({"error":e,"success":false}));
        let id = a[0].as_i64().unwrap_or(0);
        match channel {
            "DOWNLOADS_START" => return self.start_load(&a[0]),
            "DOWNLOADS_PAUSE" => match self.stop_active(id, PAUSE) {
                Some(true) => {}
                Some(false) => return no(NO_TASK),
                None => {
                    if self.unqueue(id).is_none() {
                        return no(NO_TASK);
                    }
                    put(&*self.desk.writer()?, id, "error_message=NULL,status='paused'", &[])?;
                    self.news();
                }
            },
            "DOWNLOADS_CANCEL" => match self.stop_active(id, CANCEL) {
                Some(true) => {}
                Some(false) => return no(NO_TASK),
                None => {
                    let r = match (self.unqueue(id).is_some(), self.row(id)?) {
                        (true, Some(r)) => r,
                        (false, Some(r)) if r["status"] == "paused" => r,
                        _ => return no(NO_TASK),
                    };
                    let db = self.desk.writer()?;
                    let gone = discard(&db, id, r["file_path"].as_str(), r["content_type"] == "catchup", true);
                    put(&db, id, "bytes_downloaded=0,error_message=NULL,file_path=?,resume_validator=NULL,status='canceled',total_bytes=NULL", &[if gone { Value::Null } else { r["file_path"].clone() }])?;
                    drop(db);
                    self.news();
                }
            },
            "DOWNLOADS_RESUME" | "DOWNLOADS_RETRY" => {
                let resume = channel == "DOWNLOADS_RESUME";
                let Some(r) = self.row(id)? else { return no("Download not found") };
                if resume && r["status"] != "paused" {
                    return no("Can only resume paused downloads");
                }
                if !resume && r["status"] != "failed" && r["status"] != "canceled" {
                    return no("Can only retry failed or canceled downloads");
                }
                if self.finished(&r)? {
                    return yes();
                }
                let file = r["file_path"].as_str().filter(|_| resume || r["status"] == "failed" || r["content_type"] == "catchup").map(String::from);
                let (dir, name) = match &file {
                    Some(f) => (parent(f), base(f)),
                    None => (self.folder(&a[1])?, Self::new_name(&r)?),
                };
                let mut t = self.task(&r, dir, name, file)?;
                let set = if t.file.is_some() || resume { "error_message=NULL,file_name=?,status='queued'" } else { "bytes_downloaded=0,error_message=NULL,file_name=?,file_path=NULL,resume_validator=NULL,status='queued',total_bytes=NULL" };
                let n = self.desk.writer()?.run(&format!("UPDATE downloads SET {set},updated_at=CURRENT_TIMESTAMP WHERE id=? AND status=?"), &[json!(t.name), json!(id), r["status"].clone()])?;
                if n == 0 {
                    return no(if resume { "Can only resume paused downloads" } else { "Download is no longer retryable" });
                }
                if t.file.is_some() {
                    t.validator = r["resume_validator"].as_str().map(String::from);
                    t.total = r["total_bytes"].as_u64();
                }
                self.enqueue(t);
            }
            "DOWNLOADS_REDOWNLOAD_MISSING" => {
                let Some(r) = self.row(id)? else { return no("Download not found") };
                if r["status"] != "completed" {
                    return no("Can only re-download missing completed files");
                }
                let f = js_text(&r["file_path"]);
                if r["file_path"].is_string() && !is_media(&f) {
                    return Err("Unsupported download media type".into());
                }
                if Path::new(&f).symlink_metadata().is_ok_and(|m| m.is_file()) {
                    self.news();
                    return Ok(json!({"recovered":true,"success":true}));
                }
                if r["file_path"].is_null() || !Path::new(&parent(&f)).is_dir() {
                    return no("Download folder is unavailable");
                }
                let old = r["content_type"] == "catchup";
                let t = self.task(&r, parent(&f), base(&f), (!old).then(|| f.clone()))?;
                let db = self.desk.writer()?;
                if !discard(&db, id, Some(&f), old, false) {
                    return no("Could not delete the previous partial file");
                }
                let n = db.run("UPDATE downloads SET bytes_downloaded=0,file_path=?,error_message=NULL,resume_validator=NULL,status='queued',total_bytes=NULL,updated_at=CURRENT_TIMESTAMP WHERE id=? AND status='completed'", &[json!(t.file), json!(id)])?;
                drop(db);
                if n == 0 {
                    return no("Download is no longer recoverable");
                }
                self.enqueue(t);
            }
            "DOWNLOADS_REMOVE" => {
                const BUSY: &str = "Download is completing; try again shortly";
                self.unqueue(id);
                if self.stop_active(id, CANCEL) == Some(false) {
                    return no(BUSY);
                }
                // Its file is free when the transfer is over.
                let (q, late) = self.loads.settled.wait_timeout_while(self.queue(), Duration::from_secs(10), |q| q.active.as_ref().is_some_and(|a| a.0 == id)).unwrap_or_else(|e| e.into_inner());
                drop(q);
                if late.timed_out() {
                    return no(BUSY);
                }
                if let Some(r) = self.row(id)? {
                    if !self.drop_rows(vec![r])? {
                        return no("Could not delete the partial file");
                    }
                }
                self.refresh_art();
            }
            "DOWNLOADS_CLEAR_COMPLETED" => {
                let (more, args) = if truthy(&a[0]) { (" AND playlist_id=?", &a[..1]) } else { ("", &a[..0]) };
                let rows = self.desk.reader()?.all(&format!("SELECT * FROM downloads WHERE status IN ('completed','failed','canceled'){more}"), args)?;
                let _ = self.drop_rows(rows.into_iter().filter(|r| !self.has(r["id"].as_i64().unwrap_or(0))).collect());
                self.refresh_art();
            }
            "DOWNLOADS_UPDATE_METADATA" => {
                let r = self.describe(id, &a[1]);
                return match r {
                    Ok(v) => {
                        if v["success"] == true {
                            self.refresh_art();
                        }
                        Ok(v)
                    }
                    Err(e) if e.message.contains("metadata snapshot") => no(&e.message),
                    Err(_) => no("Could not update download metadata"),
                };
            }
            "DOWNLOADS_SELECT_FOLDER" => {
                let v = self.choose(json!({"title":"Select Download Folder","folder":true,"initial":self.desk.data.join("Downloads")}));
                if let Some(d) = v.as_str() {
                    let d = std::path::absolute(d)?.to_string_lossy().into_owned();
                    crate::profile::replace(&self.desk.data.join("Profile/download-directory-authorization.json"), json!({"directory":d,"version":1}).to_string().as_bytes())?;
                    return Ok(json!(d));
                }
                return Ok(Value::Null);
            }
            c => return self.show_file("downloads", c == "DOWNLOADS_PLAY_FILE", &a[0]),
        }
        yes()
    }
    /// Deletes rows and their partial files. False when a file could not be removed.
    fn drop_rows(&self, rows: Vec<Row>) -> R<bool> {
        let db = self.desk.writer()?;
        let mut all = true;
        for r in &rows {
            let (id, file, old) = (r["id"].as_i64().unwrap_or(0), r["file_path"].as_str(), r["content_type"] == "catchup");
            let whole = old && r["status"] != "completed" && file.is_some_and(|f| proven(proof(&db, id).ok().flatten().as_ref(), f).is_none());
            if discard(&db, id, file, old, whole) {
                db.run("DELETE FROM downloads WHERE id=?", &[json!(id)])?;
            } else {
                all = false;
            }
        }
        drop(db);
        if !rows.is_empty() {
            self.news();
        }
        Ok(all)
    }
    /// The row that already stands for this title. Some(None) when two rows claim it.
    fn twin(&self, d: &Value) -> R<Option<Option<(Row, bool)>>> {
        let db = self.desk.reader()?;
        let start = if d["contentType"] == "catchup" { json!(d["catchup"]["startTimestamp"].as_i64().unwrap_or(0)) } else { Value::Null };
        let own = db.get("SELECT * FROM downloads WHERE playlist_id=? AND content_type=? AND xtream_id=? AND (?4 IS NULL OR programme_start=?4) LIMIT 1", &[d["playlistId"].clone(), d["contentType"].clone(), d["xtreamId"].clone(), start])?;
        let at = [&d["seriesXtreamId"], &d["seasonNumber"], &d["episodeNumber"]];
        if d["contentType"] != "episode" || at.iter().any(|v| v.as_i64().is_none()) {
            return Ok(Some(own.map(|r| (r, false))));
        }
        let scope = &d["episodeIdentityScope"];
        let mut args = vec![d["playlistId"].clone()];
        args.extend(at.map(Value::clone));
        let mut near = db.all("SELECT * FROM downloads WHERE playlist_id=? AND content_type='episode' AND series_xtream_id=? AND season_number=? AND episode_number=?", &args)?;
        near.retain(|r| r["episode_identity_scope"].is_null() || r["episode_identity_scope"] == *scope);
        let same = |r: &Row| own.as_ref().is_some_and(|o| o["id"] == r["id"]);
        if !scope.is_null() && near.iter().any(|r| r["episode_identity_scope"].is_null() && !same(r)) {
            return Ok(None);
        }
        near.retain(|r| r["episode_identity_scope"] == *scope);
        if near.len() > 1 || near.first().is_some_and(|r| own.is_some() && !same(r)) {
            return Ok(None);
        }
        if let Some(o) = &own {
            let differs = [("series_xtream_id", at[0]), ("season_number", at[1]), ("episode_number", at[2])].iter().any(|(k, v)| o[*k] != **v);
            let placed = ["series_xtream_id", "season_number", "episode_number"].iter().all(|k| !o[*k].is_null());
            if !scope.is_null() && !o["episode_identity_scope"].is_null() && o["episode_identity_scope"] != *scope || placed && differs {
                return Ok(None);
            }
            return Ok(Some(own.map(|r| (r, false))));
        }
        Ok(Some(near.pop().map(|r| (r, true))))
    }
    fn start_load(&self, d: &Value) -> R<Value> {
        let snap = if d["metadataSnapshot"].is_null() { None } else { Some(Snapshot::new(&d["metadataSnapshot"])?) };
        if !truthy(&d["playlistId"]) {
            return Err("playlistId is required for downloads".into());
        }
        let url = d["url"].as_str().unwrap_or("").to_string();
        let old = match self.twin(d)? {
            None => return Ok(json!({"error":"Download identity conflict","success":false})),
            Some(o) => o,
        };
        let refuse = |e: &str, id: &Value, why: Option<&str>| {
            let mut v = json!({"error":e,"id":id,"success":false});
            if let Some(w) = why {
                v["reason"] = json!(w);
            }
            Ok(v)
        };
        const DONE: &str = "already-downloaded";
        if let Some((r, _)) = &old {
            if let Some(s) = &snap {
                s.fits(&r["content_type"])?;
                s.differs(&js_text(&r["url"]))?;
                s.differs(&url)?;
            }
            if r["content_type"] != "vod" && r["status"] == "completed" {
                match here(r["file_path"].as_str().unwrap_or("")) {
                    None => return refuse("Could not verify the completed download file", &r["id"], None),
                    Some(true) => return refuse("Download already completed", &r["id"], Some(DONE)),
                    _ => {}
                }
            }
            if !matches!(r["status"].as_str(), Some("completed" | "failed" | "canceled")) {
                return refuse("Download already in progress", &r["id"], Some("already-in-progress"));
            }
            if self.finished(r)? {
                return refuse("Download already completed", &r["id"], Some(DONE));
            }
        } else if let Some(s) = &snap {
            s.fits(&d["contentType"])?;
            s.differs(&url)?;
        }
        let kind = old.as_ref().map_or(&d["contentType"], |(r, _)| &r["content_type"]);
        let secs = archive(&d["contentType"], &d["catchup"], &url)?;
        let dir = self.folder(&d["downloadFolder"])?;
        net::allowed(&url).map_err(|e| Fail { name: "UnsafeUrlError", message: e.message })?;
        let title = js_text(&d["title"]);
        let name = if secs.is_some() { clean_name(&title) + ".ts" } else { file_name(&title, &url)? };
        let headers: Vec<(String, String)> = [("User-Agent", "userAgent"), ("Origin", "origin"), ("Referer", "referer")].iter().filter_map(|(n, k)| Some((n.to_string(), d["headers"][*k].as_str().filter(|t| !t.is_empty())?.to_string()))).collect();
        let kept = if headers.is_empty() { Value::Null } else { json!(headers.iter().map(|(k, v)| (k.clone(), json!(v))).collect::<Map<_, _>>().into_iter().collect::<Value>().to_string()) };
        let (catchup, start) = if secs.is_some() { (json!(d["catchup"].to_string()), d["catchup"]["startTimestamp"].clone()) } else { (Value::Null, json!(0)) };
        let _ = kind;
        let db = self.desk.writer()?;
        let id = match &old {
            Some((r, moved)) => {
                let id = r["id"].as_i64().unwrap_or(0);
                let was = r["content_type"] == "catchup";
                let whole = was && r["file_path"].as_str().is_some_and(|f| proven(proof(&db, id).ok().flatten().as_ref(), f).is_none());
                if !discard(&db, id, r["file_path"].as_str(), was, whole) {
                    return refuse("Could not delete the previous partial file", &r["id"], None);
                }
                put(&db, id, "catchup=?,programme_start=?,bytes_downloaded=0,error_message=NULL,file_name=?,file_path=NULL,metadata_snapshot=coalesce(?,metadata_snapshot),request_headers=?,resume_validator=NULL,status='queued',total_bytes=NULL,url=?,xtream_id=?,episode_identity_scope=coalesce(?,episode_identity_scope)",
                    &[catchup, start, json!(name), json!(snap.map(|s| s.text())), kept, json!(url), if *moved { d["xtreamId"].clone() } else { r["xtream_id"].clone() }, d["episodeIdentityScope"].clone()])?;
                id
            }
            None => {
                if db.one("SELECT count(*) FROM playlists WHERE id=?", &[d["playlistId"].clone()])? == 0 {
                    db.run("INSERT INTO playlists(id,mac_address,name,server_url,type,url) VALUES(?,?,?,?,?,?)", &[d["playlistId"].clone(), d["macAddress"].clone(), if truthy(&d["playlistName"]) { d["playlistName"].clone() } else { json!("Unknown Playlist") }, d["serverUrl"].clone(), if truthy(&d["playlistType"]) { d["playlistType"].clone() } else { json!("stalker") }, d["portalUrl"].clone()])?;
                }
                db.run("INSERT INTO downloads(content_type,catchup,programme_start,episode_number,episode_identity_scope,file_name,metadata_snapshot,playlist_id,poster_url,request_headers,season_number,series_xtream_id,status,title,url,xtream_id) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,'queued',?,?,?)",
                    &[d["contentType"].clone(), catchup, start, d["episodeNumber"].clone(), d["episodeIdentityScope"].clone(), json!(name), json!(snap.map(|s| s.text())), d["playlistId"].clone(), d["posterUrl"].clone(), kept, d["seasonNumber"].clone(), d["seriesXtreamId"].clone(), json!(title), json!(url), d["xtreamId"].clone()])?;
                db.last()
            }
        };
        drop(db);
        self.enqueue(Task { id, url, headers, dir, name, archive: secs, ..Default::default() });
        Ok(json!({"id":id,"success":true}))
    }
    fn describe(&self, id: i64, v: &Value) -> R<Value> {
        let s = Snapshot::new(v)?;
        let db = self.desk.writer()?;
        db.tx(|| {
            let Some(r) = db.get("SELECT * FROM downloads WHERE id=?", &[json!(id)])? else { return Ok(json!({"error":"Download not found","success":false})) };
            s.fits(&r["content_type"])?;
            s.differs(&js_text(&r["url"]))?;
            if r["content_type"] != "episode" || r["series_xtream_id"].as_i64().unwrap_or(0) <= 0 {
                put(&db, id, "metadata_snapshot=?", &[json!(s.text())])?;
                return Ok(json!({"success":true}));
            }
            // All episodes of a series share its description and keep their own episode.
            for m in db.all("SELECT * FROM downloads WHERE playlist_id=? AND series_xtream_id=? AND content_type='episode'", &[r["playlist_id"].clone(), r["series_xtream_id"].clone()])? {
                let own = Snapshot::stored(&m["metadata_snapshot"]).map(|s| s.0["episode"].clone()).filter(|e| !e.is_null());
                let own = own.or_else(|| (m["season_number"].is_i64() && m["episode_number"].is_i64()).then(|| json!({"episodeNumber":m["episode_number"],"seasonNumber":m["season_number"],"title":m["title"]})));
                let mut one = s.0.clone();
                one["episode"] = own.unwrap_or_default();
                let one = Snapshot::new(&one)?;
                one.differs(&js_text(&m["url"]))?;
                put(&db, m["id"].as_i64().unwrap_or(0), "metadata_snapshot=?", &[json!(one.text())])?;
            }
            Ok(json!({"success":true}))
        })
    }
    /// Downloads that the end of the last run interrupted.
    pub fn repair_loads(&self) -> R<()> {
        let rows = self.desk.reader()?.all("SELECT * FROM downloads WHERE status IN ('queued','downloading')", &[])?;
        for r in rows {
            let (id, old) = (r["id"].as_i64().unwrap_or(0), r["content_type"] == "catchup");
            if self.has(id) {
                continue;
            }
            let (file, active) = (r["file_path"].as_str().unwrap_or(""), r["status"] == "downloading");
            let db = self.desk.writer()?;
            let p = if old { proof(&db, id)? } else { None };
            let done = if !active || file.is_empty() {
                None
            } else if old {
                proven(p.as_ref(), file)
            } else {
                r["total_bytes"].as_u64().filter(|n| Path::new(file).metadata().is_ok_and(|m| m.is_file() && m.len() == *n))
            };
            if let Some(n) = done {
                discard(&db, id, Some(file), old, false);
                put(&db, id, "bytes_downloaded=?,total_bytes=?,error_message=NULL,status='completed'", &[json!(n), json!(n)])?;
                continue;
            }
            let have = if file.is_empty() { 0 } else { part_size(file).unwrap_or(0) };
            let foreign = old && !file.is_empty() && p.as_ref().is_some_and(|p| match look(&part(file)) {
                Ok((_, i)) => Ident::read(&p["partialIdentity"]) != Some(i),
                Err(e) => !missing(&e),
            });
            if !foreign && (!active || have > 0) {
                put(&db, id, "bytes_downloaded=?,error_message=NULL,status='paused'", &[json!(have)])?;
                continue;
            }
            let gone = foreign || discard(&db, id, Some(file), old, true);
            put(&db, id, if gone { "error_message='Download interrupted by application restart',file_path=NULL,status='failed'" } else { "error_message='Download interrupted by application restart',status='failed'" }, &[])?;
        }
        // Leftovers of finished downloads.
        let db = self.desk.writer()?;
        for r in db.all("SELECT id,file_path,content_type FROM downloads WHERE status='completed' AND file_path IS NOT NULL", &[])? {
            let f = js_text(&r["file_path"]);
            if part(&f).exists() {
                discard(&db, r["id"].as_i64().unwrap_or(0), Some(&f), r["content_type"] == "catchup", false);
            }
        }
        Ok(())
    }

    // Pictures of finished downloads
    pub fn art_if_old(&self) {
        let due = self.loads.art.lock().is_ok_and(|a| !a.running && a.last.map_or(true, |t| t.elapsed() > Duration::from_secs(600)));
        if due {
            self.refresh_art();
        }
    }
    fn refresh_art(&self) {
        let Some(w) = self.me() else { return };
        {
            let Ok(mut a) = self.loads.art.lock() else { return };
            if a.running {
                a.again = true;
                return;
            }
            a.running = true;
        }
        std::thread::spawn(move || loop {
            if let Ok(mut a) = w.loads.art.lock() {
                a.again = false;
                a.last = Some(Instant::now());
            }
            if w.gather_art().unwrap_or(false) {
                w.news();
            }
            let Ok(mut a) = w.loads.art.lock() else { return };
            if !a.again {
                a.running = false;
                return;
            }
        });
    }
    fn gather_art(&self) -> R<bool> {
        const MOST: u64 = 512 << 20;
        let dir = self.desk.data.join("Profile/download-artwork");
        let mut want: HashMap<String, (String, String)> = HashMap::new();
        for r in self.desk.reader()?.all("SELECT metadata_snapshot,poster_url,url FROM downloads WHERE status='completed'", &[])? {
            let (s, stream) = (Snapshot::stored(&r["metadata_snapshot"]).map(|s| s.0).unwrap_or_default(), js_text(&r["url"]));
            for u in snapshot::pictures(&s, &r["poster_url"]) {
                if u != stream {
                    want.entry(snapshot::key(&u)).or_insert((u, stream.clone()));
                }
            }
        }
        let (mut news, mut size) = (false, 0);
        let mut have = std::collections::HashSet::new();
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let key = name.split('.').next().unwrap_or("").to_string();
            if key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
                continue;
            }
            if name.ends_with(".tmp") || !want.contains_key(&key) || !have.insert(key.clone()) {
                news |= std::fs::remove_file(e.path()).is_ok() && !name.ends_with(".tmp");
                have.remove(&key);
            } else {
                size += e.metadata().map_or(0, |m| m.len());
            }
        }
        if let Ok(mut a) = self.loads.art.lock() {
            a.failed.retain(|k, t| want.contains_key(k) && t.elapsed() < Duration::from_secs(600));
            want.retain(|k, _| !have.contains(k) && !a.failed.contains_key(k));
        }
        let left = Mutex::new((want.into_iter().collect::<Vec<_>>(), size, news));
        std::thread::scope(|s| {
            for _ in 0..2 {
                s.spawn(|| loop {
                    let Some((k, (url, stream))) = left.lock().ok().and_then(|mut l| if l.1 >= MOST { None } else { l.0.pop() }) else { return };
                    match picture(&url, &stream) {
                        Some((ext, b)) if std::fs::create_dir_all(&dir).is_ok() && crate::profile::replace(&dir.join(format!("{k}.{ext}")), &b).is_ok() => {
                            if let Ok(mut l) = left.lock() {
                                l.1 += b.len() as u64;
                                l.2 = true;
                            }
                        }
                        _ => {
                            if let Ok(mut a) = self.loads.art.lock() {
                                a.failed.insert(k, Instant::now());
                            }
                        }
                    }
                });
            }
        });
        Ok(left.into_inner().map(|l| l.2).unwrap_or(false))
    }
}
/// Loads one picture. The address must be public or the one of the film.
fn picture(url: &str, stream: &str) -> Option<(&'static str, Vec<u8>)> {
    art_url(&json!(url)).ok()??;
    let host = |u: &str| Url::parse(u).ok()?.host_str().map(String::from);
    let r = net::ask(&net::Ask { url: url.into(), headers: vec![("Accept".into(), "image/*".into())], timeout: 15_000, limit: 5 << 20, local: host(url) == host(stream), local_redirect: false, ..Default::default() }, &AtomicBool::new(false)).ok()?;
    let b = r.body;
    let ext = match &b[..] {
        [0xff, 0xd8, 0xff, ..] => "jpg",
        [0x89, b'P', b'N', b'G', 13, 10, 26, 10, ..] => "png",
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => "gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "webp",
        [_, _, _, _, b'f', b't', b'y', b'p', b'a', b'v', b'i', b'f' | b's', ..] => "avif",
        [b'B', b'M', ..] if b.len() > 26 => "bmp",
        _ => return None,
    };
    (r.status < 300).then_some((ext, b))
}
#[test]
fn parts() {
    assert_eq!(clean_name(" a/b:c "), "a_b_c");
    assert_eq!((clean_name("con.x"), clean_name("COM1"), clean_name("...")), ("_con.x".into(), "_COM1".into(), "download".into()));
    let n = |u: &str| file_name("T", u).map_err(|e| e.message);
    assert_eq!(n("http://h/movie/a/b/5.mkv").unwrap(), "T.mkv");
    assert_eq!(n("http://h/play.php?ext=ts").unwrap(), "T.ts");
    assert_eq!(n("http://h/play").unwrap(), "T.mp4");
    assert!(n("http://h/x.exe").is_err());
    let h = |v: &str| vec![("Content-Range".to_string(), v.to_string())];
    assert_eq!(range(&h("bytes 5-9/10")), Some((Some(5), Some(9), Some(10))));
    assert_eq!(range(&h("bytes 5-9/*")), Some((Some(5), Some(9), None)));
    assert_eq!(range(&h("bytes */10")), Some((None, None, Some(10))));
    assert!(archive(&json!("catchup"), &json!({"channelName":"a","startTimestamp":5,"stopTimestamp":9}), "http://h/a.ts").unwrap() == Some(4));
}
