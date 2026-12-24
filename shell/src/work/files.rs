//! Finished downloads and recordings on disk, and the identity of archive files.
use super::Work;
use crate::{db::R, desk::js_text};
use serde_json::{json, Value};
use std::{
    fs::{File, OpenOptions},
    io::{Error, ErrorKind},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle, process::CommandExt},
    path::{Path, PathBuf},
    time::Duration,
};
use windows_sys::Win32::Storage::FileSystem::*;

const MEDIA: [&str; 36] = [
    "3g2", "3gp", "aac", "aiff", "alac", "ape", "asf", "avi", "divx", "flac", "flv", "m2ts", "m3u", "m3u8", "m4a", "m4s", "m4v", "mkv", "mov", "mp3", "mp4", "mpd", "mpeg", "mpg", "mts", "oga", "ogg", "ogv", "opus", "rm", "rmvb", "ts", "vob", "wav", "webm", "wma",
];
pub fn is_media(file: &str) -> bool {
    Path::new(file).extension().and_then(|e| e.to_str()).map(str::to_lowercase).is_some_and(|e| e == "wmv" || MEDIA.contains(&e.as_str()))
}
/// Volume, number and birth of a file. Another file with the same name has another one.
#[derive(Clone, Debug, PartialEq)]
pub struct Ident {
    dev: String,
    ino: String,
    born: f64,
}
impl Ident {
    pub fn json(&self) -> Value {
        json!({"dev":self.dev,"ino":self.ino,"birthtimeMs":self.born})
    }
    pub fn read(v: &Value) -> Option<Self> {
        let n = |v: &Value| Some(js_text(v)).filter(|t| t.parse::<u64>().is_ok());
        Some(Ident { dev: n(&v["dev"])?, ino: n(&v["ino"])?, born: v["birthtimeMs"].as_f64().filter(|b| *b > 0.)? })
    }
    pub fn of(f: &File) -> std::io::Result<Self> {
        let mut i = BY_HANDLE_FILE_INFORMATION::default();
        if unsafe { GetFileInformationByHandle(f.as_raw_handle() as _, &mut i) } == 0 {
            return Err(Error::last_os_error());
        }
        let t = (i.ftCreationTime.dwHighDateTime as u64) << 32 | i.ftCreationTime.dwLowDateTime as u64;
        let ns = (t as i128 - 116_444_736_000_000_000) * 100;
        Ok(Ident {
            dev: i.dwVolumeSerialNumber.to_string(),
            ino: ((i.nFileIndexHigh as u64) << 32 | i.nFileIndexLow as u64).to_string(),
            born: (ns / 1_000_000_000) as f64 * 1000. + (ns % 1_000_000_000) as f64 / 1e6,
        })
    }
}
/// Opens the entry itself, never what a link points to.
fn entry(p: &Path, access: u32) -> std::io::Result<File> {
    OpenOptions::new().access_mode(access | FILE_READ_ATTRIBUTES).share_mode(7).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS).open(p)
}
/// Size and identity of a plain file.
pub fn look(p: &Path) -> std::io::Result<(u64, Ident)> {
    let f = entry(p, 0)?;
    let m = f.metadata()?;
    if !m.is_file() {
        return Err(Error::new(ErrorKind::InvalidData, "Not a regular file"));
    }
    Ok((m.len(), Ident::of(&f)?))
}
/// Removes a file only if it is still the one that was meant. False when another file is there.
pub fn remove_same(p: &Path, id: &Ident) -> std::io::Result<bool> {
    let f = match entry(p, DELETE) {
        Err(e) if missing(&e) => return Ok(true),
        f => f?,
    };
    if !f.metadata()?.is_file() || Ident::of(&f)? != *id {
        return Ok(false);
    }
    let on = FILE_DISPOSITION_INFO { DeleteFile: true };
    if unsafe { SetFileInformationByHandle(f.as_raw_handle() as _, FileDispositionInfo, (&on as *const FILE_DISPOSITION_INFO).cast(), size_of::<FILE_DISPOSITION_INFO>() as u32) } == 0 {
        return Err(Error::last_os_error());
    }
    Ok(true)
}
pub fn missing(e: &Error) -> bool {
    matches!(e.raw_os_error(), Some(2 | 3 | 267))
}
pub fn remove(p: &Path) -> std::io::Result<()> {
    std::fs::remove_file(p).or_else(|e| if missing(&e) { Ok(()) } else { Err(e) })
}
fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}
/// Gives a file its final name. Never replaces another file.
pub fn promote(from: &Path, to: &Path) -> std::io::Result<()> {
    if unsafe { MoveFileExW(wide(from).as_ptr(), wide(to).as_ptr(), MOVEFILE_WRITE_THROUGH) } == 0 {
        return Err(Error::last_os_error());
    }
    Ok(())
}
/// Free bytes for this account.
pub fn space(dir: &Path) -> std::io::Result<u64> {
    let mut n = 0;
    if unsafe { GetDiskFreeSpaceExW(wide(dir).as_ptr(), &mut n, std::ptr::null_mut(), std::ptr::null_mut()) } == 0 {
        return Err(Error::last_os_error());
    }
    Ok(n)
}
pub fn part(p: &str) -> PathBuf {
    PathBuf::from(format!("{p}.part"))
}
/// Some(true) here, Some(false) gone, None when the disk does not answer in time.
pub fn here(p: &str) -> Option<bool> {
    if p.is_empty() {
        return Some(false);
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let p = PathBuf::from(p);
    std::thread::spawn(move || tx.send(p.symlink_metadata()));
    match rx.recv_timeout(Duration::from_secs(1)).ok()? {
        Ok(m) => Some(m.is_file()),
        Err(e) if missing(&e) => Some(false),
        Err(_) => None,
    }
}
fn shell(verb: &str, file: &str, args: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let w = |t: &str| t.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let r = unsafe { ShellExecuteW(std::ptr::null_mut(), w(verb).as_ptr(), w(file).as_ptr(), w(args).as_ptr(), std::ptr::null(), SW_SHOWNORMAL) } as isize;
    if r > 32 { Ok(()) } else { Err(format!("Windows could not open the file ({r})")) }
}
/// The only web address that the app hands to the browser, never one of a page or provider.
pub const TIP: &str = "https://ko-fi.com/supa019";
pub fn tip() {
    let _ = shell("open", TIP, "");
}
impl Work {
    /// Only files of the library can be opened, never a path of the page alone.
    pub fn show_file(&self, table: &str, play: bool, path: &Value) -> R<Value> {
        let no = |e: &str| Ok(json!({"error":e,"success":false}));
        let p = path.as_str().unwrap_or("");
        if play && table == "downloads" && !is_media(p) {
            return no("Unsupported download media type");
        }
        let known = !p.is_empty() && self.desk.reader()?.one(&format!("SELECT count(*) FROM {table} WHERE file_path=?"), &[json!(p)])? != 0;
        if !known || here(p) == Some(false) {
            return no("File not found");
        }
        let p = std::path::absolute(p)?.to_string_lossy().into_owned();
        if play {
            return match shell("open", &p, "") {
                Ok(()) => Ok(json!({"success":true})),
                Err(_) if here(&p) == Some(false) => no("File not found"),
                Err(e) => no(&e),
            };
        }
        let mut c = std::process::Command::new(PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("explorer.exe"));
        c.raw_arg(format!("/select,\"{p}\"")).spawn()?;
        Ok(json!({"success":true}))
    }
}
#[test]
fn identity() {
    let d = std::env::temp_dir().join(format!("iptvcraft-ident-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let (a, b) = (d.join("a.ts"), d.join("b.ts"));
    std::fs::write(&a, b"abc").unwrap();
    let (n, id) = look(&a).unwrap();
    assert_eq!((n, Ident::read(&id.json())), (3, Some(id.clone())));
    promote(&a, &b).unwrap();
    assert_eq!(look(&b).unwrap().1, id);
    std::fs::write(&a, b"other").unwrap();
    assert!(promote(&a, &b).is_err());
    assert!(!remove_same(&a, &id).unwrap() && a.exists());
    assert!(remove_same(&b, &id).unwrap() && !b.exists());
    assert!(is_media("x.WMV") && !is_media("x.exe") && !is_media("ts"));
    assert!(space(&d).unwrap() > 0);
    std::fs::remove_dir_all(d).unwrap();
}
