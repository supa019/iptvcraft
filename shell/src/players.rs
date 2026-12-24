use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    net::{TcpListener, TcpStream},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::Controls::Dialogs::*;
type Result<T> = std::result::Result<T, &'static str>;
const WAIT: Duration = Duration::from_secs(3);
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Player {
    Mpv,
    Vlc,
}
impl Player {
    fn name(self) -> &'static str {
        match self {
            Self::Mpv => "mpv.exe",
            Self::Vlc => "vlc.exe",
        }
    }
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Action {
    Available {},
    Pick {
        player: Player,
    },
    Reset {
        player: Player,
    },
    Open {
        #[serde(default)]
        style: Vec<String>,
        player: Player,
        source: Source,
        headers: HashMap<String, String>,
        start: f64,
        reuse: bool,
    },
    List {},
    Control {
        id: u32,
        command: Control,
    },
    Close {
        id: u32,
    },
}
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub enum Source {
    Network { url: String },
    Saved { key: String },
    Local {},
}
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub enum Control {
    Pause {},
    Resume {},
    Seek { seconds: f64 },
    Volume { percent: u8 },
    Fullscreen {},
    Status {},
}
fn fixture() -> bool {
    cfg!(debug_assertions)
        && std::env::args().any(|a| a == "--check-players" || a == "--check-embedded")
}
fn choose(player: Option<Player>) -> Result<PathBuf> {
    let pattern = player
        .map(Player::name)
        .unwrap_or("*.ts;*.mp4;*.mkv;*.avi;*.webm;*.mp3;*.wav;*.m4v;*.mov;*.flac");
    pick_file(pattern)
}
pub fn pick_file(pattern: &str) -> Result<PathBuf> {
    let mut file = vec![0u16; 32768];
    let filter: Vec<_> = format!("Select {}\0{}\0\0", pattern, pattern)
        .encode_utf16()
        .collect();
    let mut dialog = OPENFILENAMEW::default();
    dialog.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    dialog.lpstrFilter = filter.as_ptr();
    dialog.lpstrFile = file.as_mut_ptr();
    dialog.nMaxFile = file.len() as u32;
    dialog.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_DONTADDTORECENT;
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        return Err("cancelled");
    }
    Ok(PathBuf::from(
        String::from_utf16(&file[..file.iter().position(|x| *x == 0).ok_or("path")?])
            .map_err(|_| "path")?,
    ))
}
fn validate(p: &Path, player: Player) -> Result<()> {
    if !p.is_absolute()
        || !p
            .file_name()
            .is_some_and(|f| f.eq_ignore_ascii_case(player.name()))
    {
        return Err("path");
    }
    let mut file = File::open(p).map_err(|_| "missing")?;
    let mut header = [0; 64];
    file.read_exact(&mut header).map_err(|_| "binary")?;
    if &header[..2] != b"MZ" {
        return Err("binary");
    }
    let offset = u32::from_le_bytes(header[60..].try_into().unwrap());
    file.seek(SeekFrom::Start(offset as u64))
        .map_err(|_| "binary")?;
    file.read_exact(&mut header[..6]).map_err(|_| "binary")?;
    if &header[..6] != b"PE\0\0\x64\x86" {
        return Err("binary");
    }
    Ok(())
}
fn executable(root: &Path, player: Player) -> Result<PathBuf> {
    let config = root.join(format!("{}.path", player.name()));
    let path = if config.exists() {
        PathBuf::from(fs::read_to_string(config).map_err(|_| "path")?)
    } else {
        let bundled = std::env::current_exe()
            .map_err(|_| "path")?
            .parent()
            .ok_or("path")?
            .join("Runtime")
            .join(if player == Player::Mpv { "MPV" } else { "VLC" })
            .join(player.name());
        // The package has no VLC. Use the installed one.
        match std::env::var_os("ProgramFiles") {
            Some(p) if player == Player::Vlc && !bundled.exists() => {
                PathBuf::from(p).join("VideoLAN/VLC").join(player.name())
            }
            _ => bundled,
        }
    };
    validate(&path, player)?;
    Ok(path)
}
pub fn media(root: &Path, source: Source) -> Result<String> {
    let p = match source {
        Source::Network { url } => {
            if url.len() > 8192 || url.chars().any(char::is_control) {
                return Err("invalid");
            }
            let parsed = tauri::Url::parse(&url).map_err(|_| "invalid")?;
            if !matches!(parsed.scheme(), "https" | "http")
                || !parsed.username().is_empty()
                || parsed.password().is_some()
            {
                return Err("invalid");
            }
            return Ok(parsed.into());
        }
        Source::Saved { key } => crate::provider::files::path(root, &key)?,
        Source::Local {} => {
            if fixture() {
                root.join("Downloads").join("Local & 100% 東京.ts")
            } else {
                choose(None)?
            }
        }
    };
    if !p.is_file() {
        return Err("missing media");
    }
    if !matches!(
        p.extension()
            .and_then(|v| v.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "ts" | "mp4" | "mkv" | "avi" | "webm" | "mp3" | "wav" | "m4v" | "mov" | "flac"
    ) {
        return Err("media");
    }
    tauri::Url::from_file_path(p)
        .map(String::from)
        .map_err(|_| "path")
}
pub fn header_args(player: Player, headers: &HashMap<String, String>) -> Result<Vec<String>> {
    let mut args = vec![];
    let mut extra: Vec<String> = vec![];
    for (k, v) in headers {
        if v.len() > 2048 || v.chars().any(char::is_control) {
            return Err("header");
        }
        let name = match (player, k.as_str()) {
            (Player::Mpv, "User-Agent") => "user-agent",
            (Player::Mpv, "Referer") => "referrer",
            (Player::Vlc, "User-Agent") => "http-user-agent",
            (Player::Vlc, "Referer") => "http-referrer",
            (Player::Vlc, "Origin") if headers.contains_key("Referer") => continue,
            (Player::Vlc, "Origin") => "http-referrer",
            (Player::Mpv, "Origin" | "Cookie" | "Authorization" | "X-User-Agent") => {
                extra.push(format!(
                    "{k}: {}",
                    v.replace('\\', "\\\\").replace(',', "\\,")
                ));
                continue;
            }
            // VLC has no option for these portal headers.
            (Player::Vlc, "Cookie" | "Authorization" | "X-User-Agent") => continue,
            _ => return Err("header"),
        };
        args.push(format!("--{name}={v}"));
    }
    // Repeating the option would replace the earlier list.
    if !extra.is_empty() {
        args.push(format!("--http-header-fields={}", extra.join(",")));
    }
    Ok(args)
}
struct Pipe(File);
impl Read for Pipe {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::Pipes::PeekNamedPipe;
        let deadline = Instant::now() + WAIT;
        loop {
            let mut ready = 0;
            if unsafe {
                PeekNamedPipe(
                    self.0.as_raw_handle(),
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    &mut ready,
                    std::ptr::null_mut(),
                )
            } == 0
            {
                return Err(std::io::Error::last_os_error());
            }
            if ready > 0 {
                return self.0.read(buf);
            }
            if Instant::now() > deadline {
                return Err(std::io::ErrorKind::TimedOut.into());
            }
            thread::sleep(Duration::from_millis(3));
        }
    }
}
// Match the accepted side of this exact loopback connection before sending media.
fn vlc_peer(socket: &TcpStream, pid: u32) -> bool {
    use windows_sys::Win32::NetworkManagement::IpHelper::*;
    let (Ok(client), Ok(server)) = (socket.local_addr(), socket.peer_addr()) else {
        return false;
    };
    if !client.ip().is_loopback() || !server.ip().is_loopback() {
        return false;
    }
    let mut size = 0;
    for _ in 0..3 {
        let mut table = vec![0u32; (size as usize).div_ceil(4)];
        let ptr = if table.is_empty() {
            std::ptr::null_mut()
        } else {
            table.as_mut_ptr().cast()
        };
        match unsafe { GetExtendedTcpTable(ptr, &mut size, 0, 2, TCP_TABLE_OWNER_PID_ALL, 0) } {
            122 if size <= 16 * 1024 * 1024 => continue,
            0 if !table.is_empty() => {
                let addr = u32::from_ne_bytes([127, 0, 0, 1]);
                return table[1..]
                    .chunks_exact(6)
                    .take(table[0] as usize)
                    .any(|row| {
                        row[1] == addr
                            && row[3] == addr
                            && row[5] == pid
                            && u16::from_be(row[2] as u16) == server.port()
                            && u16::from_be(row[4] as u16) == client.port()
                    });
            }
            _ => return false,
        }
    }
    false
}
struct Link {
    out: Box<dyn Write + Send>,
    input: BufReader<Box<dyn Read + Send>>,
    sequence: u64,
}
impl Link {
    fn new(input: impl Read + Send + 'static, output: impl Write + Send + 'static) -> Self {
        Self {
            out: Box::new(output),
            input: BufReader::new(Box::new(input)),
            sequence: 0,
        }
    }
    fn line(&mut self) -> Result<String> {
        let mut line = String::new();
        if (&mut self.input)
            .take(65536)
            .read_line(&mut line)
            .map_err(|_| "player timeout")?
            == 0
            || !line.ends_with('\n')
        {
            return Err("disconnected");
        }
        Ok(line)
    }
    fn write(&mut self, line: &str) -> Result<()> {
        writeln!(self.out, "{line}")
            .and_then(|_| self.out.flush())
            .map_err(|_| "disconnected")
    }
    fn mpv(&mut self, command: Value) -> Result<Value> {
        self.sequence += 1;
        self.write(&json!({"command":command,"request_id":self.sequence}).to_string())?;
        let until = Instant::now() + WAIT;
        loop {
            if Instant::now() > until {
                return Err("timeout");
            }
            let line = self.line()?;
            let reply: Value = serde_json::from_str(&line).map_err(|_| "reply")?;
            if reply["request_id"] == self.sequence {
                if reply["error"] == "property unavailable" {
                    return Ok(Value::Null);
                }
                if reply["error"] != "success" {
                    return Err("mpv command");
                }
                return Ok(reply["data"].clone());
            }
        }
    }
    fn vlc(&mut self, command: &str) -> Result<Vec<String>> {
        self.write(&format!("{command}\nstatus"))?;
        let until = Instant::now() + WAIT;
        let mut lines = vec![];
        loop {
            if Instant::now() > until {
                return Err("timeout");
            }
            let line = self.line()?;
            if line.starts_with("status: returned") {
                return Ok(lines);
            }
            if lines.len() > 512 {
                return Err("reply");
            }
            lines.push(line);
        }
    }
}
#[derive(Serialize)]
struct Status {
    id: u32,
    player: Player,
    position: f64,
    duration: f64,
    paused: bool,
    playing: bool,
    video: bool,
    audio: bool,
}
struct Session {
    style: Vec<String>,
    child: Child,
    link: Link,
    player: Player,
    headers: HashMap<String, String>,
    path: PathBuf,
    reuse: bool,
    paused: bool,
}
fn reap(child: &mut Child) {
    for _ in 0..30 {
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        thread::sleep(Duration::from_millis(40));
    }
    // Only the child handle created by this session, never another player's PID.
    let _ = child.kill();
    let _ = child.wait();
}
impl Drop for Session {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.link.write(if self.player == Player::Mpv {
                r#"{"command":["quit"]}"#
            } else {
                "quit"
            });
            reap(&mut self.child)
        }
    }
}
impl Session {
    fn start(
        style: Vec<String>,
        player: Player,
        path: PathBuf,
        headers: HashMap<String, String>,
        reuse: bool,
    ) -> Result<Self> {
        let runtime = std::env::current_exe()
            .map_err(|_| "path")?
            .with_file_name("Runtime");
        if path.starts_with(runtime) {
            crate::integrity::verify(if player == Player::Mpv { "MPV" } else { "VLC" })?;
        }
        let mut cmd = Command::new(&path);
        cmd.current_dir(path.parent().ok_or("path")?)
            .creation_flags(0x08000000)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        cmd.args(header_args(player, &headers)?);
        if style.len() > 16 {
            return Err("style");
        }
        for arg in &style {
            let option = arg.strip_prefix("--").ok_or("style")?;
            let (key, value) = option.split_once('=').unwrap_or((option, ""));
            let valid = match player {
                Player::Mpv => crate::embedded::valid_option(key, value),
                Player::Vlc => {
                    matches!(
                        key,
                        "freetype-font"
                            | "freetype-color"
                            | "freetype-background-color"
                            | "freetype-background-opacity"
                            | "freetype-outline-color"
                            | "freetype-shadow-color"
                            | "freetype-rel-fontsize"
                            | "freetype-bold"
                            | "no-freetype-bold"
                    ) && value.len() <= 40
                        && value
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b' ')
                }
            };
            if !valid {
                return Err("style");
            }
            cmd.arg(arg);
        }
        let endpoint = if player == Player::Mpv {
            let pipe = format!(
                r"\\.\pipe\iptvcraft-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            );
            cmd.args([
                "--no-config",
                "--load-scripts=no",
                "--idle=yes",
                "--terminal=no",
                "--no-ytdl",
            ])
            .arg(format!("--input-ipc-server={pipe}"));
            if fixture() {
                cmd.args(["--vo=null", "--ao=null", "--hwdec=no"]);
            }
            pipe
        } else {
            let addr = TcpListener::bind("127.0.0.1:0")
                .and_then(|s| s.local_addr())
                .map_err(|_| "port")?
                .to_string();
            cmd.args([
                "--ignore-config",
                "--no-media-library",
                "--no-qt-recentplay",
                "--no-qt-privacy-ask",
                "--no-qt-updates-notif",
                "--no-one-instance",
                "--no-plugins-cache",
                "--no-metadata-network-access",
                "--language=en",
                "--extraintf=oldrc",
                "--rc-quiet",
            ])
            .arg(format!("--rc-host={addr}"));
            if fixture() {
                cmd.args(["-I", "dummy", "--aout=dummy", "--vout=dummy"]);
            }
            addr
        };
        let mut child = cmd.spawn().map_err(|_| "launch")?;
        let until = Instant::now() + Duration::from_secs(8);
        let link = loop {
            if !matches!(child.try_wait(), Ok(None)) {
                return Err("player exited");
            }
            if Instant::now() > until {
                reap(&mut child);
                return Err("startup timeout");
            }
            if player == Player::Mpv {
                if let Ok(pipe) = OpenOptions::new().read(true).write(true).open(&endpoint) {
                    use std::os::windows::io::AsRawHandle;
                    let mut pid = 0;
                    if unsafe {
                        windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId(
                            pipe.as_raw_handle(),
                            &mut pid,
                        )
                    } == 0
                        || pid != child.id()
                    {
                        reap(&mut child);
                        return Err("player identity");
                    }
                    if let Ok(input) = pipe.try_clone() {
                        break Link::new(Pipe(input), pipe);
                    }
                }
            } else if let Ok(sock) =
                TcpStream::connect_timeout(&endpoint.parse().unwrap(), Duration::from_millis(150))
            {
                if !vlc_peer(&sock, child.id()) {
                    reap(&mut child);
                    return Err("player identity");
                }
                let _ = sock.set_read_timeout(Some(WAIT));
                let _ = sock.set_write_timeout(Some(WAIT));
                if let Ok(input) = sock.try_clone() {
                    break Link::new(input, sock);
                }
            }
            thread::sleep(Duration::from_millis(50));
        };
        Ok(Self {
            child,
            style,
            link,
            player,
            headers,
            path,
            reuse,
            paused: false,
        })
    }
    fn load(&mut self, url: &str, start: f64) -> Result<Status> {
        self.paused = false;
        if self.player == Player::Mpv {
            self.link.mpv(json!(["loadfile", url, "replace"]))?;
            self.link.mpv(json!(["set_property", "pause", false]))?;
        } else {
            let origin = match self.headers.get("Origin") {
                Some(value) => {
                    if value.chars().any(char::is_whitespace) {
                        return Err("header");
                    }
                    format!(" :http-header=Origin:{value}")
                }
                None => String::new(),
            };
            self.link.vlc(&format!("clear\nadd {url}{origin}"))?;
        }
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            thread::sleep(Duration::from_millis(120));
            let s = self.status()?;
            if s.playing && (s.video || s.audio) {
                if start > 0.0 {
                    self.control(Control::Seek { seconds: start })?;
                }
                return self.status();
            }
            if Instant::now() > until {
                return Err("media unavailable");
            }
        }
    }
    fn status(&mut self) -> Result<Status> {
        let mut s = Status {
            id: self.child.id(),
            player: self.player,
            position: 0.0,
            duration: 0.0,
            paused: self.paused,
            playing: false,
            video: false,
            audio: false,
        };
        if self.player == Player::Mpv {
            let mut get = |key: &str| self.link.mpv(json!(["get_property", key]));
            let pos = get("time-pos")?;
            s.playing = pos.is_number();
            s.position = pos.as_f64().unwrap_or_default();
            s.duration = get("duration")?.as_f64().unwrap_or_default();
            s.paused = get("pause")? == true;
            s.video =
                get("video-params")?.is_object() && get("estimated-frame-number")?.is_number();
            s.audio = get("audio-params")?.is_object() && get("audio-pts")?.is_number();
        } else {
            let lines = self.link.vlc("get_time\nget_length\nis_playing\nstats")?;
            let mut numbers = lines.iter().filter_map(|s| s.trim().parse::<f64>().ok());
            s.position = numbers.next().unwrap_or_default();
            s.duration = numbers.next().unwrap_or_default();
            s.playing = numbers.next() == Some(1.0);
            let decoded = |key: &str| {
                lines.iter().any(|l| {
                    l.contains(key)
                        && l.split(':')
                            .next_back()
                            .and_then(|s| s.trim().parse::<u64>().ok())
                            .is_some_and(|v| v > 0)
                })
            };
            s.video = decoded("video decoded");
            s.audio = decoded("audio decoded");
            for l in &lines {
                if l.contains("pause state: 4") {
                    s.paused = true
                }
                if l.contains("play state: 3") {
                    s.paused = false
                }
            }
            self.paused = s.paused;
        }
        Ok(s)
    }
    fn control(&mut self, command: Control) -> Result<()> {
        let (mpv, vlc) = match command {
            Control::Status {} => return Ok(()),
            Control::Seek { seconds } => {
                if !(0.0..=604800.).contains(&seconds) {
                    return Err("invalid");
                }
                (
                    json!(["seek", seconds, "absolute+exact"]),
                    format!("seek {}", seconds as u64),
                )
            }
            Control::Volume { percent } => {
                if percent > 100 {
                    return Err("invalid");
                }
                (
                    json!(["set_property", "volume", percent]),
                    format!("volume {}", percent as u32 * 256 / 100),
                )
            }
            Control::Fullscreen {} => (json!(["cycle", "fullscreen"]), "fullscreen".to_owned()),
            Control::Pause {} | Control::Resume {} => {
                let pause = matches!(command, Control::Pause {});
                if self.player == Player::Vlc && self.paused == pause {
                    return Ok(());
                }
                self.paused = pause;
                (json!(["set_property", "pause", pause]), "pause".to_owned())
            }
        };
        if self.player == Player::Mpv {
            self.link.mpv(mpv)?;
        } else {
            self.link.vlc(&vlc)?;
        }
        Ok(())
    }
}
#[derive(Default)]
pub struct Players(Mutex<Vec<Session>>);
impl Players {
    pub fn shutdown(&self) {
        if let Ok(mut list) = self.0.lock() {
            list.clear()
        }
    }
    pub fn run(&self, root: &Path, action: Action) -> Result<Value> {
        let mut list = self.0.lock().map_err(|_| "busy")?;
        list.retain_mut(|s| matches!(s.child.try_wait(), Ok(None)));
        match action {
            Action::Available {} => Ok(
                json!({"mpv":executable(root,Player::Mpv).is_ok(),"vlc":executable(root,Player::Vlc).is_ok()}),
            ),
            Action::Pick { player } => {
                drop(list);
                let p = choose(Some(player))?;
                validate(&p, player)?;
                fs::write(
                    root.join(format!("{}.path", player.name())),
                    p.to_str().ok_or("path")?,
                )
                .map_err(|_| "disk")?;
                Ok(json!(true))
            }
            Action::Reset { player } => {
                let file = root.join(format!("{}.path", player.name()));
                if file.exists() {
                    fs::remove_file(file).map_err(|_| "disk")?;
                }
                Ok(json!(true))
            }
            Action::Open {
                style,
                player,
                source,
                headers,
                start,
                reuse,
            } => {
                if !(0.0..=604800.).contains(&start) {
                    return Err("invalid");
                }
                let url = media(root, source)?;
                let path = executable(root, player)?;
                header_args(player, &headers)?;
                if reuse {
                    if let Some(index) = list.iter().position(|s| s.player == player && s.reuse) {
                        let mut session = list.remove(index);
                        if session.style == style
                            && session.headers == headers
                            && session.path == path
                        {
                            let status = session.load(&url, start)?;
                            list.push(session);
                            return Ok(json!(status));
                        }
                    }
                }
                if list.len() >= 6 {
                    return Err("busy");
                }
                let mut session = Session::start(style, player, path, headers, reuse)?;
                let status = session.load(&url, start)?;
                list.push(session);
                Ok(json!(status))
            }
            Action::List {} => {
                let mut states = vec![];
                for s in list.iter_mut() {
                    states.push(s.status()?);
                }
                Ok(json!(states))
            }
            Action::Control { id, command } => {
                let s = list
                    .iter_mut()
                    .find(|s| s.child.id() == id)
                    .ok_or("session")?;
                s.control(command)?;
                Ok(json!(s.status()?))
            }
            Action::Close { id } => {
                let index = list
                    .iter()
                    .position(|s| s.child.id() == id)
                    .ok_or("session")?;
                list.remove(index);
                Ok(json!(true))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn custom_path_roundtrip() {
        let root = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .join(format!("Player paths {}", std::process::id()));
        fs::create_dir(&root).unwrap();
        for player in [Player::Mpv, Player::Vlc] {
            let path = root.join(player.name());
            let config = root.join(format!("{}.path", player.name()));
            // A minimal PE header exercises path selection only. Never launch this file.
            let mut header = [0u8; 70];
            header[..2].copy_from_slice(b"MZ");
            header[60] = 64;
            header[64..].copy_from_slice(b"PE\0\0\x64\x86");
            fs::write(&path, header).unwrap();
            fs::write(&config, path.to_str().unwrap()).unwrap();
            assert_eq!(executable(&root, player).unwrap(), path);
            assert!(validate(
                &path,
                if player == Player::Mpv {
                    Player::Vlc
                } else {
                    Player::Mpv
                }
            )
            .is_err());
            fs::remove_file(config).unwrap();
            fs::remove_file(path).unwrap();
        }
        fs::remove_dir(root).unwrap();
    }
}
