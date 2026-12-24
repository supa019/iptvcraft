// Client for another IPTVCraft server. The renderer never receives the stored token.
use crate::{hosted::protect, provider};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{atomic::AtomicBool, Mutex},
};
type Result<T> = std::result::Result<T, &'static str>;
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub enum Action {
    Status,
    Open {
        url: String,
        token: Option<String>,
    },
    Resume,
    Disconnect,
    Forget,
    Api {
        method: String,
        path: String,
        #[serde(default)]
        body: Option<Value>,
        #[serde(default)]
        headers: HashMap<String, String>,
    },
}
#[derive(Serialize, Deserialize, Clone)]
struct Session {
    url: String,
    instance: String,
    token: String,
    #[serde(skip)]
    verified: bool,
}
#[derive(Default)]
pub struct Remote(Mutex<Option<Session>>);
fn file(root: &Path) -> PathBuf {
    root.join("remote-server.dpapi")
}
fn load(root: &Path) -> Option<Session> {
    let mut bytes = std::fs::read(file(root)).ok()?;
    serde_json::from_slice(&protect(&mut bytes, false).ok()?).ok()
}
fn origin(raw: &str) -> Result<String> {
    let url = tauri::Url::parse(raw.trim()).map_err(|_| "address")?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !matches!(url.path().trim_end_matches('/'), "" | "/api")
    {
        return Err("address");
    }
    Ok(url.origin().ascii_serialization())
}
impl Session {
    fn send(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        mut headers: HashMap<String, String>,
        secret: bool,
    ) -> Result<Value> {
        if !self.instance.is_empty() {
            headers.insert("X-IPTVnator-Instance-Id".into(), self.instance.clone());
        }
        if secret && !self.token.is_empty() {
            headers.insert("Authorization".into(), format!("Bearer {}", self.token));
        }
        if body.is_some() {
            headers.insert("Content-Type".into(), "application/json".into());
        }
        let text = body.map(Value::to_string).unwrap_or_default();
        let mut meta = provider::Meta::default();
        let reply = provider::request(
            &format!("{}/api/v1{path}", self.url),
            &headers,
            &AtomicBool::new(false),
            None,
            false,
            Some((method, text.as_bytes())),
            &mut meta,
        )?;
        let body = if reply.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&reply).unwrap_or(Value::Null)
        };
        Ok(json!({"status":meta.status,"etag":meta.etag,"body":body}))
    }
    // Prove the server identity before sending any credential.
    fn probe(&mut self) -> Result<()> {
        let reply = self.send("GET", "/instance", None, HashMap::new(), false)?;
        let info = &reply["body"];
        let id = info["instanceId"].as_str().unwrap_or("");
        if !self.instance.is_empty()
            && (reply["status"] == 409 || !id.is_empty() && id != self.instance)
        {
            return Err("Server identity changed");
        }
        if reply["status"] != 200
            || info["service"] != "iptvnator"
            || info["apiVersion"] != 1
            || info["storage"] != "server"
            || id.is_empty()
        {
            return Err("Incompatible server");
        }
        self.instance = id.into();
        self.verified = true;
        Ok(())
    }
    fn info(&self, authorized: bool) -> Value {
        json!({"url":self.url,"authorized":authorized})
    }
}
impl Remote {
    pub fn run(&self, root: &Path, action: Action) -> Result<Value> {
        let mut slot = self.0.lock().map_err(|_| "busy")?;
        match action {
            Action::Status => Ok(json!({
                "active":slot.as_ref().map(|s|s.url.clone()),
                "saved":load(root).map(|s|s.url)
            })),
            Action::Disconnect => {
                *slot = None;
                Ok(Value::Null)
            }
            Action::Forget => {
                *slot = None;
                if file(root).exists() {
                    std::fs::remove_file(file(root)).map_err(|_| "storage")?;
                }
                Ok(Value::Null)
            }
            Action::Resume => {
                let mut s = load(root).ok_or("No saved server")?;
                s.probe()?;
                let ok = s.send("GET", "/sources", None, HashMap::new(), true)?["status"] == 200;
                let info = s.info(ok);
                *slot = Some(s);
                Ok(info)
            }
            Action::Open { url, token } => {
                let url = origin(&url)?;
                let mut s = Session {
                    instance: slot
                        .as_ref()
                        .filter(|s| s.url == url)
                        .map(|s| s.instance.clone())
                        .unwrap_or_default(),
                    url,
                    token: token.unwrap_or_default(),
                    verified: false,
                };
                if s.token.len() > 8192 || s.token.chars().any(|c| !c.is_ascii_graphic()) {
                    return Err("token");
                }
                s.probe()?;
                let ok = !s.token.is_empty()
                    && s.send("GET", "/sources", None, HashMap::new(), true)?["status"] == 200;
                if ok {
                    let mut plain = serde_json::to_vec(&s).map_err(|_| "storage")?;
                    crate::profile::replace(&file(root), &protect(&mut plain, true)?)
                        .map_err(|_| "storage")?;
                } else {
                    s.token.clear();
                }
                let info = s.info(ok);
                *slot = Some(s);
                Ok(info)
            }
            Action::Api {
                method,
                path,
                body,
                headers,
            } => {
                let s = slot.as_mut().ok_or("Not connected")?;
                if !matches!(method.as_str(), "GET" | "POST" | "DELETE" | "PATCH" | "PUT")
                    || !path.starts_with('/')
                    || path.contains("..")
                    || headers
                        .keys()
                        .any(|k| !matches!(k.as_str(), "if-match" | "if-none-match"))
                {
                    return Err("invalid");
                }
                let headers = headers
                    .into_iter()
                    .map(|(k, v)| {
                        (
                            if k == "if-match" {
                                "If-Match"
                            } else {
                                "If-None-Match"
                            }
                            .into(),
                            v,
                        )
                    })
                    .collect();
                if !s.verified {
                    s.probe()?;
                }
                let result = s.send(&method, &path, body.as_ref(), headers, true);
                s.verified = result
                    .as_ref()
                    .is_ok_and(|r| !matches!(r["status"].as_u64(), Some(401 | 409 | 500..)));
                result
            }
        }
    }
}
#[test]
fn addresses() {
    assert_eq!(
        origin("http://10.0.0.2:4334/api/").unwrap(),
        "http://10.0.0.2:4334"
    );
    for bad in [
        "file:///x",
        "http://a:b@host/",
        "http://host/?x=1",
        "http://host/other",
    ] {
        assert!(origin(bad).is_err());
    }
}
