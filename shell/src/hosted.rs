use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        mpsc::{sync_channel, Receiver},
        Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use tauri::ipc::Channel;
type R = Result<Value, &'static str>;
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub enum Action {
    Start {
        config: Value,
    },
    Tunnel {
        command: String,
        token: Option<String>,
    },
    Diagnostics {
        enabled: bool,
    },
    Stop,
    Info,
    Status {
        status: Value,
    },
    Api {
        method: String,
        path: String,
        #[serde(default)]
        body: Option<Value>,
        #[serde(default)]
        headers: Value,
    },
}
struct Worker {
    tunnel: Option<Child>,
    child: Child,
    replies: Receiver<Value>,
    info: Value,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.stop_tunnel();
        self.child.stdin.take();
        let end = Instant::now() + Duration::from_secs(5);
        while matches!(self.child.try_wait(), Ok(None)) {
            if Instant::now() > end {
                let _ = self.child.kill();
                break;
            }
            thread::sleep(Duration::from_millis(25))
        }
        let _ = self.child.wait();
    }
}
impl Worker {
    fn request(&mut self, value: Value) -> R {
        let pipe = self.child.stdin.as_mut().ok_or("closed")?;
        writeln!(pipe, "{}", value).map_err(|_| "host pipe")?;
        self.replies
            .recv_timeout(Duration::from_secs(20))
            .map_err(|_| "host unavailable")
    }
    fn start(root: &Path, config: Value, events: Channel<Value>) -> Result<Self, &'static str> {
        let runtime = std::env::current_exe()
            .map_err(|_| "exe")?
            .with_file_name("Runtime")
            .join("Hosted");
        crate::integrity::verify("Hosted")?;
        crate::integrity::optional("FFmpeg")?;
        let mut cmd = Command::new(runtime.join("node.exe"));
        cmd.arg("--no-warnings")
            .arg(runtime.join("host.cjs"))
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(0x08000000)
            .env_clear();
        for k in [
            "SystemRoot",
            "WINDIR",
            "TEMP",
            "TMP",
            "APPDATA",
            "LOCALAPPDATA",
            "IPTVCRAFT_FFMPEG_DIR",
            "IPTVCRAFT_MAX_PROVIDER_RESPONSE_MB",
            "IPTVCRAFT_ACCESS_TOKEN",
        ] {
            if let Some(v) = std::env::var_os(k) {
                cmd.env(k, v);
            }
        }
        let mut child = cmd.spawn().map_err(|_| "Missing Runtime/Hosted")?;
        let output = child.stdout.take().unwrap();
        let (tx, replies) = sync_channel(1);
        thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                let Ok(v) = serde_json::from_str::<Value>(&line) else {
                    break;
                };
                if let Some(command) = v.get("command") {
                    let _ = events.send(command.clone());
                } else if tx.send(v).is_err() {
                    break;
                }
            }
        });
        let mut worker = Self {
            tunnel: None,
            child,
            replies,
            info: Value::Null,
        };
        let info = worker.request(config)?;
        if info["ready"] != true {
            return Err(match info["error"].as_str() {
                Some("port") => "Port already in use",
                Some("tls") => "Invalid TLS certificate or key",
                _ => "Hosted startup failed",
            });
        }
        worker.info = info;
        Ok(worker)
    }
}
#[derive(Default)]
pub struct Server(Mutex<Option<Worker>>);
impl Server {
    pub fn stop(&self) {
        if let Ok(mut guard) = self.0.lock() {
            guard.take();
        }
    }
    pub fn run(&self, data: &Path, action: Action, events: Option<Channel<Value>>) -> R {
        let mut guard = self.0.lock().map_err(|_| "host lock")?;
        if guard
            .as_mut()
            .is_some_and(|w| !matches!(w.child.try_wait(), Ok(None)))
        {
            guard.take();
        }
        let request = match action {
            Action::Diagnostics { enabled } => json!({"action":"diagnostics","enabled":enabled}),
            Action::Tunnel { command, token } => {
                return guard
                    .as_mut()
                    .ok_or("stopped")?
                    .tunnel(data, &command, token)
            }
            Action::Start { config } => {
                if guard.is_some() {
                    return Err("Already running");
                }
                let worker = Worker::start(data, config, events.ok_or("channel")?)?;
                let result = worker.info.clone();
                *guard = Some(worker);
                return Ok(result);
            }
            Action::Stop => {
                guard.take();
                return Ok(Value::Null);
            }
            Action::Info => {
                return Ok(guard
                    .as_ref()
                    .map(|w| w.info.clone())
                    .unwrap_or(Value::Null))
            }
            Action::Status { status } => json!({"action":"status","status":status}),
            Action::Api {
                path,
                body,
                method,
                headers,
            } => {
                if !matches!(method.as_str(), "GET" | "POST" | "DELETE" | "PATCH" | "PUT") {
                    return Err("method");
                }
                let mut h = json!({"x-iptvcraft-instance-id":guard.as_ref().ok_or("stopped")?.info["instanceId"]});
                for key in ["if-match", "if-none-match", "x-iptvcraft-instance-id"] {
                    if let Some(v) = headers[key].as_str() {
                        h[key] = json!(v);
                    }
                }
                let mut value = json!({"action":"api","path":path,"method":method,"headers":h});
                if let Some(body) = body {
                    value["body"] = body;
                }
                value
            }
        };
        let result = guard.as_mut().ok_or("stopped")?.request(request);
        if result.is_err() {
            guard.take();
        }
        result
    }
}

pub fn protect(bytes: &mut [u8], save: bool) -> Result<Vec<u8>, &'static str> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_mut_ptr(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let ok = if save {
            CryptProtectData(
                &input,
                null(),
                null(),
                null_mut(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null_mut(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 || output.pbData.is_null() {
            return Err("Windows credential storage unavailable");
        }
        let data = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(data)
    }
}
impl Worker {
    fn stop_tunnel(&mut self) {
        if let Some(mut child) = self.tunnel.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
    fn tunnel(&mut self, root: &Path, command: &str, token: Option<String>) -> R {
        let folder = root.join("Hosted");
        let saved = folder.join("connector.dpapi");
        let exe = std::env::current_exe()
            .map_err(|_| "exe")?
            .with_file_name("Runtime")
            .join("Hosted/cloudflared.exe");
        if self
            .tunnel
            .as_mut()
            .is_some_and(|c| !matches!(c.try_wait(), Ok(None)))
        {
            self.stop_tunnel();
        }
        match command {
            "start" => {
                if self.info["mode"] != "cloudflare" || !exe.is_file() {
                    return Err("Cloudflare connector unavailable");
                }
                if self.tunnel.is_some() {
                    return Err("Already running");
                }
                let provided = token.is_some();
                let mut secret = if let Some(v) = token {
                    v
                } else {
                    String::from_utf8(protect(
                        &mut std::fs::read(&saved).map_err(|_| "No saved token")?,
                        false,
                    )?)
                    .map_err(|_| "Invalid credential")?
                };
                if !(16..=8192).contains(&secret.len())
                    || !secret
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_+/=-".contains(&b))
                {
                    return Err("Invalid token");
                }
                if provided {
                    let encrypted = protect(&mut secret.as_bytes().to_vec(), true)?;
                    std::fs::write(&saved, encrypted).map_err(|_| "Token storage")?;
                }
                let config = folder.join("connector.yml");
                std::fs::write(&config, "{}\n").map_err(|_| "Configuration")?;
                self.tunnel = Some(
                    Command::new(&exe)
                        .current_dir(&folder)
                        .args(["tunnel", "--config"])
                        .arg(config)
                        .args(["--no-autoupdate", "run"])
                        .env_clear()
                        .env(
                            "SystemRoot",
                            std::env::var_os("SystemRoot").ok_or("Windows")?,
                        )
                        .env("TUNNEL_TOKEN", &secret)
                        .creation_flags(0x08000000)
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn()
                        .map_err(|_| "Connector failed")?,
                );
                secret.clear();
            }
            "stop" => self.stop_tunnel(),
            "forget" => {
                if saved.is_file() {
                    std::fs::remove_file(&saved).map_err(|_| "Token removal")?;
                }
            }
            "status" => {}
            _ => return Err("Connector command"),
        }
        Ok(
            json!({"state":if self.tunnel.is_some(){"running"}else if exe.is_file(){"stopped"}else{"unavailable"},"saved":saved.is_file()}),
        )
    }
}
#[test]
fn fixture_credential() {
    let mut secret = b"fixture-only-credential".to_vec();
    let mut encrypted = protect(&mut secret, true).unwrap();
    assert_ne!(encrypted, secret);
    assert_eq!(protect(&mut encrypted, false).unwrap(), secret);
}
