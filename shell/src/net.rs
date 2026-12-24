//! HTTP for the desktop requests, on the network code of Windows.
//! Redirects, limits and error names follow the original request code.
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering::SeqCst},
        OnceLock,
    },
    time::{Duration, Instant},
};
use tauri::Url;
use windows_sys::Win32::{Foundation::GetLastError, Networking::WinHttp::*};

#[derive(Debug)]
pub struct Failure {
    pub code: &'static str,
    pub message: String,
    /// The host took the connection.
    pub connected: bool,
    /// The failing address is not the one that was asked for.
    pub moved: bool,
}
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for Failure {}
fn fail(code: &'static str, message: impl Into<String>) -> Failure {
    Failure { code, message: message.into(), connected: false, moved: false }
}
/// Refused before any connection.
pub const UNSAFE: &str = "UNSAFE";
/// The answer ended before its announced size.
pub const CUT: &str = "ERR_BAD_RESPONSE";
pub const CANCELLED: &str = "ERR_CANCELED";
pub fn cancelled() -> Failure {
    fail(CANCELLED, "canceled")
}
pub struct Ask<'a> {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub method: &'a str,
    pub body: &'a [u8],
    pub timeout: u64,
    pub limit: usize,
    /// Addresses in the local network are allowed.
    pub local: bool,
    /// Followed by a redirect to another place, too.
    pub local_redirect: bool,
    /// The time counts for each step instead of the whole answer.
    pub steps: bool,
    /// The answer as it was sent, still packed.
    pub raw: bool,
    /// Hosts whose certificate may be invalid.
    pub trust: Vec<String>,
}
impl Default for Ask<'_> {
    fn default() -> Self {
        Ask { url: String::new(), headers: vec![], method: "GET", body: b"", timeout: 30_000, limit: 1 << 30, local: true, local_redirect: true, steps: false, raw: false, trust: vec![] }
    }
}
pub struct Answer {
    pub status: u32,
    pub text: String,
    pub body: Vec<u8>,
    pub url: Url,
    pub headers: Vec<(String, String)>,
}
fn header<'a>(list: &'a [(String, String)], name: &str) -> Option<&'a str> {
    list.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
}
impl Answer {
    pub fn header(&self, name: &str) -> Option<&str> {
        header(&self.headers, name)
    }
}
/// An answer whose body is still on its way.
pub struct Stream {
    req: Handle,
    _conn: Handle,
    flaw: Box<AtomicU32>,
    pub status: u32,
    pub text: String,
    pub url: Url,
    pub headers: Vec<(String, String)>,
    left: Option<usize>,
    timeout: u64,
}
impl Stream {
    pub fn header(&self, name: &str) -> Option<&str> {
        header(&self.headers, name)
    }
    pub fn next(&mut self, to: &mut [u8]) -> Result<usize, Failure> {
        let mut n = 0;
        if unsafe { WinHttpReadData(self.req.0, to.as_mut_ptr().cast(), to.len() as u32, &mut n) } == 0 {
            return Err(broken(&self.url, &self.flaw, self.timeout, true));
        }
        if let Some(left) = &mut self.left {
            *left = left.saturating_sub(n as usize);
            if n == 0 && *left > 0 {
                return Err(Failure { connected: true, ..fail(CUT, "stream has been aborted") });
            }
        }
        Ok(n as usize)
    }
}
impl std::io::Read for Stream {
    fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
        self.next(to).map_err(std::io::Error::other)
    }
}
fn late(ms: u64) -> Failure {
    fail("ECONNABORTED", format!("timeout of {ms}ms exceeded"))
}
fn broken(url: &Url, flaw: &AtomicU32, timeout: u64, connected: bool) -> Failure {
    let n = unsafe { GetLastError() };
    let host = url.host_str().unwrap_or("");
    let port = url.port_or_known_default().unwrap_or(80);
    let mut e = match n {
        ERROR_WINHTTP_NAME_NOT_RESOLVED => fail("ENOTFOUND", format!("getaddrinfo ENOTFOUND {host}")),
        ERROR_WINHTTP_CANNOT_CONNECT => fail("ECONNREFUSED", format!("connect ECONNREFUSED {host}:{port}")),
        ERROR_WINHTTP_TIMEOUT => late(timeout),
        ERROR_WINHTTP_CONNECTION_ERROR | ERROR_WINHTTP_INVALID_SERVER_RESPONSE => fail("ECONNRESET", "socket hang up"),
        // An address without encryption answers a handshake like this. A certificate has its own flags.
        ERROR_WINHTTP_SECURE_CHANNEL_ERROR | ERROR_WINHTTP_SECURE_FAILURE if matches!(flaw.load(SeqCst), 0 | 0x8000_0000) => fail("ERR_SSL_WRONG_VERSION_NUMBER", "wrong version number"),
        ERROR_WINHTTP_SECURE_FAILURE => fail("ERR_TLS_CERT", "The certificate of this address is not valid"),
        n => fail("ENETWORK", format!("Network error {n}")),
    };
    e.connected = connected || n != ERROR_WINHTTP_NAME_NOT_RESOLVED && n != ERROR_WINHTTP_CANNOT_CONNECT && n != ERROR_WINHTTP_TIMEOUT;
    e
}
// A handle of WinHTTP belongs to no thread.
unsafe impl Send for Handle {}
struct Handle(*mut c_void);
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
/// One session for the whole run, so connections are used again.
fn session() -> *mut c_void {
    static ONE: OnceLock<usize> = OnceLock::new();
    *ONE.get_or_init(|| unsafe {
        let s = WinHttpOpen(wide("IPTVCraft").as_ptr(), WINHTTP_ACCESS_TYPE_NO_PROXY, null(), null(), 0);
        let on = 1u32;
        WinHttpSetOption(s, WINHTTP_OPTION_IPV6_FAST_FALLBACK, (&on as *const u32).cast(), 4);
        s as usize
    }) as *mut c_void
}
/// A proxy from the environment is a matter of the original code.
pub fn proxied() -> bool {
    static ONE: OnceLock<bool> = OnceLock::new();
    *ONE.get_or_init(|| ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"].iter().any(|k| std::env::var_os(k).is_some_and(|v| !v.is_empty())))
}
fn inner(ip: std::net::IpAddr) -> bool {
    use std::net::{IpAddr, Ipv4Addr};
    fn four(ip: Ipv4Addr) -> bool {
        let [a, b, c, _] = ip.octets();
        matches!(a, 0 | 10 | 127 | 224..)
            || a == 100 && (64..128).contains(&b)
            || a == 169 && b == 254
            || a == 172 && (16..32).contains(&b)
            || a == 192 && (b == 168 || b == 0)
            || a == 198 && (matches!(b, 18 | 19) || b == 51 && c == 100)
            || a == 203 && b == 0 && c == 113
    }
    match ip {
        IpAddr::V4(ip) => four(ip),
        IpAddr::V6(ip) => {
            let s = ip.segments()[0];
            ip.is_loopback() || ip.is_unspecified() || s & 0xfe00 == 0xfc00 || s & 0xffc0 == 0xfe80 || ip.to_ipv4_mapped().is_some_and(four)
        }
    }
}
pub fn private(url: &Url) -> bool {
    let host = url.host_str().unwrap_or("").trim_matches(['[', ']']);
    if let Ok(ip) = host.parse() {
        return inner(ip);
    }
    if host == "localhost" || host.ends_with(".localhost") {
        return true;
    }
    use std::net::ToSocketAddrs;
    (host, 80).to_socket_addrs().map_or(true, |mut l| l.any(|a| inner(a.ip())))
}
fn resolves(url: &Url) -> bool {
    use std::net::ToSocketAddrs;
    let host = url.host_str().unwrap_or("").trim_matches(['[', ']']);
    host.parse::<std::net::IpAddr>().is_ok() || (host, 80).to_socket_addrs().is_ok_and(|mut l| l.next().is_some())
}
pub fn checked(raw: &str, local: bool) -> Result<Url, Failure> {
    let url = Url::parse(raw).map_err(|_| fail(UNSAFE, "Invalid URL"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(fail(UNSAFE, "Only http and https URLs are supported"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(fail(UNSAFE, "URL credentials are not supported"));
    }
    if !local && !resolves(&url) {
        return Err(fail(UNSAFE, "URL host could not be resolved"));
    }
    if !local && private(&url) {
        return Err(fail(UNSAFE, "URL points to a private or local network address"));
    }
    Ok(url)
}
/// A web address that may be asked at all.
pub fn allowed(raw: &str) -> Result<Url, Failure> {
    checked(raw, true)
}
/// Asks and reads the whole answer.
pub fn ask(a: &Ask, stop: &AtomicBool) -> Result<Answer, Failure> {
    let end = Instant::now() + Duration::from_millis(a.timeout);
    let mut s = begin(a)?;
    let mut body = vec![];
    while a.method != "HEAD" {
        if stop.load(SeqCst) {
            return Err(cancelled());
        }
        if Instant::now() > end {
            return Err(Failure { connected: true, ..late(a.timeout) });
        }
        let at = body.len();
        body.resize(at + 65536, 0);
        let n = s.next(&mut body[at..]).map_err(|mut e| {
            e.moved = Url::parse(&a.url).map_or(true, |u| u.origin() != s.url.origin() || u.path() != s.url.path());
            e
        })?;
        body.truncate(at + n);
        if n == 0 {
            break;
        }
        if body.len() > a.limit {
            return Err(fail("ERR_BAD_RESPONSE", format!("maxContentLength size of {} exceeded", a.limit)));
        }
    }
    Ok(Answer { status: s.status, text: s.text, body, url: s.url, headers: s.headers })
}
/// Asks and follows up to five redirects.
pub fn begin(a: &Ask) -> Result<Stream, Failure> {
    let first = checked(&a.url, a.local)?;
    let (mut url, mut headers) = (first.clone(), a.headers.clone());
    let (mut method, mut body) = (a.method.to_string(), a.body);
    let mut own = a.local;
    let end = Instant::now() + Duration::from_millis(a.timeout);
    for hop in 0.. {
        let began = Instant::now();
        let mut r = one(&url, &headers, &method, body, end, a, own);
        // A server may close an idle connection in the moment that it is used again.
        if method != "POST" && r.as_ref().is_err_and(|e| e.code == "ECONNRESET") && began.elapsed() < Duration::from_secs(1) {
            r = one(&url, &headers, &method, body, end, a, own);
        }
        let r = r.map_err(|mut e| {
            e.moved = url.origin() != first.origin() || url.path() != first.path();
            e
        })?;
        if !matches!(r.status, 301 | 302 | 303 | 307 | 308) {
            return Ok(r);
        }
        let to = r.header("location").ok_or_else(|| fail(UNSAFE, "Redirect response did not include a location"))?;
        if hop >= 5 {
            return Err(fail(UNSAFE, "Too many redirects"));
        }
        let next = url.join(to).map_err(|_| fail(UNSAFE, "Invalid URL"))?;
        if r.status == 303 && method != "HEAD" || matches!(r.status, 301 | 302) && method == "POST" {
            method = "GET".into();
            body = b"";
        }
        if next.host_str() != url.host_str() || url.scheme() == "https" && next.scheme() == "http" {
            if !body.is_empty() {
                return Err(fail(UNSAFE, "Redirects that change the host or downgrade to HTTP cannot replay request bodies"));
            }
            headers.retain(|(k, _)| !["authorization", "cookie", "proxy-authorization"].contains(&k.to_ascii_lowercase().as_str()));
        }
        own = a.local && (a.local_redirect || next.origin() == first.origin());
        url = checked(next.as_str(), own)?;
    }
    unreachable!()
}
/// Notes what is wrong with a certificate. The number lives until the request handle closes.
unsafe extern "system" fn flawed(_: *mut c_void, note: usize, _: u32, info: *mut c_void, _: u32) {
    if note != 0 && !info.is_null() {
        (*(note as *const AtomicU32)).store(*(info as *const u32), SeqCst);
    }
}
fn one(url: &Url, headers: &[(String, String)], method: &str, body: &[u8], end: Instant, a: &Ask, local: bool) -> Result<Stream, Failure> {
    let host = url.host_str().unwrap_or("");
    let port = url.port_or_known_default().unwrap_or(80);
    let left = if a.steps { a.timeout as i32 } else { end.saturating_duration_since(Instant::now()).as_millis() as i32 };
    if left <= 0 {
        return Err(late(a.timeout));
    }
    let flaw = Box::new(AtomicU32::new(0));
    let broken = |connected: bool| broken(url, &flaw, a.timeout, connected);
    let mut path = url.path().to_owned();
    if let Some(q) = url.query() {
        path += "?";
        path += q;
    }
    let mut extra = String::new();
    for (k, v) in headers {
        // A line break in a header value would start another header.
        if !k.is_empty() && !k.chars().chain(v.chars()).any(char::is_control) {
            extra += &format!("{k}: {v}\r\n");
        }
    }
    let extra = wide(&extra);
    // Every buffer lives until its call returns. The handles close in reverse order.
    unsafe {
        let ok = |r: i32, c: bool| if r == 0 { Err(broken(c)) } else { Ok(()) };
        let handle = |h: *mut c_void| if h.is_null() { Err(broken(false)) } else { Ok(Handle(h)) };
        let conn = handle(WinHttpConnect(session(), wide(host.trim_matches(['[', ']'])).as_ptr(), port, 0))?;
        let secure = if url.scheme() == "https" { WINHTTP_FLAG_SECURE } else { 0 };
        let req = handle(WinHttpOpenRequest(conn.0, wide(method).as_ptr(), wide(&path).as_ptr(), null(), null(), null(), WINHTTP_FLAG_ESCAPE_DISABLE | secure))?;
        ok(WinHttpSetTimeouts(req.0, left, left, left, left), false)?;
        for (key, value) in [
            (WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_COOKIES),
            (WINHTTP_OPTION_CONNECT_RETRIES, 1),
            (WINHTTP_OPTION_DECOMPRESSION, if a.raw { 0 } else { WINHTTP_DECOMPRESSION_FLAG_GZIP | WINHTTP_DECOMPRESSION_FLAG_DEFLATE }),
        ] {
            if a.raw && key == WINHTTP_OPTION_DECOMPRESSION {
                continue;
            }
            ok(WinHttpSetOption(req.0, key, (&value as *const u32).cast(), 4), false)?;
        }
        if secure != 0 {
            if a.trust.iter().any(|t| t.trim().trim_matches(['[', ']']).eq_ignore_ascii_case(host.trim_matches(['[', ']']))) {
                let any = SECURITY_FLAG_IGNORE_UNKNOWN_CA | SECURITY_FLAG_IGNORE_CERT_DATE_INVALID | SECURITY_FLAG_IGNORE_CERT_CN_INVALID | SECURITY_FLAG_IGNORE_CERT_WRONG_USAGE;
                ok(WinHttpSetOption(req.0, WINHTTP_OPTION_SECURITY_FLAGS, (&any as *const u32).cast(), 4), false)?;
            }
            WinHttpSetStatusCallback(req.0, Some(flawed), WINHTTP_CALLBACK_FLAG_SECURE_FAILURE, 0);
        }
        let data = if body.is_empty() { null() } else { body.as_ptr().cast() };
        ok(WinHttpSendRequest(req.0, extra.as_ptr(), extra.len() as u32 - 1, data, body.len() as u32, body.len() as u32, &*flaw as *const AtomicU32 as usize), false)?;
        ok(WinHttpReceiveResponse(req.0, null_mut()), true)?;
        // The name may lead elsewhere by now than when it was checked.
        if !local {
            let mut info: WINHTTP_CONNECTION_INFO = std::mem::zeroed();
            let mut size = size_of::<WINHTTP_CONNECTION_INFO>() as u32;
            info.cbSize = size;
            ok(WinHttpQueryOption(req.0, WINHTTP_OPTION_CONNECTION_INFO, (&mut info as *mut WINHTTP_CONNECTION_INFO).cast(), &mut size), true)?;
            let raw = std::slice::from_raw_parts((&info.RemoteAddress as *const _ as *const u8).cast::<u8>(), 24);
            let ip: std::net::IpAddr = if info.RemoteAddress.ss_family == 2 { <[u8; 4]>::try_from(&raw[4..8]).unwrap().into() } else { <[u8; 16]>::try_from(&raw[8..24]).unwrap().into() };
            if inner(ip) {
                return Err(fail(UNSAFE, "URL points to a private or local network address"));
            }
        }
        let (mut status, mut size) = (0u32, 4u32);
        ok(WinHttpQueryHeaders(req.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, null(), (&mut status as *mut u32).cast(), &mut size, null_mut()), true)?;
        let query = |key: u32| {
            let mut size = 0u32;
            WinHttpQueryHeaders(req.0, key, null(), null_mut(), &mut size, null_mut());
            let mut b = vec![0u16; size as usize / 2 + 1];
            let done = WinHttpQueryHeaders(req.0, key, null(), b.as_mut_ptr().cast(), &mut size, null_mut());
            if done == 0 { String::new() } else { String::from_utf16_lossy(&b[..size as usize / 2]) }
        };
        let text = query(WINHTTP_QUERY_STATUS_TEXT);
        let headers: Vec<(String, String)> = query(WINHTTP_QUERY_RAW_HEADERS_CRLF)
            .lines()
            .filter_map(|l| l.split_once(':'))
            .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
            .collect();
        let size = header(&headers, "content-length").and_then(|v| v.parse::<usize>().ok()).filter(|_| a.raw || header(&headers, "content-encoding").is_none());
        let left = size.filter(|_| status == 200 && method != "HEAD");
        Ok(Stream { req, _conn: conn, flaw, status, text, url: url.clone(), headers, left, timeout: a.timeout })
    }
}
