use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering::SeqCst},
        Mutex,
    },
};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Manager,
};
#[derive(Default)]
struct State {
    guard: AtomicBool,
    tray: AtomicBool,
    exit: AtomicBool,
    wake: std::sync::atomic::AtomicUsize,
    file: Mutex<Option<PathBuf>>,
    // Number of the waiting playlist. A late or repeated answer must not discard the next one.
    opened: std::sync::atomic::AtomicUsize,
    save: Mutex<Option<PathBuf>>,
}
pub fn launch_file(args: &mut Vec<String>) -> Result<Option<PathBuf>, &'static str> {
    if args.len() != 1 || args[0].starts_with('-') {
        return Ok(None);
    }
    let p = PathBuf::from(args.remove(0));
    if !p
        .extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| matches!(x.to_ascii_lowercase().as_str(), "m3u" | "m3u8"))
        || !p.is_file()
    {
        return Err("Expected a playlist");
    }
    crate::profile::normal(&p).map_err(|_| "playlist")?;
    Ok(Some(std::path::absolute(p).map_err(|_| "path")?))
}
fn restore(w: &tauri::WebviewWindow) {
    let _ = w.show();
    let _ = w.unminimize();
    let _ = w.set_focus();
}
fn dispatch(w: &tauri::WebviewWindow, id: &str) {
    match id {
        "exit" => {
            w.state::<State>().exit.store(true, SeqCst);
            let _ = w.close();
        }
        "hide" => {
            let _ = w.hide();
        }
        "restore" => restore(w),
        "minimize" => {
            let _ = w.minimize();
        }
        "maximize" => {
            let _ = if w.is_maximized().unwrap_or(false) {
                w.unmaximize()
            } else {
                w.maximize()
            };
        }
        "close" => {
            let _ = w.close();
        }
        _ => {
            restore(w);
            let _ = w.eval(format!("window.craftMenu?.({})", json!(id)));
        }
    }
}
pub fn setup(
    app: &mut tauri::App,
    w: &tauri::WebviewWindow,
    file: Option<PathBuf>,
) -> tauri::Result<()> {
    app.manage(State {
        file: Mutex::new(file),
        ..Default::default()
    });
    let state_path = w
        .state::<crate::store::Store>()
        .data
        .join("desktop-window.json");
    if state_path.try_exists()? {
        crate::profile::normal(&state_path)
            .map_err(|_| std::io::Error::other("Invalid window state path"))?;
    }
    if let Ok(bytes) = std::fs::metadata(&state_path).and_then(|m| {
        if m.len() <= 1024 {
            std::fs::read(&state_path)
        } else {
            Err(std::io::Error::other("window state"))
        }
    }) {
        if let Ok((width, height, maximized)) = serde_json::from_slice::<(u32, u32, bool)>(&bytes) {
            if (480..=8192).contains(&width) && (320..=4320).contains(&height) {
                if let Some(m) = w.current_monitor()? {
                    w.set_size(tauri::PhysicalSize::new(
                        width.min(m.size().width),
                        height.min(m.size().height),
                    ))?;
                    w.center()?;
                }
            }
            if maximized {
                w.maximize()?
            }
        }
    }
    use tauri::menu::{PredefinedMenuItem as Edit, Submenu};
    // An empty name adds a separator.
    let fill = |menu: &Submenu<tauri::Wry>, items: &[(&str, &str)]| -> tauri::Result<()> {
        for (id, title) in items {
            if id.is_empty() {
                menu.append(&Edit::separator(app)?)?;
            } else {
                menu.append(&MenuItem::with_id(
                    app,
                    *id,
                    title,
                    *id != "offline",
                    None::<&str>,
                )?)?;
            }
        }
        Ok(())
    };
    let part = |title| Submenu::new(app, title, true);
    let (file, edit, view, window) = (part("File")?, part("Edit")?, part("View")?, part("Window")?);
    fill(
        &file,
        &[
            ("open", "Open playlist..."),
            ("library", "Library"),
            ("sources", "Playlists and guide"),
            ("", ""),
            ("offline", "Updates: offline only"),
            ("", ""),
            ("exit", "Exit IPTVCraft"),
        ],
    )?;
    for item in [
        Edit::undo(app, None)?,
        Edit::redo(app, None)?,
        Edit::separator(app)?,
        Edit::cut(app, None)?,
        Edit::copy(app, None)?,
        Edit::paste(app, None)?,
        Edit::select_all(app, None)?,
    ] {
        edit.append(&item)?;
    }
    fill(
        &edit,
        &[
            ("", ""),
            ("preferences", "Application settings"),
            ("settings", "Desktop settings"),
        ],
    )?;
    fill(
        &view,
        &[
            ("reset", "Reset zoom"),
            ("in", "Zoom in"),
            ("out", "Zoom out"),
            ("", ""),
            ("back", "Back"),
            ("fullscreen", "Fullscreen"),
        ],
    )?;
    fill(
        &window,
        &[
            ("minimize", "Minimize"),
            ("maximize", "Maximize or restore"),
            ("hide", "Hide to tray"),
            ("close", "Close"),
        ],
    )?;
    let menu = Menu::with_items(app, &[&file, &edit, &view, &window])?;
    let tray = Menu::new(app)?;
    for (id, title) in [
        ("restore", "Show IPTVCraft"),
        ("open", "Open playlist..."),
        ("library", "Library"),
        ("sources", "Playlists and guide"),
        ("preferences", "Application settings"),
        ("hide", "Hide to tray"),
        ("exit", "Exit IPTVCraft"),
    ] {
        tray.append(&MenuItem::with_id(app, id, title, true, None::<&str>)?)?;
    }
    app.manage(menu.clone());
    TrayIconBuilder::new()
        .icon(app.default_window_icon().expect("IPTVCraft icon").clone())
        .tooltip("IPTVCraft")
        .menu(&tray)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            if let Some(w) = app.get_webview_window("main") {
                dispatch(&w, event.id.as_ref())
            }
        })
        .on_tray_icon_event(|tray, e| {
            if matches!(
                e,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                if let Some(w) = tray.app_handle().get_webview_window("main") {
                    restore(&w)
                }
            }
        })
        .build(app)?;
    let win = w.clone();
    w.on_window_event(move |e| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = e {
            let s = win.state::<State>();
            if s.guard.load(SeqCst) {
                api.prevent_close();
                let _ = win.eval("window.craftMenu?.('close')");
            } else if s.tray.load(SeqCst) && !s.exit.load(SeqCst) {
                api.prevent_close();
                let _ = win.hide();
            } else if !win.is_fullscreen().unwrap_or(true) && !win.is_minimized().unwrap_or(true) {
                if let Ok(size) = win.inner_size() {
                    let max = win.is_maximized().unwrap_or(false);
                    let (width, height) = if max {
                        (860, 540)
                    } else {
                        (size.width, size.height)
                    };
                    if let Ok(bytes) = serde_json::to_vec(&(width, height, max)) {
                        let _ = crate::profile::replace(&state_path, &bytes);
                    }
                }
            }
        }
    });
    Ok(())
}
#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Action {
    #[cfg(debug_assertions)]
    Inspect,
    #[cfg(debug_assertions)]
    TrayClick,
    #[cfg(debug_assertions)]
    CheckMenu,
    Minimize,
    Maximize,
    Fullscreen,
    Drag,
    Close,
    Confirm,
    Cancel,
    Guard {
        enabled: bool,
    },
    Tray {
        enabled: bool,
    },
    Zoom {
        factor: f64,
    },
    Menu,
    Awake {
        enabled: bool,
    },
    Pick,
    Playlist,
    Ack {
        id: usize,
    },
    Save,
    Write {
        text: String,
    },
    Restore,
    Hide,
    Exit,
}
pub fn awake(w: &tauri::WebviewWindow, enabled: bool) -> tauri::Result<()> {
    w.run_on_main_thread(move || unsafe {
        use windows_sys::Win32::System::Power::*;
        SetThreadExecutionState(
            ES_CONTINUOUS
                | if enabled {
                    ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED
                } else {
                    0
                },
        );
    })
}
pub fn run(v: &tauri::Webview, a: Action) -> Result<Value, &'static str> {
    use Action::*;
    let w = v.get_webview_window("main").ok_or("window")?;
    let s = v.state::<State>();
    match a {
        #[cfg(debug_assertions)]
        CheckMenu => {
           use windows_sys::Win32::UI::WindowsAndMessaging::*;
           let thread=unsafe{GetWindowThreadProcessId(w.hwnd().map_err(|_|"window")?.0,std::ptr::null_mut())};
           let probe=std::thread::spawn(move||{
            for _ in 0..100{
             std::thread::sleep(std::time::Duration::from_millis(20));
             let mut info=GUITHREADINFO::default();
             info.cbSize=std::mem::size_of_val(&info) as u32;
             unsafe{
              if GetGUIThreadInfo(thread,&mut info)!=0 && !info.hwndMenuOwner.is_null(){
               return PostMessageW(info.hwndMenuOwner,WM_CANCELMODE,0,0)!=0;
              }
             }
            }
            false
           });
           w.popup_menu(&*v.state::<tauri::menu::Menu<tauri::Wry>>()).map_err(|_|"menu")?;
           return Ok(json!(probe.join().unwrap_or(false)))
        }
        #[cfg(debug_assertions)]
        Inspect => return Ok(json!([w.is_visible().unwrap(),w.is_minimized().unwrap(),w.inner_size().unwrap().width])),
        #[cfg(debug_assertions)]
        TrayClick => {
          use windows_sys::Win32::UI::WindowsAndMessaging::*;
          let class:Vec<_>="tray_icon_app\0".encode_utf16().collect();
          unsafe{
            let mut h=std::ptr::null_mut();
            loop{
              h=FindWindowExW(std::ptr::null_mut(),h,class.as_ptr(),std::ptr::null());
              if h.is_null(){return Err("tray missing")}
              let mut pid=0;
              GetWindowThreadProcessId(h,&mut pid);
              if pid==std::process::id(){
                if PostMessageW(h,6002,0,WM_LBUTTONUP as isize)==0{return Err("tray message")}
                break
              }
            }
          }
          Ok(())
        }
        Minimize => w.minimize(),
        Maximize => {
            if w.is_maximized().unwrap_or(false) {
                w.unmaximize()
            } else {
                w.maximize()
            }
        }
        Drag => w.start_dragging(),
        Fullscreen => w.set_fullscreen(!w.is_fullscreen().unwrap_or(false)),
        Close => w.close(),
        Confirm => {
            s.guard.store(false, SeqCst);
            w.close()
        }
        Cancel => {
            s.exit.store(false, SeqCst);
            Ok(())
        }
        Guard { enabled } => {
            s.guard.store(enabled, SeqCst);
            Ok(())
        }
        Tray { enabled } => {
            s.tray.store(enabled, SeqCst);
            Ok(())
        }
        Zoom { factor } => v.set_zoom(factor.clamp(0.5, 3.)),
        Menu => w.popup_menu(&*v.state::<tauri::menu::Menu<tauri::Wry>>()),
        Awake { enabled } => awake(&w, enabled),
        Pick => {
            let path=crate::players::pick_file("*.m3u;*.m3u8")?;
            let mut slot=s.file.lock().map_err(|_|"lock")?;
            if slot.is_some(){return Err("playlist pending")}
            *slot=Some(path);
            Ok(())
        }
        Playlist => {
            let slot = s.file.lock().map_err(|_| "lock")?;
            let Some(p) = slot.as_ref() else {
                return Ok(Value::Null);
            };
            use std::io::Read;
            let mut text = String::new();
            std::fs::File::open(p)
                .and_then(|f| f.take(16777217).read_to_string(&mut text))
                .map_err(|_| "playlist")?;
            if text.len() > 16777216 {
                return Err("playlist too large");
            }
            return Ok(json!({"name":p.file_name().unwrap().to_string_lossy(),"text":text,"id":s.opened.load(SeqCst)+1,"path":p}));
        }
        Ack { id } => {
 let mut slot=s.file.lock().map_err(|_|"lock")?;
 let ack=id==s.opened.load(SeqCst)+1&&slot.take().is_some();
 if ack{s.opened.fetch_add(1,SeqCst);}
 drop(slot);
 let event=s.wake.load(SeqCst);
 if event!=0{unsafe{SetEvent(event as _)};}
 return Ok(json!(ack))
},
        Save => {
            use std::os::windows::ffi::OsStringExt;
            use windows_sys::Win32::UI::Controls::Dialogs::*;
            let mut buf = [0u16; 32768];
            let mut d = OPENFILENAMEW::default();
            d.lStructSize = std::mem::size_of_val(&d) as u32;
            d.hwndOwner = w.hwnd().map_err(|_| "window")?.0;
            d.lpstrFile = buf.as_mut_ptr();
            d.nMaxFile = buf.len() as u32;
            d.Flags = OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST;
            let mut slot = s.save.lock().map_err(|_| "lock")?;
            *slot = None;
            if unsafe { GetSaveFileNameW(&mut d) } == 0 {
                return Ok(Value::Null);
            }
            let path = PathBuf::from(std::ffi::OsString::from_wide(
                &buf[..buf.iter().position(|x| *x == 0).ok_or("path")?],
            ));
            let name = json!(path.file_name().ok_or("name")?.to_string_lossy());
            *slot = Some(path);
            return Ok(name);
        }
        Write { text } => {
            let path = s.save.lock().map_err(|_| "lock")?.take().ok_or("dialog")?;
            crate::profile::replace(&path,text.as_bytes()).map_err(|_| "save")?;
            Ok(())
        }
        Restore => {
            restore(&w);
            Ok(())
        }
        Hide => w.hide(),
        Exit => {
            dispatch(&w, "exit");
            Ok(())
        }
    }
    .map_err(|_| "window")?;
    Ok(json!(true))
}

use std::path::Path;
use windows_sys::Win32::{Foundation::CloseHandle, System::Threading::*};

// The event wakes one sleeping receiver per running profile. Never poll the disk.
fn event_name(root: &Path) -> Vec<u16> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    root.to_string_lossy().to_lowercase().hash(&mut h);
    format!("Local\\IPTVCraft-{:016x}\0", h.finish())
        .encode_utf16()
        .collect()
}
fn publish(from: &Path, to: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    let wide = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    unsafe {
        windows_sys::Win32::Storage::FileSystem::MoveFileW(wide(from).as_ptr(), wide(to).as_ptr())
            != 0
    }
}
pub fn forward(root: &Path, file: &Path) -> Result<(), &'static str> {
    use std::io::Write;
    let handle = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, event_name(root).as_ptr()) };
    if handle.is_null() {
        return Err("Profile still starting");
    }
    let path = root.join("pending-playlist.json");
    let result = (|| {
        let temp = root.join(format!("pending-{}.tmp", std::process::id()));
        let mut out = std::fs::File::create_new(&temp).map_err(|_| "Playlist already pending")?;
        let bytes = serde_json::to_vec(file).map_err(|_| "path")?;
        let written = out.write_all(&bytes).is_ok();
        drop(out);
        if !written || !publish(&temp, &path) {
            let _ = std::fs::remove_file(temp);
            return Err("Playlist pending or write failed");
        }
        if unsafe { SetEvent(handle) } == 0 {
            let _ = std::fs::remove_file(&path);
            return Err("Playlist delivery failed");
        }
        Ok(())
    })();
    unsafe { CloseHandle(handle) };
    result
}
pub fn listen(w: &tauri::WebviewWindow, root: PathBuf) -> std::io::Result<()> {
    let path = root.join("pending-playlist.json");
    let handle = unsafe { CreateEventW(std::ptr::null(), 0, 0, event_name(&root).as_ptr()) };
    if handle.is_null() {
        return Err(std::io::Error::last_os_error());
    }
    let event = handle as usize;
    w.state::<State>().wake.store(event, SeqCst);
    let win = w.clone();
    std::thread::Builder::new()
        .name("playlist-open".into())
        .spawn(move || {
            let h = event as *mut std::ffi::c_void;
            loop {
                if path.is_file() && crate::profile::normal(&path).is_ok() {
                    let incoming = std::fs::metadata(&path)
                        .ok()
                        .filter(|m| m.len() < 131072)
                        .and_then(|_| std::fs::read(&path).ok())
                        .and_then(|bytes| serde_json::from_slice::<String>(&bytes).ok())
                        .and_then(|name| launch_file(&mut vec![name]).ok().flatten());
                    if let Some(p) = incoming {
                        let state = win.state::<State>();
                        let Ok(mut slot) = state.file.lock() else {
                            break;
                        };
                        if slot.is_none() {
                            *slot = Some(p);
                            drop(slot);
                            let _ = std::fs::remove_file(&path);
                            restore(&win);
                            let _ = win.eval("window.craftPlaylist?.()");
                        }
                    } else {
                        let _ = std::fs::remove_file(&path);
                    }
                }
                if unsafe { WaitForSingleObject(h, INFINITE) } != 0 {
                    break;
                }
            }
            unsafe { CloseHandle(h) };
        })?;
    Ok(())
}
