//! Verify bundled code on first use by each new process or module load.
//! User-selected programs outside Runtime remain explicit trust decisions.
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
};

type R<T> = Result<T, &'static str>;
const BAD: &str = "Runtime integrity check failed";
const PINS: &str = include_str!("../runtime-pins.json");

fn walk(dir: &Path, base: &str, files: &mut Vec<String>, remaining: &mut usize) -> io::Result<()> {
    if base.len() > 1024 {
        return Err(io::Error::other(BAD));
    }
    for entry in fs::read_dir(dir)? {
        let e = entry?;
        *remaining = remaining
            .checked_sub(1)
            .ok_or_else(|| io::Error::other(BAD))?;
        let name = e
            .file_name()
            .into_string()
            .map_err(|_| io::Error::other(BAD))?;
        let key = format!("{base}{name}");
        let meta = e.path().symlink_metadata()?;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(io::Error::other(BAD));
        }
        if meta.is_dir() {
            walk(&e.path(), &format!("{key}/"), files, remaining)?
        } else {
            files.push(key)
        }
    }
    Ok(())
}
fn root() -> R<PathBuf> {
    Ok(std::env::current_exe()
        .map_err(|_| BAD)?
        .with_file_name("Runtime"))
}
fn digest(path: &Path) -> R<[u8; 32]> {
    let mut file = fs::File::open(path).map_err(|_| BAD)?;
    if file.metadata().map_err(|_| BAD)?.len() > 512 * 1024 * 1024 {
        return Err(BAD);
    }
    let mut buf = vec![0; 65536];
    let mut digest = Sha256::new();
    loop {
        let n = file.read(&mut buf).map_err(|_| BAD)?;
        if n == 0 {
            return Ok(digest.finalize().into());
        }
        digest.update(&buf[..n]);
    }
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
/// The license of MPV lets people use their own build of the library. Runtime/own-mpv.txt, written by
/// Tools/Use own MPV.cmd, names the SHA-256 of that one file. Any other change is still refused.
fn own(base: &Path, dll: &Path) -> R<()> {
    let list = base.join("own-mpv.txt");
    let meta = list.symlink_metadata().map_err(|_| BAD)?;
    if !meta.is_file() || meta.file_attributes() & 0x400 != 0 || meta.len() > 4096 {
        return Err(BAD);
    }
    let text = fs::read_to_string(&list).map_err(|_| BAD)?;
    let sum = hex(&digest(dll)?);
    if text.split_whitespace().any(|w| w.eq_ignore_ascii_case(&sum)) {
        Ok(())
    } else {
        Err(BAD)
    }
}
fn check(dir: &Path, group: &str, files: &[String]) -> R<()> {
    let pins: serde_json::Value = serde_json::from_str(PINS).map_err(|_| BAD)?;
    let pin = if group == "import-runtime"
        && files.len() as u64 == pins["import-compact"][0].as_u64().unwrap_or(0)
    {
        &pins["import-compact"]
    } else {
        &pins[group]
    };
    if pin[0].as_u64() != Some(files.len() as u64) {
        return Err(BAD);
    }
    let mut h = Sha256::new();
    for name in files {
        let sum = digest(&dir.join(name))?;
        h.update(name.as_bytes());
        h.update([0]);
        h.update(sum);
    }
    if pin[1] != hex(&h.finalize()) {
        return Err(BAD);
    }
    Ok(())
}
/// People extract a new version over the old one. Remove what older packages had and this one replaced,
/// or the leftovers would look like foreign files. The list is fixed and names nothing else.
pub fn tidy() {
    let Ok(base) = root() else { return };
    if crate::profile::normal(&base).is_err() {
        return;
    }
    for name in include_str!("../retired.txt").lines() {
        let path = base.join(name);
        let Ok(meta) = path.symlink_metadata() else {
            continue;
        };
        // Never through a link.
        let mut parent = path.parent();
        while let Some(p) = parent.filter(|p| p.starts_with(&base) && *p != base) {
            if crate::profile::normal(p).is_err() {
                return;
            }
            parent = p.parent();
        }
        if meta.file_attributes() & 0x400 != 0 {
            continue;
        }
        let _ = if meta.is_dir() {
            fs::remove_dir_all(&path)
        } else {
            fs::remove_file(&path)
        };
    }
}
pub fn verify(group: &str) -> R<()> {
    let base = root()?;
    let dir = if group == "import-runtime" {
        base.with_file_name(group)
    } else {
        crate::profile::normal(&base).map_err(|_| BAD)?;
        base.join(if group == "Embedded" { "MPV" } else { group })
    };
    crate::profile::normal(&dir).map_err(|_| BAD)?;
    let mut files = Vec::new();
    walk(&dir, "", &mut files, &mut 2048).map_err(|_| BAD)?;
    files.sort();
    // Chromium creates this plain log before the migration app initializes.
    // walk() still rejects reparse points, including for the log.
    if group == "import-runtime" {
        files.retain(|n| n != "debug.log");
    }
    if group == "Hosted" {
        files.retain(|n| n != "cloudflared.exe")
    }
    if group == "MPV" || group == "Embedded" {
        // What mpv.exe leaves when somebody opens it directly. The app itself never reads these.
        files.retain(|n| {
            n != "portable_config/playback-status.txt"
                && !n
                    .strip_prefix("portable_config/cache/shader_")
                    .is_some_and(|h| h.len() == 16 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        });
        let dll = "libmpv-2.dll".to_string();
        if group == "Embedded" || files.contains(&dll) {
            check(&dir, "Embedded", &[dll.clone()]).or_else(|_| own(&base, &dir.join(&dll)))?;
            files.retain(|n| *n != dll);
        }
        if group == "Embedded" && files.is_empty() {
            return Ok(());
        }
        return check(&dir, "MPV", &files);
    }
    check(&dir, group, &files)
}
pub fn optional(group: &str) -> R<()> {
    let root = root()?;
    let dir = if group == "import-runtime" {
        root.with_file_name(group)
    } else {
        root.join(group)
    };
    if dir.try_exists().map_err(|_| BAD)? {
        if group == "MPV" && !dir.join("mpv.exe").exists() {
            verify("Embedded")
        } else {
            verify(group)
        }
    } else {
        Ok(())
    }
}
pub fn all(complete: bool) -> R<()> {
    if complete && !root()?.join("MPV/libmpv-2.dll").is_file() {
        return Err(BAD);
    }
    for group in ["MPV", "VLC", "Hosted", "FFmpeg", "import-runtime"] {
        // VLC and the import helper are not part of the package. Copies of older ones are still checked.
        if complete && !["VLC", "import-runtime"].contains(&group) {
            verify(group)?
        } else {
            optional(group)?
        }
    }
    Ok(())
}
