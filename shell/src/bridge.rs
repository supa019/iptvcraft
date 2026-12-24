use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use tauri::{
    ipc::{Channel, InvokeBody, JavaScriptChannelId, Request, Response},
    Manager, Webview,
};
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
enum Operation {
    #[cfg(debug_assertions)]
    Hosted {
        request: crate::hosted::Action,
        callback: Option<JavaScriptChannelId>,
    },
    #[cfg(debug_assertions)]
    Embedded {
        #[serde(default)]
        pane: usize,
        request: crate::embedded::Action,
    },
    #[cfg(debug_assertions)]
    Remote {
        request: crate::remote::Action,
    },
    #[cfg(debug_assertions)]
    Player {
        request: crate::players::Action,
    },
    #[cfg(debug_assertions)]
    Provider {
        request: crate::provider::Action,
    },
    Profile {
        request: crate::store::Action,
    },
    Shell {
        action: crate::desktop::Action,
    },
    Version {},
    State {},
    Watch {
        callback: JavaScriptChannelId,
    },
    Cancel {},
}
#[derive(Serialize)]
#[serde(untagged)]
enum Reply {
    Profile(serde_json::Value),
    Version(&'static str),
    State(WindowState),
    Done(bool),
}
#[derive(Serialize, Clone)]
struct WindowState {
    #[serde(rename = "isMaximized")]
    maximized: bool,
    #[serde(rename = "isFullScreen")]
    fullscreen: bool,
}
type Watch = Mutex<Option<Channel<WindowState>>>;
fn snapshot(w: &tauri::Window) -> tauri::Result<WindowState> {
    Ok(WindowState {
        maximized: w.is_maximized()?,
        fullscreen: w.is_fullscreen()?,
    })
}
fn local(url: &tauri::Url) -> bool {
    url.scheme() == "http"
        && url.origin().ascii_serialization() == "http://tauri.localhost"
        && url.username().is_empty()
        && url.password().is_none()
}
// Bound work before cloning or deserializing the IPC payload. Accommodate
// the existing 32 MiB playlist input plus metadata and nested catalog data.
fn charge(value: &serde_json::Value, remaining: &mut usize, depth: u8) -> Result<(), &'static str> {
    use serde_json::Value::*;
    if depth > 64 {
        return Err("limit");
    }
    let mut debit = |n: usize| -> Result<(), &'static str> {
        *remaining = remaining.checked_sub(n).ok_or("limit")?;
        Ok(())
    };
    debit(16)?;
    match value {
        String(s) => debit(s.len())?,
        Object(map) => {
            for (k, v) in map {
                *remaining = remaining.checked_sub(k.len()).ok_or("limit")?;
                charge(v, remaining, depth + 1)?;
            }
        }
        Array(items) => {
            for v in items {
                charge(v, remaining, depth + 1)?
            }
        }
        _ => {}
    }
    Ok(())
}
/// JSON starts the backend and connects its events. Raw bytes carry one message.
#[tauri::command]
async fn backend(webview: Webview, request: Request<'_>) -> Result<Response, &'static str> {
    if webview.label() != "main" || !local(&webview.url().map_err(|_| "origin")?) {
        return Err("origin");
    }
    let state = webview.state::<crate::backend::Backend>();
    match request.body() {
        InvokeBody::Raw(body) => state.call(body.clone()).await.map(Response::new),
        InvokeBody::Json(v) => {
            let id: JavaScriptChannelId =
                serde_json::from_value(v["callback"].clone()).map_err(|_| "invalid")?;
            let (view, events) = (webview.clone(), id.channel_on(webview.clone()));
            let on = tauri::async_runtime::spawn_blocking(move || {
                let window = view.get_webview_window("main").ok_or("window")?;
                view.state::<crate::backend::Backend>().start(&window, events)
            })
            .await
            .map_err(|_| "worker")??;
            Ok(Response::new(on.to_string()))
        }
    }
}
#[tauri::command]
async fn desktop(
    webview: Webview,
    request: Request<'_>,
    watch: tauri::State<'_, Watch>,
) -> Result<Reply, &'static str> {
    if webview.label() != "main" || !local(&webview.url().map_err(|_| "origin")?) {
        return Err("origin");
    }
    let InvokeBody::Json(value) = request.body() else {
        return Err("invalid");
    };
    charge(value, &mut (256 * 1024 * 1024), 0)?;
    let op: Operation = serde_json::from_value(value.clone()).map_err(|_| "invalid")?;
    let state = || snapshot(&webview.window()).map_err(|_| "window");
    match op {
        Operation::Shell { action } => crate::desktop::run(&webview, action).map(Reply::Profile),
        #[cfg(debug_assertions)]
        Operation::Hosted { request, callback } => {
            let app = webview.app_handle().clone();
            let events = callback.map(|c| c.channel_on(webview.clone()));
            tauri::async_runtime::spawn_blocking(move || {
                app.state::<crate::hosted::Server>().run(
                    &app.state::<crate::store::Store>().data,
                    request,
                    events,
                )
            })
            .await
            .map_err(|_| "worker")?
            .map(Reply::Profile)
        }
        #[cfg(debug_assertions)]
        Operation::Embedded { pane, request } => {
            let view = webview.clone();
            tauri::async_runtime::spawn_blocking(move || {
                view.state::<[crate::embedded::Host; 2]>()
                    .get(pane)
                    .ok_or("pane")?
                    .run(&view, request)
            })
            .await
            .map_err(|_| "worker")?
            .map(Reply::Profile)
        }
        #[cfg(debug_assertions)]
        Operation::Remote { request } => {
            let app = webview.app_handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                app.state::<crate::remote::Remote>()
                    .run(&app.state::<crate::store::Store>().data, request)
            })
            .await
            .map_err(|_| "worker")?
            .map(Reply::Profile)
        }
        #[cfg(debug_assertions)]
        Operation::Player { request } => {
            let app = webview.app_handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                app.state::<crate::players::Players>()
                    .run(&app.state::<crate::store::Store>().data, request)
            })
            .await
            .map_err(|_| "worker")?
            .map(Reply::Profile)
        }
        #[cfg(debug_assertions)]
        Operation::Provider { request } => {
            let app = webview.app_handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                app.state::<crate::provider::Jobs>()
                    .run(&app.state::<crate::store::Store>().data, request)
            })
            .await
            .map_err(|_| "worker")?
            .map(Reply::Profile)
        }
        Operation::Profile { request } => {
            let app = webview.app_handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                app.state::<crate::store::Store>().handle(request)
            })
            .await
            .map_err(|_| "worker")?
            .map(Reply::Profile)
        }
        Operation::Version {} => Ok(Reply::Version(env!("CARGO_PKG_VERSION"))),
        Operation::State {} => Ok(Reply::State(state()?)),
        Operation::Watch { callback } => {
            let initial = state()?;
            let mut slot = watch.lock().map_err(|_| "lock")?;
            if slot.is_some() {
                return Err("busy");
            }
            let channel = callback.channel_on(webview.clone());
            channel.send(initial).map_err(|_| "event")?;
            *slot = Some(channel);
            Ok(Reply::Done(true))
        }
        Operation::Cancel {} => Ok(Reply::Done(
            watch.lock().map_err(|_| "lock")?.take().is_some(),
        )),
    }
}
pub fn install(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    // The small panels, which only tests of the shell use.
    #[cfg(debug_assertions)]
    let builder = builder
        .manage(crate::provider::Jobs::default())
        .manage(crate::players::Players::default())
        .manage(crate::hosted::Server::default())
        .manage(crate::remote::Remote::default());
    builder
        .manage(Watch::default())
        .manage(crate::backend::Backend::default())
        .invoke_handler(tauri::generate_handler![desktop, backend])
        .on_window_event(|w, event| {
            if matches!(event, tauri::WindowEvent::Destroyed) && w.label() == "main" {
                w.state::<crate::backend::Backend>().stop();
                #[cfg(debug_assertions)]
                {
                    w.state::<crate::hosted::Server>().stop();
                    w.state::<crate::players::Players>().shutdown();
                    if let Some(h) = w.try_state::<[crate::embedded::Host; 2]>() {
                        for host in h.iter() {
                            host.stop();
                        }
                    }
                }
            }
            if matches!(event, tauri::WindowEvent::Resized(_)) {
                if let Ok(s) = snapshot(w) {
                    let watch = w.state::<Watch>();
                    if let Ok(slot) = watch.lock() {
                        if let Some(ch) = slot.as_ref() {
                            let _ = ch.send(s);
                        }
                    };
                }
            }
        })
}
pub fn navigate(url: &tauri::Url) -> bool {
    let allowed = local(url);
    if !allowed {
        println!("Blocked nonlocal navigation");
    }
    allowed
}
#[test]
fn rejects_hosted() {
    for url in [
        "http://localhost:8080/",
        "http://tauri.localhost.evil/",
        "http://tauri.localhost:8080/",
        "https://tauri.localhost/",
        "file:///index.html",
    ] {
        assert!(!local(&url.parse().unwrap()));
    }
    assert!(local(&"http://tauri.localhost/index.html".parse().unwrap()));
}

#[test]
fn command_limits() {
    use serde_json::json;
    let mut v = json!({"op":"version"});
    assert!(charge(&v, &mut 64, 0).is_ok());
    for _ in 0..65 {
        v = json!([v]);
    }
    assert_eq!(charge(&v, &mut 8192, 0), Err("limit"));
    assert_eq!(charge(&json!("x".repeat(1025)), &mut 1024, 0), Err("limit"));
    for value in [
        json!({"op":"shell","action":{"kind":"write","text":"x","path":"unselected"}}),
        json!({"op":"run"}),
        json!({"op":"version","extra":true}),
    ] {
        assert!(serde_json::from_value::<Operation>(value).is_err());
    }
}
