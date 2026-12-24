#[path = "files.rs"]
pub mod files;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    ffi::c_void,
    io::Read,
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::Networking::WinHttp::*;
type Result<T> = std::result::Result<T, &'static str>;
const LIMIT: usize = 32 * 1024 * 1024;
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Action {
    Probe {
        url: String,
        headers: HashMap<String, String>,
    },
    File {
        key: String,
        operation: String,
    },
    Transfer {
        id: u32,
        key: String,
        url: String,
        headers: HashMap<String, String>,
        recording: bool,
    },
    Fetch {
        id: u32,
        url: String,
        headers: HashMap<String, String>,
    },
    Cancel {
        id: u32,
    },
    Folder {
        change: Option<bool>,
    },
}
#[derive(Default)]
pub struct Jobs(
    Mutex<HashMap<u32, Arc<AtomicBool>>>,
    Mutex<std::collections::HashSet<String>>,
);
impl Jobs {
    pub fn run(&self, root: &std::path::Path, action: Action) -> Result<Value> {
        match action {
            Action::Folder { change } => files::choose(root, change),
            Action::Probe { url, headers } => {
                fetch(&url, headers, &AtomicBool::new(false), None, true).map(|_| json!(true))
            }
            Action::File { key, operation } => {
                let files = self.1.lock().map_err(|_| "busy")?;
                if operation != "stat" && files.contains(&key) {
                    return Err("busy");
                }
                files::file(root, &key, &operation)
            }
            Action::Transfer {
                id,
                key,
                url,
                headers,
                recording,
            } => {
                let flag = Arc::new(AtomicBool::new(false));
                {
                    let mut jobs = self.0.lock().map_err(|_| "busy")?;
                    if jobs.len() >= 8
                        || jobs.contains_key(&id)
                        || !self.1.lock().map_err(|_| "busy")?.insert(key.clone())
                    {
                        return Err("busy");
                    }
                    jobs.insert(id, flag.clone());
                }
                let result = (|| {
                    let mut transfer = files::Transfer::new(root, &key, recording)?;
                    let response = fetch(&url, headers, &flag, Some(&mut transfer), false);
                    let stopped = flag.load(Ordering::Acquire);
                    if !recording || !stopped {
                        response?;
                    }
                    transfer.finish(stopped && recording)
                })();
                self.0.lock().map_err(|_| "busy")?.remove(&id);
                self.1.lock().map_err(|_| "busy")?.remove(&key);
                result
            }
            Action::Cancel { id } => {
                let jobs = self.0.lock().map_err(|_| "busy")?;
                if let Some(flag) = jobs.get(&id) {
                    flag.store(true, Ordering::Release);
                    return Ok(json!(true));
                }
                Ok(json!(false))
            }
            Action::Fetch { id, url, headers } => {
                let flag = Arc::new(AtomicBool::new(false));
                {
                    let mut jobs = self.0.lock().map_err(|_| "busy")?;
                    if jobs.len() >= 8 || jobs.contains_key(&id) {
                        return Err("busy");
                    }
                    jobs.insert(id, flag.clone());
                }
                let result = fetch(&url, headers, &flag, None, false);
                self.0.lock().map_err(|_| "busy")?.remove(&id);
                if flag.load(Ordering::Acquire) {
                    return Err("cancelled");
                }
                result.map(Value::String)
            }
        }
    }
}
struct Handle(*mut c_void);
impl Handle {
    fn new(raw: *mut c_void) -> Result<Self> {
        if raw.is_null() {
            return Err("offline");
        }
        Ok(Self(raw))
    }
    fn option(&self, key: u32, value: u32) -> Result<()> {
        check(unsafe { WinHttpSetOption(self.0, key, (&value as *const u32).cast(), 4) })
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn check(code: i32) -> Result<()> {
    if code == 0 {
        Err("offline")
    } else {
        Ok(())
    }
}
#[derive(Default)]
pub struct Meta {
    pub status: u32,
    pub etag: String,
    location: String,
}
fn header(request: &Handle, key: u32) -> Option<String> {
    let mut buf = vec![0u16; 8192];
    let mut len = 16384;
    let ok = unsafe {
        WinHttpQueryHeaders(
            request.0,
            key,
            null(),
            buf.as_mut_ptr().cast(),
            &mut len,
            null_mut(),
        )
    };
    if ok == 0 {
        return None;
    }
    String::from_utf16(&buf[..len as usize / 2]).ok()
}
// A public address must not steer requests into the local network.
fn private(url: &tauri::Url) -> bool {
    let host = url.host_str().unwrap_or("").trim_matches(['[', ']']);
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => {
            ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified()
        }
        Ok(std::net::IpAddr::V6(ip)) => {
            ip.is_loopback()
                || ip.is_unspecified()
                || ip.to_ipv4_mapped().is_some()
                || (ip.segments()[0] & 0xfe00) == 0xfc00
                || (ip.segments()[0] & 0xffc0) == 0xfe80
        }
        _ => {
            let name = host.trim_end_matches('.');
            name == "localhost" || name.ends_with(".localhost")
        }
    }
}
fn follow(
    from: &tauri::Url,
    location: &str,
    headers: &mut HashMap<String, String>,
) -> Result<tauri::Url> {
    let next = from.join(location).map_err(|_| "http")?;
    if private(&next) && !private(from) {
        return Err("http");
    }
    if next.host_str() != from.host_str() || (from.scheme() == "https" && next.scheme() != "https")
    {
        headers.remove("Authorization");
        headers.remove("Cookie");
    }
    Ok(next)
}
#[test]
fn redirects() {
    let base = "https://tv.example/a/b".parse().unwrap();
    let mut h = HashMap::from([
        ("Cookie".into(), "x".into()),
        ("Referer".into(), "y".into()),
    ]);
    assert_eq!(follow(&base, "../c", &mut h).unwrap().path(), "/c");
    assert!(h.contains_key("Cookie"));
    for target in [
        "http://127.0.0.1/",
        "http://192.168.1.2/",
        "http://localhost./",
        "http://[::1]/",
        "http://[::ffff:10.0.0.1]/",
    ] {
        assert!(follow(&base, target, &mut h).is_err());
    }
    follow(&base, "https://cdn.example/", &mut h).unwrap();
    assert!(!h.contains_key("Cookie") && h.contains_key("Referer"));
}
fn fetch(
    raw: &str,
    mut headers: HashMap<String, String>,
    cancel: &AtomicBool,
    mut transfer: Option<&mut files::Transfer>,
    probe: bool,
) -> Result<String> {
    let mut url = raw.to_owned();
    for _ in 0..6 {
        let mut meta = Meta::default();
        match request(
            &url,
            &headers,
            cancel,
            transfer.as_deref_mut(),
            probe,
            None,
            &mut meta,
        ) {
            Err("redirect") => {
                let from = tauri::Url::parse(&url).map_err(|_| "invalid")?;
                url = follow(&from, &meta.location, &mut headers)?.into();
            }
            result => return result,
        }
    }
    Err("http")
}
pub fn request(
    raw: &str,
    headers: &HashMap<String, String>,
    cancel: &AtomicBool,
    mut transfer: Option<&mut files::Transfer>,
    probe: bool,
    exchange: Option<(&str, &[u8])>,
    meta: &mut Meta,
) -> Result<String> {
    if raw.len() > 8192 || raw.chars().any(char::is_control) {
        return Err("invalid");
    }
    let url = tauri::Url::parse(raw).map_err(|_| "invalid")?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("invalid");
    }
    let host = wide(url.host_str().ok_or("invalid")?);
    let port = url.port_or_known_default().ok_or("invalid")?;
    let mut path = url.path().to_owned();
    if let Some(q) = url.query() {
        path.push('?');
        path.push_str(q)
    }
    let path = wide(&path);
    let mut extra = String::new();
    for (key, value) in headers {
        if !matches!(
            key.as_str(),
            "User-Agent" | "Referer" | "Origin" | "Authorization" | "Cookie" | "X-User-Agent"
        ) && !(exchange.is_some()
            && matches!(
                key.as_str(),
                "If-Match" | "If-None-Match" | "X-IPTVnator-Instance-Id" | "Content-Type"
            ))
            || value.len() > 8300
            || value.chars().any(char::is_control)
        {
            return Err("invalid");
        }
        extra.push_str(&format!("{key}: {value}\r\n"));
    }
    if let Some(t) = &transfer {
        extra.push_str(&t.headers());
    }
    let extra = wide(&extra);
    let start = Instant::now();
    let mut bytes = vec![];
    // Synchronous WinHTTP handles stay on the blocking worker. Buffers live until each call returns.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            wide("IPTVCraft").as_ptr(),
            WINHTTP_ACCESS_TYPE_NO_PROXY,
            null(),
            null(),
            0,
        ))?;
        check(WinHttpSetTimeouts(session.0, 4000, 5000, 5000, 10000))?;
        let connection = Handle::new(WinHttpConnect(session.0, host.as_ptr(), port, 0))?;
        let flags = WINHTTP_FLAG_ESCAPE_DISABLE
            | if url.scheme() == "https" {
                WINHTTP_FLAG_SECURE
            } else {
                0
            };
        let req = Handle::new(WinHttpOpenRequest(
            connection.0,
            wide(exchange.map_or("GET", |x| x.0)).as_ptr(),
            path.as_ptr(),
            null(),
            null(),
            null(),
            flags,
        ))?;
        req.option(
            WINHTTP_OPTION_DISABLE_FEATURE,
            WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_COOKIES,
        )?;
        if transfer.is_none() {
            req.option(
                WINHTTP_OPTION_DECOMPRESSION,
                WINHTTP_DECOMPRESSION_FLAG_GZIP | WINHTTP_DECOMPRESSION_FLAG_DEFLATE,
            )?;
        }
        check(WinHttpSendRequest(
            req.0,
            extra.as_ptr(),
            (extra.len() - 1) as u32,
            exchange.map_or(null(), |x| x.1.as_ptr().cast()),
            exchange.map_or(0, |x| x.1.len() as u32),
            exchange.map_or(0, |x| x.1.len() as u32),
            0,
        ))?;
        check(WinHttpReceiveResponse(req.0, null_mut()))?;
        let mut status = 0u32;
        let mut size = 4;
        check(WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status as *mut u32).cast(),
            &mut size,
            null_mut(),
        ))?;
        meta.status = status;
        if matches!(status, 301 | 302 | 303 | 307 | 308) && exchange.is_none() {
            meta.location = header(&req, WINHTTP_QUERY_LOCATION).ok_or("http")?;
            return Err("redirect");
        }
        if exchange.is_some() {
            meta.etag = header(&req, WINHTTP_QUERY_ETAG).unwrap_or_default();
        } else if !(200..300).contains(&status) {
            return Err("http");
        }
        if probe {
            return Ok(String::new());
        }
        if let Some(t) = transfer.as_mut() {
            t.start(&req, status)?;
        }
        let mut buf = vec![0u8; 32768];
        loop {
            if cancel.load(Ordering::Acquire) {
                return Err("cancelled");
            }
            if transfer.is_none() && start.elapsed() > Duration::from_secs(90) {
                return Err("timeout");
            }
            let mut n = 0;
            check(WinHttpReadData(
                req.0,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                &mut n,
            ))?;
            if n == 0 {
                break;
            }
            if let Some(t) = transfer.as_mut() {
                t.write(&buf[..n as usize])?;
                continue;
            }
            bytes.extend_from_slice(&buf[..n as usize]);
            if bytes.len() > LIMIT {
                return Err("limit");
            }
        }
    }
    if bytes.starts_with(&[31, 139]) {
        let mut decoded = vec![];
        flate2::read::MultiGzDecoder::new(bytes.as_slice())
            .take((LIMIT + 1) as u64)
            .read_to_end(&mut decoded)
            .map_err(|_| "gzip")?;
        if decoded.len() > LIMIT {
            return Err("limit");
        }
        bytes = decoded;
    }
    String::from_utf8(bytes).map_err(|_| "encoding")
}
