use crate::players::{header_args, media, Player, Source};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    ffi::{CStr, CString},
    os::windows::ffi::OsStrExt,
    ptr::null_mut,
    sync::Mutex,
};
use tauri::{Manager, Webview};
use windows_sys::Win32::{
    Foundation::{FreeLibrary, RECT},
    System::LibraryLoader::*,
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};
type R<T> = Result<T, &'static str>;
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub enum Action {
    Open {
        source: Source,
        headers: HashMap<String, String>,
        start: f64,
        #[serde(default)]
        muted: bool,
    },
    Bounds {
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    },
    Control {
        name: String,
        value: f64,
    },
    Tracks,
    Subtitle,
    Style {
        options: HashMap<String, String>,
    },
    Status,
    Stop,
    Fullscreen,
    Focus,
    Zoom {
        scale: f64,
    },
}
struct Module(usize);
impl Drop for Module {
    fn drop(&mut self) {
        unsafe {
            FreeLibrary(self.0 as _);
        }
    }
}
#[repr(C)]
struct Event {
    id: i32,
    error: i32,
    reply: u64,
    data: *const [i32; 2],
}
// The module outlives all API pointers. Only the serialized worker accesses the client.
pub struct Client {
    _module: Module,
    ctx: usize,
    url: String,
    destroy: unsafe extern "C" fn(usize),
    cmd: unsafe extern "C" fn(usize, *const *const i8) -> i32,
    get: unsafe extern "C" fn(usize, *const i8) -> *mut i8,
    wait: unsafe extern "C" fn(usize, f64) -> *const Event,
    text: unsafe extern "C" fn(i32) -> *const i8,
    free: unsafe extern "C" fn(*mut i8),
    recording: Option<(std::path::PathBuf, String)>,
}
impl Drop for Client {
    fn drop(&mut self) {
        if self.ctx != 0 {
            unsafe { (self.destroy)(self.ctx) }
        }
    }
}
fn string(s: &str) -> R<CString> {
    CString::new(s).map_err(|_| "invalid")
}
impl Client {
    fn new(
        wid: usize,
        url: String,
        headers: HashMap<String, String>,
        start: f64,
        muted: bool,
    ) -> R<Self> {
        let mut options = vec![
            ("load-scripts".into(), "no".into()),
            ("audio-display".into(), "no".into()),
            ("cache-secs".into(), "2".into()),
        ];
        if muted {
            options.push(("mute".into(), "yes".into()));
        }
        for arg in header_args(Player::Mpv, &headers)? {
            let (k, v) = arg[2..].split_once('=').ok_or("header")?;
            options.push((k.into(), v.into()));
        }
        if start > 0. {
            options.push(("start".into(), start.to_string()));
        }
        let (mut c, rejected) = Self::open(wid, &options)?;
        if !rejected.is_empty() {
            return Err("mpv option");
        }
        c.url = url;
        c.load()?;
        Ok(c)
    }
    /// Rejected extra options are returned, not fatal.
    pub fn open(wid: usize, options: &[(String, String)]) -> R<(Self, Vec<String>)> {
        let path = std::env::current_exe()
            .map_err(|_| "exe")?
            .with_file_name("Runtime")
            .join("MPV/libmpv-2.dll");
        crate::integrity::verify("Embedded")?;
        let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        unsafe {
            let dll = LoadLibraryExW(
                wide.as_ptr(),
                null_mut(),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            if dll.is_null() {
                return Err("Missing or incompatible Runtime/MPV/libmpv-2.dll");
            }
            let module = Module(dll as _);
            macro_rules! api {
                ($name:literal,$ty:ty) => {
                    std::mem::transmute::<_, $ty>(
                        GetProcAddress(dll, concat!("mpv_", $name, "\0").as_ptr())
                            .ok_or("libmpv API")?,
                    )
                };
            }
            let create = api!("create", unsafe extern "C" fn() -> usize);
            let initialize = api!("initialize", unsafe extern "C" fn(usize) -> i32);
            let opt = api!(
                "set_option_string",
                unsafe extern "C" fn(usize, *const i8, *const i8) -> i32
            );
            let c = Self {
                _module: module,
                url: String::new(),
                wait: api!(
                    "wait_event",
                    unsafe extern "C" fn(usize, f64) -> *const Event
                ),
                text: api!("error_string", unsafe extern "C" fn(i32) -> *const i8),
                recording: None,
                destroy: api!("terminate_destroy", unsafe extern "C" fn(usize)),
                cmd: api!(
                    "command",
                    unsafe extern "C" fn(usize, *const *const i8) -> i32
                ),
                get: api!(
                    "get_property_string",
                    unsafe extern "C" fn(usize, *const i8) -> *mut i8
                ),
                free: api!("free", unsafe extern "C" fn(*mut i8)),
                ctx: create(),
            };
            if c.ctx == 0 {
                return Err("mpv create");
            }
            let set = |k: &str, v: &str| -> R<()> {
                if opt(c.ctx, string(k)?.as_ptr(), string(v)?.as_ptr()) < 0 {
                    Err("mpv option")
                } else {
                    Ok(())
                }
            };
            set("wid", &wid.to_string())?;
            for (k, v) in [
                ("config", "no"),
                ("vo", "gpu"),
                ("hwdec", "auto-safe"),
                ("input-default-bindings", "no"),
                ("input-vo-keyboard", "no"),
                ("osc", "no"),
                ("ytdl", "no"),
                ("idle", "yes"),
                ("keep-open", "yes"),
            ] {
                set(k, v)?
            }
            let rejected = options
                .iter()
                .filter(|(k, v)| set(k, v).is_err())
                .map(|(k, _)| k.clone())
                .collect();
            if initialize(c.ctx) < 0 {
                return Err("mpv initialize");
            }
            Ok((c, rejected))
        }
    }
    /// Events since the last call plus the named properties.
    pub fn state(&self, names: &[&str]) -> Value {
        let mut events = Vec::new();
        for _ in 0..1000 {
            unsafe {
                let e = (self.wait)(self.ctx, 0.);
                if e.is_null() || (*e).id == 0 {
                    break;
                }
                match (*e).id {
                    7 if !(*e).data.is_null() => {
                        let [reason, error] = *(*e).data;
                        let text = if error < 0 {
                            CStr::from_ptr((self.text)(error)).to_string_lossy().into_owned()
                        } else {
                            String::new()
                        };
                        events.push(json!({"id":7,"reason":reason,"error":text}));
                    }
                    id @ (6 | 8) => events.push(json!({ "id": id })),
                    _ => {}
                }
            }
        }
        let props: serde_json::Map<_, _> = names
            .iter()
            .map(|n| (n.to_string(), json!(self.get(n))))
            .collect();
        let count = |k| self.get(k).parse::<usize>().unwrap_or(0).min(512);
        let tracks: Vec<_> = (0..count("track-list/count"))
            .map(|i| {
                let f = |k: &str| self.get(&format!("track-list/{i}/{k}"));
                json!({"type":f("type"),"id":f("id").parse::<i64>().unwrap_or(-1),"title":f("title"),"lang":f("lang"),"selected":f("selected")=="yes","default":f("default")=="yes","forced":f("forced")=="yes"})
            })
            .collect();
        let chapters: Vec<_> = (0..count("chapter-list/count"))
            .map(|i| json!({"time":self.get(&format!("chapter-list/{i}/time")).parse::<f64>().unwrap_or(0.),"title":self.get(&format!("chapter-list/{i}/title"))}))
            .collect();
        json!({"events":events,"props":props,"tracks":tracks,"chapters":chapters})
    }
    fn load(&mut self) -> R<()> {
        self.command(&["loadfile", &self.url, "replace"])
    }
    pub fn command(&self, args: &[&str]) -> R<()> {
        let strings = args.iter().map(|s| string(s)).collect::<R<Vec<_>>>()?;
        let mut argv: Vec<_> = strings.iter().map(|s| s.as_ptr()).collect();
        argv.push(std::ptr::null());
        if unsafe { (self.cmd)(self.ctx, argv.as_ptr()) } < 0 {
            Err("mpv command")
        } else {
            Ok(())
        }
    }
    /// A short recording can finish before the next demux keyframe. Save the buffered part then.
    /// libmpv closes the muxer on its demux thread.
    pub fn finish(&self, file: &std::path::Path, start: &str, path: &std::path::Path) -> R<()> {
        use std::os::windows::fs::OpenOptionsExt;
        for _ in 0..50 {
            if std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(file)
                .is_ok()
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        if file.metadata().map_or(true, |m| m.len() < 2048) {
            let end = self.get("time-pos");
            self.command(&["dump-cache", start, &end, path.to_str().ok_or("path")?])?;
            if file != path && file.is_file() && file.metadata().is_ok_and(|m| m.len() < 2048) {
                std::fs::remove_file(file).map_err(|_| "incomplete recording")?;
            }
        }
        Ok(())
    }
    pub fn get(&self, k: &str) -> String {
        unsafe {
            let p = (self.get)(self.ctx, CString::new(k).unwrap().as_ptr());
            if p.is_null() {
                return String::new();
            }
            let s = CStr::from_ptr(p).to_string_lossy().into_owned();
            (self.free)(p);
            s
        }
    }
    fn tracks(&self) -> Value {
        let count = self
            .get("track-list/count")
            .parse::<usize>()
            .unwrap_or(0)
            .min(512);
        Value::Array((0..count).map(|i|{
       let field=|k:&str|self.get(&format!("track-list/{i}/{k}"));
       json!({"kind":field("type"),"id":field("id").parse::<i32>().unwrap_or(-1),"title":field("title"),"lang":field("lang"),"selected":field("selected")=="yes"})
      }).collect())
    }
    fn status(&self) -> Value {
        let n = |k| self.get(k).parse::<f64>().unwrap_or_default();
        json!({"muted":self.get("mute")=="yes","delay":n("sub-delay"),"position":n("time-pos"),"duration":n("duration"),"fit":if self.get("keepaspect")=="no"{2}else{n("panscan") as i32},"paused":self.get("pause")=="yes","audio":self.get("current-ao"),"video":self.get("current-vo"),"volume":n("volume"),"speed":n("speed"),"aspect":n("video-aspect-override"),"chapters":n("chapters"),"chapter":n("chapter"),"recording":self.recording.is_some(),"ended":self.get("eof-reached")=="yes"||self.get("idle-active")=="yes"})
    }
}
pub struct Host(usize, Mutex<Option<Client>>);
impl Host {
    pub fn new(parent: usize) -> R<Self> {
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE,
                windows_sys::w!("STATIC"),
                std::ptr::null(),
                WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
                0,
                0,
                1,
                1,
                parent as _,
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        if hwnd.is_null() {
            return Err("video surface");
        }
        Ok(Self(hwnd as _, Mutex::new(None)))
    }
    pub fn stop(&self) {
        if let Ok(mut slot) = self.1.lock() {
            slot.take();
        }
    }
    pub fn run(&self, view: &Webview, a: Action) -> R<Value> {
        let hwnd = self.0 as *mut _;
        let window = view.window();
        let data = &view.state::<crate::store::Store>().data;
        match a {
            Action::Bounds {
                x,
                y,
                width,
                height,
            } => unsafe {
                if !(0..=32768).contains(&width) || !(0..=32768).contains(&height) {
                    return Err("bounds");
                }
                let show = if width * height == 0 {
                    SWP_HIDEWINDOW
                } else {
                    SWP_SHOWWINDOW
                };
                if SetWindowPos(hwnd, HWND_TOP, x, y, width, height, SWP_NOACTIVATE | show) == 0 {
                    return Err("resize");
                }
                let mut rect = RECT::default();
                GetClientRect(hwnd, &mut rect);
                return Ok(
                    json!({"width":rect.right,"height":rect.bottom,"dpi":GetDpiForWindow(hwnd),"visible":IsWindowVisible(hwnd)!=0}),
                );
            },
            Action::Fullscreen => {
                let next = !window.is_fullscreen().map_err(|_| "window")?;
                window.set_fullscreen(next).map_err(|_| "fullscreen")?;
                return Ok(json!(next));
            }
            Action::Focus => {
                window.set_focus().map_err(|_| "focus")?;
                view.set_focus().map_err(|_| "focus")?;
                return Ok(json!(window.is_focused().unwrap_or(false)));
            }
            Action::Zoom { scale }
                if cfg!(debug_assertions) && std::env::args().any(|a| a == "--check-embedded") =>
            {
                view.set_zoom(scale).map_err(|_| "zoom")?;
                return Ok(Value::Null);
            }
            Action::Stop => {
                self.stop();
                return Ok(Value::Null);
            }
            _ => {}
        }
        let subtitle = if matches!(a, Action::Subtitle) {
            let path =
                if cfg!(debug_assertions) && std::env::args().any(|a| a == "--check-embedded") {
                    data.join("Downloads/fixture.srt")
                } else {
                    crate::players::pick_file("*.srt;*.vtt;*.ass;*.ssa")?
                };
            if !path.is_file()
                || !matches!(
                    path.extension()
                        .and_then(|x| x.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .as_str(),
                    "srt" | "vtt" | "ass" | "ssa"
                )
            {
                return Err("subtitle file");
            }
            Some(path)
        } else {
            None
        };
        let mut slot = self.1.lock().map_err(|_| "busy")?;
        if let Some(path) = subtitle {
            slot.as_ref().ok_or("closed")?.command(&[
                "sub-add",
                path.to_str().ok_or("path")?,
                "select",
            ])?;
        } else if matches!(a, Action::Tracks) {
            return Ok(slot.as_ref().ok_or("closed")?.tracks());
        } else if let Action::Style { options } = a {
            let c = slot.as_ref().ok_or("closed")?;
            for (k, v) in options {
                if !valid_option(&k, &v) {
                    return Err("style");
                }
                c.command(&["set", &k, &v])?;
            }
        } else if let Action::Open {
            source,
            headers,
            start,
            muted,
        } = a
        {
            let url = media(data, source)?;
            slot.take();
            *slot = Some(Client::new(self.0, url, headers, start, muted)?);
        } else if let Action::Control { name, value: v } = a {
            let c = slot.as_mut().ok_or("closed")?;
            let val = v.to_string();
            match name.as_str() {
                "frame"
                    if cfg!(debug_assertions)
                        && std::env::args().any(|a| a == "--check-embedded") =>
                {
                    c.command(&[
                        "screenshot-to-file",
                        data.join(if v == 0. {
                            "Downloads/frame.png".into()
                        } else {
                            format!("Downloads/frame-{}.png", v as u8)
                        })
                        .to_str()
                        .ok_or("path")?,
                        if v == 0. { "video" } else { "subtitles" },
                    ])?
                }
                "mute" => c.command(&["set", "mute", if v == 0. { "no" } else { "yes" }])?,
                "delay" if v.abs() <= 60. => c.command(&["set", "sub-delay", &val])?,
                "aid" | "sid" | "vid" if v.fract() == 0. && v >= 0. && v <= i32::MAX as f64 => {
                    let key = match name.as_str() {
                        "aid" => "audio",
                        "sid" => "sub",
                        _ => "video",
                    };
                    if v == 0. && name == "sid" {
                        c.command(&["set", "sid", "no"])?
                    } else if c
                        .tracks()
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|t| t["kind"] == key && t["id"] == v as i32)
                    {
                        c.command(&["set", &name, &val])?
                    } else {
                        return Err("track");
                    }
                }
                "pause" => c.command(&["cycle", "pause"])?,
                "seek" if v >= 0. => c.command(&["seek", &val, "absolute+exact"])?,
                // Relative steps accumulate in the player instead of a stale position.
                "step" if v.abs() <= 600. => c.command(&["seek", &val, "relative+exact"])?,
                "fit" if v == 0. || v == 1. || v == 2. => {
                    c.command(&["set", "keepaspect", if v == 2. { "no" } else { "yes" }])?;
                    c.command(&["set", "panscan", if v == 1. { "1" } else { "0" }])?
                }
                "volume" if (0. ..=100.).contains(&v) => c.command(&["set", "volume", &val])?,
                "speed" if (0.25..=4.).contains(&v) => c.command(&["set", "speed", &val])?,
                "chapter" if v.abs() == 1. => c.command(&["add", "chapter", &val])?,
                "aspect" if v == -1. || (0.5..=3.).contains(&v) => {
                    c.command(&["set", "video-aspect-override", &val])?
                }
                "reconnect" => {
                    c.load()?;
                    c.command(&["set", "pause", "no"])?
                }
                "record" => {
                    let path = crate::provider::files::folders(data)[0].join(format!(
                        "Recording-{}.mkv",
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_nanos()
                    ));
                    if c.recording.is_some() {
                        c.command(&["set", "stream-record", ""])?;
                        let (file, start) = c.recording.take().ok_or("recording")?;
                        c.finish(&file, &start, &path)?;
                    } else {
                        let start = c.get("time-pos");
                        if start.is_empty() {
                            return Err("not playing");
                        }
                        c.command(&["set", "stream-record", path.to_str().ok_or("path")?])?;
                        c.recording = Some((path, start));
                    }
                }
                _ => return Err("control"),
            }
        }
        Ok(slot.as_ref().ok_or("closed")?.status())
    }
}

pub fn valid_option(k: &str, v: &str) -> bool {
    matches!(
        k,
        "sub-ass-override"
            | "sub-font"
            | "sub-scale"
            | "sub-color"
            | "sub-bold"
            | "sub-italic"
            | "sub-align-x"
            | "sub-align-y"
            | "sub-pos"
            | "sub-margin-y"
            | "sub-border-style"
            | "sub-back-color"
            | "sub-outline-color"
            | "sub-outline-size"
            | "sub-shadow-offset"
    ) && v.len() <= 40
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" .#-".contains(&b))
}
