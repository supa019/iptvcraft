//! libmpv windows for the embedded player (work/play.rs).
use crate::embedded::Client;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{
        mpsc::{channel, RecvTimeoutError, Sender},
        Mutex, OnceLock,
    },
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::*, Graphics::Gdi::*, System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};
type R<T> = Result<T, &'static str>;
const PROPS: [&str; 20] = [
    "time-pos", "duration", "pause", "volume", "speed", "video-aspect-override", "eof-reached",
    "estimated-vf-fps", "video-bitrate", "audio-bitrate", "video-format", "audio-codec-name",
    "file-format", "demuxer-cache-duration", "frame-drop-count", "decoder-frame-drop-count",
    "audio-params/channels", "audio-params/samplerate", "current-vo", "current-ao",
];
enum Job {
    Run(Value),
    Stop(Sender<()>),
}
struct Session {
    hwnd: usize,
    client: Option<Client>,
    rejected: Vec<String>,
}
pub struct Video {
    window: tauri::WebviewWindow,
    jobs: Mutex<Option<Sender<Job>>>,
}
static PAGE: OnceLock<tauri::WebviewWindow> = OnceLock::new();
/// The video covers the page, so pointer input goes back to the page.
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    static LAST: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(-1);
    let name = match m {
        WM_ERASEBKGND => return 1,
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_MOUSEMOVE => {
            // Windows repeats a move when the window changes under a still pointer.
            // Client coordinates can differ then, so compare the screen position.
            let mut s = POINT { x: 0, y: 0 };
            GetCursorPos(&mut s);
            let at = ((s.x as isize) << 32) | s.y as u32 as isize;
            if LAST.swap(at, std::sync::atomic::Ordering::Relaxed) == at {
                return 0;
            }
            "move"
        }
        WM_LBUTTONDOWN => "down",
        WM_LBUTTONUP => "up",
        WM_LBUTTONDBLCLK => "double",
        WM_RBUTTONUP => "menu",
        WM_MOUSEWHEEL => "wheel",
        _ => return DefWindowProcW(h, m, w, l),
    };
    let mut p = POINT {
        x: l as i16 as i32,
        y: (l >> 16) as i16 as i32,
    };
    let parent = GetParent(h);
    if m == WM_MOUSEWHEEL {
        ScreenToClient(parent, &mut p);
    } else {
        MapWindowPoints(h, parent, &mut p, 1);
    }
    if let Some(page) = PAGE.get() {
        let delta = if m == WM_MOUSEWHEEL {
            (w >> 16) as i16
        } else {
            0
        };
        let _ = page.eval(format!(
            "window.craftPointer?.({name:?},{},{},{delta})",
            p.x, p.y
        ));
    }
    0
}
fn create(parent: usize) -> usize {
    unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        let class = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(proc),
            hInstance: module,
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: GetStockObject(BLACK_BRUSH) as _,
            lpszClassName: windows_sys::w!("IPTVCraftVideo"),
            ..Default::default()
        };
        RegisterClassW(&class);
        CreateWindowExW(
            WS_EX_NOACTIVATE,
            class.lpszClassName,
            std::ptr::null(),
            WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
            0,
            0,
            1,
            1,
            parent as _,
            std::ptr::null_mut(),
            module,
            std::ptr::null(),
        ) as usize
    }
}
fn place(hwnd: usize, b: &Value) {
    let n = |k: &str| b[k].as_f64().unwrap_or(0.).clamp(-32768., 32768.).round() as i32;
    unsafe {
        // `only`: a panel opened or closed. The place and the order of the surfaces stay.
        if b["only"] != true {
            SetWindowPos(
            hwnd as _,
            HWND_TOP,
            n("x"),
            n("y"),
            n("width").max(1),
            n("height").max(1),
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        // In fullscreen the picture keeps its size. The page shows through below the clip line.
        let clip = n("clip");
        // The page also shows through where its panels lie and outside its rounded frame.
        let part = |v: &Value| {
            let p = |i: usize| v[i].as_f64().unwrap_or(0.).clamp(-32768., 32768.).round() as i32;
            let (x, y, r) = (p(0), p(1), p(4).max(0) * 2);
            let (right, bottom) = (x + p(2).max(1), y + p(3).max(1));
            if r > 0 {
                CreateRoundRectRgn(x, y, right + 1, bottom + 1, r, r)
            } else {
                CreateRectRgn(x, y, right, bottom)
            }
        };
        let holes = b["holes"].as_array().map_or(&[][..], |h| &h[..h.len().min(32)]);
        let region = if clip > 0 || !holes.is_empty() || b["box"].is_array() {
            let all = CreateRectRgn(0, 0, n("width").max(1), if clip > 0 { clip } else { n("height").max(1) });
            if b["box"].is_array() {
                let r = part(&b["box"]);
                CombineRgn(all, all, r, RGN_AND);
                DeleteObject(r as _);
            }
            for h in holes {
                let r = part(h);
                CombineRgn(all, all, r, RGN_DIFF);
                DeleteObject(r as _);
            }
            all
        } else {
            std::ptr::null_mut()
        };
        SetWindowRgn(hwnd as _, region, 1);
    }
}
impl Video {
    pub fn new(window: tauri::WebviewWindow) -> Self {
        Self {
            window,
            jobs: Mutex::new(None),
        }
    }
    /// Every state and error goes to `to`.
    pub fn attach(&self, to: Box<dyn Fn(Value) + Send>) {
        let _ = PAGE.set(self.window.clone());
        let (tx, rx) = channel();
        let window = self.window.clone();
        if let Ok(mut slot) = self.jobs.lock() {
            *slot = Some(tx);
        }
        let _ = thread::Builder::new().name("video".into()).spawn(move || {
            let mut sessions: HashMap<String, Session> = HashMap::new();
            loop {
                // No timer runs while nothing plays.
                let job = if sessions.is_empty() {
                    rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
                } else {
                    rx.recv_timeout(Duration::from_millis(250))
                };
                match job {
                    Ok(Job::Run(v)) => {
                        let id = v["id"].as_str().unwrap_or("").to_string();
                        if let Err(e) = run(&window, &mut sessions, &id, &v) {
                            if v["op"] == "create" || v["command"][0] == "loadfile" {
                                to(json!({"id": id, "error": e}));
                            }
                        }
                        continue;
                    }
                    Ok(Job::Stop(done)) => {
                        for (_, s) in sessions.drain() {
                            close(&window, s);
                        }
                        let _ = done.send(());
                        return;
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => {}
                }
                for (id, s) in &mut sessions {
                    if let Some(c) = &s.client {
                        let mut state = c.state(&PROPS);
                        state["rejected"] = json!(s.rejected);
                        to(json!({"id": id, "state": state}));
                    }
                }
            }
        });
    }
    pub fn push(&self, v: Value) {
        self.job(Job::Run(v));
    }
    fn job(&self, j: Job) {
        if let Ok(slot) = self.jobs.lock() {
            if let Some(tx) = slot.as_ref() {
                let _ = tx.send(j);
            }
        }
    }
    pub fn stop(&self) {
        let (tx, rx) = channel();
        self.job(Job::Stop(tx));
        let _ = rx.recv_timeout(Duration::from_secs(3));
    }
}
fn close(window: &tauri::WebviewWindow, s: Session) {
    drop(s.client);
    let hwnd = s.hwnd;
    let _ = window.run_on_main_thread(move || unsafe {
        DestroyWindow(hwnd as _);
    });
}
fn run(
    window: &tauri::WebviewWindow,
    sessions: &mut HashMap<String, Session>,
    id: &str,
    v: &Value,
) -> R<()> {
    match v["op"].as_str().unwrap_or("") {
        "create" => {
            let parent = window.hwnd().map_err(|_| "window")?.0 as usize;
            let (tx, rx) = channel();
            window
                .run_on_main_thread(move || {
                    let _ = tx.send(create(parent));
                })
                .map_err(|_| "window")?;
            let hwnd = rx.recv().ok().filter(|h| *h != 0).ok_or("video surface")?;
            let s = sessions.entry(id.into()).or_insert(Session {
                hwnd,
                client: None,
                rejected: Vec::new(),
            });
            let options: Vec<(String, String)> =
                serde_json::from_value(v["options"].clone()).map_err(|_| "options")?;
            let (client, rejected) = Client::open(hwnd, &options)?;
            s.client = Some(client);
            s.rejected = rejected;
            place(hwnd, &v["bounds"]);
        }
        "bounds" => place(sessions.get(id).ok_or("closed")?.hwnd, &v["bounds"]),
        "command" => {
            let args: Vec<&str> = v["command"]
                .as_array()
                .ok_or("command")?
                .iter()
                .filter_map(|a| a.as_str())
                .collect();
            sessions
                .get(id)
                .and_then(|s| s.client.as_ref())
                .ok_or("closed")?
                .command(&args)?;
        }
        "finish" => {
            let c = sessions.get(id).and_then(|s| s.client.as_ref()).ok_or("closed")?;
            let file = std::path::Path::new(v["file"].as_str().ok_or("path")?);
            c.finish(file, v["start"].as_str().unwrap_or("0"), file)?;
        }
        "dispose" => {
            if let Some(s) = sessions.remove(id) {
                close(window, s);
            }
        }
        _ => return Err("invalid"),
    }
    Ok(())
}
