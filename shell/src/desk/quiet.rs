//! Small requests that kept Node running for nothing: the lists of downloads and recordings, and what the page asks at
//! every start. The work behind them (transfers, players, servers) stays in Node, which starts when it is needed.
use super::{js_text, Desk};
use crate::db::{Row, R};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::{
    path::Path,
    sync::{mpsc::channel, Arc, Mutex},
    time::{Duration, Instant},
};
pub fn knows(channel: &str) -> bool {
    matches!(
        channel,
        "DOWNLOADS_GET_LIST" | "DOWNLOADS_GET" | "DOWNLOADS_GET_DEFAULT_FOLDER" | "RECORDINGS_GET_LIST" | "RECORDINGS_GET" | "EMBEDDED_MPV_SUPPORT" | "EMBEDDED_MPV_PREPARE"
    )
}
#[derive(Clone, Copy, PartialEq)]
enum File {
    Here(u64),
    Missing,
    Unknown,
}
/// Looks at all files at once. A sleeping disk holds up nothing for longer than a second.
fn look(paths: Vec<String>, link: bool) -> Vec<File> {
    let mut out = vec![File::Unknown; paths.len()];
    let (left, (tx, rx)) = (Arc::new(Mutex::new(paths.into_iter().enumerate())), channel());
    for _ in 0..out.len().min(4) {
        let (left, tx) = (left.clone(), tx.clone());
        std::thread::spawn(move || loop {
            let Some((i, p)) = left.lock().ok().and_then(|mut l| l.next()) else { return };
            let p = Path::new(&p);
            let m = if link { p.symlink_metadata() } else { p.metadata() };
            let f = match m {
                Ok(m) if m.is_file() => File::Here(m.len()),
                Ok(_) => File::Missing,
                Err(e) if matches!(e.raw_os_error(), Some(2 | 3 | 267)) => File::Missing,
                Err(_) => File::Unknown,
            };
            if tx.send((i, f)).is_err() {
                return;
            }
        });
    }
    drop(tx);
    let end = Instant::now() + Duration::from_secs(1);
    while let Ok((i, f)) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
        out[i] = f;
    }
    out
}
/// `file_path` as `filePath`.
fn camel(name: &str) -> String {
    let mut up = false;
    name.chars().filter_map(|c| if c == '_' { up = true; None } else if std::mem::take(&mut up) { Some(c.to_ascii_uppercase()) } else { Some(c) }).collect()
}
fn named(row: Row) -> Map<String, Value> {
    row.into_iter().map(|(k, v)| (camel(&k), v)).collect()
}
fn paths(rows: &[Map<String, Value>], wanted: impl Fn(&str) -> bool) -> Vec<String> {
    rows.iter().map(|r| if wanted(r["status"].as_str().unwrap_or("")) { js_text(&r["filePath"]) } else { String::new() }).collect()
}
/// Pictures that Node saved beside a finished download (download-artwork-cache).
fn artwork(dir: &Path, r: &Map<String, Value>) -> Option<Value> {
    let s = r.get("metadataSnapshot").unwrap_or(&Value::Null);
    let people = ["cast", "creators"].iter().flat_map(|k| s[k].as_array().into_iter().flatten()).map(|p| &p["profileUrl"]).take(6);
    let mut out = Map::new();
    for u in [&s["posterUrl"], &s["backdropUrl"], &r["posterUrl"], &s["episode"]["stillUrl"]].into_iter().chain(people) {
        let Some(u) = u.as_str().map(str::trim).filter(|u| u.starts_with("http")) else { continue };
        if r["url"] == u {
            continue;
        }
        let key = Sha256::digest(u.as_bytes()).iter().map(|b| format!("{b:02x}")).collect::<String>();
        if ["avif", "bmp", "gif", "jpg", "png", "webp"].iter().any(|e| dir.join(format!("{key}.{e}")).is_file()) {
            out.insert(u.into(), json!(format!("iptvcraft-artwork://image/{key}")));
        }
    }
    (!out.is_empty()).then_some(Value::Object(out))
}
fn downloads(desk: &Desk, rows: Vec<Row>) -> Vec<Value> {
    let mut rows: Vec<_> = rows.into_iter().map(named).collect();
    let files = look(paths(&rows, |s| s == "completed"), true);
    let dir = desk.data.join("Profile/download-artwork");
    for (r, f) in rows.iter_mut().zip(files) {
        let text = |r: &Map<String, Value>, k: &str| r[k].as_str().filter(|t| t.len() <= 128 * 1024).and_then(|t| serde_json::from_str::<Value>(t).ok());
        let (snapshot, catchup) = (text(r, "metadataSnapshot").filter(|v| v["version"] == 1), text(r, "catchup"));
        r.insert("catchup".into(), catchup.unwrap_or_default());
        // Node checked it when it saved it.
        match snapshot {
            Some(v) => r.insert("metadataSnapshot".into(), v),
            None => r.shift_remove("metadataSnapshot"),
        };
        let state = if r["status"] != "completed" { "not-applicable" } else if matches!(f, File::Here(_)) { "available" } else { "missing" };
        r.insert("fileAvailability".into(), json!(state));
        if let Some(a) = artwork(&dir, r) {
            r.insert("offlineArtwork".into(), a);
        }
    }
    rows.into_iter().map(Value::Object).collect()
}
/// Programmes noted while recording, within the limits of recording-programs.
fn programs(text: &Value) -> Option<Value> {
    let l = serde_json::from_str::<Value>(text.as_str()?).ok()?;
    let out = clean_programs(l.as_array().filter(|l| l.len() <= 64)?);
    (!out.is_empty()).then_some(Value::Array(out))
}
pub fn clean_programs(l: &[Value]) -> Vec<Value> {
    let cut = |v: &Value, n: usize| -> String { String::from_utf16_lossy(&v.as_str().unwrap_or("").trim().encode_utf16().take(n).collect::<Vec<_>>()) };
    l.iter()
        .filter_map(|p| {
            let (title, start, stop, more) = (cut(&p["title"], 512), cut(&p["start"], 65), cut(&p["stop"], 65), cut(&p["description"], 4096));
            if title.is_empty() || start.is_empty() || stop.is_empty() || start.len() > 64 || stop.len() > 64 {
                return None;
            }
            let mut o = json!({"title":title});
            if !more.is_empty() {
                o["description"] = json!(more);
            }
            o["start"] = json!(start);
            o["stop"] = json!(stop);
            Some(o)
        })
        .collect()
}
fn recordings(rows: Vec<Row>) -> Vec<Value> {
    let rows: Vec<_> = rows.into_iter().map(named).collect();
    let done = |s: &str| matches!(s, "completed" | "interrupted");
    let (files, live) = (look(paths(&rows, done), true), look(paths(&rows, |s| s == "recording"), false));
    rows.into_iter()
        .zip(files.into_iter().zip(live))
        .map(|(mut r, (f, l))| {
            let status = js_text(&r["status"]);
            r.shift_remove("ownerPid");
            if status == "recording" {
                r.insert("fileSizeBytes".into(), if let File::Here(n) = l { json!(n) } else { Value::Null });
            }
            let p = r.shift_remove("programsJson").and_then(|t| programs(&t));
            r.insert("programs".into(), p.unwrap_or_default());
            r.retain(|_, v| !v.is_null());
            let state = match f {
                _ if !done(&status) => "not-applicable",
                File::Here(_) => "available",
                File::Missing => "missing",
                File::Unknown => "unknown",
            };
            r.insert("fileAvailability".into(), json!(state));
            Value::Object(r)
        })
        .collect()
}
pub fn answer(desk: &Desk, channel: &str, a: &[Value]) -> R<Value> {
    let table = if channel.starts_with('D') { "downloads" } else { "recordings" };
    let order = if table == "downloads" { "created_at" } else { "started_at DESC" };
    let dress = |rows| if table == "downloads" { downloads(desk, rows) } else { recordings(rows) };
    match channel {
        // What the embedded player of this program can do.
        "EMBEDDED_MPV_SUPPORT" | "EMBEDDED_MPV_PREPARE" => Ok(json!({
            "supported":true,"platform":"win32","engine":"native","frameCopyAvailable":false,"frameCopyUnavailableReason":"runtime-artifact-missing",
            "capabilities":{"subtitles":true,"playbackSpeed":true,"aspectOverride":true,"videoFit":true,"screenshot":false,"recording":true,"externalSubtitles":true,"subtitleDelay":true,"subtitleStyle":true}
        })),
        "DOWNLOADS_GET_DEFAULT_FOLDER" => {
            let chosen = std::fs::read(desk.data.join("Profile/download-directory-authorization.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
            let chosen = chosen.as_ref().and_then(|v| v["directory"].as_str()).map(str::trim).filter(|d| !d.is_empty());
            let dir = chosen.map_or_else(|| desk.data.join("Downloads"), Into::into);
            Ok(json!(std::path::absolute(&dir).unwrap_or(dir).to_string_lossy()))
        }
        "DOWNLOADS_GET_LIST" | "RECORDINGS_GET_LIST" => {
            let rows = if super::truthy(&a[0]) {
                desk.reader()?.all(&format!("SELECT * FROM {table} WHERE playlist_id=? ORDER BY {order}"), &[a[0].clone()])?
            } else {
                desk.reader()?.all(&format!("SELECT * FROM {table} ORDER BY {order}"), &[])?
            };
            Ok(Value::Array(dress(rows)))
        }
        _ => {
            let rows = desk.reader()?.all(&format!("SELECT * FROM {table} WHERE id=? LIMIT 1"), &[a[0].clone()])?;
            Ok(dress(rows).pop().unwrap_or_default())
        }
    }
}
