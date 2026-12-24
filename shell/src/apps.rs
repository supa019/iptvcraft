//! Installed video players, as Windows lists them for the "Open with" window.
use serde_json::{json, Value};
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
};
use windows_sys::{
    core::GUID,
    Win32::{
        Graphics::Gdi::*,
        System::Com::*,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};
type R<T> = Result<T, &'static str>;
type Hr = i32;
// The leading methods of the COM interfaces used here. windows-sys has no interface types.
#[repr(C)]
struct Unknown {
    query: usize,
    add: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}
#[repr(C)]
struct Enumerator {
    base: Unknown,
    next: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void, *mut u32) -> Hr,
}
#[repr(C)]
struct Handler {
    base: Unknown,
    name: unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> Hr,
    title: unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> Hr,
    icon: unsafe extern "system" fn(*mut c_void, *mut *mut u16, *mut i32) -> Hr,
    recommended: usize,
    make_default: usize,
    invoke: unsafe extern "system" fn(*mut c_void, *mut c_void) -> Hr,
}
#[repr(C)]
struct Item {
    base: Unknown,
    bind: unsafe extern "system" fn(*mut c_void, *mut c_void, *const GUID, *const GUID, *mut *mut c_void) -> Hr,
}
const SHELL_ITEM: GUID = GUID::from_u128(0x43826d1e_e718_42ee_bc55_a1e261c37bfe);
const DATA_OBJECT: GUID = GUID::from_u128(0x0000010e_0000_0000_c000_000000000046);
/// Owns one reference.
struct Com(*mut c_void);
impl Com {
    unsafe fn table<T>(&self) -> &T {
        &**(self.0 as *mut *const T)
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { (self.table::<Unknown>().release)(self.0) };
        }
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
unsafe fn take(p: *mut u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let n = (0..32768).find(|i| *p.add(*i) == 0).unwrap_or(0);
    let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
    CoTaskMemFree(p as _);
    s
}
/// Runs on its own thread with COM ready.
fn with_com<T: Send>(f: impl FnOnce() -> T + Send) -> R<T> {
    std::thread::scope(|s| {
        s.spawn(|| unsafe {
            let ready = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) >= 0;
            let v = f();
            if ready {
                CoUninitialize();
            }
            v
        })
        .join()
        .map_err(|_| "worker")
    })
}
/// Calls `f` for each registered app until it returns true.
unsafe fn each(extension: &str, mut f: impl FnMut(&Com, String) -> bool) {
    let mut list = Com(null_mut());
    if SHAssocEnumHandlers(wide(extension).as_ptr(), ASSOC_FILTER_RECOMMENDED, &mut list.0) < 0 || list.0.is_null() {
        return;
    }
    for _ in 0..64 {
        let (mut h, mut n) = (Com(null_mut()), 0);
        if (list.table::<Enumerator>().next)(list.0, 1, &mut h.0, &mut n) != 0 || n != 1 || h.0.is_null() {
            return;
        }
        let mut name = null_mut();
        if (h.table::<Handler>().name)(h.0, &mut name) < 0 {
            continue;
        }
        let name = take(name);
        if !name.is_empty() && f(&h, name) {
            return;
        }
    }
}
fn is_exe(name: &str) -> bool {
    name.as_bytes().get(1) == Some(&b':') && name.to_ascii_lowercase().ends_with(".exe")
}
/// An .ico file with one 32-bit picture.
unsafe fn exe_icon(path: &str, index: i32) -> Option<Vec<u8>> {
    const SIZE: i32 = 48;
    let mut icon: HICON = null_mut();
    let found = PrivateExtractIconsW(wide(path).as_ptr(), index, SIZE, SIZE, &mut icon, null_mut(), 1, 0);
    if found == 0 || found == u32::MAX || icon.is_null() {
        return None;
    }
    let mut info: ICONINFO = std::mem::zeroed();
    let ok = GetIconInfo(icon, &mut info) != 0;
    DestroyIcon(icon);
    if !ok {
        return None;
    }
    let mut head: BITMAPINFO = std::mem::zeroed();
    head.bmiHeader = BITMAPINFOHEADER {
        biSize: 40,
        biWidth: SIZE,
        biHeight: SIZE,
        biPlanes: 1,
        biBitCount: 32,
        ..std::mem::zeroed()
    };
    let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
    let dc = GetDC(null_mut());
    let lines = if info.hbmColor.is_null() {
        0
    } else {
        GetDIBits(dc, info.hbmColor, 0, SIZE as u32, pixels.as_mut_ptr() as _, &mut head, DIB_RGB_COLORS)
    };
    ReleaseDC(null_mut(), dc);
    DeleteObject(info.hbmColor);
    DeleteObject(info.hbmMask);
    if lines != SIZE {
        return None;
    }
    if pixels.chunks(4).all(|p| p[3] == 0) {
        pixels.chunks_mut(4).for_each(|p| p[3] = 255);
    }
    let mask = vec![0u8; (SIZE * 8) as usize];
    let mut out = vec![0, 0, 1, 0, 1, 0, SIZE as u8, SIZE as u8, 0, 0, 1, 0, 32, 0];
    out.extend((40 + pixels.len() as u32 + mask.len() as u32).to_le_bytes());
    out.extend(22u32.to_le_bytes());
    for v in [40u32, SIZE as u32, 2 * SIZE as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
        out.extend(v.to_le_bytes());
    }
    out.extend(pixels);
    out.extend(mask);
    Some(out)
}
fn picture(path: &str, index: i32) -> String {
    let encode = crate::backend::encode;
    unsafe {
        // Store apps name a resource, which Windows turns into the path of a picture.
        if path.starts_with('@') {
            let mut out = [0u16; 1024];
            if SHLoadIndirectString(wide(path).as_ptr(), out.as_mut_ptr(), 1024, null()) < 0 {
                return String::new();
            }
            let file = String::from_utf16_lossy(&out[..out.iter().position(|c| *c == 0).unwrap_or(0)]);
            return match std::fs::metadata(&file) {
                Ok(m) if file.to_ascii_lowercase().ends_with(".png") && m.len() < 1 << 20 => {
                    std::fs::read(&file).map_or(String::new(), |b| format!("data:image/png;base64,{}", encode(&b)))
                }
                _ => String::new(),
            };
        }
        exe_icon(path, index).map_or(String::new(), |b| format!("data:image/x-icon;base64,{}", encode(&b)))
    }
}
/// Players for .mp4 files, the Windows default first. `paths` asks for the icons of further programs.
pub fn list(v: &Value) -> R<Value> {
    with_com(|| unsafe {
        // A store app gets no address on its command line. It needs a playlist, so it must open those.
        let mut playlists = Vec::new();
        for kind in [".m3u", ".m3u8"] {
            each(kind, |_, name| {
                playlists.push(name);
                false
            });
        }
        let mut apps = Vec::new();
        each(".mp4", |h, name| {
            let exe = is_exe(&name);
            if !exe && !playlists.contains(&name) {
                return false;
            }
            let (mut title, mut icon, mut index) = (null_mut(), null_mut(), 0);
            let table = h.table::<Handler>();
            let title = if (table.title)(h.0, &mut title) >= 0 { take(title) } else { String::new() };
            let icon = if (table.icon)(h.0, &mut icon, &mut index) >= 0 { take(icon) } else { String::new() };
            apps.push(json!({
                "name": if title.is_empty() { &name } else { &title },
                "path": if exe { json!(name) } else { Value::Null },
                "key": name, "icon": picture(&icon, index),
            }));
            false
        });
        let icons: Vec<_> = v["paths"]
            .as_array()
            .into_iter()
            .flatten()
            .take(40)
            .map(|p| p.as_str().filter(|p| is_exe(p)).map_or(String::new(), |p| picture(p, 0)))
            .collect();
        json!({ "apps": apps, "icons": icons })
    })
}
/// Hands a playlist file to a store app from the list.
pub fn launch(v: &Value) -> R<Value> {
    let (key, file) = (v["key"].as_str().ok_or("app")?, v["file"].as_str().ok_or("file")?);
    with_com(|| unsafe {
        let mut item = Com(null_mut());
        let mut data = Com(null_mut());
        if SHCreateItemFromParsingName(wide(file).as_ptr(), null_mut(), &SHELL_ITEM, &mut item.0) < 0
            || (item.table::<Item>().bind)(item.0, null_mut(), &BHID_DataObject, &DATA_OBJECT, &mut data.0) < 0
        {
            return Err("The playlist could not be prepared");
        }
        let mut result = Err("This app is no longer installed");
        for kind in [".m3u", ".m3u8"] {
            each(kind, |h, name| {
                if name != key {
                    return false;
                }
                let ok = (h.table::<Handler>().invoke)(h.0, data.0) >= 0;
                result = if ok { Ok(Value::Null) } else { Err("Windows could not open this app") };
                true
            });
            if result.is_ok() {
                break;
            }
        }
        result
    })?
}
#[test]
fn installed() {
    let v = list(&json!({"paths": ["C:\\Windows\\explorer.exe", "C:\\missing.exe", "notepad"]})).unwrap();
    assert!(v["apps"].is_array());
    let icons = v["icons"].as_array().unwrap();
    assert!(icons[0].as_str().unwrap().starts_with("data:image/x-icon;base64,AAABAAEA"));
    assert!(icons[1] == "" && icons[2] == "");
    assert!(launch(&json!({"key": "No such app", "file": "C:\\Windows\\win.ini"})).is_err());
}
