// Setup and removal of IPTVCraft for one Windows user. No administrator rights, no services, no downloads.
// The app keeps its Data folder beside its program, so both work in a folder that the user may write to.
#![cfg_attr(not(feature = "pack"), windows_subsystem = "windows")]
#![cfg_attr(feature = "pack", allow(dead_code))]
mod win;
use std::{
    env, fs, io,
    path::{Component, Path, PathBuf},
};
pub const VERSION: &str = env!("IPTVCRAFT_VERSION");
const EXE: &str = "IPTVCraft.exe";
const REMOVER: &str = "Uninstall.exe";
/// Written by Tools/Use own MPV.cmd. An update brings the original library back.
#[cfg(not(feature = "pack"))]
const OWN: &str = "Runtime/own-mpv.txt";
const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\IPTVCraft";
type Done<T> = Result<T, String>;

/// A name of a list becomes a path only if it stays inside the folder.
fn inside(name: &str) -> bool {
    !name.is_empty() && !name.contains(':') && Path::new(name).components().all(|c| matches!(c, Component::Normal(_)))
}
/// The files that the packages in this folder brought along.
fn listed(dir: &Path) -> Vec<String> {
    let mut all = vec![];
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with("Manifest") && name.ends_with(".tsv") {
            let text = fs::read_to_string(e.path()).unwrap_or_default();
            all.extend(text.lines().filter_map(|l| l.split('\t').nth(2)).filter(|n| inside(n)).map(String::from));
            all.push(name);
        }
    }
    all
}
/// A program that runs cannot be opened for writing.
fn busy(dir: &Path, names: &[String]) -> bool {
    names.iter().filter(|n| n.ends_with(".exe") || n.ends_with(".dll")).any(|n| {
        matches!(fs::OpenOptions::new().write(true).open(dir.join(n)), Err(e) if e.raw_os_error() == Some(32))
    })
}
/// Virus scanners hold new files for a moment.
fn patient<T>(mut f: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for _ in 0..40 {
        match f() {
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32)) => std::thread::sleep(std::time::Duration::from_millis(100)),
            r => return r,
        }
    }
    f()
}
/// Removes files and then the folders that became empty. Anything else in them stays.
fn clear(dir: &Path, names: &[String]) -> Vec<String> {
    let mut left = vec![];
    let mut folders = std::collections::BTreeSet::new();
    for n in names {
        match patient(|| fs::remove_file(dir.join(n))) {
            Err(e) if !matches!(e.kind(), io::ErrorKind::NotFound) => left.push(n.clone()),
            _ => {}
        }
        folders.extend(Path::new(n).ancestors().skip(1).filter(|p| !p.as_os_str().is_empty()).map(PathBuf::from));
    }
    for f in folders.iter().rev() {
        let _ = fs::remove_dir(dir.join(f));
    }
    left
}
fn option(name: &str) -> bool {
    env::args().skip(1).any(|a| a.eq_ignore_ascii_case(name))
}
fn same(a: &Path, b: &Path) -> bool {
    a.as_os_str().eq_ignore_ascii_case(b)
}
#[cfg(not(any(feature = "pack", feature = "payload")))]
/// The links of this installation. Links of the same name to another copy are left alone.
fn links() -> Vec<PathBuf> {
    [win::PROGRAMS, win::DESKTOP].iter().filter_map(win::known).flat_map(|d| [d.join("IPTVCraft.lnk"), d.join("IPTVCraft (installed).lnk")]).collect()
}

#[cfg(feature = "pack")]
fn main() {
    let a: Vec<_> = env::args().collect();
    let root = Path::new(&a[1]);
    let mut names = listed(root);
    names.push(REMOVER.into());
    names.sort_by_key(|n| std::cmp::Reverse(fs::metadata(root.join(n)).unwrap().len()));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let parts = std::sync::Mutex::new(vec![vec![]; names.len()]);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(n) = names.get(i) else { break };
                let raw = fs::read(root.join(n)).unwrap();
                let small = win::pack(&raw);
                assert!(win::unpack(&small, raw.len()).unwrap() == raw, "{n}");
                let mut b = (n.len() as u32).to_le_bytes().to_vec();
                b.extend(n.as_bytes());
                b.extend((raw.len() as u64).to_le_bytes());
                b.extend((small.len() as u64).to_le_bytes());
                b.extend(win::sha(&raw));
                b.extend(small);
                parts.lock().unwrap()[i] = b;
            });
        }
    });
    let all = parts.into_inner().unwrap().concat();
    fs::write(&a[2], &all).unwrap();
    println!("{} files, {} bytes", names.len(), all.len());
}

#[cfg(feature = "payload")]
mod setup {
    use super::*;
    use std::sync::atomic::Ordering::SeqCst;
    static FILES: &[u8] = include_bytes!(env!("IPTVCRAFT_PAYLOAD"));
    struct Entry {
        name: String,
        size: usize,
        sha: [u8; 32],
        data: &'static [u8],
    }
    fn entries() -> Vec<Entry> {
        let (mut p, mut all) = (FILES, vec![]);
        while !p.is_empty() {
            let mut take = |n: usize| {
                let (a, b) = p.split_at(n);
                p = b;
                a
            };
            let n = u32::from_le_bytes(take(4).try_into().unwrap()) as usize;
            let name = String::from_utf8(take(n).to_vec()).unwrap();
            let size = u64::from_le_bytes(take(8).try_into().unwrap()) as usize;
            let packed = u64::from_le_bytes(take(8).try_into().unwrap()) as usize;
            let sha = take(32).try_into().unwrap();
            all.push(Entry { name, size, sha, data: take(packed) });
        }
        all
    }
    /// Everything is written beside the old files first. Until then the old version stays complete.
    fn write(dir: &Path, all: &[Entry]) -> Done<()> {
        let fresh = |n: &str| dir.join(format!("{n}.new"));
        let total: usize = all.iter().map(|e| e.size).sum();
        let run = || -> Done<()> {
            let mut done = 0;
            for e in all {
                if win::STOP.load(SeqCst) {
                    return Err(String::new());
                }
                let data = win::unpack(e.data, e.size).filter(|d| win::sha(d) == e.sha).ok_or("This setup file is damaged. Download it again.")?;
                let to = fresh(&e.name);
                fs::create_dir_all(to.parent().unwrap()).and_then(|_| fs::write(&to, data)).map_err(|x| format!("{} could not be written.\n{x}", e.name))?;
                done += e.size;
                win::PART.store(done * 1000 / total.max(1), SeqCst);
            }
            Ok(())
        };
        let mut result = run();
        let old = listed(dir);
        if result.is_ok() && busy(dir, &old) {
            result = Err("IPTVCraft was opened in the meantime. Close it and run the setup again.".into());
        }
        if result.is_err() {
            let mut names: Vec<_> = all.iter().map(|e| e.name.clone() + ".new").collect();
            names.retain(|n| dir.join(n).exists());
            clear(dir, &names);
            for e in all {
                for p in Path::new(&e.name).ancestors().skip(1) {
                    let _ = fs::remove_dir(dir.join(p));
                }
            }
            return result;
        }
        for e in all {
            patient(|| fs::rename(fresh(&e.name), dir.join(&e.name))).map_err(|x| format!("{} could not be replaced. Run the setup again.\n{x}", e.name))?;
        }
        // Files that only the older version had.
        let mut gone: Vec<_> = old.into_iter().filter(|n| !n.starts_with("Manifest") && !all.iter().any(|e| e.name.eq_ignore_ascii_case(n))).filter(|n| !kept(dir, n)).collect();
        gone.push(OWN.into());
        clear(dir, &gone);
        Ok(())
    }
    /// The import add-on has its own list and stays.
    fn kept(dir: &Path, name: &str) -> bool {
        fs::read_to_string(dir.join("Manifest import.tsv")).is_ok_and(|t| t.lines().any(|l| l.split('\t').nth(2) == Some(name)))
    }
    fn register(dir: &Path, bytes: usize, desktop: bool) -> Done<()> {
        let exe = dir.join(EXE);
        let quoted = format!("\"{}\"", dir.join(REMOVER).display());
        win::set(KEY, "DisplayName", "IPTVCraft")?;
        win::set(KEY, "DisplayVersion", VERSION)?;
        win::set(KEY, "Publisher", "IPTVCraft")?;
        win::set(KEY, "DisplayIcon", &exe.display().to_string())?;
        win::set(KEY, "InstallLocation", &dir.display().to_string())?;
        win::set(KEY, "UninstallString", &quoted)?;
        win::set(KEY, "QuietUninstallString", &format!("{quoted} /S"))?;
        for (k, v) in [("EstimatedSize", (bytes / 1024) as u32), ("NoModify", 1), ("NoRepair", 1)] {
            win::number(KEY, k, v)?;
        }
        for (i, base) in [win::PROGRAMS, win::DESKTOP].iter().enumerate() {
            if i == 1 && !desktop {
                continue;
            }
            let Some(base) = win::known(base) else { continue };
            let mut link = base.join("IPTVCraft.lnk");
            if link.exists() && !win::target(&link).is_some_and(|t| same(&t, &exe)) {
                link = base.join("IPTVCraft (installed).lnk");
            }
            win::link(&link, &exe, dir)?;
        }
        Ok(())
    }
    /// The folder for a choice of the user, never one that holds other things.
    fn fit(chosen: &Path) -> Done<PathBuf> {
        // After a removal that kept the library only Data is left.
        let free = |p: &Path| fs::read_dir(p).map_or(true, |mut d| d.all(|e| e.is_ok_and(|e| e.file_name() == "Data")));
        let named = chosen.file_name().is_some_and(|n| n.eq_ignore_ascii_case("IPTVCraft"));
        let dir = if chosen.join(EXE).is_file() || (named && free(chosen)) { chosen.to_path_buf() } else { chosen.join("IPTVCraft") };
        if !dir.is_absolute() || !(dir.join(EXE).is_file() || free(&dir)) {
            return Err(format!("{} holds other files. Choose another folder.", dir.display()));
        }
        Ok(dir)
    }
    fn go(dir: &Path, quiet: bool, desktop: bool) -> Done<()> {
        let all = entries();
        if !all.iter().all(|e| inside(&e.name)) {
            return Err("This setup file is damaged. Download it again.".into());
        }
        while busy(dir, &listed(dir)) {
            if quiet {
                return Err("IPTVCraft is open".into());
            }
            if win::ask("IPTVCraft is still open", "Close it first, also with Exit in the menu of its icon beside the clock. Then choose Try again.", &["Try again"], None, None).0 != 0 {
                return Err(String::new());
            }
        }
        if quiet {
            write(dir, &all)?;
        } else {
            win::progress("Installing IPTVCraft", &dir.display().to_string(), || write(dir, &all))?;
        }
        register(dir, all.iter().map(|e| e.size).sum(), desktop)
    }
    pub fn main() -> Done<()> {
        let before = win::get(KEY, "InstallLocation").map(PathBuf::from).filter(|p| p.join(EXE).is_file());
        let usual = || win::known(&win::USER_PROGRAMS).map(|p| p.join("IPTVCraft")).ok_or("No folder for programs found");
        let wish = env::args().find_map(|a| a.strip_prefix("/D=").map(PathBuf::from));
        let mut dir = match wish {
            Some(p) => fit(&p)?,
            None => match before {
                Some(p) => p,
                None => usual()?,
            },
        };
        if option("/S") {
            return go(&fit(&dir)?, true, !option("/NODESKTOP"));
        }
        let mut desktop = true;
        loop {
            let update = dir.join(EXE).is_file();
            let text = format!(
                "Folder: {}\n\n{}",
                dir.display(),
                if update { "IPTVCraft is already there. It is updated, your library and settings stay." } else { "For your Windows account only. About 230 MB. No administrator rights needed." }
            );
            let (button, ticked) = win::ask(&format!("Install IPTVCraft {VERSION}"), &text, &[if update { "Update" } else { "Install" }, "Choose folder..."], Some(("Shortcut on the desktop", desktop)), None);
            desktop = ticked;
            match button {
                0 => match fit(&dir).and_then(|d| {
                    dir = d;
                    go(&dir, false, desktop)
                }) {
                    Ok(()) => break,
                    Err(e) if e.is_empty() => return Ok(()),
                    Err(e) => win::fail(&e),
                },
                1 => {
                    if let Some(p) = win::folder("Choose where IPTVCraft goes. Data, with your library, will be in the same folder.") {
                        match fit(&p) {
                            Ok(p) => dir = p,
                            Err(e) => win::fail(&e),
                        }
                    }
                }
                _ => return Ok(()),
            }
        }
        let hint = if win::webview() { "You find it in the Start menu." } else { "Windows still needs the Microsoft Edge WebView2 Runtime (x64) for it. Install it from microsoft.com, then open IPTVCraft." };
        if win::ask("IPTVCraft is installed", hint, &["Open IPTVCraft"], None, Some("Close")).0 == 0 {
            std::process::Command::new(dir.join(EXE)).current_dir(&dir).spawn().map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

/// Uninstall.exe lies beside the app and removes only what the lists of the packages name.
#[cfg(not(any(feature = "pack", feature = "payload")))]
mod setup {
    use super::*;
    use std::os::windows::process::CommandExt;
    pub fn main() -> Done<()> {
        let me = env::current_exe().map_err(|e| e.to_string())?;
        let dir = me.parent().unwrap().to_path_buf();
        let quiet = option("/S");
        let mut names = listed(&dir);
        if !dir.join(EXE).is_file() || !names.iter().any(|n| n == EXE) {
            return Err("IPTVCraft was not found beside this program.".into());
        }
        let mut data = false;
        if !quiet {
            let (button, ticked) = win::ask("Remove IPTVCraft?", &format!("Folder: {}\n\nYour library, settings and downloads stay in its Data folder unless you tick the box.", dir.display()), &["Remove"], Some(("Also delete my library, settings and downloads for good", false)), Some("Cancel"));
            if button != 0 {
                return Ok(());
            }
            data = ticked;
        }
        while busy(&dir, &names) {
            if quiet {
                return Err("IPTVCraft is open".into());
            }
            if win::ask("IPTVCraft is still open", "Close it first, also with Exit in the menu of its icon beside the clock. Then choose Try again.", &["Try again"], None, None).0 != 0 {
                return Ok(());
            }
        }
        let exe = dir.join(EXE);
        for l in links() {
            if win::target(&l).is_some_and(|t| same(&t, &exe)) {
                let _ = fs::remove_file(l);
            }
        }
        names.retain(|n| n != REMOVER);
        names.push(OWN.into());
        let mut left = clear(&dir, &names);
        let folder = dir.join("Data");
        // A link in place of the folder is not followed.
        if data && fs::symlink_metadata(&folder).is_ok_and(|m| m.is_dir()) && patient(|| fs::remove_dir_all(&folder)).is_err() {
            left.push("Data".into());
        }
        if win::get(KEY, "InstallLocation").is_some_and(|p| same(Path::new(&p), &dir)) {
            win::forget(KEY);
        }
        if !quiet {
            let kept = folder.is_dir() && !data;
            let text = if !left.is_empty() { format!("These could not be deleted:\n{}", left.join("\n")) } else if kept { format!("Your library is still in\n{}", folder.display()) } else { String::new() };
            win::ask("IPTVCraft was removed", &text, &[], None, Some("Close"));
        }
        // A program cannot delete itself while it runs. rd removes the folder only if it is empty.
        let _ = env::set_current_dir(env::temp_dir());
        let system = env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_default().join("System32");
        let _ = std::process::Command::new(system.join("cmd.exe"))
            .raw_arg("/d /c \"ping -n 3 127.0.0.1 >nul & del \"%CRAFT_DIR%\\Uninstall.exe\" & rd \"%CRAFT_DIR%\"\"")
            .env("CRAFT_DIR", &dir)
            .creation_flags(0x0800_0000)
            .spawn();
        Ok(())
    }
}

#[cfg(not(feature = "pack"))]
fn main() -> std::process::ExitCode {
    win::start();
    match setup::main() {
        Ok(()) => 0.into(),
        Err(e) => {
            if !option("/S") && !e.is_empty() {
                win::fail(&e);
            }
            1.into()
        }
    }
}
