//! mpv.exe for the package: the command line of mpv on top of the libmpv-2.dll beside it.
//! Both come from the same mpv build, so the complete program would only repeat the library.
#![windows_subsystem = "windows"]
use std::{
    ffi::{c_char, c_int, c_void, CStr, CString},
    os::windows::ffi::OsStrExt,
    process::ExitCode,
};

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
}
#[link(name = "user32")]
extern "system" {
    fn MessageBoxW(owner: *mut c_void, text: *const u16, title: *const u16, kind: u32) -> c_int;
}
#[repr(C)]
struct Event {
    id: c_int,
    error: c_int,
    user: u64,
    data: *const c_int,
}
type Handle = *mut c_void;
struct Mpv {
    given: std::cell::RefCell<Vec<(CString, CString)>>,
    handle: Handle,
    set: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int,
    property: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int,
    start: unsafe extern "C" fn(Handle) -> c_int,
    run: unsafe extern "C" fn(Handle, *const *const c_char) -> c_int,
    wait: unsafe extern "C" fn(Handle, f64) -> *const Event,
    end: unsafe extern "C" fn(Handle),
    text: unsafe extern "C" fn(c_int) -> *const c_char,
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn c(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}
impl Mpv {
    fn load() -> Result<Self, String> {
        const MISSING: &str = "libmpv-2.dll is missing or damaged.";
        let dll = std::env::current_exe()
            .map_err(|e| e.to_string())?
            .with_file_name("libmpv-2.dll");
        let path: Vec<u16> = dll.as_os_str().encode_wide().chain([0]).collect();
        unsafe {
            // Its own folder and System32 only.
            let module = LoadLibraryExW(path.as_ptr(), std::ptr::null_mut(), 0x100 | 0x800);
            if module.is_null() {
                return Err(MISSING.into());
            }
            macro_rules! f {
                ($name:literal) => {{
                    let p = GetProcAddress(module, $name.as_ptr());
                    if p.is_null() {
                        return Err(MISSING.into());
                    }
                    std::mem::transmute(p)
                }};
            }
            let create: unsafe extern "C" fn() -> Handle = f!(c"mpv_create");
            let handle = create();
            if handle.is_null() {
                return Err("mpv did not start.".into());
            }
            Ok(Self {
                given: Default::default(),
                handle,
                set: f!(c"mpv_set_option_string"),
                property: f!(c"mpv_set_property_string"),
                start: f!(c"mpv_initialize"),
                run: f!(c"mpv_command"),
                wait: f!(c"mpv_wait_event"),
                end: f!(c"mpv_terminate_destroy"),
                text: f!(c"mpv_error_string"),
            })
        }
    }
    fn check(&self, code: c_int) -> Result<(), String> {
        if code >= 0 {
            return Ok(());
        }
        Err(unsafe { CStr::from_ptr((self.text)(code)) }
            .to_string_lossy()
            .into_owned())
    }
    fn option(&self, name: &str, value: &str) -> Result<(), String> {
        let (name, value) = (c(name), c(value));
        self.check(unsafe { (self.set)(self.handle, name.as_ptr(), value.as_ptr()) })?;
        self.given.borrow_mut().push((name, value));
        Ok(())
    }
    fn command(&self, args: &[&str]) -> Result<(), String> {
        let text: Vec<CString> = args.iter().map(|a| c(a)).collect();
        let mut list: Vec<*const c_char> = text.iter().map(|a| a.as_ptr()).collect();
        list.push(std::ptr::null());
        self.check(unsafe { (self.run)(self.handle, list.as_ptr()) })
    }
}
/// The library takes changes to a list (--sub-files-append=x) and scripts only after its start.
fn later(name: &str, value: &str) -> Option<[String; 4]> {
    if matches!(name, "script" | "scripts-append") {
        return Some(["load-script", value, "", ""].map(String::from));
    }
    let (list, change) = name.rsplit_once('-')?;
    matches!(change, "append" | "add" | "set" | "pre" | "clr" | "remove" | "toggle")
        .then(|| ["change-list", list, change, value].map(String::from))
}
/// One option of the command line. True when it used the next argument as its value.
fn option(
    mpv: &Mpv,
    arg: &str,
    next: Option<&str>,
    after: &mut Vec<[String; 4]>,
) -> Result<bool, String> {
    let name = arg.strip_prefix("--").unwrap_or(&arg[1..]);
    let failed = |e: String| format!("Error in option {name}: {e}");
    if let Some((name, value)) = name.split_once('=') {
        return match (mpv.option(name, value), later(name, value)) {
            (Err(_), Some(change)) => {
                after.push(change);
                Ok(false)
            }
            (r, _) => r.map(|()| false).map_err(failed),
        };
    }
    if let Some(plain) = name.strip_prefix("no-") {
        if mpv.option(plain, "no").is_ok() {
            return Ok(false);
        }
    }
    if mpv.option(name, "yes").is_ok() || mpv.option(name, "").is_ok() {
        return Ok(false);
    }
    // The old form: -name value
    match next {
        Some(value) if !arg.starts_with("--") => {
            mpv.option(name, value).map(|()| true).map_err(failed)
        }
        _ => Err(format!("Unknown option {name}")),
    }
}
fn play() -> Result<u8, String> {
    let mpv = Mpv::load()?;
    // The library starts without these parts of the program (mpv --show-profile=libmpv).
    for name in [
        "config",
        "osc",
        "input-default-bindings",
        "input-vo-keyboard",
        "input-media-keys",
        "media-controls",
    ] {
        mpv.option(name, "yes")?;
    }
    mpv.option("script-opts", "")?;
    mpv.given.borrow_mut().clear();
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let (mut files, mut after, mut only_files, mut i) = (Vec::new(), Vec::new(), false, 0);
    let mut idle = "no".to_string();
    while i < args.len() {
        let arg = args[i].as_str();
        i += 1;
        if only_files || !arg.starts_with('-') || arg == "-" {
            files.push(("loadfile", arg));
        } else if arg == "--" {
            only_files = true;
        } else if matches!(arg, "--{" | "--}") {
        } else if let Some(list) = arg.strip_prefix("--playlist=") {
            files.push(("loadlist", list));
        } else if matches!(arg, "--idle" | "-idle") {
            idle = "yes".into();
        } else if arg == "--no-idle" {
            idle = "no".into();
        } else if let Some(v) = arg.strip_prefix("--idle=") {
            idle = v.into();
        } else if option(&mpv, arg, args.get(i).map(String::as_str), &mut after)? {
            i += 1;
        }
    }
    // Without a file mpv opens an empty window that takes dropped files.
    if files.is_empty() && idle == "no" {
        idle = "yes".into();
        mpv.option("force-window", "yes")?;
    }
    mpv.check(unsafe { (mpv.start)(mpv.handle) })?;
    // The settings file came after the command line. The command line wins.
    for (name, value) in mpv.given.borrow().iter() {
        unsafe { (mpv.set)(mpv.handle, name.as_ptr(), value.as_ptr()) };
    }
    for change in &after {
        let words: Vec<&str> = change.iter().map(String::as_str).collect();
        mpv.command(if change[0] == "load-script" { &words[..2] } else { &words })
            .map_err(|e| format!("Error in option {}: {e}", change[1]))?;
    }
    for (n, (command, file)) in files.iter().enumerate() {
        mpv.command(&[command, file, if n == 0 { "replace" } else { "append" }])?;
    }
    // The library waits for work by default. Set this after the files, or it would leave at once.
    mpv.check(unsafe {
        (mpv.property)(mpv.handle, c"idle".as_ptr(), c(&idle).as_ptr())
    })?;
    let mut code = 0;
    loop {
        let e = unsafe { &*(mpv.wait)(mpv.handle, -1.0) };
        match e.id {
            1 => break,
            // A file ended: 4 is an error.
            7 if !e.data.is_null() => code = if unsafe { *e.data } == 4 { 2 } else { 0 },
            _ => {}
        }
    }
    unsafe { (mpv.end)(mpv.handle) };
    Ok(code)
}
fn main() -> ExitCode {
    match play() {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("{e}");
            // Started by the app nobody reads a message box, so only a double click gets one.
            if std::env::args_os().len() < 2 {
                unsafe { MessageBoxW(std::ptr::null_mut(), wide(&e).as_ptr(), wide("mpv").as_ptr(), 0x10) };
            }
            ExitCode::from(1)
        }
    }
}
