//! A small HTTP/1.1 server. One thread for each connection, none while nobody is connected except the one that waits.
use std::{
    cell::{Cell, RefCell},
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream},
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering::SeqCst},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
/// A plain or encrypted connection.
pub trait Wire: Read + Write + Send {
    fn tcp(&self) -> &TcpStream;
    fn secure(&self) -> bool {
        false
    }
}
impl Wire for TcpStream {
    fn tcp(&self) -> &TcpStream {
        self
    }
}
const HEAD: usize = 32 << 10;
const LINES: usize = 128;
const PEERS: usize = 512;
const PAUSE: Duration = Duration::from_secs(20);
struct Line {
    wire: Box<dyn Wire>,
    held: Vec<u8>,
}
impl Line {
    fn more(&mut self) -> io::Result<usize> {
        let mut b = [0; 16 << 10];
        let n = self.wire.read(&mut b)?;
        self.held.extend_from_slice(&b[..n]);
        Ok(n)
    }
    /// A line without its end.
    fn row(&mut self, limit: usize) -> io::Result<String> {
        loop {
            if let Some(i) = self.held.iter().position(|b| *b == b'\n') {
                let l: Vec<u8> = self.held.drain(..=i).collect();
                return Ok(String::from_utf8_lossy(&l).trim_end_matches(['\r', '\n']).into());
            }
            if self.held.len() > limit || self.more()? == 0 {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
    }
    fn take(&mut self, n: usize, out: &mut Vec<u8>) -> io::Result<()> {
        let h = n.min(self.held.len());
        out.extend(self.held.drain(..h));
        let mut left = n - h;
        let mut b = vec![0; left.min(64 << 10)];
        while left > 0 {
            let m = left.min(b.len());
            let r = self.wire.read(&mut b[..m])?;
            if r == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            out.extend_from_slice(&b[..r]);
            left -= r;
        }
        Ok(())
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Size {
    None,
    Known(usize),
    Chunks,
}
pub struct Req {
    pub method: String,
    /// The path as it was sent.
    pub path: String,
    pub query: String,
    pub headers: Vec<(String, String)>,
    pub peer: IpAddr,
    pub local: SocketAddr,
    /// Asked by this program and not over the network.
    pub inside: bool,
    /// The address the browser shows when a tunnel or proxy stands before it.
    pub origin: Option<String>,
    /// The address of this server in the local network, when it was asked directly.
    pub lan: Option<String>,
    size: Size,
    line: RefCell<Option<Line>>,
    given: RefCell<Vec<u8>>,
    broken: Cell<bool>,
    read: Cell<bool>,
}
impl Req {
    /// A request of this program itself.
    pub fn inside(method: &str, target: &str, headers: Vec<(String, String)>, body: Vec<u8>) -> Self {
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        Req {
            method: method.into(),
            path: path.into(),
            query: query.into(),
            headers,
            peer: IpAddr::from([127, 0, 0, 1]),
            local: SocketAddr::from(([127, 0, 0, 1], 0)),
            inside: true,
            origin: None,
            lan: None,
            size: Size::None,
            line: Default::default(),
            given: RefCell::new(body),
            broken: Default::default(),
            read: Default::default(),
        }
    }
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|h| h.0.eq_ignore_ascii_case(name)).map(|h| h.1.as_str())
    }
    /// The server a device believes to talk to. Older devices use the former name.
    pub fn instance(&self) -> Option<&str> {
        self.header("x-iptvcraft-instance-id").or_else(|| self.header("x-iptvnator-instance-id"))
    }
    pub fn text(&self, name: &str) -> &str {
        self.header(name).unwrap_or("")
    }
    pub fn args(&self) -> Vec<(String, String)> {
        pairs(&self.query)
    }
    pub fn arg(&self, name: &str) -> Option<String> {
        self.args().into_iter().find(|a| a.0 == name).map(|a| a.1)
    }
    /// The body. None when it is larger than the limit or did not arrive.
    pub fn body(&self, limit: usize) -> Option<Vec<u8>> {
        let mut slot = self.line.borrow_mut();
        let Some(l) = slot.as_mut() else {
            let b = self.given.take();
            return (b.len() <= limit).then_some(b);
        };
        if self.broken.get() || self.read.replace(true) {
            return None;
        }
        let known = matches!(self.size, Size::Known(n) if n > limit);
        // Until the end this connection cannot be used again.
        self.broken.set(self.size != Size::None);
        if known {
            return None;
        }
        if self.size != Size::None && self.text("expect").eq_ignore_ascii_case("100-continue") {
            l.wire.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").ok()?;
        }
        let mut out = vec![];
        let end = Instant::now() + Duration::from_secs(300);
        match self.size {
            Size::None => {}
            Size::Known(n) => l.take(n, &mut out).ok()?,
            Size::Chunks => loop {
                let row = l.row(1024).ok()?;
                let n = usize::from_str_radix(row.split(';').next().unwrap_or("").trim(), 16).ok()?;
                if out.len().checked_add(n)? > limit || Instant::now() > end {
                    return None;
                }
                if n == 0 {
                    while !l.row(HEAD).ok()?.is_empty() {}
                    break;
                }
                l.take(n, &mut out).ok()?;
                l.row(8).ok()?;
            },
        }
        self.broken.set(false);
        Some(out)
    }
    /// Whether the other side closed the connection.
    pub fn gone(&self) -> bool {
        let Ok(l) = self.line.try_borrow() else { return false };
        l.as_ref().is_some_and(|l| closed(&*l.wire))
    }
}
fn closed(w: &dyn Wire) -> bool {
    let t = w.tcp();
    if t.set_nonblocking(true).is_err() {
        return true;
    }
    let r = t.peek(&mut [0]);
    let _ = t.set_nonblocking(false);
    match r {
        Ok(n) => n == 0 || w.secure(),
        Err(e) => e.kind() != io::ErrorKind::WouldBlock,
    }
}
fn unhex(t: &str, plus: bool) -> Option<String> {
    let (b, mut o, mut i) = (t.as_bytes(), vec![], 0);
    while i < b.len() {
        match b[i] {
            b'%' => match t.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                Some(c) => {
                    o.push(c);
                    i += 2;
                }
                None if plus => o.push(b'%'),
                None => return None,
            },
            b'+' if plus => o.push(b' '),
            c => o.push(c),
        }
        i += 1;
    }
    if plus { Some(String::from_utf8_lossy(&o).into()) } else { String::from_utf8(o).ok() }
}
/// `decodeURIComponent`.
pub fn plain(t: &str) -> Option<String> {
    unhex(t, false)
}
pub fn pairs(q: &str) -> Vec<(String, String)> {
    let one = |t: &str| unhex(t, true).unwrap_or_default();
    q.split('&').filter(|p| !p.is_empty()).map(|p| p.split_once('=').map_or_else(|| (one(p), String::new()), |(a, b)| (one(a), one(b)))).collect()
}
type Flow = Box<dyn FnOnce(&mut Out) -> io::Result<()> + Send>;
pub enum Body {
    Bytes(Vec<u8>),
    File(File, u64, u64),
    /// Written piece by piece.
    Flow(Flow),
}
pub struct Res {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Body,
}
/// The open answer.
pub struct Out<'a> {
    wire: &'a mut dyn Wire,
    chunks: bool,
}
impl Write for Out<'_> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        if b.is_empty() {
            return Ok(0);
        }
        if self.chunks {
            let mut all = format!("{:x}\r\n", b.len()).into_bytes();
            all.extend_from_slice(b);
            all.extend_from_slice(b"\r\n");
            self.wire.write_all(&all)?;
        } else {
            self.wire.write_all(b)?;
        }
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.wire.flush()
    }
}
impl Res {
    pub fn new(status: u16) -> Self {
        Res { status, headers: vec![], body: Body::Bytes(vec![]) }
    }
    pub fn text(status: u16, kind: &str, body: impl Into<Vec<u8>>) -> Self {
        let mut r = Res::new(status).with("Content-Type", kind);
        r.body = Body::Bytes(body.into());
        r
    }
    pub fn json(status: u16, v: &serde_json::Value) -> Self {
        Res::text(status, "application/json; charset=utf-8", v.to_string())
    }
    pub fn flow(status: u16, f: impl FnOnce(&mut Out) -> io::Result<()> + Send + 'static) -> Self {
        let mut r = Res::new(status);
        r.body = Body::Flow(Box::new(f));
        r
    }
    pub fn with(mut self, k: &str, v: impl Into<String>) -> Self {
        self.set(k, v);
        self
    }
    pub fn set(&mut self, k: &str, v: impl Into<String>) {
        self.headers.retain(|h| !h.0.eq_ignore_ascii_case(k));
        self.headers.push((k.into(), v.into()));
    }
    /// Set unless the answer has it.
    pub fn default(&mut self, k: &str, v: &str) {
        if self.header(k).is_none() {
            self.headers.push((k.into(), v.into()));
        }
    }
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|h| h.0.eq_ignore_ascii_case(name)).map(|h| h.1.as_str())
    }
    /// The whole body of an answer to this program.
    pub fn bytes(self) -> Vec<u8> {
        match self.body {
            Body::Bytes(b) => b,
            Body::File(mut f, at, n) => {
                let mut b = vec![];
                let _ = f.seek(SeekFrom::Start(at)).and_then(|_| f.take(n).read_to_end(&mut b));
                b
            }
            Body::Flow(_) => vec![],
        }
    }
}
fn reason(s: u16) -> &'static str {
    match s {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        206 => "Partial Content",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        410 => "Gone",
        412 => "Precondition Failed",
        413 => "Payload Too Large",
        416 => "Range Not Satisfiable",
        428 => "Precondition Required",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "Status",
    }
}
/// `Sun, 06 Nov 1994 08:49:37 GMT`.
pub fn date(ms: i64) -> String {
    let p = crate::when::parts(ms);
    let day = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"][ms.div_euclid(86_400_000).rem_euclid(7) as usize];
    let month = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][(p[1] - 1).clamp(0, 11) as usize];
    format!("{day}, {:02} {month} {:04} {:02}:{:02}:{:02} GMT", p[2], p[0], p[3], p[4], p[5])
}
pub fn kind_of(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json; charset=utf-8",
        "webmanifest" => "application/manifest+json; charset=utf-8",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "wasm" => "application/wasm",
        "txt" => "text/plain; charset=utf-8",
        "vtt" => "text/vtt; charset=utf-8",
        "mp4" | "m4s" => "video/mp4",
        "ts" => "video/mp2t",
        "m3u8" => "application/vnd.apple.mpegurl",
        _ => "application/octet-stream",
    }
}
/// `bytes=a-b` of a size. None when it cannot be met.
pub fn range(h: &str, size: u64) -> Option<(u64, u64)> {
    let r = h.trim().strip_prefix("bytes=")?;
    let (a, b) = r.split(',').next()?.trim().split_once('-')?;
    let (from, to) = if a.is_empty() {
        let n: u64 = b.trim().parse().ok().filter(|n| *n > 0)?;
        (size.saturating_sub(n), size.checked_sub(1)?)
    } else {
        (a.trim().parse().ok()?, b.trim().parse::<u64>().unwrap_or(u64::MAX).min(size.checked_sub(1)?))
    };
    (from <= to && from < size).then_some((from, to))
}
/// A file with everything a browser may ask of it: parts of it, or whether it changed.
pub fn file(req: &Req, path: &Path) -> Option<Res> {
    let f = File::open(path).ok()?;
    let m = f.metadata().ok().filter(|m| m.is_file())?;
    let at = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64);
    let tag = format!("W/\"{:x}-{:x}\"", m.len(), at);
    let mut r = Res::new(200).with("Accept-Ranges", "bytes").with("ETag", tag.clone()).with("Last-Modified", date(at));
    let bare = |t: &str| t.trim().trim_start_matches("W/").to_string();
    if req.header("if-none-match").is_some_and(|h| h.split(',').any(|t| t.trim() == "*" || bare(t) == bare(&tag))) {
        r.status = 304;
        return Some(r);
    }
    r.set("Content-Type", kind_of(&path.to_string_lossy()));
    let same = req.header("if-range").map_or(true, |t| bare(t) == bare(&tag) || t == date(at));
    r.body = match req.header("range").filter(|h| same && h.starts_with("bytes=")) {
        Some(h) => match range(h, m.len()) {
            Some((a, b)) => {
                r.status = 206;
                r.set("Content-Range", format!("bytes {a}-{b}/{}", m.len()));
                Body::File(f, a, b - a + 1)
            }
            None => {
                r.status = 416;
                r.set("Content-Range", format!("bytes */{}", m.len()));
                Body::Bytes(vec![])
            }
        },
        None => Body::File(f, 0, m.len()),
    };
    Some(r)
}
/// The file of a folder that a path names. None when it would leave the folder or is hidden.
pub fn inside(root: &Path, path: &str) -> Option<std::path::PathBuf> {
    let mut p = root.to_path_buf();
    for s in plain(path)?.split('/').filter(|s| !s.is_empty()) {
        if s.starts_with('.') || s.contains(['\\', ':', '\0']) {
            return None;
        }
        p.push(s);
    }
    Some(p)
}
type App = dyn Fn(&mut Req) -> Res + Send + Sync;
/// Opens the encrypted side of a new connection.
pub type Wrap = dyn Fn(TcpStream) -> Option<Box<dyn Wire>> + Send + Sync;
struct Peers {
    open: Mutex<Vec<(u64, TcpStream)>>,
    next: AtomicU64,
    ended: AtomicBool,
}
/// A listening server. It ends with this value.
pub struct Server {
    peers: Arc<Peers>,
    pub at: SocketAddr,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Server {
    pub fn open(at: SocketAddr, wrap: Option<Arc<Wrap>>, app: Arc<App>) -> io::Result<Self> {
        let l = listen(at)?;
        let at = l.local_addr()?;
        let peers = Arc::new(Peers { open: Default::default(), next: AtomicU64::new(1), ended: Default::default() });
        let p = peers.clone();
        let thread = std::thread::Builder::new().name("serve".into()).stack_size(128 << 10).spawn(move || {
            for s in l.incoming() {
                if p.ended.load(SeqCst) {
                    return;
                }
                let Ok(s) = s else {
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                };
                let (Ok(peer), Ok(mine), Ok(copy)) = (s.peer_addr(), s.local_addr(), s.try_clone()) else { continue };
                let id = p.next.fetch_add(1, SeqCst);
                {
                    let mut o = p.open.lock().unwrap_or_else(|e| e.into_inner());
                    if o.len() >= PEERS {
                        continue;
                    }
                    o.push((id, copy));
                }
                let (p2, app, wrap) = (p.clone(), app.clone(), wrap.clone());
                let run = std::thread::Builder::new().name("client".into()).stack_size(1 << 20).spawn(move || {
                    let _ = s.set_nodelay(true);
                    let _ = s.set_read_timeout(Some(PAUSE));
                    let _ = s.set_write_timeout(Some(Duration::from_secs(120)));
                    let wire = match &wrap {
                        Some(w) => w(s),
                        None => Some(Box::new(s) as Box<dyn Wire>),
                    };
                    if let Some(w) = wire {
                        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| talk(w, peer, mine, &*app, &p2.ended)));
                    }
                    p2.open.lock().unwrap_or_else(|e| e.into_inner()).retain(|c| c.0 != id);
                });
                if run.is_err() {
                    p.open.lock().unwrap_or_else(|e| e.into_inner()).retain(|c| c.0 != id);
                }
            }
        })?;
        Ok(Server { peers, at, thread: Some(thread) })
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.peers.ended.store(true, SeqCst);
        for (_, s) in self.peers.open.lock().unwrap_or_else(|e| e.into_inner()).drain(..) {
            let _ = s.shutdown(Shutdown::Both);
        }
        // Wakes the thread that waits for the next connection.
        let mut to = self.at;
        if to.ip().is_unspecified() {
            to.set_ip(if to.is_ipv4() { IpAddr::from([127, 0, 0, 1]) } else { IpAddr::from([0u16, 0, 0, 0, 0, 0, 0, 1]) });
        }
        let _ = TcpStream::connect_timeout(&to, Duration::from_secs(1));
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
/// Nobody else may take the port while it is used. The default of Windows would allow it.
fn listen(at: SocketAddr) -> io::Result<TcpListener> {
    use std::os::windows::io::FromRawSocket;
    use windows_sys::Win32::Networking::WinSock::*;
    // Starts the network library of the process.
    drop(std::net::UdpSocket::bind("127.0.0.1:0"));
    unsafe {
        let six = at.is_ipv6();
        let s = WSASocketW(if six { AF_INET6 } else { AF_INET } as i32, SOCK_STREAM, IPPROTO_TCP, std::ptr::null(), 0, WSA_FLAG_OVERLAPPED | WSA_FLAG_NO_HANDLE_INHERIT);
        if s == INVALID_SOCKET {
            return Err(io::Error::last_os_error());
        }
        let l = TcpListener::from_raw_socket(s as _);
        let on = 1i32;
        setsockopt(s, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, &on as *const i32 as _, 4);
        let bad = match at {
            SocketAddr::V4(a) => {
                let mut v: SOCKADDR_IN = std::mem::zeroed();
                v.sin_family = AF_INET;
                v.sin_port = a.port().to_be();
                v.sin_addr.S_un.S_addr = u32::from_ne_bytes(a.ip().octets());
                bind(s, &v as *const _ as _, size_of::<SOCKADDR_IN>() as i32)
            }
            SocketAddr::V6(a) => {
                let mut v: SOCKADDR_IN6 = std::mem::zeroed();
                v.sin6_family = AF_INET6;
                v.sin6_port = a.port().to_be();
                v.sin6_addr.u.Byte = a.ip().octets();
                v.Anonymous.sin6_scope_id = a.scope_id();
                // Every address of this computer, of either kind.
                setsockopt(s, IPPROTO_IPV6, IPV6_V6ONLY, &(!a.ip().is_unspecified() as i32) as *const i32 as _, 4);
                bind(s, &v as *const _ as _, size_of::<SOCKADDR_IN6>() as i32)
            }
        };
        if bad != 0 || windows_sys::Win32::Networking::WinSock::listen(s, 128) != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(l)
    }
}
fn head(l: &mut Line, peer: SocketAddr, local: SocketAddr) -> Result<Option<Req>, u16> {
    let began = Instant::now();
    let end = loop {
        while l.held.starts_with(b"\r\n") {
            l.held.drain(..2);
        }
        if let Some(i) = l.held.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        if l.held.len() > HEAD {
            return Err(431);
        }
        if began.elapsed() > Duration::from_secs(30) || !matches!(l.more(), Ok(n) if n > 0) {
            return Ok(None);
        }
    };
    let raw: Vec<u8> = l.held.drain(..end + 4).collect();
    let text = std::str::from_utf8(&raw[..end]).map(String::from).unwrap_or_else(|_| raw[..end].iter().map(|b| *b as char).collect());
    let mut rows = text.split("\r\n");
    let first: Vec<&str> = rows.next().unwrap_or("").split(' ').collect();
    let [method, target, version] = first[..] else { return Err(400) };
    if !version.starts_with("HTTP/1.") || method.is_empty() || !method.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(400);
    }
    let mut headers: Vec<(String, String)> = vec![];
    for r in rows {
        let (k, v) = r.split_once(':').ok_or(400u16)?;
        if k.is_empty() || k.bytes().any(|b| b <= b' ' || b >= 127) || v.bytes().any(|b| b < b' ' && b != b'\t') || headers.len() >= LINES {
            return Err(400);
        }
        headers.push((k.into(), v.trim().into()));
    }
    let all = |n: &str| headers.iter().filter(|h| h.0.eq_ignore_ascii_case(n)).map(|h| h.1.clone()).collect::<Vec<_>>();
    if all("host").len() > 1 || version == "HTTP/1.1" && all("host").is_empty() {
        return Err(400);
    }
    // Two sizes in one request could hide a second one.
    let size = match (&all("transfer-encoding")[..], &all("content-length")[..]) {
        ([], []) => Size::None,
        ([t], []) if t.eq_ignore_ascii_case("chunked") => Size::Chunks,
        ([], [n]) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => match n.parse() {
            Ok(0) => Size::None,
            Ok(n) => Size::Known(n),
            Err(_) => return Err(413),
        },
        _ => return Err(400),
    };
    let target = match target.find("://") {
        Some(i) if !target.starts_with('/') => target[i + 3..].find('/').map_or("/", |j| &target[i + 3 + j..]),
        _ => target,
    };
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if !path.starts_with('/') && path != "*" {
        return Err(400);
    }
    Ok(Some(Req {
        method: method.into(),
        path: path.into(),
        query: query.into(),
        peer: match peer.ip() {
            IpAddr::V6(a) => a.to_ipv4_mapped().map_or(IpAddr::V6(a), IpAddr::V4),
            a => a,
        },
        local,
        inside: false,
        origin: None,
        lan: None,
        size,
        line: Default::default(),
        given: Default::default(),
        broken: Default::default(),
        read: Default::default(),
        headers: {
            // Whether the connection stays open after this answer.
            if version == "HTTP/1.0" && !headers.iter().any(|h| h.0.eq_ignore_ascii_case("connection")) {
                headers.push(("Connection".into(), "close".into()));
            }
            headers
        },
    }))
}
fn talk(wire: Box<dyn Wire>, peer: SocketAddr, local: SocketAddr, app: &App, ended: &AtomicBool) -> io::Result<()> {
    let mut l = Line { wire, held: vec![] };
    loop {
        let mut r = match head(&mut l, peer, local) {
            Ok(Some(r)) => r,
            Ok(None) => return Ok(()),
            Err(s) => {
                let _ = write!(l.wire, "HTTP/1.1 {s} {}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n", reason(s));
                return Ok(());
            }
        };
        *r.line.borrow_mut() = Some(l);
        let res = app(&mut r);
        let mut left = r.size != Size::None;
        if left && !r.read.get() {
            // Read what the answer did not need, or a browser would not see the answer.
            r.body(1 << 20);
        }
        left &= r.broken.get();
        l = r.line.take().ok_or(io::ErrorKind::Other)?;
        let close = left || r.text("connection").to_ascii_lowercase().contains("close") || ended.load(SeqCst);
        let open = send(&mut *l.wire, &r, res, close)?;
        if !open {
            let _ = l.wire.flush();
            let _ = l.wire.tcp().shutdown(Shutdown::Write);
            return Ok(());
        }
    }
}
/// True when the connection can be used again.
fn send(w: &mut dyn Wire, r: &Req, res: Res, mut close: bool) -> io::Result<bool> {
    let bare = r.method == "HEAD" || matches!(res.status, 204 | 304);
    let mut h = format!("HTTP/1.1 {} {}\r\n", res.status, reason(res.status));
    for (k, v) in &res.headers {
        // An answer that names its own size keeps it.
        h += &format!("{k}: {}\r\n", v.replace(['\r', '\n'], " "));
    }
    h += &format!("Date: {}\r\n", date(crate::when::now()));
    let sized = res.header("content-length").is_some();
    let flow = matches!(res.body, Body::Flow(_)) && !bare;
    let chunks = flow && !sized && !r.text("connection").eq_ignore_ascii_case("close");
    if chunks {
        h += "Transfer-Encoding: chunked\r\n";
    }
    close |= flow && !sized && !chunks;
    match &res.body {
        Body::Bytes(b) if res.status != 204 && res.status != 304 && !sized => h += &format!("Content-Length: {}\r\n", b.len()),
        Body::File(_, _, n) if !sized => h += &format!("Content-Length: {n}\r\n"),
        _ => {}
    }
    h += if close { "Connection: close\r\n\r\n" } else { "Connection: keep-alive\r\nKeep-Alive: timeout=15\r\n\r\n" };
    let mut h = h.into_bytes();
    if bare {
        w.write_all(&h)?;
        return Ok(!close);
    }
    match res.body {
        Body::Bytes(b) => {
            if b.len() < 64 << 10 {
                h.extend_from_slice(&b);
                w.write_all(&h)?;
            } else {
                w.write_all(&h)?;
                w.write_all(&b)?;
            }
        }
        Body::File(mut f, at, mut n) => {
            w.write_all(&h)?;
            f.seek(SeekFrom::Start(at))?;
            let mut b = vec![0; 64 << 10];
            while n > 0 {
                let m = f.read(&mut b[..(n as usize).min(64 << 10)])?;
                if m == 0 {
                    return Ok(false);
                }
                w.write_all(&b[..m])?;
                n -= m as u64;
            }
        }
        Body::Flow(f) => {
            w.write_all(&h)?;
            f(&mut Out { wire: w, chunks })?;
            if chunks {
                w.write_all(b"0\r\n\r\n")?;
            }
        }
    }
    Ok(!close)
}
#[test]
fn serves() {
    let app = |r: &mut Req| match r.path.as_str() {
        "/echo" => match r.body(8) {
            Some(b) => Res::text(200, "text/plain", b),
            None => Res::new(413),
        },
        "/flow" => Res::flow(200, |o| o.write_all(b"ab").and_then(|_| o.write_all(b"c"))),
        _ => Res::json(404, &serde_json::json!({"q":r.arg("a b")})),
    };
    let s = Server::open(([127, 0, 0, 1], 0).into(), None, Arc::new(app)).unwrap();
    let ask = |t: &str| {
        let mut c = TcpStream::connect(s.at).unwrap();
        c.write_all(t.as_bytes()).unwrap();
        let mut o = String::new();
        c.read_to_string(&mut o).unwrap();
        o
    };
    let two = ask("POST /echo HTTP/1.1\r\nHost: a\r\nContent-Length: 3\r\n\r\nxyzPOST /echo HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n2\r\nhi\r\n0\r\n\r\n");
    assert!(two.contains("\r\n\r\nxyzHTTP/1.1 200") && two.ends_with("\r\n\r\nhi"), "{two}");
    assert!(ask("POST /echo HTTP/1.1\r\nHost: a\r\nContent-Length: 9\r\n\r\n123456789").starts_with("HTTP/1.1 413"));
    assert!(ask("GET /flow HTTP/1.1\r\nHost: a\r\nConnection: x, close\r\n\r\n").contains("2\r\nab\r\n1\r\nc\r\n0\r\n\r\n"));
    assert!(ask("GET /?a+b=%C3%A4 HTTP/1.1\r\nHost: a\r\nConnection: close\r\n\r\n").ends_with("{\"q\":\"ä\"}"));
    assert!(ask("GET / HTTP/1.1\r\nHost: a\r\nContent-Length: 1\r\nTransfer-Encoding: chunked\r\n\r\n").starts_with("HTTP/1.1 400"));
    assert!(Server::open(s.at, None, Arc::new(|_: &mut Req| Res::new(200))).is_err());
    assert_eq!(range("bytes=2-", 10), Some((2, 9)));
    assert_eq!((range("bytes=-3", 10), range("bytes=10-", 10)), (Some((7, 9)), None));
    assert_eq!(date(784_111_777_000), "Sun, 06 Nov 1994 08:49:37 GMT");
    assert!(inside(Path::new("a"), "/%2e%2e/x").is_none() && inside(Path::new("a"), "/b%5Cc").is_none());
}
