//! Conversion for devices whose browser cannot play a stream, with FFmpeg. Work happens only while somebody watches.
use super::{
    http::{file, Req, Res, Server},
    store::body,
};
use crate::{
    desk::truthy,
    net::{self, Ask},
    when,
    work::random,
};
use regex::Regex;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io::Read,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering::SeqCst},
        Arc, LazyLock, Mutex, MutexGuard,
    },
    time::{Duration, Instant},
};
use tauri::Url;
#[derive(Default)]
struct Encoder {
    child: Option<Child>,
    next: usize,
    runs: usize,
}
impl Encoder {
    fn end(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
    fn busy(&mut self) -> bool {
        self.child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)))
    }
}
/// A film that is made piece by piece, where the viewer is.
struct Film {
    list: String,
    count: usize,
    filter: String,
}
struct Job {
    id: String,
    client: String,
    last: AtomicI64,
    dir: PathBuf,
    closed: AtomicBool,
    relay: Mutex<Option<Server>>,
    input: Mutex<Vec<String>>,
    encoder: Mutex<Encoder>,
    film: Mutex<Option<Arc<Film>>>,
    height: AtomicU32,
    trim: AtomicU32,
}
pub struct Media {
    bin: PathBuf,
    data: PathBuf,
    jobs: Mutex<HashMap<String, Arc<Job>>>,
    bars: Mutex<HashMap<String, f64>>,
    ended: Arc<AtomicBool>,
    ends: Mutex<Vec<std::thread::JoinHandle<()>>>,
    reports: Mutex<(i64, u32)>,
}
fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}
/// What `ffmpeg -i` prints about a file: the first video and sound track and the length.
#[derive(Default, Debug, PartialEq)]
struct About {
    video: Option<Video>,
    audio: Option<String>,
    length: Option<f64>,
}
#[derive(Default, Debug, PartialEq, Clone)]
struct Video {
    codec: String,
    format: String,
    progressive: bool,
    width: i64,
    height: i64,
    square: bool,
}
fn describe(text: &str) -> About {
    static R: LazyLock<[Regex; 4]> = LazyLock::new(|| {
        [r"(?m)^ {2}Duration: (\d+):(\d+):([\d.]+)", r"^ {2}Stream #0:\d+(?:\[0x[\da-f]+\])?(?:\([^)]*\))?: (Video|Audio): (\w+)(.*)$", r", (\d+)x(\d+)(?: \[SAR (\d+:\d+) DAR|[, ]|$)", r", ([a-z]\w*)(?:\(([^)]*)\))?$"].map(|r| Regex::new(r).expect("a fixed pattern"))
    });
    let mut a = About::default();
    if let Some(c) = R[0].captures(text) {
        let n = |i: usize| c[i].parse::<f64>().unwrap_or(0.);
        a.length = Some(n(1) * 3600. + n(2) * 60. + n(3));
    }
    // Only the first input counts. Titles are indented deeper and cannot start such a line.
    for c in text.lines().filter_map(|l| R[1].captures(l)) {
        if &c[1] == "Audio" {
            a.audio.get_or_insert_with(|| c[2].into());
            continue;
        }
        if a.video.is_some() {
            continue;
        }
        let mut v = Video { codec: c[2].into(), square: true, ..Default::default() };
        let rest = c.get(3).map_or("", |m| m.as_str());
        let mut before = rest;
        if let Some(s) = R[2].captures(rest) {
            v.width = s[1].parse().unwrap_or(0);
            v.height = s[2].parse().unwrap_or(0);
            v.square = s.get(3).map_or(true, |m| m.as_str() == "1:1");
            before = &rest[..s.get(0).map_or(0, |m| m.start())];
        }
        if let Some(f) = R[3].captures(before) {
            v.format = f[1].into();
            v.progressive = f.get(2).is_some_and(|m| m.as_str().split(|c: char| !c.is_alphanumeric()).any(|w| w == "progressive"));
        }
        a.video = Some(v);
    }
    a
}
impl Video {
    fn plain(&self) -> bool {
        self.codec == "h264" && matches!(self.format.as_str(), "yuv420p" | "yuvj420p")
    }
}
/// The picture without black bars, for each frame of the output of `cropdetect`.
fn crops(text: &str) -> Vec<HashMap<&str, i64>> {
    text.split("frame:")
        .skip(1)
        .map(|f| f.split("lavfi.cropdetect.").skip(1).filter_map(|p| p.lines().next()?.split_once('=')).filter_map(|(k, v)| Some((k, v.trim().parse().ok()?))).collect())
        .collect()
}
fn even(x: f64) -> i64 {
    2 * (x / 2.).floor() as i64
}
fn round_even(x: f64) -> i64 {
    2 * (x / 2. + 0.5).floor() as i64
}
impl Job {
    fn open(&self) -> bool {
        !self.closed.load(SeqCst)
    }
    fn command(&self, bin: &Path, args: &[&str], out: bool, err: bool) -> std::io::Result<Child> {
        let pipe = |on: bool| if on { Stdio::piped() } else { Stdio::null() };
        let mut c = Command::new(bin.join("ffmpeg.exe"));
        c.args(args).stdin(Stdio::null()).stdout(pipe(out)).stderr(pipe(err)).creation_flags(0x0800_0000);
        if self.dir.is_dir() {
            c.current_dir(&self.dir);
        }
        c.spawn()
    }
    /// What a short run prints. Ends with the job and with its time.
    fn listen(&self, bin: &Path, args: &[&str], err: bool, ms: u64, r: Option<&Req>) -> Option<(bool, String)> {
        let mut c = self.command(bin, args, !err, err).ok()?;
        let from: Box<dyn Read + Send> = if err { Box::new(c.stderr.take()?) } else { Box::new(c.stdout.take()?) };
        let read = std::thread::spawn(move || {
            let (mut from, mut b, mut all) = (from, [0; 8192], vec![]);
            while let Ok(n @ 1..) = from.read(&mut b) {
                if all.len() < 65536 {
                    all.extend_from_slice(&b[..n]);
                }
            }
            all
        });
        let end = Instant::now() + Duration::from_millis(ms);
        let good = loop {
            match c.try_wait() {
                Ok(Some(s)) => break s.success(),
                Ok(None) if self.open() && Instant::now() < end && !r.is_some_and(Req::gone) => sleep(30),
                _ => {
                    let _ = c.kill();
                    let _ = c.wait();
                    break false;
                }
            }
        };
        Some((good, String::from_utf8_lossy(&read.join().unwrap_or_default()).into()))
    }
    fn piece(&self, bin: &Path, f: &Film, n: usize) -> bool {
        let there = |n: usize| self.dir.join(format!("seg{n}.ts")).is_file();
        if there(n) {
            return true;
        }
        let mut e = hold(&self.encoder);
        if there(n) || !self.open() {
            return self.open();
        }
        if !e.busy() || n < e.next || n > e.next + 2 {
            e.end();
            e.next = n;
            e.runs += 1;
            let (at, first, list) = ((n * 4).to_string(), n.to_string(), format!("run{}.m3u8", e.runs));
            let input = hold(&self.input).clone();
            let mut a = vec!["-v", "error", "-nostdin", "-threads", "2", "-ss", &at];
            a.extend(input.iter().map(String::as_str));
            a.extend(["-map", "0:v:0", "-map", "0:a:0?", "-vf", &f.filter, "-c:v", "libx264", "-threads", "4", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p", "-sc_threshold", "0", "-force_key_frames", "expr:gte(t,n_forced*4)", "-c:a", "aac", "-ac", "2", "-b:a", "160k", "-output_ts_offset", &at, "-f", "hls", "-hls_time", "4", "-start_number", &first, "-hls_segment_filename", "seg%d.ts", "-hls_list_size", "4", "-hls_flags", "temp_file", &list]);
            e.child = self.command(bin, &a, false, false).ok();
        }
        for _ in 0..240 {
            if !self.open() {
                break;
            }
            while e.next < f.count && there(e.next) {
                e.next += 1;
            }
            if there(n) {
                return true;
            }
            if !e.busy() {
                return there(n);
            }
            sleep(100);
        }
        false
    }
}
/// Bars above and below the picture in two places of a film.
fn measure(j: &Job, bin: &Path, input: &[String], v: &Video, length: Option<f64>, r: &Req) -> i64 {
    let (w, h) = (v.width, v.height);
    let Some(length) = length.filter(|l| *l >= 4.) else { return 0 };
    if !(320..=4096).contains(&w) || !(180..=2160).contains(&h) || (w as f64 / h as f64 - 16. / 9.).abs() > 0.035 || !v.progressive || !v.square {
        return 0;
    }
    let mut trim = 0;
    for part in [0.19, 0.61] {
        let at = (length * part).to_string();
        let mut a = vec!["-v", "error", "-nostdin", "-threads", "2", "-ss", &at];
        a.extend(input.iter().map(String::as_str));
        a.extend(["-map", "0:v:0", "-an", "-frames:v", "6", "-vf", "cropdetect=limit=20:round=2:skip=0:reset=1,metadata=mode=print:file=-", "-f", "null", "NUL"]);
        let Some((true, text)) = j.listen(bin, &a, false, 3200, Some(r)) else { return 0 };
        let all = crops(&text);
        if all.len() < 5 {
            return 0;
        }
        for b in all {
            let n = |k: &str| b.get(k).copied().unwrap_or(-1);
            let (bw, bh, y) = (n("w"), n("h"), n("y"));
            if !(bw >= w - 4 && y as f64 >= h as f64 * 0.02 && (y as f64) < h as f64 * 0.18 && (h - bh - 2 * y).abs() <= 2) || trim > 0 && (trim - y).abs() > 2 {
                return 0;
            }
            trim = (if trim > 0 { trim } else { h }).min(y).min(h - bh - y);
        }
    }
    trim / 2 * 2
}
/// The input for FFmpeg: a local address that leads to this one stream only.
fn relay(url: String, local: bool) -> std::io::Result<(Server, Vec<String>)> {
    let secret = format!("/{}", super::crypt::hex(&random::<24>()));
    let path = secret.clone();
    let app = move |r: &mut Req| {
        if r.method != "GET" || r.path != path {
            return Res::new(404);
        }
        let mut headers = vec![("User-Agent".to_string(), "IPTVCraft/1.0".to_string()), ("Accept".into(), "*/*".into())];
        if let Some(h) = r.header("range") {
            headers.push(("Range".into(), h.into()));
        }
        let Ok(mut s) = net::begin(&Ask { url: url.clone(), headers, timeout: 18_000, steps: true, raw: true, local, local_redirect: local, ..Default::default() }) else { return Res::new(502) };
        let mut a = Res::new(s.status as u16);
        for k in ["content-type", "content-length", "content-range", "accept-ranges"] {
            if let Some(v) = s.header(k) {
                a.set(k, v);
            }
        }
        a.body = super::http::Body::Flow(Box::new(move |out| {
            use std::io::Write;
            let mut b = vec![0; 64 << 10];
            loop {
                match s.next(&mut b).map_err(std::io::Error::other)? {
                    0 => return Ok(()),
                    n => out.write_all(&b[..n])?,
                }
            }
        }));
        a
    };
    let s = Server::open(([127, 0, 0, 1], 0).into(), None, Arc::new(app))?;
    let address = format!("http://127.0.0.1:{}{secret}", s.at.port());
    let input = ["-protocol_whitelist", "http,tcp", "-format_whitelist", "mov,matroska,webm,avi,mpegts,mpeg,flv,asf,ogg,m4v,mp3,aac,flac,wav", "-rw_timeout", "18000000", "-i", &address].map(String::from).to_vec();
    Ok((s, input))
}
impl Media {
    pub fn new(bin: PathBuf, data: PathBuf) -> Arc<Self> {
        let bin = std::env::var_os("IPTVCRAFT_FFMPEG_DIR").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or(bin);
        Arc::new(Media { bin, data, jobs: Default::default(), bars: Default::default(), ended: Default::default(), ends: Default::default(), reports: Default::default() })
    }
    pub fn available(&self) -> bool {
        self.bin.join("ffmpeg.exe").is_file()
    }
    fn stop(&self, id: &str) {
        let Some(j) = hold(&self.jobs).remove(id) else { return };
        j.closed.store(true, SeqCst);
        let end = std::thread::spawn(move || {
            drop(hold(&j.relay).take());
            hold(&j.encoder).end();
            for _ in 0..40 {
                if !j.dir.exists() || std::fs::remove_dir_all(&j.dir).is_ok() {
                    return;
                }
                sleep(50);
            }
        });
        let mut l = hold(&self.ends);
        l.retain(|t| !t.is_finished());
        l.push(end);
    }
    /// Everything that one tab of a device watches.
    pub fn drop_client(&self, client: &str) {
        let l: Vec<String> = hold(&self.jobs).values().filter(|j| j.client == client).map(|j| j.id.clone()).collect();
        l.iter().for_each(|id| self.stop(id));
    }
    pub fn shutdown(&self) {
        self.ended.store(true, SeqCst);
        let l: Vec<String> = hold(&self.jobs).keys().cloned().collect();
        l.iter().for_each(|id| self.stop(id));
        let l = std::mem::take(&mut *hold(&self.ends));
        l.into_iter().for_each(|t| drop(t.join()));
    }
    /// Ends what nobody asked for in 90 seconds, or what grew too large. Runs while there is work.
    fn watch(self: Arc<Self>) {
        loop {
            sleep(10_000);
            let l: Vec<Arc<Job>> = hold(&self.jobs).values().cloned().collect();
            if l.is_empty() {
                return;
            }
            for j in l {
                let size = || std::fs::read_dir(&j.dir).map_or(0, |d| d.flatten().filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum::<u64>());
                if when::now() - j.last.load(SeqCst) > 90_000 || size() > 8 << 30 {
                    self.stop(&j.id);
                }
            }
        }
    }
    fn job(&self, id: &str) -> Option<Arc<Job>> {
        hold(&self.jobs).get(id).cloned()
    }
    pub fn send(&self, r: &Req, id: &str, name: &str) -> Res {
        let n = name.strip_prefix("seg").and_then(|n| n.strip_suffix(".ts")).filter(|n| !n.is_empty() && n.len() < 9 && n.bytes().all(|b| b.is_ascii_digit()));
        let Some(j) = self.job(id).filter(|_| n.is_some() || name == "index.m3u8") else { return Res::new(404) };
        j.last.store(when::now(), SeqCst);
        let list = |t: String| Res::text(200, "application/vnd.apple.mpegurl", t);
        let film = hold(&j.film).clone();
        let a = match (film, n) {
            (Some(f), None) => list(f.list.clone()),
            (Some(f), Some(n)) => match n.parse::<usize>() {
                Ok(i) if i < f.count && i.to_string() == n => if j.piece(&self.bin, &f, i) { file(r, &j.dir.join(name)).unwrap_or_else(|| Res::new(404)) } else { Res::new(503) },
                _ => Res::new(404),
            },
            (None, None) if j.trim.load(SeqCst) > 0 => std::fs::read_to_string(j.dir.join(name)).map_or_else(|_| Res::new(404), |t| list(t.replacen("#EXTM3U", "#EXTM3U\n#EXT-X-START:TIME-OFFSET=0", 1))),
            _ => file(r, &j.dir.join(name)).unwrap_or_else(|| Res::new(404)),
        };
        a.with("Cache-Control", "no-store").with("Referrer-Policy", "no-referrer")
    }
    pub fn touch(&self, r: &Req, id: &str) -> Res {
        let Some(j) = self.job(id) else { return Res::new(404) };
        j.last.store(when::now(), SeqCst);
        let film = hold(&j.film).is_some();
        if r.arg("bars").as_deref() != Some("1") || j.height.load(SeqCst) == 0 && !film {
            return Res::new(204);
        }
        Res::json(200, &json!({"bar":if film || j.trim.load(SeqCst) > 0 { Some(0.) } else { self.look(&j) }}))
    }
    /// The bars in what is already converted. None while there is too little.
    fn look(&self, j: &Job) -> Option<f64> {
        let mut l: Vec<u32> = std::fs::read_dir(&j.dir).ok()?.flatten().filter_map(|f| f.file_name().to_str()?.strip_prefix("seg")?.strip_suffix(".ts")?.parse().ok()).collect();
        l.sort_unstable();
        l.pop();
        let mut at: Vec<u32> = [0.15, 0.35, 0.55, 0.75, 0.95].iter().filter_map(|k| l.get((l.len() as f64 * k) as usize).copied()).collect();
        at.dedup();
        let h = j.height.load(SeqCst) as i64;
        let mut found: Vec<f64> = vec![];
        for n in at {
            let f = format!("seg{n}.ts");
            let (_, t) = j.listen(&self.bin, &["-v", "error", "-nostdin", "-threads", "2", "-i", &f, "-map", "0:v:0", "-an", "-frames:v", "4", "-vf", "cropdetect=limit=20:round=2:skip=0:reset=1,metadata=mode=print:file=-", "-f", "null", "NUL"], false, 5000, None)?;
            for b in crops(&t) {
                if let (Some(bh), Some(y)) = (b.get("h").filter(|b| **b >= h / 2), b.get("y")) {
                    found.push((*y).min(h - bh - y).max(0) as f64 / h as f64);
                }
            }
        }
        if found.len() < 4 {
            return None;
        }
        let votes = |n: f64| found.iter().filter(|x| (*x - n).abs() < 0.008).count();
        let best = found.iter().copied().max_by(|a, b| votes(*a).cmp(&votes(*b)).then(b.total_cmp(a)))?;
        Some(if best < 0.015 { 0. } else { best })
    }
    pub fn close(&self, id: &str) -> Res {
        self.stop(id);
        Res::new(204)
    }
    pub fn start(self: &Arc<Self>, r: &Req) -> Res {
        // Fixtures of the tests stand on this computer.
        let local = cfg!(debug_assertions) && std::env::var("IPTVCRAFT_MEDIA_LOCAL").is_ok_and(|v| v == "1");
        let b = match body(r, 12 << 10) {
            Ok(b) => b,
            Err(e) => return e.into(),
        };
        let Some(url) = b["url"].as_str().filter(|u| u.len() <= 8192) else { return Res::new(400) };
        if hold(&self.jobs).len() >= 3 {
            return Res::new(429);
        }
        let Ok(url) = net::checked(url, local) else { return Res::new(403) };
        if self.ended.load(SeqCst) || !self.available() {
            return Res::new(503);
        }
        let id = super::crypt::hex(&random::<24>());
        let j = Arc::new(Job {
            dir: self.data.join("Temp").join(format!("iptvcraft-hls-{}", &id[..12])),
            id: id.clone(),
            client: b["client"].as_str().unwrap_or("").into(),
            last: AtomicI64::new(when::now()),
            closed: Default::default(),
            relay: Default::default(),
            input: Default::default(),
            encoder: Default::default(),
            film: Default::default(),
            height: Default::default(),
            trim: Default::default(),
        });
        {
            let mut l = hold(&self.jobs);
            if l.len() >= 3 {
                return Res::new(429);
            }
            l.insert(id.clone(), j.clone());
            if l.len() == 1 {
                let me = self.clone();
                std::thread::spawn(move || me.watch());
            }
        }
        match self.convert(&j, r, &b, &url, local) {
            Some(v) if !r.gone() => {
                if v["direct"] == true {
                    self.stop(&id);
                }
                Res::json(200, &v).with("Cache-Control", "no-store")
            }
            _ => {
                self.stop(&id);
                Res::new(502)
            }
        }
    }
    fn convert(&self, j: &Job, r: &Req, b: &Value, url: &Url, local: bool) -> Option<Value> {
        let live = b["live"] == true;
        let (server, input) = relay(url.to_string(), local).ok()?;
        *hold(&j.relay) = Some(server);
        *hold(&j.input) = input.clone();
        let with = |before: &[&'static str], after: &[&str]| -> Vec<String> { before.iter().map(|t| t.to_string()).chain(input.iter().cloned()).chain(after.iter().map(|t| t.to_string())).collect() };
        let mut about = About::default();
        let mut trim = 0;
        if !live {
            let a = with(&["-v", "info", "-hide_banner", "-nostdin"], &[]);
            let (_, text) = j.listen(&self.bin, &a.iter().map(String::as_str).collect::<Vec<_>>(), true, 10_000, Some(r))?;
            about = describe(&text);
            let v = about.video.clone()?;
            let length = about.length.unwrap_or(0.);
            let copy = v.plain();
            let native = copy || v.codec == "hevc" && b["hevc"] == true;
            let force = truthy(&b["force"]);
            if b["trimBars"] == true && copy && !force {
                trim = measure(j, &self.bin, &input, &v, about.length, r);
                if let Some(f) = film(&v, trim, length, b) {
                    std::fs::create_dir_all(&j.dir).ok()?;
                    let (f, pad) = (Arc::new(f.0), f.1);
                    *hold(&j.film) = Some(f.clone());
                    return j.piece(&self.bin, &f, 0).then(|| json!({"id":j.id,"video":"h264","audio":"aac","padded":pad}));
                }
            }
            let low = url.path().to_ascii_lowercase();
            let simple = !force && trim == 0 && native && [".mp4", ".m4v", ".mov"].iter().any(|e| low.ends_with(e)) && about.audio.as_deref().map_or(true, |a| a == "aac");
            if simple && b["bars"] == true {
                let had = hold(&self.bars).get(url.as_str()).copied();
                let bar = had.unwrap_or_else(|| {
                    let n = measure(j, &self.bin, &input, &v, about.length, r) as f64 / v.height.max(1) as f64;
                    let mut l = hold(&self.bars);
                    if l.len() > 200 {
                        l.clear();
                    }
                    l.insert(url.to_string(), n);
                    n
                });
                return Some(json!({"direct":true,"bar":bar}));
            }
            if simple {
                return Some(json!({"direct":true}));
            }
        }
        let video = about.video.clone().unwrap_or_default();
        let (copy_video, copy_audio) = (video.plain(), about.audio.as_deref() == Some("aac"));
        j.trim.store(trim as u32, SeqCst);
        j.height.store(video.height as u32, SeqCst);
        std::fs::create_dir_all(&j.dir).ok()?;
        let cut = format!("h264_mp4toannexb,h264_metadata=crop_top={trim}:crop_bottom={}", trim + (16 - video.height % 16) % 16);
        let mut out = vec!["-map", "0:v:0", "-map", "0:a:0?"];
        out.extend(if copy_video { vec!["-c:v", "copy"] } else { vec!["-c:v", "libx264", "-threads", "3", "-preset", "veryfast", "-crf", "22", "-pix_fmt", "yuv420p", "-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2", "-force_key_frames", "expr:gte(t,n_forced*4)"] });
        if trim > 0 {
            out.extend(["-bsf:v", &cut]);
        }
        out.extend(if copy_audio { vec!["-c:a", "copy"] } else { vec!["-c:a", "aac", "-ac", "2", "-b:a", "160k"] });
        out.extend(["-f", "hls", "-hls_time", "4", "-hls_segment_filename", "seg%d.ts"]);
        out.extend(if live { ["-hls_list_size", "8", "-hls_flags", "delete_segments+temp_file"] } else { ["-hls_playlist_type", "event", "-hls_flags", "temp_file"] });
        out.push("index.m3u8");
        let a = with(&["-v", "error", "-nostdin", "-threads", "2"], &out);
        hold(&j.encoder).child = Some(j.command(&self.bin, &a.iter().map(String::as_str).collect::<Vec<_>>(), false, false).ok()?);
        for _ in 0..240 {
            if j.dir.join("index.m3u8").is_file() {
                j.last.store(when::now(), SeqCst);
                return Some(json!({"id":j.id,"video":if copy_video { "copy" } else { "h264" },"audio":if copy_audio { "copy" } else { "aac" }}));
            }
            if !j.open() || r.gone() || !hold(&j.encoder).busy() && !j.dir.join("index.m3u8").is_file() {
                return None;
            }
            sleep(100);
        }
        None
    }
    /// Turns the reports about the layout of a device on for a day, or off.
    pub fn toggle(&self, on: bool) -> std::io::Result<Value> {
        let d = self.data.join("Diagnostics");
        std::fs::create_dir_all(&d)?;
        let f = d.join("enable-screen-diagnostics.txt");
        let _ = std::fs::remove_file(&f);
        if on {
            std::fs::write(f, "on")?;
        }
        Ok(json!({"enabled":on}))
    }
    pub fn report(&self, r: &Req) -> Res {
        const WORDS: [(&str, &[&str]); 6] = [
            ("device", &["ipad", "iphone", "android", "mac", "other"]),
            ("browser", &["chrome", "safari", "firefox", "edge", "other"]),
            ("event", &["ready", "resize", "rotate", "request", "native", "exit", "change", "pip", "fallback", "error", "settled", "layout"]),
            ("engine", &["native", "hls", "mpegts", "shaka", "other"]),
            ("mode", &["inline", "native", "dom", "window", "pip"]),
            ("fit", &["contain", "cover", "fill", "none", "scale-down"]),
        ];
        let d = self.data.join("Diagnostics");
        let age = std::fs::metadata(d.join("enable-screen-diagnostics.txt")).and_then(|m| m.modified()).ok().map(|t| t.elapsed().unwrap_or_default());
        if !age.is_some_and(|a| a < Duration::from_secs(86_400)) {
            return Res::new(410);
        }
        if r.method != "POST" {
            return Res::new(204).with("Cache-Control", "no-store");
        }
        let now = when::now();
        {
            let mut c = hold(&self.reports);
            if now - c.0 > 60_000 {
                *c = (now, 0);
            }
            c.1 += 1;
            if c.1 > 120 {
                return Res::new(429);
            }
        }
        let b = match body(r, 2 << 10) {
            Ok(b) => b,
            Err(e) => return e.into(),
        };
        let mut o = json!({"time":when::iso(now)});
        for (k, l) in WORDS {
            if b[k].as_str().is_some_and(|v| l.contains(&v)) {
                o[k] = b[k].clone();
            }
        }
        if o.get("device").is_none() || o.get("event").is_none() {
            return Res::new(400);
        }
        for k in ["screen", "viewport", "visual", "host", "player", "video", "media", "insets", "state", "os"] {
            let l: Option<Vec<f64>> = b[k].as_array().filter(|l| l.len() <= 8).and_then(|l| l.iter().map(|n| n.as_f64().filter(|n| n.abs() <= 32768.)).collect());
            if let Some(l) = l {
                o[k] = json!(l.iter().map(|n| crate::db::num((n * 100.).round() / 100.)).collect::<Vec<_>>());
            }
        }
        let f = d.join("screen.jsonl");
        if f.metadata().is_ok_and(|m| m.len() > 512 << 10) {
            let _ = std::fs::rename(&f, d.join("screen.jsonl.old"));
        }
        use std::io::Write;
        let done = std::fs::OpenOptions::new().append(true).create(true).open(f).and_then(|mut f| writeln!(f, "{o}"));
        Res::new(if done.is_ok() { 204 } else { 410 })
    }
}
/// A film cut to the shape of the screen, and whether room was left for the island of a phone.
fn film(v: &Video, trim: i64, length: f64, b: &Value) -> Option<(Film, bool)> {
    let (w, h) = (v.width as f64, v.height as f64);
    let ratio = b["fillRatio"].as_f64().filter(|r| (1.7..=2.5).contains(r))?;
    if !(4. ..=21600.).contains(&length) || !(320. ..=4096.).contains(&w) || !(180. ..=2160.).contains(&h) || !(1.5..=2.6).contains(&(w / h)) || !v.progressive || !v.square {
        return None;
    }
    let share = b["leftShare"].as_f64().filter(|s| (0.045..=0.10).contains(s) && ratio >= 2.).unwrap_or(0.);
    let free = h - 2. * trim as f64;
    let out_w = even(w.min(1920.).min(free * ratio));
    let out_h = round_even(out_w as f64 / ratio);
    let pad = round_even(out_w as f64 * share);
    let active = out_w - pad;
    let ch = even(free.min(w * out_h as f64 / active as f64));
    let cw = even(w.min(ch as f64 * active as f64 / out_h as f64));
    let (x, y) = (even((w - cw as f64) / 2.), even((h - ch as f64) / 2.));
    let filter = format!("crop={cw}:{ch}:{x}:{y},scale={active}:{out_h},setsar=1{}", if pad > 0 { format!(",pad={out_w}:{out_h}:{pad}:0:black") } else { String::new() });
    let count = (length / 4.).ceil() as usize;
    let mut list = String::from("#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:4\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-INDEPENDENT-SEGMENTS\n");
    for n in 0..count {
        list += &format!("#EXTINF:{:.6},\nseg{n}.ts\n", (length - n as f64 * 4.).min(4.));
    }
    list += "#EXT-X-ENDLIST\n";
    Some((Film { list, count, filter }, pad > 0))
}
#[test]
fn descriptions() {
    let t = "Input #0, mov,mp4, from 'x':\n  Duration: 01:02:03.50, start: 0.000000\n  Stream #0:0[0x1](und): Video: h264 (High) (avc1 / 0x31637661), yuv420p(tv, bt709, progressive), 1920x1080 [SAR 1:1 DAR 16:9], 4000 kb/s, 25 fps\n  Stream #0:1[0x2](eng): Audio: aac (LC), 48000 Hz\n";
    let a = describe(t);
    assert_eq!(a.length, Some(3723.5));
    assert_eq!(a.audio.as_deref(), Some("aac"));
    let v = a.video.unwrap();
    assert!(v.plain() && v.progressive && v.square && (v.width, v.height) == (1920, 1080));
    let (f, pad) = film(&v, 138, 10., &json!({"fillRatio":2.17,"leftShare":0.07})).unwrap();
    assert!(pad && f.count == 3 && f.list.contains("#EXTINF:2.000000,\nseg2.ts"));
    let c = crops("frame:0 pts:0\nlavfi.cropdetect.y=138\nlavfi.cropdetect.h=804\nframe:1\nlavfi.cropdetect.y=-2\n");
    assert_eq!((c.len(), c[0]["h"], c[1]["y"]), (2, 804, -2));
}
