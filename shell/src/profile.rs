use crate::library;
use std::{
    env, fs,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub fn normal(p: &Path) -> Result<()> {
    if p.symlink_metadata()?.file_attributes() & 0x400 != 0 {
        return Err("Reparse point refused".into());
    }
    Ok(())
}
pub fn dir(p: &Path) -> Result<()> {
    if !p.try_exists()? {
        fs::create_dir(p)?
    }
    normal(p)
}
/// WebView2 can hold profile files briefly after the window has closed.
fn patient<T>(mut attempt: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    for _ in 0..50 {
        match attempt() {
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32)) => {
                std::thread::sleep(std::time::Duration::from_millis(100))
            }
            done => return done,
        }
    }
    attempt()
}
/// Copy a closed tree. Files that change or stay locked during browser shutdown
/// restart the copy, so a finished copy is always from one quiet pass.
fn copy(from: &Path, to: &Path) -> Result<()> {
    if to.symlink_metadata().is_ok() {
        return Err("Copy target exists".into());
    }
    for _ in 0..24 {
        match tree(from, to) {
            Err(e) if e.is::<std::io::Error>() && from.try_exists()? => {}
            done => return done,
        }
        if to.is_dir() {
            fs::remove_dir_all(to)?
        } else if to.exists() {
            fs::remove_file(to)?
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    tree(from, to)
}
fn tree(from: &Path, to: &Path) -> Result<()> {
    normal(from)?;
    if from.is_dir() {
        fs::create_dir(to)?;
        for e in fs::read_dir(from)? {
            let e = e?;
            tree(&e.path(), &to.join(e.file_name()))?
        }
    } else {
        let mut input = fs::OpenOptions::new().read(true).share_mode(0).open(from)?;
        let mut output = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(to)?;
        std::io::copy(&mut input, &mut output)?;
        output.sync_all()?;
    }
    Ok(())
}
/// The library. A folder of an earlier version or of the old application still has the former name.
pub fn db(data: &Path) -> PathBuf {
    let (own, old) = (data.join("databases/iptvcraft.db"), data.join("databases/iptvnator.db"));
    if !own.exists() && old.exists() {
        old
    } else {
        own
    }
}
/// Gives the library its present name before anything opens it. When that fails it stays usable as it is.
pub fn settle(data: &Path) -> PathBuf {
    let old = db(data);
    let own = old.with_file_name("iptvcraft.db");
    if old != own && normal(&old).is_ok() {
        // Everything that waits in the write-ahead log goes into the file first.
        let whole = crate::db::Db::open(&old).is_ok_and(|d| d.one("PRAGMA wal_checkpoint(TRUNCATE)", &[]).is_ok_and(|v| v == 0));
        let rest = |e: &str| old.with_extension(format!("db-{e}"));
        let empty = |e: &str| fs::metadata(rest(e)).map_or(true, |m| m.len() == 0);
        if whole && empty("wal") && empty("journal") && fs::rename(&old, &own).is_ok() {
            for e in ["wal", "shm", "journal"] {
                let _ = fs::remove_file(rest(e));
            }
        }
    }
    db(data)
}
fn closed(data: &Path) -> Result<()> {
    normal(data)?;
    normal(&data.join("databases"))?;
    normal(&db(data))?;
    for ext in ["wal", "journal"] {
        let f = db(data).with_extension(format!("db-{ext}"));
        if f.try_exists()? && f.metadata()?.len() > 0 {
            return Err("Pending WAL or journal. Close and checkpoint the source first.".into());
        }
    }
    Ok(())
}
fn legacy(source: &Path, stage: &Path) -> Result<()> {
    closed(source)?;
    fs::create_dir(stage)?;
    fs::create_dir(stage.join("databases"))?;
    copy(&db(source), &db(stage))?;
    closed(source)?;
    library::prepare(&db(stage), false)?;
    let profile = source.join("Profile");
    if profile.try_exists()? {
        normal(&profile)?;
        let tmp = stage.with_extension("browser");
        fs::create_dir(&tmp)?;
        for name in ["Local Storage", "IndexedDB", "config.json"] {
            let p = profile.join(name);
            if p.try_exists()? {
                copy(&p, &tmp.join(name))?
            }
        }
        let config = tmp.join("config.json");
        if config.try_exists()? {
            let value: serde_json::Value = serde_json::from_slice(&fs::read(&config)?)?;
            if !value.is_object() {
                return Err("Invalid profile configuration".into());
            }
            fs::create_dir(stage.join("Profile"))?;
            fs::rename(config, stage.join("Profile/config.json"))?;
        }
        if tmp.join("Local Storage").exists() || tmp.join("IndexedDB").exists() {
            let tool = env::current_exe()?
                .parent()
                .ok_or("No application root")?
                .join("import-runtime/IPTVCraft-Import.exe");
            crate::integrity::verify("import-runtime")?;
            let status = Command::new(tool)
                .arg("--lang=en-US")
                .arg("--disable-logging")
                .arg(format!("--log-file={}", tmp.join("import.log").display()))
                .env_remove("NODE_OPTIONS")
                .env_remove("NODE_PATH")
                .stderr(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .arg(format!("--user-data-dir={}", tmp.display()))
                .env_remove("ELECTRON_RUN_AS_NODE")
                .status()?;
            if !status.success() {
                return Err("Browser export failed".into());
            }
            let storage = tmp.join("storage.json");
            let value: serde_json::Value = serde_json::from_slice(&fs::read(&storage)?)?;
            if !value["local"].is_array() || !value["databases"].is_array() {
                return Err("Invalid browser export".into());
            }
            fs::rename(storage, stage.join("pending.json"))?;
        }
        // Only remove this freshly created private staging sibling.
        if tmp.parent() != stage.parent()
            || !tmp
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("stage-")
        {
            return Err("Invalid stage".into());
        }
        normal(&tmp)?;
        fs::remove_dir_all(tmp)?;
    }
    Ok(())
}
// The digest covers relative names and bytes, including browser data.
fn digest(root: &Path) -> Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    fn walk(dir: &Path, h: &mut Sha256) -> Result<()> {
        normal(dir)?;
        let mut entries = fs::read_dir(dir)?.collect::<std::io::Result<Vec<_>>>()?;
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let p = entry.path();
            normal(&p)?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| "Invalid name")?;
            h.update((name.len() as u64).to_le_bytes());
            h.update(name.as_bytes());
            if p.is_dir() {
                h.update([1]);
                walk(&p, h)?;
            } else {
                h.update([2]);
                let mut file = fs::File::open(p)?;
                h.update(file.metadata()?.len().to_le_bytes());
                let mut buf = vec![0; 65536];
                loop {
                    let n = file.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    h.update(&buf[..n]);
                }
            }
        }
        h.update(0u64.to_le_bytes());
        Ok(())
    }
    let mut hash = Sha256::new();
    walk(root, &mut hash)?;
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}
fn unique(root: &Path, label: &str) -> PathBuf {
    root.join(format!(
        "{label}-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ))
}
/// Profile named in Data/default-profile.txt, if that file exists.
pub fn preferred(root: &Path) -> Result<Option<String>> {
    let file = root.join("default-profile.txt");
    if !file.try_exists()? {
        return Ok(None);
    }
    normal(&file)?;
    let mut name = String::new();
    std::io::Read::read_to_string(
        &mut std::io::Read::take(fs::File::open(file)?, 256),
        &mut name,
    )?;
    Ok(Some(name.trim().to_owned()))
}
pub fn select(root: &Path, name: Option<&str>) -> Result<PathBuf> {
    dir(root)?;
    let Some(name) = name else {
        return Ok(root.to_owned());
    };
    if name.is_empty()
        || name.len() > 64
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
    {
        return Err("Invalid profile".into());
    }
    let profiles = root.join("Profiles");
    dir(&profiles)?;
    let p = profiles.join(format!("user-{name}"));
    dir(&p)?;
    Ok(p)
}
pub fn activate(root: &Path, args: &[String]) -> Result<Option<PathBuf>> {
    let active = root.join("active");
    let previous = root.join("previous");
    if !active.try_exists()? && previous.try_exists()? {
        normal(&previous)?;
        fs::rename(&previous, &active)?;
    }
    if active.try_exists()? {
        normal(&active)?
    }
    let stage = unique(root, "stage");
    match args.first().map(String::as_str) {
        None => return Ok(Some(active)),
        Some("--reset") if args.len() == 1 => {
            println!("Reset cancelled");
            return Ok(None);
        }
        Some("--reset-confirmed") if args.len() == 1 => {
            fs::create_dir(&stage)?;
            fs::create_dir(stage.join("databases"))?;
            library::prepare(&db(&stage), true)?;
        }
        Some("--import") if args.len() == 2 => {
            let source = Path::new(&args[1]).canonicalize()?;
            let target = root.canonicalize()?;
            if source.starts_with(&target) || target.starts_with(&source) {
                return Err("Overlapping profiles".into());
            }
            legacy(&source, &stage)?;
        }
        Some("--backup") if args.len() == 1 => {
            normal(&db(&active))?;
            library::settle(&db(&active))?;
            closed(&active)?;
            copy(&active, &stage)?;
            library::prepare(&db(&stage), false)?;
            let backup = unique(root, "backup");
            fs::write(backup.with_extension("sha256"), digest(&stage)?)?;
            fs::rename(stage, &backup)?;
            println!("{}", backup.file_name().unwrap().to_string_lossy());
            return Ok(None);
        }
        Some("--restore") if args.len() == 2 => {
            let id = &args[1];
            if !id
                .strip_prefix("backup-")
                .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            {
                return Err("Invalid backup".into());
            }
            let source = root.join(id);
            closed(&source)?;
            copy(&source, &stage)?;
            if digest(&stage)? != fs::read_to_string(source.with_extension("sha256"))? {
                return Err("Corrupt backup".into());
            }
            library::prepare(&db(&stage), false)?;
        }
        Some("--rollback") if args.len() == 1 => {
            normal(&db(&previous))?;
            library::settle(&db(&previous))?;
            closed(&previous)?;
            copy(&previous, &stage)?;
            library::prepare(&db(&stage), false)?;
        }
        _ => return Err("Unknown maintenance operation".into()),
    }
    let counts = library::counts(&db(&stage))?;
    if previous.try_exists()? {
        let history = unique(root, "history");
        patient(|| fs::rename(&previous, &history))?
    }
    if active.try_exists()? {
        patient(|| fs::rename(&active, &previous))?
    }
    if let Err(e) = fs::rename(stage, &active) {
        if previous.try_exists()? {
            fs::rename(&previous, &active)?
        }
        return Err(e.into());
    }
    println!("{counts}");
    Ok(None)
}

// Stage in the same directory so a failed write cannot truncate the old file.
pub fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let dir = path
        .parent()
        .ok_or_else(|| std::io::Error::other("directory"))?;
    let tmp = unique(dir, ".iptvcraft-write");
    let mut out = fs::File::create_new(&tmp)?;
    let result = out.write_all(bytes).and_then(|_| out.sync_all());
    drop(out);
    let result = result.and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}
#[test]
fn interrupted_replace_preserves_old_file() {
    let dir = unique(&std::env::temp_dir(), "iptvcraft-replace");
    fs::create_dir(&dir).unwrap();
    let file = dir.join("test");
    fs::write(&file, b"old").unwrap();
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&file)
        .unwrap();
    assert!(replace(&file, b"new").is_err());
    drop(held);
    assert_eq!(fs::read(&file).unwrap(), b"old");
    replace(&file, b"new").unwrap();
    assert_eq!(fs::read(&file).unwrap(), b"new");
    fs::remove_file(file).unwrap();
    fs::remove_dir(dir).unwrap();
}
