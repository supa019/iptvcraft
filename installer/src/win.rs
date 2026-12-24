// The few Windows calls that the setup needs.
#![allow(dead_code)]
use std::{
    ffi::{c_void, OsStr, OsString},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
};
use windows_sys::{
    core::GUID,
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        Security::Cryptography::BCryptHash,
        Storage::Compression::*,
        System::{Com::*, LibraryLoader::GetModuleHandleW, Registry::*},
        UI::{Controls::*, Shell::*, WindowsAndMessaging::SendMessageW},
    },
};
pub static STOP: AtomicBool = AtomicBool::new(false);
pub static PART: AtomicUsize = AtomicUsize::new(0);
static READY: AtomicBool = AtomicBool::new(false);
pub const PROGRAMS: GUID = GUID::from_u128(0xA77F5D77_2E2B_44C3_A6A2_ABA601054A51);
pub const DESKTOP: GUID = GUID::from_u128(0xB4BFCC3A_DB2C_424C_B029_7FE99A87C641);
pub const USER_PROGRAMS: GUID = GUID::from_u128(0x5CD7AEE2_2219_4A67_B85D_6C9CE15660CB);

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}
fn text(b: &[u16]) -> OsString {
    OsString::from_wide(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())])
}
pub fn start() {
    unsafe {
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
    }
}
pub fn sha(data: &[u8]) -> [u8; 32] {
    let mut out = [0; 32];
    // 0x41 stands for SHA-256 without opening a provider.
    let r = unsafe { BCryptHash(0x41 as _, null(), 0, data.as_ptr(), data.len() as u32, out.as_mut_ptr(), 32) };
    assert_eq!(r, 0);
    out
}
#[cfg(feature = "pack")]
pub fn pack(data: &[u8]) -> Vec<u8> {
    unsafe {
        let mut h = Default::default();
        assert!(CreateCompressor(COMPRESS_ALGORITHM_LZMS, null(), &mut h) != 0);
        let block = 1u32 << 26;
        assert!(SetCompressorInformation(h, COMPRESS_INFORMATION_CLASS_BLOCK_SIZE, &block as *const _ as _, 4) != 0);
        let mut out = vec![0; data.len() + data.len() / 8 + 65536];
        let mut n = 0;
        assert!(Compress(h, data.as_ptr() as _, data.len(), out.as_mut_ptr() as _, out.len(), &mut n) != 0, "{}", std::io::Error::last_os_error());
        CloseCompressor(h);
        out.truncate(n);
        out
    }
}
pub fn unpack(data: &[u8], size: usize) -> Option<Vec<u8>> {
    unsafe {
        let mut h = Default::default();
        if CreateDecompressor(COMPRESS_ALGORITHM_LZMS, null(), &mut h) == 0 {
            return None;
        }
        let (mut out, mut n) = (vec![0; size], 0);
        let ok = Decompress(h, data.as_ptr() as _, data.len(), out.as_mut_ptr() as _, size, &mut n);
        CloseDecompressor(h);
        (ok != 0 && n == size).then_some(out)
    }
}
pub fn known(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let mut p = null_mut();
        // 0x8000 creates the folder if this account never had one.
        let r = SHGetKnownFolderPath(id, 0x8000, null_mut(), &mut p);
        let out = (r >= 0).then(|| {
            let n = (0..).take_while(|i| *p.add(*i) != 0).count();
            PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(p, n)))
        });
        CoTaskMemFree(p as _);
        out
    }
}

pub fn set(key: &str, name: &str, value: &str) -> Result<(), String> {
    let v = wide(value);
    put(key, name, REG_SZ, v.as_ptr() as _, v.len() as u32 * 2)
}
pub fn number(key: &str, name: &str, value: u32) -> Result<(), String> {
    put(key, name, REG_DWORD, &value as *const _ as _, 4)
}
fn put(key: &str, name: &str, kind: u32, data: *const c_void, size: u32) -> Result<(), String> {
    match unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr(), kind, data, size) } {
        0 => Ok(()),
        e => Err(format!("Windows did not accept the entry for the list of apps.\n{}", std::io::Error::from_raw_os_error(e as i32))),
    }
}
fn read(root: HKEY, key: &str, name: &str) -> Option<String> {
    let (mut b, mut n) = (vec![0u16; 4096], 8192);
    let r = unsafe { RegGetValueW(root, wide(key).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, null_mut(), b.as_mut_ptr() as _, &mut n) };
    (r == 0).then(|| text(&b).to_string_lossy().into_owned()).filter(|s| !s.is_empty())
}
pub fn get(key: &str, name: &str) -> Option<String> {
    read(HKEY_CURRENT_USER, key, name)
}
pub fn forget(key: &str) {
    unsafe {
        RegDeleteKeyW(HKEY_CURRENT_USER, wide(key).as_ptr());
    }
}
pub fn webview() -> bool {
    let id = r"Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
    [(HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\"), (HKEY_CURRENT_USER, r"Software\")].iter().any(|(r, p)| read(*r, &format!("{p}{id}"), "pv").is_some_and(|v| v != "0.0.0.0"))
}

/// A COM object with calls by their place in the interface.
struct Object(*mut c_void);
impl Object {
    unsafe fn at<F: Copy>(&self, i: usize) -> F {
        std::mem::transmute_copy(&*(*(self.0 as *const *const *const c_void)).add(i))
    }
}
impl Drop for Object {
    fn drop(&mut self) {
        unsafe { self.at::<unsafe extern "system" fn(*mut c_void) -> u32>(2)(self.0) };
    }
}
type Text = unsafe extern "system" fn(*mut c_void, *const u16) -> i32;
type TextNumber = unsafe extern "system" fn(*mut c_void, *const u16, i32) -> i32;
/// IShellLinkW and its IPersistFile.
fn shell() -> Option<(Object, Object)> {
    unsafe {
        let mut p = null_mut();
        let class = GUID::from_u128(0x00021401_0000_0000_C000_000000000046);
        if CoCreateInstance(&class, null_mut(), CLSCTX_INPROC_SERVER, &GUID::from_u128(0x000214F9_0000_0000_C000_000000000046), &mut p) < 0 {
            return None;
        }
        let link = Object(p);
        let mut f = null_mut();
        let r = link.at::<unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32>(0)(p, &GUID::from_u128(0x0000010B_0000_0000_C000_000000000046), &mut f);
        (r >= 0).then(|| (link, Object(f)))
    }
}
pub fn link(file: &Path, exe: &Path, dir: &Path) -> Result<(), String> {
    let make = || unsafe {
        let (l, f) = shell()?;
        let ok = l.at::<Text>(20)(l.0, wide(exe).as_ptr()) >= 0 && l.at::<Text>(9)(l.0, wide(dir).as_ptr()) >= 0 && l.at::<TextNumber>(17)(l.0, wide(exe).as_ptr(), 0) >= 0 && f.at::<TextNumber>(6)(f.0, wide(file).as_ptr(), 1) >= 0;
        ok.then_some(())
    };
    make().ok_or_else(|| format!("The shortcut {} could not be made.", file.display()))
}
pub fn target(file: &Path) -> Option<PathBuf> {
    if !file.is_file() {
        return None;
    }
    unsafe {
        let (l, f) = shell()?;
        if f.at::<unsafe extern "system" fn(*mut c_void, *const u16, u32) -> i32>(5)(f.0, wide(file).as_ptr(), 0) < 0 {
            return None;
        }
        let mut b = [0u16; 1024];
        let r = l.at::<unsafe extern "system" fn(*mut c_void, *mut u16, i32, *mut c_void, u32) -> i32>(3)(l.0, b.as_mut_ptr(), 1024, null_mut(), 4);
        (r == 0).then(|| PathBuf::from(text(&b)))
    }
}
pub fn folder(title: &str) -> Option<PathBuf> {
    unsafe {
        let title = wide(title);
        // Folders only, with the button for a new one.
        let info = BROWSEINFOW { lpszTitle: title.as_ptr(), ulFlags: 0x41, ..std::mem::zeroed() };
        let id = SHBrowseForFolderW(&info);
        if id.is_null() {
            return None;
        }
        let mut b = [0u16; 1024];
        let ok = SHGetPathFromIDListW(id, b.as_mut_ptr());
        CoTaskMemFree(id as _);
        (ok != 0).then(|| PathBuf::from(text(&b)))
    }
}

/// Shows a window with big buttons. Gives the button (-1 for closing) and the state of the box.
pub fn ask(title: &str, body: &str, buttons: &[&str], tick: Option<(&str, bool)>, close: Option<&str>) -> (i32, bool) {
    let mut all: Vec<_> = buttons.iter().enumerate().map(|(i, b)| (100 + i as i32, wide(b))).collect();
    all.push((2, wide(close.unwrap_or("Cancel"))));
    let tick_text = tick.map(|t| wide(t.0));
    dialog(title, body, &all, tick_text.as_deref(), tick.is_some_and(|t| t.1), false)
}
pub fn fail(body: &str) {
    ask("That did not work", body, &[], None, Some("Close"));
}
fn dialog(title: &str, body: &str, buttons: &[(i32, Vec<u16>)], tick: Option<&[u16]>, on: bool, bar: bool) -> (i32, bool) {
    unsafe {
        let (window, title, body) = (wide(format!("IPTVCraft {}", crate::VERSION)), wide(title), wide(body));
        let list: Vec<_> = buttons.iter().map(|(id, t)| TASKDIALOG_BUTTON { nButtonID: *id, pszButtonText: t.as_ptr() }).collect();
        let mut c: TASKDIALOGCONFIG = std::mem::zeroed();
        c.cbSize = size_of::<TASKDIALOGCONFIG>() as u32;
        c.hInstance = GetModuleHandleW(null());
        c.dwFlags = TDF_ALLOW_DIALOG_CANCELLATION | TDF_CAN_BE_MINIMIZED | TDF_SIZE_TO_CONTENT | if on { TDF_VERIFICATION_FLAG_CHECKED } else { 0 } | if bar { TDF_SHOW_PROGRESS_BAR | TDF_CALLBACK_TIMER } else { 0 };
        c.pszWindowTitle = window.as_ptr();
        c.Anonymous1.pszMainIcon = 1 as _;
        c.pszMainInstruction = title.as_ptr();
        c.pszContent = body.as_ptr();
        c.cButtons = list.len() as u32;
        c.pButtons = list.as_ptr();
        c.nDefaultButton = buttons[0].0;
        c.pszVerificationText = tick.map_or(null(), |t| t.as_ptr());
        if bar {
            c.pfCallback = Some(watch);
        }
        let (mut pressed, mut ticked) = (2, on as i32);
        if TaskDialogIndirect(&c, &mut pressed, null_mut(), &mut ticked) < 0 {
            return (-1, on);
        }
        (if pressed >= 100 { pressed - 100 } else { -1 }, ticked != 0)
    }
}
unsafe extern "system" fn watch(w: HWND, msg: u32, _: WPARAM, _: LPARAM, _: isize) -> i32 {
    match msg as i32 {
        TDN_CREATED => {
            SendMessageW(w, TDM_SET_PROGRESS_BAR_RANGE as u32, 0, 1000 << 16);
        }
        TDN_TIMER => {
            SendMessageW(w, TDM_SET_PROGRESS_BAR_POS as u32, PART.load(SeqCst), 0);
            if READY.load(SeqCst) {
                SendMessageW(w, TDM_CLICK_BUTTON as u32, 2, 0);
            }
        }
        // The window closes when the work has ended, also after Cancel.
        TDN_BUTTON_CLICKED if !READY.load(SeqCst) => {
            STOP.store(true, SeqCst);
            return 1;
        }
        _ => {}
    }
    0
}
pub fn progress<T: Send>(title: &str, body: &str, work: impl FnOnce() -> T + Send) -> T {
    STOP.store(false, SeqCst);
    READY.store(false, SeqCst);
    PART.store(0, SeqCst);
    std::thread::scope(|s| {
        let job = s.spawn(|| {
            let r = work();
            READY.store(true, SeqCst);
            r
        });
        dialog(title, body, &[(2, wide("Cancel"))], None, false, true);
        job.join().unwrap()
    })
}
