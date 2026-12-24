use super::*;
use serde_json::json;
use std::{
    fs,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

const LIST: &str = "download-folders.json";
fn listed(root: &Path) -> Vec<PathBuf> {
    fs::read(root.join(LIST))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}
// Newest first. An empty entry marks the portable default. Skip unavailable drives.
pub(crate) fn folders(root: &Path) -> Vec<PathBuf> {
    let base = root.join("Downloads");
    let mut dirs: Vec<_> = listed(root)
        .into_iter()
        .map(|p| {
            if p.as_os_str().is_empty() {
                base.clone()
            } else {
                p
            }
        })
        .filter(|p| *p == base || (p.is_dir() && crate::profile::normal(p).is_ok()))
        .collect();
    if !dirs.contains(&base) {
        dirs.push(base);
    }
    dirs
}
pub(super) fn choose(root: &Path, change: Option<bool>) -> Result<Value> {
    if let Some(custom) = change {
        let dir = if custom { pick(root)? } else { PathBuf::new() };
        let mut list = listed(root);
        list.retain(|p| *p != dir);
        list.insert(0, dir);
        list.truncate(20);
        let text = serde_json::to_vec(&list).map_err(|_| "path")?;
        crate::profile::replace(&root.join(LIST), &text).map_err(|_| "disk")?;
    }
    let dir = folders(root).swap_remove(0);
    Ok(if dir == root.join("Downloads") {
        Value::Null
    } else {
        json!(dir)
    })
}
fn pick(root: &Path) -> Result<PathBuf> {
    use windows_sys::Win32::{System::Com::*, UI::Shell::*};
    if cfg!(debug_assertions) && std::env::args().any(|a| a == "--check-catalog") {
        return Ok(root.with_file_name("Picked 東京"));
    }
    let mut text = [0u16; 260];
    unsafe {
        let com = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let mut info: BROWSEINFOW = std::mem::zeroed();
        info.hwndOwner = windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
        info.lpszTitle = windows_sys::w!("Folder for downloads and recordings");
        info.ulFlags = BIF_RETURNONLYFSDIRS | if com >= 0 { BIF_NEWDIALOGSTYLE } else { 0 };
        let item = SHBrowseForFolderW(&info);
        let ok = !item.is_null() && SHGetPathFromIDListW(item, text.as_mut_ptr()) != 0;
        CoTaskMemFree(item.cast());
        if com >= 0 {
            CoUninitialize();
        }
        if !ok {
            return Err("cancelled");
        }
    }
    let end = text.iter().position(|c| *c == 0).ok_or("path")?;
    let path = PathBuf::from(String::from_utf16(&text[..end]).map_err(|_| "path")?);
    let probe = path.join(format!(".iptvcraft-{}", std::process::id()));
    fs::write(&probe, b"").map_err(|_| "disk")?;
    fs::remove_file(probe).map_err(|_| "disk")?;
    Ok(path)
}
pub(crate) fn path(root: &Path, id: &str) -> Result<PathBuf> {
    let (key, ext) = id.split_once('.').ok_or("file")?;
    if key.len() != 32
        || !key.bytes().all(|b| b.is_ascii_hexdigit())
        || !matches!(
            ext,
            "mp4" | "webm" | "wav" | "mp3" | "ts" | "mkv" | "png" | "jpg"
        )
    {
        return Err("file");
    }
    let name = format!("craft-{id}");
    let dirs = folders(root);
    // Existing files stay reachable after the user selects another folder.
    let p = dirs
        .iter()
        .map(|d| d.join(&name))
        .find(|p| p.exists() || p.with_extension("part").exists())
        .unwrap_or_else(|| dirs[0].join(&name));
    crate::profile::normal(p.parent().ok_or("disk")?).map_err(|_| "disk")?;
    for file in [&p, &p.with_extension("part"), &p.with_extension("etag")] {
        if file.try_exists().map_err(|_| "disk")? {
            crate::profile::normal(file).map_err(|_| "disk")?
        }
    }
    Ok(p)
}
pub struct Transfer {
    target: PathBuf,
    part: PathBuf,
    output: Option<fs::File>,
    offset: u64,
    expected: Option<u64>,
    validator: String,
}
impl Transfer {
    pub(super) fn new(root: &Path, id: &str, recording: bool) -> Result<Self> {
        let target = path(root, id)?;
        if target.exists() {
            return Err("exists");
        }
        let part = target.with_extension("part");
        let validator = fs::read_to_string(target.with_extension("etag")).unwrap_or_default();
        let offset = if !recording
            && validator.starts_with('"')
            && validator.ends_with('"')
            && !validator.chars().any(char::is_control)
        {
            part.metadata().map_or(0, |m| m.len())
        } else {
            0
        };
        Ok(Self {
            target,
            part,
            output: None,
            offset,
            expected: None,
            validator,
        })
    }
    pub(super) fn headers(&self) -> String {
        if self.offset > 0 {
            format!(
                "Range: bytes={}-\r\nIf-Range: {}\r\n",
                self.offset, self.validator
            )
        } else {
            String::new()
        }
    }
    pub(super) fn start(&mut self, request: &Handle, status: u32) -> Result<()> {
        let field = |key| header(request, key);
        let tag = field(WINHTTP_QUERY_ETAG).unwrap_or_default();
        self.expected = field(WINHTTP_QUERY_CONTENT_LENGTH).and_then(|s| s.parse::<u64>().ok());
        if status == 206 {
            let range = field(WINHTTP_QUERY_CONTENT_RANGE).ok_or("range")?;
            if self.offset == 0
                || tag != self.validator
                || !range.starts_with(&format!("bytes {}-", self.offset))
            {
                return Err("range");
            }
            let total = range
                .split('/')
                .next_back()
                .and_then(|n| n.parse().ok())
                .ok_or("range")?;
            if self.expected.and_then(|n| n.checked_add(self.offset)) != Some(total) {
                return Err("range");
            }
            self.expected = Some(total);
        } else if status == 200 {
            self.offset = 0;
        } else {
            return Err("http");
        }
        let file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .append(self.offset > 0)
            .truncate(self.offset == 0)
            .open(&self.part)
            .map_err(|_| "disk")?;
        if file.metadata().map_err(|_| "disk")?.len() != self.offset {
            return Err("range");
        }
        fs::write(self.target.with_extension("etag"), tag).map_err(|_| "disk")?;
        self.output = Some(file);
        Ok(())
    }
    pub(super) fn write(&mut self, buf: &[u8]) -> Result<()> {
        self.output
            .as_mut()
            .ok_or("disk")?
            .write_all(buf)
            .map_err(|_| "disk")
    }
    pub(super) fn finish(mut self, stopped: bool) -> Result<Value> {
        let file = self.output.take().ok_or("empty")?;
        file.sync_all().map_err(|_| "disk")?;
        let size = file.metadata().map_err(|_| "disk")?.len();
        drop(file);
        if size == 0 || (!stopped && self.expected.is_some_and(|n| n != size)) {
            return Err("incomplete");
        }
        fs::rename(&self.part, &self.target).map_err(|_| "disk")?;
        let _ = fs::remove_file(self.target.with_extension("etag"));
        Ok(json!(size))
    }
}
pub(super) fn file(root: &Path, id: &str, op: &str) -> Result<Value> {
    let p = path(root, id)?;
    match op {
        "stat" => Ok(
            json!({"complete":p.metadata().ok().filter(|m|m.is_file()).map(|m|m.len()),"partial":p.with_extension("part").metadata().map_or(0,|m|m.len())}),
        ),
        "remove" => {
            for f in [&p, &p.with_extension("part"), &p.with_extension("etag")] {
                if f.exists() {
                    fs::remove_file(f).map_err(|_| "disk")?
                }
            }
            Ok(json!(true))
        }
        "reveal" if p.is_file() => {
            std::process::Command::new(
                std::env::var_os("SystemRoot")
                    .map(PathBuf::from)
                    .ok_or("shell")?
                    .join("explorer.exe"),
            )
            .arg("/select,")
            .arg(&p)
            .spawn()
            .map_err(|_| "shell")?;
            Ok(json!(true))
        }
        _ => Err("file"),
    }
}
pub fn serve(root: &Path, req: tauri::http::Request<Vec<u8>>) -> tauri::http::Response<Vec<u8>> {
    use tauri::http::Response;
    let error = |code| Response::builder().status(code).body(vec![]).unwrap();
    let id = req.uri().path().trim_start_matches('/');
    let Ok(p) = path(root, id) else {
        return error(404);
    };
    let Ok(mut f) = fs::File::open(&p) else {
        return error(404);
    };
    let size = f.metadata().map_or(0, |m| m.len());
    if size == 0 {
        return error(404);
    }
    let mime = match p.extension().and_then(|s| s.to_str()) {
        Some("png") => "image/png",
        Some("jpg") => "image/jpeg",
        Some("wav") => "audio/wav",
        Some("mp3") => "audio/mpeg",
        Some("webm") => "video/webm",
        Some("ts") => "video/mp2t",
        Some("mkv") => "video/x-matroska",
        _ => "video/mp4",
    };
    let mut response = Response::builder()
        .header("Content-Type", mime)
        .header("X-Content-Type-Options", "nosniff")
        .header("Cache-Control", "no-store")
        .header("Accept-Ranges", "bytes");
    let mut start = 0;
    let mut end = size - 1;
    if let Some(range) = req.headers().get("Range") {
        let Some((a, b)) = range
            .to_str()
            .ok()
            .and_then(|s| s.strip_prefix("bytes="))
            .and_then(|v| v.split_once('-'))
        else {
            return error(416);
        };
        start = a.parse().unwrap_or(size);
        end = end
            .min(b.parse().unwrap_or(end))
            .min(start.saturating_add(4194303));
        if start > end {
            return error(416);
        }
        response = response
            .status(206)
            .header("Content-Range", format!("bytes {start}-{end}/{size}"));
    }
    let length = end - start + 1;
    if length > 32 * 1024 * 1024 {
        return error(413);
    }
    let mut data = vec![0; length as usize];
    if f.seek(SeekFrom::Start(start)).is_err() || f.read_exact(&mut data).is_err() {
        return error(500);
    }
    response
        .header("Content-Length", length)
        .body(data)
        .unwrap()
}
