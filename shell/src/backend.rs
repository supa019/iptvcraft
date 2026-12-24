//! Answers the requests of the page: the library (desk), providers (portal) and what runs for longer (work).
use crate::{
    desk::{js_text, Desk},
    portal::Portal,
    work::Work,
};
use serde_json::{json, Value};
#[cfg(debug_assertions)]
use std::{io::Write, time::Instant};
use std::{
    path::Path,
    sync::{Arc, Mutex, OnceLock},
    thread,
};
use tauri::{
    ipc::{Channel, InvokeResponseBody},
    Manager,
};
type R<T> = Result<T, &'static str>;
const STOPPED: &str = "IPTVCraft is not ready. Restart IPTVCraft.";
/// Key for saved provider and server secrets. Windows protects it for this account.
pub fn key(data: &Path) -> R<Vec<u8>> {
    use windows_sys::Win32::Security::Cryptography::*;
    let path = data.join("backend.key");
    if path.try_exists().map_err(|_| "key")? {
        crate::profile::normal(&path).map_err(|_| "key")?;
        let mut saved = std::fs::read(&path).map_err(|_| "key")?;
        if let Ok(k) = crate::hosted::protect(&mut saved, false) {
            if k.len() == 32 {
                return Ok(k);
            }
        }
        // Copied from another Windows account. Saved secrets must be entered again.
    }
    let mut k = vec![0u8; 32];
    if unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            k.as_mut_ptr(),
            32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    } != 0
    {
        return Err("key");
    }
    crate::profile::replace(&path, &crate::hosted::protect(&mut k.clone(), true)?)
        .map_err(|_| "key")?;
    Ok(k)
}
/// Imported Electron profiles keep their own protected key.
pub fn legacy(data: &Path) -> Option<Vec<u8>> {
    let text = std::fs::read(data.join("Profile/Local State")).ok()?;
    let v: Value = serde_json::from_slice(&text).ok()?;
    let mut sealed = decode(v["os_crypt"]["encrypted_key"].as_str()?)?;
    if !sealed.starts_with(b"DPAPI") {
        return None;
    }
    crate::hosted::protect(&mut sealed[5..], false).ok()
}
const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
pub(crate) fn encode(bytes: &[u8]) -> String {
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() {
                ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    out
}
pub(crate) fn decode(text: &str) -> Option<Vec<u8>> {
    let (mut out, mut n, mut bits) = (Vec::new(), 0u32, 0);
    for b in text.trim_end_matches('=').bytes() {
        n = n << 6 | ALPHABET.iter().position(|x| *x == b)? as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((n >> bits) as u8);
            n &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// The main screens. Without them the shell shows its own small panels, which only tests of the shell use.
pub fn present() -> bool {
    #[cfg(debug_assertions)]
    if std::env::var_os("IPTVCRAFT_PANELS").is_some() {
        return false;
    }
    true
}
/// The desk is prepared beside the window, long before the page asks for it.
static EARLY: Mutex<Option<thread::JoinHandle<Arc<Desk>>>> = Mutex::new(None);
pub fn early(data: &Path) {
    if !present() {
        return;
    }
    let data = data.to_path_buf();
    if let Ok(mut e) = EARLY.lock() {
        *e = Some(thread::spawn(move || {
            crate::integrity::tidy();
            let d = Arc::new(Desk::new(&data));
            d.usable();
            d
        }));
    }
}
struct Local {
    desk: Arc<Desk>,
    portal: Arc<Portal>,
    /// Players, downloads, servers and what else runs for longer.
    work: Arc<Work>,
}
#[derive(Default)]
pub struct Backend {
    local: OnceLock<Option<Local>>,
    /// Where the page listens.
    events: Mutex<Option<Channel<InvokeResponseBody>>>,
}
/// The channel of `{"channel":"NAME",...`.
fn channel(body: &[u8]) -> Option<&str> {
    let t = body.get(1..)?.strip_prefix(b"{\"channel\":\"")?;
    let end = t.iter().position(|b| *b == b'"')?;
    std::str::from_utf8(&t[..end]).ok()
}
/// An answer in the form of the page: JSON, then how it went.
fn sealed(out: crate::db::R<Vec<u8>>) -> Vec<u8> {
    let (mut b, kind) = match out {
        Ok(b) => (b, 1),
        Err(e) => (json!({"name":e.name,"message":e.message}).to_string().into_bytes(), 2),
    };
    b.push(kind);
    b
}
impl Backend {
    fn local(&self) -> Option<&Local> {
        self.local.get()?.as_ref()
    }
    /// Takes over what early() prepared.
    pub fn begin(&self, window: &tauri::WebviewWindow) {
        self.local.get_or_init(|| {
            let desk = EARLY.lock().ok().and_then(|mut e| e.take()).and_then(|t| t.join().ok())?;
            let w = window.clone();
            desk.listen(Box::new(move |c, v| w.state::<Backend>().event(json!({"channel":c,"args":[v]}).to_string())));
            let w = window.clone();
            desk.ask(Box::new(move |what, v| {
                let owner = w.hwnd().map(|h| h.0 as usize).unwrap_or(0);
                match what {
                    "message" => crate::dialogs::message(owner, v).ok(),
                    "open" => crate::dialogs::open(owner, v).ok(),
                    "save" => crate::dialogs::save(owner, v).ok(),
                    _ => None,
                }
            }));
            let portal: Arc<Portal> = Default::default();
            let work = Work::new(desk.clone(), portal.clone(), window.clone());
            work.begin();
            Some(Local { desk, portal, work })
        });
    }
    /// A page is there. False when it has to show the small panels.
    pub fn start(&self, window: &tauri::WebviewWindow, events: Channel<InvokeResponseBody>) -> R<bool> {
        if !present() {
            return Ok(false);
        }
        self.begin(window);
        *self.events.lock().map_err(|_| STOPPED)? = Some(events);
        let l = self.local().ok_or(STOPPED)?;
        // A reloaded page starts without players.
        l.work.restart();
        l.desk.relock();
        Ok(true)
    }
    fn event(&self, text: String) {
        if let Ok(e) = self.events.lock() {
            if let Some(ch) = e.as_ref() {
                let _ = ch.send(InvokeResponseBody::Json(text));
            }
        }
    }
    /// Body: kind byte (1 a request, 2 one that waits, 7 a note), then the encoded message. Reply: message, then how it went.
    pub async fn call(&self, body: Vec<u8>) -> R<Vec<u8>> {
        #[cfg(debug_assertions)]
        if let Some(file) = std::env::var_os("IPTVCRAFT_TRACE") {
            let (began, asked) = (Instant::now(), body.clone());
            let out = self.route(body).await;
            trace(&file, &asked, out.as_deref().unwrap_or(b"?"), began);
            return out;
        }
        self.route(body).await
    }
    async fn route(&self, body: Vec<u8>) -> R<Vec<u8>> {
        if !matches!(body.first(), Some(1 | 2 | 7)) {
            return Err("invalid");
        }
        let name = channel(&body).ok_or("invalid")?.to_string();
        let local = self.local().ok_or(STOPPED)?;
        if crate::portal::knows(&name) {
            let a = match crate::desk::parse(&body[1..]) {
                Ok(mut v) => v["args"][0].take(),
                Err(e) => return Ok(sealed(Err(e))),
            };
            let asked = a["params"].clone();
            let out = local.portal.answer(&local.desk, &name, a).await;
            // The connection guard learns the limit of the account from this.
            if let (Ok(b), true) = (&out, asked["action"] == "get_account_info") {
                if let Ok(v) = serde_json::from_slice::<Value>(b) {
                    if v["payload"]["user_info"].is_object() {
                        local.work.learn(&js_text(&asked["username"]), &js_text(&asked["password"]), &v["payload"]["user_info"]);
                    }
                }
            }
            return Ok(sealed(out));
        }
        let (desk, work) = (local.desk.clone(), local.work.clone());
        let out = tauri::async_runtime::spawn_blocking(move || {
            let mut v = crate::desk::parse(&body[1..])?;
            let mut args = v["args"].as_array_mut().map(std::mem::take).unwrap_or_default();
            if Work::knows(&name) {
                args.iter_mut().for_each(crate::desk::unpack);
                args.resize(args.len().max(16), Value::Null);
                return work.answer(&name, &args).map(|v| v.to_string().into_bytes());
            }
            if !desk.knows(&name) {
                return Err(format!("No handler registered for '{name}'").into());
            }
            let library = name != "PARENTAL_LOCK:SET_STATE" && !name.starts_with("EMBEDDED") && name != "DOWNLOADS_GET_DEFAULT_FOLDER";
            if library && !desk.usable() {
                return Err("The library cannot be opened".into());
            }
            let out = desk.answer(&name, args);
            if name == "DOWNLOADS_GET_LIST" {
                work.art_if_old();
            }
            if crate::desk::changes(&name) {
                work.share_change(&name);
            }
            out
        })
        .await;
        Ok(sealed(out.unwrap_or_else(|_| Err("The request failed".into()))))
    }
    pub fn stop(&self) {
        if let Some(l) = self.local() {
            l.work.stop();
        }
    }
}
/// Requests and answers of a test run with made-up data, one per line. Debug builds only.
#[cfg(debug_assertions)]
fn trace(file: &std::ffi::OsStr, asked: &[u8], answer: &[u8], began: Instant) {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock();
    let short = |b: &[u8]| String::from_utf8_lossy(&b[..b.len().min(4000)]).into_owned();
    let line = json!({
        "kind": asked.first(), "ask": String::from_utf8_lossy(asked.get(1..).unwrap_or(&[])),
        "size": answer.len(), "answer": short(answer), "ms": began.elapsed().as_millis() as u64,
    });
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        let _ = writeln!(f, "{line}");
    }
}
/// Images cached with downloads. The name must be a full content key.
pub fn artwork(dir: &Path, req: tauri::http::Request<Vec<u8>>) -> tauri::http::Response<Vec<u8>> {
    let key = req.uri().path().trim_start_matches("/image/");
    let found = (key.len() == 64 && key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
        .then(|| {
            [("jpg", "jpeg"), ("png", "png"), ("webp", "webp"), ("avif", "avif"), ("gif", "gif"), ("bmp", "bmp")]
                .into_iter()
                .find_map(|(ext, kind)| {
                    let p = dir.join(format!("{key}.{ext}"));
                    let m = p.symlink_metadata().ok()?;
                    if !m.is_file() || m.len() > 5 << 20 {
                        return None;
                    }
                    Some((kind, std::fs::read(p).ok()?))
                })
        })
        .flatten();
    let r = tauri::http::Response::builder().header("X-Content-Type-Options", "nosniff");
    match found {
        Some((kind, bytes)) => r.header("Content-Type", format!("image/{kind}")).body(bytes),
        None => r.status(404).body(Vec::new()),
    }
    .unwrap()
}
#[test]
fn art() {
    let dir = std::env::temp_dir().join(format!("iptvcraft-art-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let key = "a".repeat(64);
    std::fs::write(dir.join(format!("{key}.png")), b"x").unwrap();
    let get = |p: &str| {
        artwork(
            &dir,
            tauri::http::Request::builder().uri(format!("http://craftart.localhost{p}")).body(vec![]).unwrap(),
        )
    };
    assert_eq!(get(&format!("/image/{key}")).body(), b"x");
    for bad in ["/image/..%2Fx", "/image/aa", &format!("/image/{}", "b".repeat(64))] {
        assert_eq!(get(bad).status(), 404);
    }
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn text() {
    for v in [&b""[..], b"a", b"ab", b"abc", &[0, 255, 7, 9]] {
        assert_eq!(decode(&encode(v)).unwrap(), v);
    }
    assert_eq!(encode(b"ab"), "YWI=");
    assert!(decode("*").is_none());
}
