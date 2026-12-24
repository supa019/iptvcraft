//! M3U playlists: fetching, reading and refreshing (events/playlist*, playlist-refresh.worker, iptv-playlist-parser).
use super::{js_text, truthy, Desk};
use crate::{
    db::{Fail, R},
    net,
};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::{
    collections::{BTreeSet, HashMap},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
        mpsc::{channel, RecvTimeoutError},
        Arc, LazyLock, Mutex,
    },
    time::{Duration, Instant},
};
pub fn knows(channel: &str) -> bool {
    matches!(
        channel,
        "fetch-playlist-by-url" | "update-playlist-from-file-path" | "open-playlist-from-file" | "AUTO_UPDATE" | "PLAYLIST:REFRESH" | "PLAYLIST:CANCEL_REFRESH" | "save-file-dialog" | "write-file" | "STREAM_PROBE_URL" | "XTREAM_PROBE_URL"
    ) && !net::proxied()
}
fn re(text: &str) -> Regex {
    Regex::new(text).unwrap()
}
/// `trim()` of the page.
fn trim(t: &str) -> &str {
    t.trim_matches(|c: char| c == '\u{feff}' || c.is_whitespace() && c != '\u{85}')
}
/// All `name="value"` of a line in order.
fn attributes(line: &str) -> Vec<(&str, &str)> {
    let (mut out, mut from) = (vec![], 0);
    while let Some(at) = line[from..].find("=\"").map(|i| i + from) {
        let name = line[from..at].rfind(|c: char| !c.is_ascii_alphanumeric() && c != '-').map_or(from, |i| from + i + line[from + i..].chars().next().map_or(1, char::len_utf8));
        let value = at + 2;
        if name == at {
            from = value;
            continue;
        }
        let Some(end) = line[value..].find('"').map(|i| i + value) else { break };
        out.push((&line[name..at], &line[value..end]));
        from = end + 1;
    }
    out
}
const WANTED: [&str; 15] = [
    "tvg-id", "tvg-name", "tvg-logo", "tvg-url", "tvg-rec", "tvg-shift", "group-title", "referrer", "user-agent", "catchup", "catchup-days", "catchup-source", "timeshift", "lang", "radio",
];
/// The first attribute whose name ends like the wanted one.
fn fields(line: &str) -> [&str; 15] {
    let mut out = [None; 15];
    for (name, value) in attributes(line) {
        for (w, o) in WANTED.iter().zip(out.iter_mut()) {
            if o.is_none() && name.len() >= w.len() && name.as_bytes()[name.len() - w.len()..].eq_ignore_ascii_case(w.as_bytes()) {
                *o = Some(value);
            }
        }
    }
    out.map(|o| o.unwrap_or(""))
}
/// The text after the first comma outside of attribute values.
fn title(line: &str) -> String {
    let (mut clean, mut rest) = (String::new(), line);
    while let Some(i) = rest.find("=\"") {
        let Some(end) = rest[i + 2..].find('"') else { break };
        clean.push_str(&rest[..i]);
        rest = &rest[i + 2 + end + 1..];
    }
    clean.push_str(rest);
    clean.split_once(',').map(|(_, n)| n.to_string()).unwrap_or_default()
}
#[derive(Default)]
struct Item {
    name: String,
    f: Vec<String>,
    url: Option<String>,
    raw: String,
    line: usize,
}
pub struct List {
    header: String,
    items: Vec<Item>,
}
/// Reads a playlist. Lines that start with # belong to the entry they stand in.
pub fn parse(text: &str) -> Result<List, &'static str> {
    static OPTION: LazyLock<[Regex; 2]> = LazyLock::new(|| [re(r"(?i):http-referrer=([^\n\r\u2028\u2029]*)"), re(r"(?i):http-user-agent=([^\n\r\u2028\u2029]*)")]);
    static PARAM: LazyLock<[Regex; 2]> = LazyLock::new(|| [re(r"(?i)referer=([0-9A-Za-z_][^&]*)"), re(r"(?i)user-agent=([0-9A-Za-z_][^&]*)")]);
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).enumerate().peekable();
    // The last line has no line end that could take its \r.
    let last = text.ends_with('\r').then(|| text.rfind('\n').map_or(text, |i| &text[i + 1..]));
    let total = text.matches('\n').count();
    while lines.next_if(|(_, l)| trim(l).is_empty()).is_some() {}
    let header = trim(lines.next().map_or("", |l| l.1)).to_string();
    if !header.get(..7).is_some_and(|h| h.eq_ignore_ascii_case("#EXTM3U")) {
        return Err("Playlist is not valid");
    }
    let (mut items, mut current, mut props) = (vec![], None::<Item>, String::new());
    for (n, raw) in lines {
        let raw = last.filter(|_| n == total).unwrap_or(raw);
        let line = trim(raw);
        if line.starts_with("#EXTINF:") {
            let mut all = std::mem::take(&mut props);
            all.push_str(raw);
            // An entry without an address gives way to the next one.
            current = Some(Item { name: title(line), f: fields(line).map(String::from).to_vec(), url: None, raw: all, line: n + 1 });
            continue;
        }
        let Some(c) = current.as_mut() else {
            if line.len() > 10 && line.get(..10).is_some_and(|p| p.eq_ignore_ascii_case("#KODIPROP:")) {
                props.push_str(raw);
                props.push_str("\r\n");
            }
            continue;
        };
        c.raw.push_str("\r\n");
        c.raw.push_str(raw);
        if line.starts_with('#') {
            let mut set = |i: usize, v: Option<regex::Captures>| {
                if let Some(v) = v.map(|m| m[1].replace('"', "")).filter(|v| !v.is_empty()) {
                    c.f[i] = v;
                }
            };
            if line.starts_with("#EXTVLCOPT:") {
                set(7, OPTION[0].captures(line));
                set(8, OPTION[1].captures(line));
            } else if let Some(v) = line.strip_prefix("#EXTGRP:") {
                let v = v.split(['\n', '\r', '\u{2028}', '\u{2029}']).next().unwrap_or("").replace('"', "");
                if !v.is_empty() {
                    c.f[6] = v;
                }
            }
            continue;
        }
        let url = line.split('|').next().unwrap_or("");
        if url.is_empty() {
            continue;
        }
        let params = line.rsplit('|').next().unwrap_or("");
        for (i, p) in PARAM.iter().enumerate() {
            if let Some(m) = p.captures(params) {
                c.f[7 + i] = m[1].into();
            }
        }
        c.url = Some(url.into());
        items.extend(current.take());
    }
    items.extend(current);
    Ok(List { header, items })
}
/// Value of an attribute in a line, with any kind of quotes.
fn attribute<'a>(raw: &'a str, one: &Regex) -> Option<&'a str> {
    let m = one.captures(raw)?;
    m.get(2).or(m.get(3)).or(m.get(4)).map(|m| m.as_str())
}
fn unique(l: impl Iterator<Item = String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    l.filter(|u| seen.insert(u.clone())).collect()
}
fn region(v: &str) -> Option<String> {
    let v = trim(v).to_lowercase();
    (v.len() == 2 && v.bytes().all(|b| b.is_ascii_lowercase())).then_some(v)
}
/// Guides named in the header: all of them, and those to load without being asked.
fn guides(list: &List) -> (Vec<String>, Vec<String>) {
    static NAMES: LazyLock<Vec<(&str, Regex)>> = LazyLock::new(|| ["x-tvg-url", "url-tvg", "tvg-url"].map(|n| (n, re(&format!(r#"(?i)(?-u:\b){n}\s*=\s*("([^"]*)"|'([^']*)'|([^\s]+))"#)))).into());
    static URL: LazyLock<Regex> = LazyLock::new(|| re(r#"(?i)(?-u:\b)https?://[^\s,"']+"#));
    static TAGS: LazyLock<[Regex; 2]> = LazyLock::new(|| ["tvg-country", "tvg-language"].map(|n| re(&format!(r#"(?i)(?-u:\b){n}\s*=\s*("([^"]*)"|'([^']*)'|([^\s,]+))"#))));
    let own = attributes(&list.header);
    let mut found = vec![];
    for (name, one) in NAMES.iter() {
        // Only the first two are kept as attributes.
        let first = own.iter().find(|(n, _)| n.to_ascii_lowercase().ends_with(name)).map(|a| a.1).filter(|_| *name != "tvg-url");
        for v in [first, attribute(&list.header, one)].into_iter().flatten() {
            found.extend(URL.find_iter(v).map(|m| m.as_str().to_string()));
        }
    }
    let found = unique(found.into_iter());
    if found.len() <= 5 {
        return (found.clone(), found);
    }
    let (mut countries, mut languages) = (BTreeSet::new(), BTreeSet::new());
    for i in &list.items {
        if let Some(v) = attribute(&i.raw, &TAGS[0]) {
            countries.extend(v.split(|c: char| c == ';' || c == ',' || c.is_whitespace()).filter_map(region));
        }
        let id = trim(&i.f[0]).to_lowercase();
        if let Some((_, end)) = id.rsplit_once('.') {
            countries.extend(region(end).filter(|r| r == end));
        }
        if let Some(v) = attribute(&i.raw, &TAGS[1]) {
            let v = trim(v).to_lowercase();
            let names = [("arabic", "ar"), ("english", "en"), ("french", "fr"), ("german", "de"), ("italian", "it"), ("polish", "pl"), ("portuguese", "pt"), ("russian", "ru"), ("spanish", "es"), ("turkish", "tr"), ("ukrainian", "uk")];
            languages.extend(region(&v).or_else(|| names.iter().find(|n| n.0 == v).map(|n| n.1.into())));
        }
    }
    let good = |u: &String| {
        let path = tauri::Url::parse(u).map_or(u.clone(), |u| u.path().to_string());
        let parts: Vec<String> = path.split('/').map(|s| trim(s).to_lowercase()).filter(|s| !s.is_empty()).collect();
        let Some(code) = parts.iter().position(|p| p == "guides").and_then(|i| parts.get(i + 1)) else { return false };
        let mut code = code.split('-').map(region);
        let (country, language) = (code.next().flatten(), code.next().flatten());
        country.is_some_and(|c| countries.contains(&c)) || countries.is_empty() && language.is_some_and(|l| languages.contains(&l))
    };
    let mut chosen: Vec<String> = found.iter().filter(|u| good(u)).take(12).cloned().collect();
    if chosen.is_empty() {
        chosen = found[..5].to_vec();
    }
    (found, chosen)
}
/// A 128-bit key in hexadecimal or base64.
fn key(v: Option<&str>) -> Option<String> {
    let v = trim(v?);
    let compact = v.replace('-', "").to_lowercase();
    if compact.len() == 32 && compact.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Some(compact);
    }
    let core = v.trim_end_matches('=');
    if core.len() != 22 || !matches!(v.len(), 22 | 24) {
        return None;
    }
    let bytes = crate::backend::decode(&core.replace('-', "+").replace('_', "/"))?;
    Some(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
fn keys(v: &str) -> Option<Value> {
    let mut out = Map::new();
    let mut put = |kid: Option<&str>, k: Option<&str>| -> Option<()> {
        out.insert(key(kid)?, json!(key(k)?));
        Some(())
    };
    if v.starts_with('{') {
        let v: Value = serde_json::from_str(v).ok()?;
        if let Some(l) = v["keys"].as_array() {
            for e in l {
                put(e["kid"].as_str(), e["k"].as_str())?;
            }
        } else {
            for (kid, k) in v.as_object()? {
                put(Some(kid), Some(k.as_str()?))?;
            }
        }
    } else {
        for pair in v.split(',').filter(|_| !v.is_empty()) {
            let mut p = pair.split(':');
            put(p.next(), p.next())?;
            if p.next().is_some() {
                return None;
            }
        }
    }
    (!out.is_empty()).then_some(Value::Object(out))
}
fn drm(raw: &str) -> Option<Value> {
    if !raw.to_ascii_lowercase().contains("#kodiprop:") {
        return None;
    }
    let mut props = HashMap::new();
    for l in raw.split('\n').map(trim) {
        if l.get(..10).is_some_and(|p| p.eq_ignore_ascii_case("#kodiprop:")) {
            if let Some((n, v)) = l[10..].split_once('=').filter(|(n, _)| !n.is_empty()) {
                if let Some(n) = trim(n).to_lowercase().strip_prefix("inputstream.adaptive.").filter(|n| matches!(*n, "license_type" | "license_key" | "drm_legacy")) {
                    props.insert(n.to_string(), trim(v).to_string());
                }
            }
        }
    }
    let mut kind = props.remove("license_type").unwrap_or_default();
    let mut license = props.remove("license_key").unwrap_or_default();
    if let Some(old) = props.get("drm_legacy").filter(|o| !o.is_empty() && (kind.is_empty() || license.is_empty())) {
        let (k, l) = old.split_once('|').unwrap_or((old, ""));
        if kind.is_empty() {
            kind = trim(k).into();
        }
        if license.is_empty() {
            license = trim(l).into();
        }
    }
    if kind.is_empty() && license.is_empty() {
        return None;
    }
    let kind = kind.to_lowercase();
    let clear = matches!(kind.as_str(), "" | "clearkey" | "org.w3.clearkey").then(|| keys(&license)).flatten();
    Some(match clear {
        Some(k) => json!({"licenseType":if kind.is_empty() { "clearkey" } else { &kind },"supported":true,"clearKeys":k}),
        None => json!({"licenseType":kind,"supported":false}),
    })
}
/// Random ids for entries, many at once.
fn ids(n: usize) -> R<Vec<String>> {
    use windows_sys::Win32::Security::Cryptography::*;
    let mut b = vec![0u8; n * 16];
    if n > 0 && unsafe { BCryptGenRandom(std::ptr::null_mut(), b.as_mut_ptr(), b.len() as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) } != 0 {
        return Err("No random numbers".into());
    }
    Ok(b.chunks_mut(16)
        .map(|b| {
            b[6] = b[6] & 15 | 64;
            b[8] = b[8] & 63 | 128;
            let h: String = b.iter().map(|b| format!("{b:02x}")).collect();
            format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
        })
        .collect())
}
/// The playlist in the form that the library stores.
pub fn object(title: Value, list: List, from: &str, file: bool) -> R<Value> {
    let (found, enabled) = guides(&list);
    let mut id = ids(list.items.len() + 1)?.into_iter();
    let mut attrs = Map::new();
    for name in ["x-tvg-url", "url-tvg"] {
        if let Some((_, v)) = attributes(&list.header).into_iter().find(|(n, _)| n.to_ascii_lowercase().ends_with(name)).filter(|a| !a.1.is_empty()) {
            attrs.insert(name.into(), json!(v));
        }
    }
    let mut out = json!({"_id":id.next(),"filename":title,"title":title,"count":list.items.len()});
    let items: Vec<Value> = list
        .items
        .into_iter()
        .zip(id)
        .map(|(i, id)| {
            let mut f = i.f.into_iter().map(Value::String);
            let mut n = || f.next().unwrap_or_default();
            let mut v = json!({"name":i.name,"tvg":{"id":n(),"name":n(),"logo":n(),"url":n(),"rec":n(),"shift":n()},"group":{"title":n()},"http":{"referrer":n(),"user-agent":n()}});
            if let Some(u) = i.url {
                v["url"] = json!(u);
            }
            let d = drm(&i.raw);
            v["raw"] = json!(i.raw);
            v["line"] = json!(i.line);
            v["catchup"] = json!({"type":n(),"days":n(),"source":n()});
            for k in ["timeshift", "lang", "radio"] {
                v[k] = n();
            }
            v["id"] = json!(id);
            if let Some(d) = d {
                v["drm"] = d;
            }
            v
        })
        .collect();
    out["playlist"] = json!({"header":{"attrs":attrs,"raw":list.header}});
    out["playlist"]["items"] = Value::Array(items);
    let now = crate::when::iso_now();
    out["importDate"] = json!(now);
    out["lastUsage"] = json!(now);
    out["favorites"] = json!([]);
    out["autoRefresh"] = json!(false);
    for (k, l) in [("epgUrls", enabled), ("detectedEpgUrls", found)] {
        if !l.is_empty() {
            out[k] = json!(l);
        }
    }
    out[if file { "filePath" } else { "url" }] = json!(from);
    if let (true, Some(o)) = (title.is_null(), out.as_object_mut()) {
        o.shift_remove("title");
        o.shift_remove("filename");
    }
    Ok(out)
}
fn agent(v: &Value) -> Option<String> {
    v.as_str().map(trim).filter(|a| !a.is_empty()).map(String::from)
}
const NOWHERE: &str = "URL host could not be resolved";
fn failed(e: net::Failure, url: &str) -> Fail {
    if e.code == "ERR_TLS_CERT" {
        let host = tauri::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_lowercase));
        let v = json!({"code":"invalid-tls-certificate","host":host,"message":"Certificate for this playlist host is invalid."});
        return Fail { name: "SecurityPolicyError", message: format!("IPTVCRAFT_SECURITY_ERROR:{v}") };
    }
    let name = match e.code {
        net::UNSAFE => "UnsafeUrlError",
        net::CANCELLED => "CanceledError",
        _ if ["connect ", "getaddrinfo "].iter().any(|s| e.message.starts_with(s)) => "Error",
        _ => "AxiosError",
    };
    Fail { name, message: e.message }
}
fn download(url: &str, title: &Value, own: Option<String>, trust: &Value, timeout: u64, stop: &AtomicBool, step: &dyn Fn()) -> R<Value> {
    let trust: Vec<String> = trust.as_array().into_iter().flatten().filter_map(Value::as_str).map(|t| trim(t).to_lowercase()).collect();
    let ask = net::Ask {
        url: url.into(),
        headers: vec![("Accept".into(), "application/json, text/plain, */*".into()), ("User-Agent".into(), own.clone().unwrap_or_else(|| crate::portal::AGENT.into()))],
        timeout,
        limit: 1 << 30,
        local: true,
        local_redirect: true,
        trust,
        ..Default::default()
    };
    let r = net::ask(&ask, stop).map_err(|e| failed(e, url))?;
    if !(200..300).contains(&r.status) {
        return Err(Fail { name: "AxiosError", message: format!("Request failed with status code {}", r.status) });
    }
    step();
    let mut text = String::from_utf8(r.body).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
    // A provider that answers with a message instead of a list.
    if !trim(&text).starts_with('#') {
        match serde_json::from_str::<Value>(text.strip_prefix('\u{feff}').unwrap_or(&text)) {
            Ok(Value::String(t)) => text = t,
            Ok(v) => {
                let kind = match v {
                    Value::Null => "null",
                    Value::Bool(_) => "boolean",
                    Value::Number(_) => "number",
                    _ => "object",
                };
                return Err(Fail { name: "TypeError", message: format!("parse() expects an M3U playlist as a string or Buffer, got {kind}") });
            }
            Err(_) => {}
        }
    }
    let list = parse(&text)?;
    drop(text);
    let title = if title.is_null() { json!(url.rsplit('/').next().filter(|n| url.len() > 1 && !n.is_empty() && *n != "Untitled playlist").unwrap_or("Imported from URL")) } else { title.clone() };
    let mut v = object(title, list, url, false)?;
    if let Some(a) = own {
        v["userAgent"] = json!(a);
    }
    Ok(v)
}
fn from_file(path: &Value, title: &Value, step: &dyn Fn()) -> R<Value> {
    let path = js_text(path);
    let b = std::fs::read(&path).map_err(|e| match e.raw_os_error() {
        Some(2 | 3) => format!("ENOENT: no such file or directory, open '{path}'"),
        Some(5) => format!("EPERM: operation not permitted, open '{path}'"),
        _ => e.to_string(),
    })?;
    step();
    let text = String::from_utf8(b).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
    object(title.clone(), parse(&text)?, &path, true)
}
fn refresh(desk: &Desk, p: &Value) -> R<Value> {
    enum News {
        Parsing,
        Done(R<Value>),
    }
    let id = js_text(&p["operationId"]);
    let stop = Arc::new(AtomicBool::new(false));
    if let Ok(mut r) = desk.running.lock() {
        r.insert(format!("playlist {id}"), stop.clone());
    }
    let tell = |phase: &str, status: &str, error: Option<&str>| {
        let mut e = json!({"operationId":p["operationId"],"playlistId":p["playlistId"],"status":status,"phase":phase});
        if let Some(t) = error {
            e["error"] = json!(t);
        }
        desk.event("PLAYLIST:REFRESH_EVENT", e);
    };
    let web = truthy(&p["url"]);
    let first = if web { "fetching" } else { "reading-file" };
    let mut phase = first;
    tell(first, "started", None);
    let (tx, rx) = channel();
    let (p2, end) = (p.clone(), stop.clone());
    std::thread::spawn(move || {
        let step = || {
            let _ = tx.send(News::Parsing);
        };
        let title = if truthy(&p2["title"]) { &p2["title"] } else { &Value::Null };
        let out = if web { download(&js_text(&p2["url"]), title, agent(&p2["userAgent"]), &p2["trustedInsecureTlsHosts"], 120_000, &end, &step).map(|mut v| {
            // This way never noted it. The page keeps its own.
            v.as_object_mut().and_then(|o| o.shift_remove("userAgent"));
            v
        }) } else { from_file(&p2["filePath"], &p2["title"], &step) };
        let _ = tx.send(News::Done(out));
    });
    let out = loop {
        if stop.load(SeqCst) {
            tell(phase, "cancelled", None);
            break Ok(json!({"operationId":p["operationId"],"type":"playlist-refresh-cancelled"}));
        }
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(News::Parsing) => {
                phase = "parsing";
                tell(phase, "progress", None);
            }
            Ok(News::Done(out)) => {
                if let Err(e) = &out {
                    tell(first, "error", Some(&e.message));
                }
                break out;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(_) => break Err("Playlist refresh worker exited unexpectedly".into()),
        }
    };
    if let Ok(mut r) = desk.running.lock() {
        r.remove(&format!("playlist {id}"));
    }
    out
}
/// Three at a time, and one that fails holds up no other.
fn update_all(lists: &[Value], o: &Value) -> Value {
    let (next, done) = (AtomicUsize::new(0), Mutex::new(vec![(Value::Null, "failed"); lists.len()]));
    std::thread::scope(|s| {
        for _ in 0..lists.len().min(3) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, SeqCst);
                let Some(p) = lists.get(i) else { return };
                let out = if truthy(&p["importDate"]) && truthy(&p["url"]) {
                    download(&js_text(&p["url"]), &p["title"], agent(&p["userAgent"]), &o["trustedInsecureTlsHosts"], 30_000, &AtomicBool::new(false), &|| {})
                } else if truthy(&p["filePath"]) {
                    from_file(&p["filePath"], &p["title"], &|| {})
                } else {
                    Ok(Value::Null)
                };
                let got = match out {
                    Ok(Value::Object(mut v)) => {
                        for k in ["_id", "autoRefresh", "userAgent"] {
                            v.shift_remove(k);
                            if !p[k].is_null() {
                                v.insert(k.into(), p[k].clone());
                            }
                        }
                        v.insert("favorites".into(), if truthy(&p["favorites"]) { p["favorites"].clone() } else { json!([]) });
                        (Value::Object(v), "updated")
                    }
                    Ok(_) => (Value::Null, "skipped"),
                    Err(_) => (Value::Null, "failed"),
                };
                if let Ok(mut d) = done.lock() {
                    d[i] = got;
                }
            });
        }
    });
    let done = done.into_inner().unwrap_or_default();
    let outcomes: Vec<Value> = lists.iter().zip(&done).map(|(p, d)| json!({"playlistId":p["_id"],"title":p["title"],"status":d.1})).collect();
    json!({"playlists":done.into_iter().map(|d| d.0).filter(|v| !v.is_null()).collect::<Vec<_>>(),"outcomes":outcomes})
}
/// Whether a stream answers, without playing it.
fn probe(v: &Value) -> Value {
    let url = js_text(&v["url"]);
    let get = v["method"] == "GET";
    let mut headers = vec![("Accept".into(), "application/json, text/plain, */*".into()), ("User-Agent".into(), agent(&v["userAgent"]).unwrap_or_else(|| "VLC/3.0.18 LibVLC/3.0.18".into()))];
    for (k, name) in [("referer", "Referer"), ("origin", "Origin")] {
        if let Some(t) = agent(&v[k]) {
            headers.push((name.into(), t));
        }
    }
    if get {
        headers.push(("Range".into(), "bytes=0-4095".into()));
    }
    let began = Instant::now();
    let ask = net::Ask { url: url.clone(), headers, method: if get { "GET" } else { "HEAD" }, timeout: 10_000, local: true, raw: true, ..Default::default() };
    match net::begin(&ask) {
        Ok(s) => json!({"status":s.status,"url":s.url.as_str(),"latencyMs":began.elapsed().as_millis() as u64}),
        Err(e) if e.code == net::UNSAFE => json!({"status":0,"url":url,"error":e.message}),
        Err(e) if e.message.contains("ENOTFOUND") => json!({"status":0,"url":url,"error":NOWHERE}),
        Err(_) => json!({"status":0,"url":url}),
    }
}
/// Files that a save dialog named. Each may be written once.
static WRITE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
pub fn answer(desk: &Desk, channel: &str, a: &[Value]) -> R<Value> {
    let never = AtomicBool::new(false);
    match channel {
        "fetch-playlist-by-url" => download(&js_text(&a[0]), &a[1], agent(&a[2]["userAgent"]), &a[2]["trustedInsecureTlsHosts"], if a[2]["background"] == true { 30_000 } else { 120_000 }, &never, &|| {}),
        "update-playlist-from-file-path" => from_file(&a[0], &a[1], &|| {}),
        "open-playlist-from-file" => {
            let filters = json!([{"name":"Playlists","extensions":["m3u","m3u8","pls","txt"]},{"name":"All Files","extensions":["*"]}]);
            let Some(p) = desk.host("open", json!({"title":"IPTVCraft","initial":"","filters":filters})).and_then(|l| l[0].as_str().map(String::from)) else { return Ok(Value::Null) };
            let name = p.rsplit(['\\', '/']).next().unwrap_or("");
            let lower = name.to_lowercase();
            let name = [".m3u8", ".m3u", ".pls", ".txt"].iter().find(|e| lower.ends_with(*e)).map_or(name, |e| &name[..name.len() - e.len()]);
            from_file(&json!(p), &json!(if name.is_empty() { "from file" } else { name }), &|| {}).map_err(|_| "Failed to process the selected file.".into())
        }
        "AUTO_UPDATE" => Ok(update_all(a[0].as_array().map_or(&[], Vec::as_slice), &a[1])),
        "PLAYLIST:REFRESH" => refresh(desk, &a[0]),
        "PLAYLIST:CANCEL_REFRESH" => {
            let r = desk.running.lock().ok().and_then(|r| r.get(&format!("playlist {}", js_text(&a[0]))).cloned());
            if let Some(s) = &r {
                s.store(true, SeqCst);
            }
            Ok(json!({"success":r.is_some()}))
        }
        "save-file-dialog" => {
            let filters = if truthy(&a[1]) { a[1].clone() } else { json!([{"name":"All Files","extensions":["*"]}]) };
            let v = json!({"title":"IPTVCraft","initial":if truthy(&a[0]) { a[0].clone() } else { json!("") },"filters":filters});
            let Some(p) = desk.host("save", v).and_then(|p| p.as_str().filter(|p| !p.is_empty()).map(String::from)) else { return Ok(Value::Null) };
            if let Ok(mut w) = WRITE.lock() {
                w.push(std::path::absolute(&p).unwrap_or_else(|_| (&p).into()));
                let n = w.len().saturating_sub(32);
                w.drain(..n);
            }
            Ok(json!(p))
        }
        "write-file" => {
            let p = std::path::absolute(js_text(&a[0])).unwrap_or_default();
            let known = WRITE.lock().ok().and_then(|mut w| w.iter().position(|k| *k == p).map(|i| w.remove(i)));
            if known.is_none() {
                return Err("Refusing to write to a path not authorized by a save dialog".into());
            }
            let Some(text) = a[1].as_str() else { return Err("The \"data\" argument must be of type string.".into()) };
            std::fs::write(&p, text).map_err(|e| e.to_string())?;
            Ok(json!({"success":true}))
        }
        _ => Ok(probe(&a[0])),
    }
}
