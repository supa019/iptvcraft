//! The phone remote: a small page and a few commands for the player of this computer.
use super::http::{self, Req, Res, Server};
use crate::{
    db::R,
    desk::{js_text, truthy},
    when,
    work::Work,
};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tauri::Url;
pub struct Phone {
    status: Mutex<Value>,
    /// The wanted port and the server on it.
    server: Mutex<Option<(u16, Server)>>,
}
impl Default for Phone {
    fn default() -> Self {
        Phone { status: Mutex::new(json!({"portal":"unknown","isLiveView":false,"supportsVolume":false,"updatedAt":when::iso_now()})), server: Default::default() }
    }
}
/// The name of this computer in its network.
pub fn host_name() -> String {
    let mut b = [0u8; 256];
    drop(std::net::UdpSocket::bind("127.0.0.1:0"));
    let r = unsafe { windows_sys::Win32::Networking::WinSock::gethostname(b.as_mut_ptr(), 256) };
    let n = b.iter().position(|c| *c == 0).unwrap_or(0);
    if r == 0 { String::from_utf8_lossy(&b[..n]).to_lowercase() } else { String::new() }
}
/// Only pages of this server itself may send commands.
fn allowed(r: &Req) -> bool {
    let kind = r.text("content-type").split(';').next().unwrap_or("").trim().to_lowercase();
    if r.method == "POST" && kind != "application/json" || r.text("sec-fetch-site") == "cross-site" {
        return false;
    }
    let Some(u) = r.header("host").and_then(|h| Url::parse(&format!("http://{h}")).ok()) else { return false };
    let name = host_name();
    let name = name.strip_suffix(".local").unwrap_or(&name);
    let own = match r.local.ip() {
        std::net::IpAddr::V6(a) => a.to_ipv4_mapped().map_or(a.to_string(), |a| a.to_string()),
        a => a.to_string(),
    };
    let host = u.host_str().unwrap_or("").trim_matches(['[', ']']);
    (host == "localhost" || host == name || host.strip_suffix(".local") == Some(name) || host == own)
        && u.port_or_known_default() == Some(r.local.port())
        && r.header("origin").map_or(true, |o| o == u.origin().ascii_serialization())
}
fn site(r: &Req) -> Res {
    let no = || Res::text(404, "text/plain", "404 Not Found");
    let Some(root) = std::env::current_exe().ok().map(|e| e.with_file_name("Runtime").join("Hosted/remote-control-web/browser")) else { return no() };
    let find = |p: &str| http::inside(&root, p).and_then(|p| http::file(r, &p));
    // The page of the web app asks below /remote/.
    find(r.path.strip_prefix("/remote").filter(|p| p.starts_with('/')).unwrap_or(&r.path)).or_else(|| find("/index.html")).unwrap_or_else(no)
}
impl Work {
    pub fn phone_status(&self, v: &Value) {
        let Ok(mut s) = self.phone.status.lock() else { return };
        if v["isLiveView"] == false {
            *s = json!({"portal":if v["portal"].is_string() { &v["portal"] } else { &s["portal"] },"isLiveView":false,"supportsVolume":false});
        } else if let (Some(s), Some(v)) = (s.as_object_mut(), v.as_object()) {
            s.extend(v.iter().filter(|(_, v)| v["\u{1}craft"] != "u").map(|(k, v)| (k.clone(), v.clone())));
        }
        s["updatedAt"] = json!(when::iso_now());
    }
    pub fn channel_step(&self, way: &str) {
        self.desk.event("CHANNEL_CHANGE", json!({"direction":way}));
    }
    /// A command of the phone remote. The caller checks who asks.
    pub fn phone_command(&self, name: &str, r: &Req) -> Res {
        let no = |s: u16, t: &str| Res::json(s, &json!({"error":t}));
        let wanted = match name {
            "status" => "GET",
            "channel/up" | "channel/down" | "channel/select-number" | "volume/up" | "volume/down" | "volume/toggle-mute" => "POST",
            _ => return no(404, "Endpoint not found"),
        };
        if r.method != wanted {
            return no(405, "Method not allowed");
        }
        let send = |v: Value| self.desk.event("REMOTE_CONTROL_COMMAND", v);
        match name {
            "status" => return Res::json(200, &self.phone.status.lock().map(|s| s.clone()).unwrap_or_default()),
            "channel/up" => self.channel_step("up"),
            "channel/down" => self.channel_step("down"),
            "volume/up" => send(json!({"type":"volume-up"})),
            "volume/down" => send(json!({"type":"volume-down"})),
            "volume/toggle-mute" => send(json!({"type":"volume-toggle-mute"})),
            _ => {
                let Some(b) = r.body(10 << 10) else { return no(413, "Payload too large") };
                let v = if b.is_empty() { json!({}) } else {
                    match serde_json::from_slice::<Value>(&b) {
                        Ok(v) => v,
                        Err(_) => return no(400, "Invalid JSON payload"),
                    }
                };
                let n = v["number"].as_f64().or_else(|| js_text(&v["number"]).trim().parse().ok()).filter(|n| n.is_finite() && *n >= 1.);
                let Some(n) = n else { return no(400, "Invalid channel number") };
                send(json!({"type":"channel-select-number","number":crate::db::num(n.floor())}));
            }
        }
        Res::json(200, &json!({"success":true}))
    }
    fn phone_answer(&self, r: &Req) -> Res {
        match r.path.strip_prefix("/api/remote-control/") {
            Some(_) if !allowed(r) => Res::json(403, &json!({"error":"Forbidden remote request"})),
            Some(name) => self.phone_command(name, r),
            None => site(r),
        }
    }
    /// Starts, moves or ends the remote as the settings say.
    pub fn phone_apply(&self) -> R<()> {
        let on = truthy(&self.desk.setting("remoteControl"));
        let port = self.desk.setting("remoteControlPort").as_u64().filter(|p| (1..65_536).contains(p)).unwrap_or(8765) as u16;
        let mut s = self.phone.server.lock().map_err(|_| "remote")?;
        if s.as_ref().is_some_and(|s| !on || s.0 != port) {
            s.take();
        }
        if !on || s.is_some() {
            return Ok(());
        }
        let me = self.me.clone();
        let app: Arc<dyn Fn(&mut Req) -> Res + Send + Sync> = Arc::new(move |r: &mut Req| me.upgrade().map_or_else(|| Res::new(503), |w| w.phone_answer(r)));
        let local = std::env::var("IPTVCRAFT_LOCAL_ONLY").is_ok_and(|v| v == "1");
        let place = |a: std::net::IpAddr| Server::open((a, port).into(), None, app.clone());
        let server = if local { place([127, 0, 0, 1].into()) } else { place(std::net::Ipv6Addr::UNSPECIFIED.into()).or_else(|_| place([0, 0, 0, 0].into())) };
        *s = Some((port, server?));
        Ok(())
    }
    pub fn phone_stop(&self) {
        if let Ok(mut s) = self.phone.server.lock() {
            s.take();
        }
    }
}
