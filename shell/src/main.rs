#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// The small panels are left out of the shipped program, and with them parts of their modules.
#![cfg_attr(not(debug_assertions), allow(dead_code))]
mod apps;
mod backend;
mod bridge;
mod db;
mod desk;
mod desktop;
mod dialogs;
mod embedded;
mod hosted;
mod integrity;
use tauri::Manager;
mod library;
mod net;
mod pin;
mod players;
mod portal;
mod profile;
mod provider;
mod remote;
mod serve;
mod store;
mod text;
mod video;
mod when;
mod work;
mod xml;
mod xz;
use std::{
    env, fs,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    process::ExitCode,
};

fn launch() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(debug_assertions)]
    if env::args().any(|a| a == "--check-embedded") && env::var_os("IPTVCRAFT_TEST_96").is_some() {
        use windows_sys::Win32::UI::HiDpi::*;
        unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE);
        }
    }
    #[cfg(debug_assertions)]
    if env::args().nth(1).as_deref() == Some("--check-desk") {
        let data = env::args().nth(2).ok_or("Missing folder")?;
        return desk::serve(data.as_ref()).map_err(|e| {
            eprintln!("{}", e.message);
            e.message.into()
        });
    }
    #[cfg(debug_assertions)]
    if env::args().nth(1).as_deref() == Some("--check-tune") {
        for (k, v) in work::play::tune(&serde_json::from_str(&env::args().nth(2).unwrap_or_default())?) {
            println!("{k}={v}");
        }
        return Ok(());
    }
    #[cfg(debug_assertions)]
    if env::args().nth(1).as_deref() == Some("--check-host") {
        serve::check::run(env::args().nth(2).ok_or("Missing folder")?.as_ref());
        return Ok(());
    }
    let complete = env::args().skip(1).eq(["--verify-runtime", "--complete"]);
    if complete || env::args().skip(1).eq(["--verify-runtime"]) {
        integrity::tidy();
        integrity::all(complete)?;
        println!("IPTVCraft bundled runtime verified");
        return Ok(());
    }
    let mut args: Vec<_> = env::args()
        .skip(1)
        .filter(|s| {
            !cfg!(debug_assertions)
                || s != "--check-desktop"
                    && s != "--check-bridge"
                    && s != "--check-profile"
                    && s != "--check-sources"
                    && s != "--check-catalog"
                    && s != "--check-players"
                    && s != "--check-embedded"
                    && s != "--check-hosted"
                    && s != "--check-media"
        })
        .collect();
    let mut name = if args.first().is_some_and(|s| s == "--profile") && args.len() > 1 {
        args.remove(0);
        Some(args.remove(0))
    } else {
        None
    };
    let minimized = args.iter().any(|s| s == "--minimized");
    args.retain(|s| s != "--minimized");
    // After a restart by the program itself the file is open already.
    let file = desktop::launch_file(&mut args)?.filter(|_| env::var_os("IPTVCRAFT_AGAIN").is_none());
    env::remove_var("IPTVCRAFT_AGAIN");
    let base = env::current_exe()?.parent().unwrap().join("Data");
    // An imported library can be the one opened by a plain launch.
    if name.is_none() && args.is_empty() {
        name = profile::preferred(&base)?;
    }
    let root = profile::select(&base, name.as_deref())?;

    let _lock = match fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(root.join("shell.lock"))
    {
        Err(e) if e.raw_os_error() == Some(32) => {
            if !args.is_empty() {
                return Err("Profile in use".into());
            }
            if let Some(p) = file {
                desktop::forward(&root, &p)?;
            }
            println!("IPTVCraft is already running");
            return Ok(());
        }
        file => file?,
    };
    let data = if name.is_some() {
        let Some(path) = profile::activate(&root, &args)? else {
            return Ok(());
        };
        path
    } else {
        if !args.is_empty() {
            return Err("Maintenance requires --profile NAME".into());
        }
        root.clone()
    };
    for name in [
        "",
        "Profile",
        "Temp",
        "AppData",
        "LocalAppData",
        "Downloads",
        "WebView2",
    ] {
        let path = data.join(name);
        fs::create_dir_all(&path)?;
        if path.symlink_metadata()?.file_attributes() & 0x400 != 0 {
            return Err("Portable directories cannot be reparse points".into());
        }
    }

    profile::dir(&data.join("databases"))?;
    let db = profile::settle(&data);
    if !db.try_exists()? {
        let fresh = data
            .join("databases")
            .join(format!("new-{}.db", std::process::id()));
        if fresh.try_exists()? {
            return Err("Incomplete database setup".into());
        }
        library::prepare(&fresh, true)?;
        fs::rename(fresh, &db)?;
    } else {
        profile::normal(&db)?;
        library::startup(&db)?;
    }
    for (key, name) in [
        ("TEMP", "Temp"),
        ("TMP", "Temp"),
        ("APPDATA", "AppData"),
        ("LOCALAPPDATA", "LocalAppData"),
        ("WEBVIEW2_USER_DATA_FOLDER", "WebView2"),
    ] {
        // Players outside this app start with the folders of the user.
        let own = format!("CRAFT_OS_{key}");
        if let (None, Some(v)) = (env::var_os(&own), env::var_os(key)) {
            env::set_var(own, v);
        }
        env::set_var(key, data.join(name));
    }
    backend::early(&data);
    let version = tauri::webview_version().map_err(|_| {
        "WebView2 Runtime unavailable. Install the x64 WebView2 Runtime offline and retry."
    })?;
    println!("WebView2 {version}");
    let media = data.clone();
    let art = data.join("Profile/download-artwork");
    bridge::install(tauri::Builder::default())
        .register_uri_scheme_protocol("craftmedia", move |_, req| {
            provider::files::serve(&media, req)
        })
        .register_uri_scheme_protocol("craftart", move |_, req| backend::artwork(&art, req))
        .manage(store::Store {
            data: data.clone(),
            access: Default::default(),
        })
        .setup(move |app| {
            #[cfg(debug_assertions)]
            if env::args().any(|a| a == "--check-media") {
                let port = env::var("IPTVCRAFT_TEST_PORT")?.parse::<u16>()?;
                let url: tauri::Url = format!("http://127.0.0.1:{port}/test").parse()?;
                let origin = url.origin();
                tauri::WebviewWindowBuilder::new(
                    app,
                    "media-test",
                    tauri::WebviewUrl::External(url),
                )
                .on_navigation(move |u| u.origin() == origin)
                .on_document_title_changed(|w, title| {
                    let _ = w.set_title(&title);
                })
                .data_directory(data.join("WebView2"))
                .build()?;
                return Ok(());
            }
            let window = tauri::WebviewWindowBuilder::new(
                app,
                "main",
                tauri::WebviewUrl::App("index.html".into()),
            )
            .on_navigation(bridge::navigate)
            // Pages never open windows. The tip button of the About page goes to the browser of the user.
            .on_new_window(|url, _| {
                if url.as_str() == work::files::TIP {
                    work::files::tip();
                }
                tauri::webview::NewWindowResponse::Deny
            })
            .initialization_script(
                if cfg!(debug_assertions) && env::args().any(|a| a == "--check-hosted") {
                    format!(
                        "window.mediaPort={};window.fixturePort={};{}",
                        env::var("IPTVCRAFT_MEDIA_PORT")?.parse::<u16>()?,
                        env::var("IPTVCRAFT_TEST_PORT")?.parse::<u16>()?,
                        include_str!("../../checks/hosted-ui.js")
                    )
                } else {
                    String::new()
                },
            )
            .initialization_script(
                if cfg!(debug_assertions) && env::args().any(|a| a == "--check-embedded") {
                    format!(
                        "window.fixturePort={};{}",
                        env::var("IPTVCRAFT_TEST_PORT")?.parse::<u16>()?,
                        if env::var_os("IPTVCRAFT_CAPTIONS").is_some() {
                            include_str!("../../checks/captions-ui.js")
                        } else {
                            include_str!("../../checks/embedded-ui.js")
                        }
                    )
                } else {
                    String::new()
                },
            )
            .initialization_script(
                if cfg!(debug_assertions) && env::args().any(|a| a == "--check-players") {
                    let port = env::var("IPTVCRAFT_TEST_PORT")?.parse::<u16>()?;
                    format!(
                        "window.fixturePort={port};{}",
                        include_str!("../../checks/players-ui.js")
                    )
                } else {
                    String::new()
                },
            )
            .initialization_script(
                if cfg!(debug_assertions) && env::args().any(|a| a == "--check-catalog") {
                    let port = env::var("IPTVCRAFT_TEST_PORT")?.parse::<u16>()?;
                    format!(
                        "window.fixturePort={port};window.phase={:?};{}",
                        env::var("IPTVCRAFT_TEST_PHASE")?,
                        include_str!("../../checks/catalog-ui.js")
                    )
                } else {
                    String::new()
                },
            )
            .initialization_script(
                if cfg!(debug_assertions) && env::args().any(|a| a == "--check-sources") {
                    let port = env::var("IPTVCRAFT_TEST_PORT")?.parse::<u16>()?;
                    format!(
                        "window.fixturePort={port};{}",
                        include_str!("../../checks/source-ui.js")
                    )
                } else {
                    String::new()
                },
            )
            .initialization_script(if env::args().any(|a| a == "--check-profile") {
                if cfg!(debug_assertions) {
                    include_str!("../../checks/profile-ui.js")
                } else {
                    ""
                }
            } else if cfg!(debug_assertions) && env::args().any(|a| a == "--check-desktop") {
                include_str!("../../checks/desktop-ui.js")
            } else if env::args().any(|a| a == "--check-bridge") {
                "window.checkBridge=true;"
            } else {
                ""
            })
            .visible(!minimized)
            // The full desktop screens draw their own title bar.
            .decorations(!backend::present())
            .title("IPTVCraft")
            .on_document_title_changed(|window, title| {
                let _ = window.set_title(&title);
            })
            .inner_size(
                if backend::present() { 1280. } else { 860. },
                if backend::present() { 720. } else { 540. },
            )
            .min_inner_size(
                if backend::present() { 900. } else { 480. },
                if backend::present() { 600. } else { 320. },
            )
            .data_directory(data.join("WebView2"))
            .build()?;
            desktop::setup(app, &window, file)?;
            desktop::listen(&window, root)?;
            // Start beside the page. The page reports a failure when it connects.
            let early = window.clone();
            std::thread::spawn(move || early.state::<backend::Backend>().begin(&early));
            #[cfg(debug_assertions)]
            {
                let parent = window.hwnd()?.0 as usize;
                app.manage([embedded::Host::new(parent)?, embedded::Host::new(parent)?]);
            }
            Ok(())
        })
        .run(context())?;
    Ok(())
}
/// The settings and the screens in this program.
pub fn context() -> tauri::Context {
    tauri::generate_context!()
}
/// Terminals and pipes receive text. A double click has neither.
fn silent() -> bool {
    use windows_sys::Win32::System::Console::*;
    unsafe {
        let h = GetStdHandle(STD_ERROR_HANDLE);
        (h.is_null() || h as isize == -1) && AttachConsole(ATTACH_PARENT_PROCESS) == 0
    }
}
fn main() -> ExitCode {
    let silent = silent();
    match launch() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let message = e.to_string();
            let safe=match message.as_str(){
                "Runtime integrity check failed"|"Invalid profile"|"Profile in use"|"Corrupt backup"|"Invalid backup"|"Reparse point refused"|"Incomplete database setup"|"Invalid database"|"Expected a playlist"|"WebView2 Runtime unavailable. Install the x64 WebView2 Runtime offline and retry."=>message.as_str(),
                _=>"Operation failed. Check the selected profile and local runtime."
            };
            eprintln!("IPTVCraft: {safe}");
            if silent {
                use windows_sys::Win32::UI::WindowsAndMessaging::*;
                let text: Vec<u16> = safe.encode_utf16().chain([0]).collect();
                let title: Vec<u16> = "IPTVCraft".encode_utf16().chain([0]).collect();
                unsafe {
                    MessageBoxW(
                        std::ptr::null_mut(),
                        text.as_ptr(),
                        title.as_ptr(),
                        MB_ICONERROR,
                    );
                }
            }
            ExitCode::FAILURE
        }
    }
}
