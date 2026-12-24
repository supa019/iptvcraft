//! Native file and message dialogs for the backend.
use serde_json::{json, Value};
use std::{path::Path, ptr::null_mut};
use windows_sys::Win32::{
    System::Com::*,
    UI::{Controls::Dialogs::*, Controls::*, Shell::*},
};
type R<T> = Result<T, &'static str>;
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn text(b: &[u16]) -> String {
    String::from_utf16_lossy(&b[..b.iter().position(|x| *x == 0).unwrap_or(b.len())])
}
fn filters(v: &Value) -> Vec<u16> {
    let mut out = String::new();
    for f in v["filters"].as_array().into_iter().flatten() {
        let list: Vec<_> = f["extensions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| e.as_str())
            .map(|e| format!("*.{e}"))
            .collect();
        if !list.is_empty() {
            out += &format!(
                "{}\0{}\0",
                f["name"].as_str().unwrap_or("Files"),
                list.join(";")
            );
        }
    }
    if out.is_empty() {
        out = "All files\0*.*\0".into();
    }
    out.push('\0');
    out.encode_utf16().collect()
}
struct Request {
    title: Vec<u16>,
    filter: Vec<u16>,
    dir: Vec<u16>,
    file: Vec<u16>,
    ext: Vec<u16>,
}
impl Request {
    fn new(v: &Value, save: bool) -> Self {
        let initial = v["initial"].as_str().unwrap_or("");
        let p = Path::new(initial);
        let (dir, name) = if initial.is_empty() {
            (String::new(), String::new())
        } else if p.is_dir() {
            (initial.into(), String::new())
        } else {
            (
                p.parent().map_or(String::new(), |d| d.display().to_string()),
                p.file_name()
                    .map_or(String::new(), |n| n.to_string_lossy().into_owned()),
            )
        };
        let mut file = vec![0u16; 65536];
        if save {
            for (i, c) in name.encode_utf16().take(1000).enumerate() {
                file[i] = c;
            }
        }
        Self {
            title: wide(v["title"].as_str().unwrap_or("IPTVCraft")),
            filter: filters(v),
            dir: wide(&dir),
            file,
            ext: wide(v["filters"][0]["extensions"][0].as_str().filter(|e| *e != "*").unwrap_or("")),
        }
    }
    fn native(&mut self, owner: usize, flags: u32) -> OPENFILENAMEW {
        OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: owner as _,
            lpstrFilter: self.filter.as_ptr(),
            lpstrFile: self.file.as_mut_ptr(),
            nMaxFile: self.file.len() as u32,
            lpstrTitle: self.title.as_ptr(),
            lpstrInitialDir: if self.dir.len() > 1 { self.dir.as_ptr() } else { std::ptr::null() },
            lpstrDefExt: if self.ext.len() > 1 { self.ext.as_ptr() } else { std::ptr::null() },
            Flags: flags | OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY,
            ..Default::default()
        }
    }
}
pub fn open(owner: usize, v: &Value) -> R<Value> {
    if v["folder"] == true {
        return folder(owner, v);
    }
    let multiple = v["multiple"] == true;
    let mut r = Request::new(v, false);
    let mut d = r.native(
        owner,
        OFN_FILEMUSTEXIST | if multiple { OFN_ALLOWMULTISELECT } else { 0 },
    );
    if unsafe { GetOpenFileNameW(&mut d) } == 0 {
        return Ok(json!([]));
    }
    // Several files arrive as the folder followed by names.
    let parts: Vec<String> = r
        .file
        .split(|c| *c == 0)
        .take_while(|p| !p.is_empty())
        .map(String::from_utf16_lossy)
        .collect();
    Ok(if parts.len() < 2 {
        json!(parts)
    } else {
        json!(parts[1..]
            .iter()
            .map(|n| Path::new(&parts[0]).join(n).display().to_string())
            .collect::<Vec<_>>())
    })
}
pub fn save(owner: usize, v: &Value) -> R<Value> {
    let mut r = Request::new(v, true);
    let mut d = r.native(owner, OFN_OVERWRITEPROMPT);
    Ok(json!(if unsafe { GetSaveFileNameW(&mut d) } == 0 {
        String::new()
    } else {
        text(&r.file)
    }))
}
fn folder(owner: usize, v: &Value) -> R<Value> {
    let title = wide(v["title"].as_str().unwrap_or("IPTVCraft"));
    let mut buf = vec![0u16; 32768];
    unsafe {
        CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED as u32);
        let info = BROWSEINFOW {
            hwndOwner: owner as _,
            lpszTitle: title.as_ptr(),
            ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | BIF_EDITBOX,
            ..Default::default()
        };
        let id = SHBrowseForFolderW(&info);
        let ok = !id.is_null()
            && SHGetPathFromIDListEx(id, buf.as_mut_ptr(), buf.len() as u32, 0) != 0;
        CoTaskMemFree(id as _);
        CoUninitialize();
        Ok(if ok { json!([text(&buf)]) } else { json!([]) })
    }
}
pub fn message(owner: usize, v: &Value) -> R<Value> {
    let labels: Vec<Vec<u16>> = v["buttons"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| b.as_str())
        .take(8)
        .map(wide)
        .collect();
    let buttons: Vec<_> = labels
        .iter()
        .enumerate()
        .map(|(i, l)| TASKDIALOG_BUTTON {
            nButtonID: 100 + i as i32,
            pszButtonText: l.as_ptr(),
        })
        .collect();
    let (title, main, detail) = (
        wide("IPTVCraft"),
        wide(v["message"].as_str().unwrap_or("")),
        wide(v["detail"].as_str().unwrap_or("")),
    );
    let mut c: TASKDIALOGCONFIG = unsafe { std::mem::zeroed() };
    c.cbSize = std::mem::size_of::<TASKDIALOGCONFIG>() as u32;
    c.hwndParent = owner as _;
    c.dwFlags = TDF_ALLOW_DIALOG_CANCELLATION | TDF_SIZE_TO_CONTENT;
    c.pszWindowTitle = title.as_ptr();
    c.pszMainInstruction = main.as_ptr();
    c.pszContent = detail.as_ptr();
    c.cButtons = buttons.len() as u32;
    c.pButtons = buttons.as_ptr();
    c.nDefaultButton = 100 + v["defaultId"].as_i64().unwrap_or(0) as i32;
    let mut hit = 0;
    if unsafe { TaskDialogIndirect(&c, &mut hit, null_mut(), null_mut()) } != 0 {
        return Err("dialog");
    }
    Ok(if hit >= 100 {
        json!(hit - 100)
    } else {
        v["cancelId"].clone()
    })
}
