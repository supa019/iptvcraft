//! The server without a window, for checks/hosted.cjs. Debug builds only.
use super::{
    app::{Door, Host, Plan, Site},
    crypt,
    http::{Req, Res},
};
use crate::{db::R, work::Client};
use serde_json::{json, Value};
use std::{
    io::{BufRead, Write},
    path::Path,
    sync::{Arc, Mutex},
};
fn say(v: Value) {
    let mut o = std::io::stdout().lock();
    let _ = writeln!(o, "{v}").and_then(|_| o.flush());
}
struct Bell(Arc<Mutex<Value>>);
impl Door for Bell {
    fn remote(&self, name: &str, r: &Req) -> Res {
        if (r.method.as_str(), name) == ("GET", "status") {
            return Res::json(200, &*self.0.lock().unwrap());
        }
        if r.method != "POST" || !["channel/up", "channel/down", "channel/select-number", "volume/up", "volume/down", "volume/toggle-mute"].contains(&name) {
            return Res::new(404);
        }
        let mut c = json!({"type":name.replace('/', "-")});
        if name.ends_with("number") {
            let Some(n) = super::store::body(r, 1024).ok().and_then(|b| b["number"].as_i64()).filter(|n| (1..=999_999).contains(n)) else { return Res::new(400) };
            c["number"] = json!(n);
        }
        say(json!({"command":c}));
        Res::json(200, &json!({"success":true}))
    }
    fn link(&self, _: &Req, _: &Client, _: &str, _: &Value) -> Option<R<Value>> {
        None
    }
}
fn open(c: &Value, web: &Path, state: Arc<Mutex<Value>>) -> Result<(Site, Value), &'static str> {
    let data = std::env::current_dir().map_err(|_| "startup")?;
    let folder = data.join("Hosted");
    let t = |k: &str| c[k].as_str().unwrap_or("").to_string();
    let port = c["port"].as_u64().and_then(|p| u16::try_from(p).ok()).ok_or("configuration")?;
    let (tls, tunnel) = (c["tls"] == true, c["tunnel"] == true);
    let code = std::env::var("IPTVCRAFT_ACCESS_TOKEN").unwrap_or_else(|_| crypt::token(24));
    let mode = if tunnel { "cloudflare" } else if tls { "https" } else { "lan" };
    let address = if t("address").is_empty() { "127.0.0.1".to_string() } else { t("address") };
    let origin = match mode {
        "lan" => String::new(),
        "https" if port != 443 => format!("https://{}:{port}", t("domain")),
        _ => format!("https://{}", t("domain")),
    };
    let file = |n: &str| if mode == "https" { folder.join(n) } else { Default::default() };
    let shown = if origin.is_empty() { format!("http://{address}:{port}") } else { origin.clone() };
    let plan = Plan { mode, address, port, origin, cert: file("certificate.pem"), key: file("key.pem"), team: t("team"), audience: t("audience"), code: code.clone(), data: folder, web: web.into(), work: data };
    let s = Site::open(&plan, Box::new(Bell(state)))?;
    let v = json!({"ready":true,"conversion":s.host.media.available(),"origin":shown,"instanceId":s.host.store.id,"code":code,"mode":mode,"addresses":crate::work::ask::addresses()});
    Ok((s, v))
}
fn ask(host: &Arc<Host>, shown: &str, d: &Value) -> Value {
    let route = d["path"].as_str().unwrap_or("");
    let body = if route == "/device-pairing/invite" { Some(json!({"origin":shown})) } else { d.get("body").cloned().filter(|b| !b.is_null()) };
    let h = d["headers"].as_object().into_iter().flatten().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect();
    host.inside(d["method"].as_str().unwrap_or("GET"), &format!("/v1{route}"), h, body.as_ref())
}
pub fn run(web: &Path) {
    let state = Arc::new(Mutex::new(json!({"portal":"unknown","isLiveView":false,"supportsVolume":false})));
    let mut site: Option<(Site, String)> = None;
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let d: Value = serde_json::from_str(&line).unwrap_or_default();
        let Some((s, shown)) = &site else {
            match open(&d, web, state.clone()) {
                Ok((s, v)) => {
                    site = Some((s, v["origin"].as_str().unwrap_or("").into()));
                    say(v);
                }
                Err(e) => say(json!({"error":e})),
            }
            continue;
        };
        match d["action"].as_str().unwrap_or("") {
            "stop" => break,
            "diagnostics" => say(s.host.media.toggle(d["enabled"] == true).unwrap_or_default()),
            "status" => {
                *state.lock().unwrap() = d["status"].clone();
                say(json!({"ok":true}));
            }
            "api" => say(ask(&s.host, shown, &d)),
            _ => say(json!({"error":"configuration"})),
        }
    }
}
