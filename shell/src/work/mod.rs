//! What runs for longer than one request: players, recordings, downloads and the streams in use.
pub mod ask;
pub mod far;
pub mod files;
mod host;
mod load;
mod outside;
pub mod play;
mod share;
mod snapshot;
mod streams;
pub use streams::Client;
use crate::{
    db::R,
    desk::{Desk, js_text},
    portal::Portal,
    video::Video,
};
use serde_json::{json, Value};
use std::{
    sync::{atomic::{AtomicBool, Ordering::SeqCst}, Arc, Mutex, Weak},
    time::Duration,
};
fn millis(n: u64) -> Duration {
    Duration::from_millis(n)
}
/// The value `undefined` of the page.
pub fn undefined() -> R<Value> {
    Ok(json!({"\u{1}craft":"u"}))
}
pub fn random<const N: usize>() -> [u8; N] {
    use windows_sys::Win32::Security::Cryptography::*;
    let mut b = [0; N];
    let r = unsafe { BCryptGenRandom(std::ptr::null_mut(), b.as_mut_ptr(), N as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    assert_eq!(r, 0, "no random numbers");
    b
}
pub struct Work {
    pub desk: Arc<Desk>,
    pub portal: Arc<Portal>,
    window: tauri::WebviewWindow,
    video: Video,
    play: play::Play,
    loads: load::Loads,
    outside: outside::Outside,
    stalker: ask::Contexts,
    streams: streams::Streams,
    style: Mutex<play::Style>,
    awake: AtomicBool,
    hosting: host::Hosting,
    share: share::Share,
    far: far::Far,
    pub phone: crate::serve::Phone,
    pub me: Weak<Work>,
}
impl Work {
    pub fn new(desk: Arc<Desk>, portal: Arc<Portal>, window: tauri::WebviewWindow) -> Arc<Self> {
        let w = Arc::new_cyclic(|me: &Weak<Work>| Work {
            desk,
            portal,
            video: Video::new(window.clone()),
            window,
            play: Default::default(),
            loads: Default::default(),
            outside: Default::default(),
            stalker: Default::default(),
            streams: Default::default(),
            style: Default::default(),
            awake: Default::default(),
            hosting: Default::default(),
            share: Default::default(),
            far: Default::default(),
            phone: Default::default(),
            me: me.clone(),
        });
        let me = w.me.clone();
        w.video.attach(Box::new(move |v| {
            if let Some(w) = me.upgrade() {
                let r = match v["error"].as_str() {
                    Some(e) => Err(e.to_string()),
                    None => Ok(v["state"].clone()),
                };
                w.video_state(v["id"].as_str().unwrap_or(""), r);
            }
        }));
        w
    }
    pub fn me(&self) -> Option<Arc<Work>> {
        self.me.upgrade()
    }
    fn style(&self) -> play::Style {
        self.style.lock().map(|s| s.clone()).unwrap_or_default()
    }
    /// The screen stays on while something plays.
    fn wake(&self, on: bool) {
        if self.awake.swap(on, SeqCst) != on {
            let _ = crate::desktop::awake(&self.window, on);
        }
    }
    fn owner(&self) -> usize {
        self.window.hwnd().map(|h| h.0 as usize).unwrap_or(0)
    }
    /// The first path of an open dialog, or null.
    fn choose(&self, v: Value) -> Value {
        crate::dialogs::open(self.owner(), &v).map(|v| v[0].clone()).unwrap_or_default()
    }
    /// Files for an input of the page. Only what was chosen in the system dialog is read.
    fn pick(&self, a: &Value) -> R<Value> {
        let ext: Vec<&str> = a["accept"].as_str().unwrap_or("").split(',').filter_map(|x| x.trim().strip_prefix('.')).filter(|x| !x.is_empty() && x.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))).collect();
        let mut filters = vec![];
        if !ext.is_empty() {
            filters.push(json!({"name":"Supported files","extensions":ext}));
        }
        filters.push(json!({"name":"All files","extensions":["*"]}));
        let l = crate::dialogs::open(self.owner(), &json!({"multiple":a["multiple"] == true,"filters":filters}))?;
        let mut out = vec![];
        for p in l.as_array().into_iter().flatten().filter_map(Value::as_str) {
            if std::fs::metadata(p)?.len() > 256 << 20 {
                return Err("The file is too large".into());
            }
            out.push(json!({"path":p,"name":p.rsplit(['\\', '/']).next(),"bytes":{"\u{1}craft":"b","v":crate::backend::encode(&std::fs::read(p)?)}}));
        }
        Ok(json!(out))
    }
    pub fn knows(channel: &str) -> bool {
        play::knows(channel) || load::knows(channel) || outside::knows(channel) || ask::knows(channel) || host::knows(channel) || far::knows(channel) || matches!(channel, "craft:pick" | "craft:streams")
    }
    pub fn answer(&self, channel: &str, a: &[Value]) -> R<Value> {
        match channel {
            "craft:pick" => self.pick(&a[0]),
            "craft:streams" => self.page_stream(a),
            c if play::knows(c) => self.player(c, a),
            c if load::knows(c) => self.load(c, a),
            c if outside::knows(c) => self.outside(c, a),
            c if host::knows(c) => self.server(c, a),
            c if far::knows(c) => self.far_request(c, a),
            c => self.request(c, a),
        }
    }
    /// What the last run left behind.
    pub fn begin(&self) {
        let w = self.me();
        std::thread::spawn(move || {
            let Some(w) = w else { return };
            Work::tidy_outside();
            let _ = w.phone_apply();
            w.server_restore();
            if w.desk.usable() {
                let _ = w.repair_recordings();
                let _ = w.repair_loads();
            }
        });
    }
    /// A new page starts without players.
    pub fn restart(&self) {
        self.close_players(false);
        self.wake(false);
    }
    pub fn stop(&self) {
        self.phone_stop();
        self.server_down();
        self.stop_loads();
        self.close_players(true);
        self.close_kept();
    }
    /// Local source id to server source id.
    fn shared_ids(&self) -> std::collections::HashMap<String, String> {
        let v = std::fs::read(self.desk.data.join("hosted-server/share.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).unwrap_or_default();
        v["sources"].as_object().into_iter().flatten().map(|(k, e)| (k.clone(), js_text(&e["id"]))).collect()
    }
}
