//! The hosted server of this program: start, stop, settings, devices and the Cloudflare connector.
use super::{far, undefined, Work};
use crate::{
    db::{Fail, R},
    desk::{js_text, truthy},
    net::{self, Ask},
    serve::{
        app::{self, Door, Host, Plan, Site},
        crypt,
        http::{Req, Res},
    },
    when,
};
use serde_json::{json, Value};
use std::{
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{atomic::AtomicBool, Arc, Mutex, MutexGuard, Weak},
};
#[derive(Default)]
pub struct Hosting {
    state: Mutex<State>,
    /// Starts and stops in the order they were asked for.
    turn: Mutex<()>,
}
struct State {
    site: Option<Arc<Site>>,
    shown: Value,
    code: String,
    checking: bool,
    tunnel: Option<Child>,
    phase: &'static str,
}
impl Default for State {
    fn default() -> Self {
        State { site: None, shown: json!({"state":"stopped"}), code: String::new(), checking: false, tunnel: None, phase: "stopped" }
    }
}
pub fn knows(c: &str) -> bool {
    matches!(c, "hosted-server:control" | "hosted-server:devices" | "hosted-server:access-code" | "hosted-cloudflare:control")
}
struct Gate(Weak<Work>);
impl Door for Gate {
    fn remote(&self, name: &str, r: &Req) -> Res {
        self.0.upgrade().map_or_else(|| Res::new(503), |w| w.phone_command(name, r))
    }
    fn link(&self, r: &Req, c: &super::Client, op: &str, a: &Value) -> Option<R<Value>> {
        let w = self.0.upgrade()?;
        Some(if op == "wait" { Ok(w.wait_news(c, truthy(&a["known"]), || r.gone())) } else { w.stream(c, op, a) })
    }
}
fn folder() -> PathBuf {
    std::env::current_exe().unwrap_or_default().with_file_name("Runtime").join("Hosted")
}
fn near(a: &str) -> bool {
    a.parse::<std::net::Ipv4Addr>().is_ok_and(|a| a.is_private())
}
fn addresses() -> Vec<String> {
    let mut l: Vec<String> = app::networks().into_iter().filter(|a| a.0.is_private()).map(|a| a.0.to_string()).collect();
    let mut seen = std::collections::HashSet::new();
    l.retain(|a| seen.insert(a.clone()));
    l
}
fn origin(v: &Value) -> R<String> {
    v.as_str().and_then(app::https_origin).ok_or_else(|| "Invalid HTTPS origin".into())
}
/// The settings of a mode, complete and checked.
fn checked(c: &Value, near: &[String]) -> R<Value> {
    let text = |k: &str| c[k].as_str().unwrap_or("");
    let place = |v: &Value| v.as_str().is_some_and(|a| a.is_empty() || near.iter().any(|n| n == a));
    let mode = text("mode");
    if mode == "lan" {
        if !place(&c["address"]) || !matches!(text("access"), "paired" | "open") || text("address").is_empty() && text("access") == "open" {
            return Err("Invalid Home network settings".into());
        }
        return Ok(json!({"mode":"lan","address":c["address"],"access":"paired"}));
    }
    if !matches!(mode, "https" | "cloudflare") {
        return Err("Invalid hosted server mode".into());
    }
    let o = origin(&c["origin"])?;
    let (cert, key) = (text("certificatePath"), text("keyPath"));
    let full = |p: &str| std::path::Path::new(p).is_absolute();
    if (mode == "https" || !cert.is_empty() || !key.is_empty()) && !(full(cert) && full(key)) {
        return Err("TLS requires absolute certificate and private key paths".into());
    }
    if mode == "cloudflare" {
        if app::Access::new(text("team"), text("audience")).is_none() || !c["managed"].is_boolean() {
            return Err("Invalid Cloudflare Access settings".into());
        }
        return Ok(json!({"mode":mode,"origin":o,"certificatePath":cert,"keyPath":key,"team":c["team"],"audience":c["audience"],"managed":c["managed"]}));
    }
    if !place(&c["address"]) {
        return Err("Invalid HTTPS interface".into());
    }
    Ok(json!({"mode":mode,"origin":o,"address":c["address"],"certificatePath":cert,"keyPath":key}))
}
fn secret(t: &str) -> bool {
    (16..=8192).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_alphanumeric() || b"_+/=-".contains(&b))
}
impl Work {
    fn hosting(&self) -> MutexGuard<'_, State> {
        self.hosting.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// The running server.
    pub fn host(&self) -> Option<Arc<Host>> {
        self.hosting().site.as_ref().map(|s| s.host.clone())
    }
    pub fn server_code(&self) -> String {
        self.hosting().code.clone()
    }
    fn server_status(&self) -> Value {
        if !folder().join("web/index.html").exists() {
            return json!({"state":"unavailable"});
        }
        let (near, set) = (addresses(), |k: &str| self.desk.setting(k));
        let mut v = self.hosting().shown.clone();
        let lan = set("HOSTED_SERVER_LAN_ADDRESS").as_str().filter(|a| !a.is_empty()).map(String::from);
        let url = match &lan {
            Some(a) if near.contains(a) => v["lanUrl"].take(),
            _ => Value::Null,
        };
        let o = v.as_object_mut().expect("state");
        o.remove("lanUrl");
        let mut put = |k: &str, v: Value| {
            if !v.is_null() {
                o.insert(k.into(), v);
            }
        };
        put("autoStart", json!(truthy(&set("HOSTED_SERVER_ENABLED"))));
        put("noAutoStart", json!(truthy(&set("IPTVCRAFT_NO_AUTOSTART"))));
        put("share", json!(self.share_on()));
        put("configuration", set("HOSTED_SERVER_MODE"));
        put("savedConfigurations", set("HOSTED_SERVER_CONFIGURATIONS"));
        put("availableAddresses", json!(near));
        put("lanAddress", json!(lan));
        put("lanUrl", url.clone());
        if v["mode"] == "lan" {
            if let Some(o) = v.as_object_mut() {
                o.remove("endpoint");
                if !url.is_null() {
                    o.insert("endpoint".into(), url);
                }
            }
        }
        v
    }
    /// The access code of this installation, written once.
    fn access_code(&self) -> R<String> {
        let f = self.desk.data.join("hosted-server/access-code");
        if !f.exists() {
            std::fs::create_dir_all(self.desk.data.join("hosted-server"))?;
            crate::profile::replace(&f, crypt::hex(&super::random::<10>()).as_bytes())?;
        }
        let t = std::fs::read_to_string(&f)?;
        let good = t.len() == 20 && t.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if good { Ok(t) } else { Err("Invalid hosted access code".into()) }
    }
    fn server_up(&self, lan: &str, c: Option<&Value>, token: Option<&str>) {
        if self.host().is_some() || !folder().join("web/index.html").exists() {
            return;
        }
        self.hosting().shown = json!({"state":"starting"});
        let mut failure = "startup";
        let out = (|| -> R<Value> {
            crate::integrity::verify("Hosted")?;
            crate::integrity::optional("FFmpeg")?;
            let code = self.access_code()?;
            let own = if addresses().iter().any(|a| a == lan) { lan } else { "" };
            let of = |k: &str| c.map_or(String::new(), |c| js_text(&c[k]).replace("null", ""));
            let mode = match c.and_then(|c| c["mode"].as_str()) {
                Some("lan") => "lan",
                Some("https") => "https",
                Some("cloudflare") => "cloudflare",
                _ => "",
            };
            let data = self.desk.data.join("hosted-server");
            let path = |k: &str| c.and_then(|c| c[k].as_str()).unwrap_or("").into();
            let plan = Plan {
                mode,
                address: if mode == "https" { of("address") } else { own.into() },
                port: app::PORT,
                origin: of("origin"),
                cert: path("certificatePath"),
                key: path("keyPath"),
                team: of("team"),
                audience: of("audience"),
                code: code.clone(),
                data,
                web: folder(),
                work: self.desk.data.join("hosted-server"),
            };
            let site = Site::open(&plan, Box::new(Gate(self.me.clone()))).map_err(|e| {
                failure = e;
                Fail::from(e)
            })?;
            if mode == "cloudflare" && c.is_some_and(|c| c["managed"] == true) {
                failure = "connector";
                self.tunnel_up(token)?;
                failure = "startup";
            }
            let host = site.host.clone();
            let mut set: Vec<(&str, Value)> = vec![];
            if matches!(mode, "" | "lan") {
                set.push(("HOSTED_SERVER_LAN_ADDRESS", json!(lan)));
            }
            if let Some(c) = c {
                let mut all = self.desk.setting("HOSTED_SERVER_CONFIGURATIONS");
                if !all.is_object() {
                    all = json!({});
                }
                let old = self.desk.setting("HOSTED_SERVER_MODE");
                if let Some(m) = old["mode"].as_str() {
                    all[m] = old.clone();
                }
                all[mode] = c.clone();
                set.extend([("HOSTED_SERVER_CONFIGURATIONS", all), ("HOSTED_SERVER_MODE", c.clone()), ("HOSTED_SERVER_INSTANCE_ID", json!(host.store.id))]);
            }
            set.push(("HOSTED_SERVER_ENABLED", json!(!truthy(&self.desk.setting("IPTVCRAFT_NO_AUTOSTART")))));
            self.desk.keep_all(set);
            {
                let mut s = self.hosting();
                s.site = Some(Arc::new(site));
                s.code = code;
            }
            let media = Arc::downgrade(&host.media);
            self.on_drop(Some(Box::new(move |c: &str| {
                if let Some(m) = media.upgrade() {
                    m.drop_client(c);
                }
            })));
            self.share_with(Some(host));
            let url = if own.is_empty() { Value::Null } else { json!(format!("http://{own}:{}", app::PORT)) };
            let mut v = json!({"state":"running","localUrl":format!("http://127.0.0.1:{}", app::PORT)});
            if !mode.is_empty() {
                let o = json!(plan.origin);
                let end = if plan.origin.is_empty() { &url } else { &o };
                if !end.is_null() {
                    v["endpoint"] = end.clone();
                }
                v["mode"] = json!(mode);
                if !plan.origin.is_empty() {
                    v["httpsOrigin"] = o;
                }
                if mode == "cloudflare" {
                    v["publicRoute"] = json!("unchecked");
                }
            }
            if !url.is_null() {
                v["lanUrl"] = url;
            }
            Ok(v)
        })();
        match out {
            Ok(v) => {
                self.hosting().shown = v;
                self.check_route();
            }
            Err(e) => {
                #[cfg(debug_assertions)]
                eprintln!("server {failure}: {}", e.message);
                let _ = e;
                self.server_down();
                self.hosting().shown = json!({"state":"error","error":failure});
            }
        }
    }
    /// Ends the server and what belongs to it.
    pub fn server_down(&self) {
        self.tunnel_down();
        let site = {
            let mut s = self.hosting();
            s.code.clear();
            s.shown = json!({"state":"stopped"});
            s.site.take()
        };
        if site.is_some() {
            self.on_drop(None);
            self.share_with(None);
            self.streams_closed();
        }
        // Closes the doors and waits for running conversions.
        drop(site);
    }
    /// Asks from outside whether Cloudflare Access guards the address.
    fn check_route(&self) {
        let end = {
            let mut s = self.hosting();
            if s.checking || s.shown["mode"] != "cloudflare" || s.shown["state"] != "running" {
                return;
            }
            s.checking = true;
            js_text(&s.shown["endpoint"])
        };
        let me = self.me.clone();
        std::thread::spawn(move || {
            let a = net::ask(&Ask { url: format!("{end}/api/v1/instance"), timeout: 4000, limit: 1 << 20, ..Default::default() }, &AtomicBool::new(false));
            let good = a.is_ok_and(|a| a.status == 401 && a.url.as_str().starts_with(&end) && a.header("www-authenticate").is_some_and(|h| h.contains("resource_metadata=")));
            let Some(w) = me.upgrade() else { return };
            let mut s = w.hosting();
            s.checking = false;
            if s.shown["endpoint"] == end.as_str() && s.shown["state"] == "running" {
                s.shown["publicRoute"] = json!(if good { "access-protected" } else { "unverified" });
            }
        });
    }
    /// The server as it was when the program ended.
    pub fn server_restore(&self) {
        let resume = truthy(&self.desk.setting("IPTVCRAFT_RESUME_SERVER"));
        if resume {
            self.desk.keep("IPTVCRAFT_RESUME_SERVER", json!(false));
        }
        if !resume && !truthy(&self.desk.setting("HOSTED_SERVER_ENABLED")) {
            return;
        }
        let _turn = self.hosting.turn.lock();
        let (address, saved) = (js_text(&self.desk.setting("HOSTED_SERVER_LAN_ADDRESS")), self.desk.setting("HOSTED_SERVER_MODE"));
        if saved["mode"] == "proxy" {
            self.desk.keep("HOSTED_SERVER_ENABLED", json!(false));
            return;
        }
        let c = if saved.is_object() { saved } else { json!({"mode":"lan","address":if near(&address) { address.as_str() } else { "" },"access":"paired"}) };
        let own = js_text(&c["address"]);
        // The network may not be there yet. The address stays in the settings then.
        let l = if c["mode"] == "lan" && near(&own) { vec![own] } else { addresses() };
        match checked(&c, &l) {
            Ok(c) => self.server_up(if c["mode"] == "lan" { c["address"].as_str().unwrap_or("") } else { "" }, Some(&c), None),
            Err(_) => self.hosting().shown = json!({"state":"error","error":"startup"}),
        }
    }
    fn control(&self, c: &Value) -> R<Value> {
        let running = || self.hosting().shown["state"] == "running";
        if c == "status" || c.is_null() {
            self.check_route();
            return Ok(self.server_status());
        }
        if let Some(on) = c["share"].as_bool() {
            self.share_set(on);
            return Ok(self.server_status());
        }
        if c["craftConnect"] == true && running() {
            self.share_all()?;
        }
        let _turn = self.hosting.turn.lock();
        if c["craftConnect"] == true && running() {
            self.desk.keep_all(vec![("IPTVCRAFT_NO_AUTOSTART", json!(false)), ("HOSTED_SERVER_ENABLED", json!(true))]);
        } else if let Some(on) = c["autoStart"].as_bool() {
            self.desk.keep_all(vec![("IPTVCRAFT_NO_AUTOSTART", json!(!on)), ("HOSTED_SERVER_ENABLED", json!(on && running()))]);
        } else if c == "stop" {
            self.desk.keep("HOSTED_SERVER_ENABLED", json!(false));
            self.server_down();
        } else if c["start"] == true && c.get("configuration").is_some() {
            let m = checked(&c["configuration"], &addresses())?;
            let token = match c.get("connectorToken").filter(|t| t.is_string() || !t.is_null()) {
                None => None,
                Some(t) => Some(t.as_str().filter(|t| secret(t) && m["mode"] == "cloudflare" && m["managed"] == true).ok_or("Invalid tunnel token")?),
            };
            self.server_down();
            self.server_up(if m["mode"] == "lan" { m["address"].as_str().unwrap_or("") } else { "" }, Some(&m), token);
        } else if c["start"] == true {
            let a = c["lanAddress"].as_str().unwrap_or("");
            if !a.is_empty() && !addresses().iter().any(|n| n == a) {
                return Err("Invalid hosted server address".into());
            }
            self.server_up(a, None, None);
        } else if let Some(o) = c.get("httpsOrigin") {
            let o = if o == "" { String::new() } else { origin(o)? };
            self.tunnel_down();
            let site = { self.hosting().site.clone() }.filter(|s| s.host.mode.is_empty()).ok_or("Server is unavailable")?;
            let failed = site.secure(&o).is_err();
            let mut s = self.hosting();
            s.shown["httpsOrigin"] = json!(if failed { "" } else { &o });
            s.shown["httpsError"] = json!(failed);
        } else if c["restart"] == true {
            let a = c["lanAddress"].as_str().filter(|a| addresses().iter().any(|n| n == a)).ok_or("Invalid hosted server address")?;
            if self.host().is_none_or(|h| !h.mode.is_empty()) {
                return Err("Server is unavailable".into());
            }
            if truthy(&self.hosting().shown["httpsOrigin"]) {
                return Err("Stop HTTPS access before changing the LAN address".into());
            }
            let old = js_text(&self.desk.setting("HOSTED_SERVER_LAN_ADDRESS")).replace("null", "");
            self.server_down();
            self.server_up(a, None, None);
            if !running() {
                self.server_up(&old, None, None);
                return Err(if running() { "LAN access could not be enabled; previous server settings restored" } else { "LAN access could not be enabled and previous server settings could not be restored" }.into());
            }
        } else {
            return Err("Invalid hosted server command".into());
        }
        Ok(self.server_status())
    }
    fn devices(&self, c: &Value) -> R<Value> {
        if c["action"].is_null() {
            return Err("Invalid hosted device request".into());
        }
        let _turn = self.hosting.turn.lock();
        let now = self.server_status();
        let host = self.host().filter(|_| now["state"] == "running").ok_or("Hosted server is unavailable")?;
        let ask = |method: &str, path: &str, body: Option<Value>| -> R<Value> {
            let mut r = host.inside(method, &format!("/v1{path}"), vec![], body.as_ref());
            if r["status"].as_u64().is_some_and(|s| (200..300).contains(&s)) { Ok(r["body"].take()) } else { Err("Hosted device request failed".into()) }
        };
        let cloud = now["mode"] == "cloudflare";
        let id = |k: &str| c[k].as_str().filter(|t| t.len() == 43 && t.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b)));
        match c["action"].as_str().unwrap_or("") {
            "invite" => {
                let end = [&now["endpoint"], &now["lanUrl"]].into_iter().find_map(Value::as_str).ok_or("Hosted sharing is unavailable")?;
                if cloud && now["publicRoute"] != "access-protected" {
                    return Err("Cloudflare Access route is unavailable".into());
                }
                let r = ask("POST", "/device-pairing/invite", if host.mode.is_empty() { None } else { Some(json!({"origin":end})) })?;
                let i = js_text(&r["inviteId"]);
                if when::parse(&js_text(&r["expiresAt"])).is_none() {
                    return Err("Invalid hosted device invitation".into());
                }
                let url = if cloud { format!("{end}/connect-device.html#iptvcraft-access={}&invite={i}", host.store.id) } else { format!("{end}/pair-device#{i}") };
                Ok(json!({"url":url,"expiresAt":r["expiresAt"]}))
            }
            "list" => {
                let q = id("inviteId").filter(|_| cloud).map_or(String::new(), |i| format!("?invite={i}"));
                let r = ask("GET", &format!("/devices{q}"), None)?;
                let each = |k: &str, f: &dyn Fn(&Value) -> Value| r[k].as_array().into_iter().flatten().map(f).collect::<Vec<_>>();
                let mut v = json!({});
                if r["inviteActive"].is_boolean() {
                    v["inviteActive"] = r["inviteActive"].clone();
                }
                v["pending"] = json!(each("pending", &|p| json!({"claimId":p["claimId"],"inviteId":p["inviteId"],"name":p["name"],"confirmationCode":p["confirmationCode"]})));
                v["devices"] = json!(each("devices", &|d| json!({"id":d["id"],"name":d["name"],"canApprove":d["canApprove"] == true})));
                Ok(v)
            }
            "approve" => {
                let i = id("claimId").ok_or("Invalid hosted device claim")?;
                ask("POST", "/device-pairing/approve", Some(json!({"claimId":i})))?;
                undefined()
            }
            what @ ("revoke" | "set-device-approval") => {
                let d = c["deviceId"].as_str().filter(|d| d.len() == 36 && d.bytes().all(|b| b == b'-' || b.is_ascii_hexdigit())).ok_or("Invalid hosted device ID")?;
                if what == "revoke" {
                    ask("DELETE", &format!("/devices/{d}"), None)?;
                } else {
                    let on = c["canApprove"].as_bool().ok_or("Invalid hosted device approval setting")?;
                    ask("PUT", &format!("/devices/{d}/approval"), Some(json!({"canApprove":on})))?;
                }
                undefined()
            }
            "browser-settings" => {
                let r = ask("GET", "/device-pairing/browser-settings", None)?;
                if r["passwordConfigured"].is_boolean() { Ok(json!({"passwordConfigured":r["passwordConfigured"]})) } else { Err("Invalid hosted pairing settings".into()) }
            }
            "set-browser-password" => {
                if !truthy(&now["httpsOrigin"]) || cloud {
                    return Err("Hosted HTTPS access is unavailable".into());
                }
                let p = &c["password"];
                if !p.is_null() && p.as_str().is_none_or(|p| p.is_empty()) {
                    return Err("Invalid hosted pairing password".into());
                }
                ask("POST", "/device-pairing/browser-settings", Some(json!({"password":p})))?;
                undefined()
            }
            _ => Err("Invalid hosted device request".into()),
        }
    }
    fn tunnel_file(&self) -> PathBuf {
        self.desk.data.join("hosted-server/cloudflare-token.enc")
    }
    fn tunnel_status(&self) -> Value {
        let mut s = self.hosting();
        if s.tunnel.as_mut().is_some_and(|c| !matches!(c.try_wait(), Ok(None))) {
            s.tunnel = None;
            s.phase = "error";
        }
        let phase = if folder().join("cloudflared.exe").exists() { s.phase } else { "unavailable" };
        json!({"state":phase,"savedToken":self.tunnel_file().exists(),"secureStorage":true})
    }
    fn tunnel_up(&self, token: Option<&str>) -> R<()> {
        let now = self.tunnel_status();
        if self.hosting().tunnel.is_some() {
            return Err("Connector is already running or stopping".into());
        }
        if now["state"] == "unavailable" {
            return Err("Bundled connector is unavailable".into());
        }
        let data = &self.desk.data;
        let key = match token {
            Some(t) if !secret(t) => return Err("Invalid tunnel token".into()),
            Some(t) => {
                crate::profile::replace(&self.tunnel_file(), &far::seal(data, t)?)?;
                t.to_string()
            }
            None => std::fs::read(self.tunnel_file()).ok().and_then(|b| far::unseal(data, &b)).ok_or("Saved tunnel token is unavailable")?,
        };
        let config = data.join("hosted-server/cloudflare-config.yml");
        crate::profile::replace(&config, b"{}\n")?;
        let mut cmd = Command::new(folder().join("cloudflared.exe"));
        cmd.args(["tunnel", "--config"]).arg(&config).args(["--no-autoupdate", "run"]);
        for (k, _) in std::env::vars_os() {
            let n = k.to_string_lossy().to_uppercase();
            if n.starts_with("TUNNEL_") || n.starts_with("CLOUDFLARED_") || n == "NO_AUTOUPDATE" {
                cmd.env_remove(&k);
            }
        }
        let c = cmd.env("TUNNEL_TOKEN", key).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(0x0800_0000).spawn();
        let mut s = self.hosting();
        s.phase = if c.is_ok() { "running" } else { "error" };
        s.tunnel = c.ok();
        if s.tunnel.is_some() { Ok(()) } else { Err("The connector did not start".into()) }
    }
    fn tunnel_down(&self) {
        let c = {
            let mut s = self.hosting();
            s.phase = "stopped";
            s.tunnel.take()
        };
        if let Some(mut c) = c {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
    fn tunnel(&self, c: &Value) -> R<Value> {
        let _turn = self.hosting.turn.lock();
        if c == "stop" {
            self.tunnel_down();
        } else if c == "forget" {
            if self.hosting().tunnel.is_some() {
                return Err("Stop the connector first".into());
            }
            let _ = std::fs::remove_file(self.tunnel_file());
        } else if c["start"] == true {
            let ready = {
                let s = self.hosting();
                s.shown["state"] == "running" && s.shown["mode"].is_null() && truthy(&s.shown["httpsOrigin"]) && !truthy(&s.shown["httpsError"])
            };
            if !ready {
                return Err("Hosted HTTPS ingress is unavailable".into());
            }
            self.tunnel_up(c["token"].as_str())?;
        } else if c != "status" {
            return Err("Invalid connector command".into());
        }
        Ok(self.tunnel_status())
    }
    pub fn server(&self, channel: &str, a: &[Value]) -> R<Value> {
        match channel {
            "hosted-server:control" => self.control(&a[0]),
            "hosted-server:devices" => self.devices(&a[0]),
            "hosted-cloudflare:control" => self.tunnel(&a[0]),
            _ => match self.host() {
                Some(h) if h.mode.is_empty() => Ok(json!(self.server_code())),
                _ => Err("Server access code is unavailable".into()),
            },
        }
    }
}
#[test]
fn settings() {
    let l = ["192.168.1.2".to_string()];
    let lan = |a: &str, w: &str| checked(&json!({"mode":"lan","address":a,"access":w}), &l);
    assert_eq!(lan("192.168.1.2", "open").unwrap()["access"], "paired");
    assert!(lan("", "paired").is_ok() && lan("", "open").is_err() && lan("192.168.1.3", "paired").is_err());
    let c = |o: &str, f: &str| checked(&json!({"mode":"https","origin":o,"address":"","certificatePath":f,"keyPath":f}), &l);
    assert_eq!(c("https://A.example/", "C:\\x.pem").unwrap()["origin"], "https://a.example");
    assert!(c("http://a", "C:\\x").is_err() && c("https://u@a", "C:\\x").is_err() && c("https://a", "x.pem").is_err());
    assert!(secret(&"a".repeat(16)) && !secret("short") && !secret(&"$".repeat(20)));
}
