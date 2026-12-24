//! The description that a download keeps, and which pictures may be saved with it.
use crate::{db::R, desk::js_text};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use tauri::Url;

const BAD: &str = "Invalid download metadata snapshot";
const BIG: &str = "Download metadata snapshot is too large";
const MOST: usize = 128 << 10;
/// Names that would carry an account into the library.
const FORBIDDEN: [&str; 25] = ["accesstoken", "apikey", "authorization", "cookie", "cookies", "credential", "credentials", "deviceid", "headers", "macaddress", "origin", "password", "playbackurl", "portalauth", "portalurl", "proxyauthorization", "referer", "refreshtoken", "requestheaders", "secret", "serialnumber", "serverurl", "streamurl", "token", "url"];
pub struct Snapshot(pub Value);
fn token(t: &str) -> String {
    t.to_lowercase().chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit()).collect()
}
fn secret_query(k: &str) -> bool {
    let k = token(k);
    ["key", "sig"].contains(&k.as_str())
        || k.ends_with("auth")
        || k.ends_with("mac")
        || ["authentication", "authorization", "cookie", "credential", "macaddress", "oauth", "password", "passwd", "secret", "session", "signature", "token", "username", "accesskey", "apikey", "privatekey", "secretkey", "signingkey"].iter().any(|t| k.contains(t))
}
fn secret_path(s: &str) -> bool {
    let k = token(s.split(['=', ':']).next().unwrap_or(""));
    ["accesskey", "accesstoken", "apikey", "auth", "authentication", "authorization", "cookie", "credential", "credentials", "devicemac", "key", "mac", "macaddress", "oauth", "password", "passwd", "privatekey", "refreshtoken", "secret", "secretkey", "session", "sig", "signature", "signingkey", "token", "username"].contains(&k.as_str())
}
fn decoded(t: &str) -> Option<String> {
    let b = t.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(t.get(i + 1..i + 3)?, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}
/// Address of a picture without an account in it. None when there is none.
pub fn art_url(v: &Value) -> R<Option<String>> {
    if v.is_null() {
        return Ok(None);
    }
    let t = v.as_str().ok_or(BAD)?.trim();
    if t.is_empty() {
        return Ok(None);
    }
    let u = Url::parse(t).map_err(|_| BAD)?;
    let path = decoded(u.path()).ok_or(BAD)?;
    let path = path.trim_end_matches('/');
    let low = path.to_lowercase();
    const HINTS: [&str; 13] = ["backdrop", "backdrops", "cover", "covers", "getimage", "image", "images", "logo", "logos", "poster", "posters", "still", "stills"];
    let image = [".avif", ".bmp", ".gif", ".jpg", ".jpeg", ".png", ".svg", ".webp"].iter().any(|e| low.ends_with(e))
        || matches!(u.host_str(), Some("image.tmdb.org" | "picsum.photos"))
        || path.split('/').any(|s| HINTS.contains(&token(s).as_str()))
        || u.query_pairs().any(|(k, v)| ["action", "method"].contains(&token(&k).as_str()) && ["getimage", "image"].contains(&token(&v).as_str()));
    if !matches!(u.scheme(), "http" | "https") || !u.username().is_empty() || u.password().is_some() || u.fragment().is_some_and(|f| !f.is_empty()) || u.query_pairs().any(|(k, _)| secret_query(&k)) || path.split('/').any(|s| !s.is_empty() && secret_path(s)) || !image {
        return Err(BAD.into());
    }
    Ok(Some(t.into()))
}
pub fn key(url: &str) -> String {
    Sha256::digest(url.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}
/// Pictures worth keeping: poster, backdrop, episode and up to six people.
pub fn pictures(s: &Value, poster: &Value) -> Vec<String> {
    let people = ["cast", "creators"].iter().flat_map(|k| s[*k].as_array().into_iter().flatten()).map(|p| &p["profileUrl"]).take(6);
    let mut out: Vec<String> = [&s["posterUrl"], &s["backdropUrl"], poster, &s["episode"]["stillUrl"]].into_iter().chain(people).filter_map(|u| art_url(u).ok().flatten()).collect();
    let mut seen = std::collections::HashSet::new();
    out.retain(|u| seen.insert(u.clone()));
    out
}
fn text(o: &mut Map<String, Value>, from: &Value, k: &str, need: bool) -> R<()> {
    match &from[k] {
        Value::Null if !need => {}
        Value::String(t) if !need || !t.trim().is_empty() => {
            o.insert(k.into(), json!(t.trim()));
        }
        _ => return Err(BAD.into()),
    }
    Ok(())
}
fn whole(o: &mut Map<String, Value>, from: &Value, k: &str, need: bool) -> R<()> {
    match crate::desk::int(&from[k]) {
        Some(n) => {
            o.insert(k.into(), json!(n));
        }
        None if from[k].is_null() && !need => {}
        None => return Err(BAD.into()),
    }
    Ok(())
}
fn art(o: &mut Map<String, Value>, from: &Value, k: &str) -> R<()> {
    if let Some(u) = art_url(&from[k])? {
        o.insert(k.into(), json!(u));
    }
    Ok(())
}
fn safe(v: &Value) -> R<()> {
    let (mut todo, mut size, mut keys, mut nodes) = (vec![(0, v)], 0, 0, 0);
    while let Some((depth, v)) = todo.pop() {
        nodes += 1;
        if depth > 6 || nodes > 1024 {
            return Err(BAD.into());
        }
        match v {
            Value::String(t) => size += t.len(),
            Value::Array(l) if l.len() > 256 => return Err(BAD.into()),
            Value::Array(l) => todo.extend(l.iter().map(|v| (depth + 1, v))),
            Value::Object(o) => {
                for (k, v) in o {
                    keys += 1;
                    size += k.len();
                    let k = k.to_lowercase().replace(['-', '_'], "");
                    if keys > 2048 || FORBIDDEN.contains(&k.as_str()) || k == "useragent" || k == "username" {
                        return Err(BAD.into());
                    }
                    todo.push((depth + 1, v));
                }
            }
            _ => {}
        }
        if size > MOST {
            return Err(BIG.into());
        }
    }
    Ok(())
}
impl Snapshot {
    pub fn new(v: &Value) -> R<Self> {
        safe(v)?;
        if v["version"] != 1 || v["mediaKind"] != "movie" && v["mediaKind"] != "series" {
            return Err(BAD.into());
        }
        let mut o = Map::new();
        o.insert("version".into(), json!(1));
        text(&mut o, v, "language", true)?;
        o.insert("mediaKind".into(), v["mediaKind"].clone());
        text(&mut o, v, "title", true)?;
        for k in ["originalTitle", "plot", "releaseDate"] {
            text(&mut o, v, k, false)?;
        }
        for k in ["year", "durationMinutes"] {
            whole(&mut o, v, k, false)?;
        }
        if !v["genres"].is_null() {
            let l = v["genres"].as_array().ok_or(BAD)?;
            let l: Option<Vec<&str>> = l.iter().take(20).map(|g| g.as_str().map(str::trim).filter(|g| !g.is_empty())).collect();
            o.insert("genres".into(), json!(l.ok_or(BAD)?));
        }
        match &v["rating"] {
            Value::Null => {}
            Value::Number(n) => {
                o.insert("rating".into(), json!(n));
            }
            _ => return Err(BAD.into()),
        }
        text(&mut o, v, "status", false)?;
        art(&mut o, v, "posterUrl")?;
        art(&mut o, v, "backdropUrl")?;
        whole(&mut o, v, "tmdbId", false)?;
        text(&mut o, v, "providerCategoryId", false)?;
        for k in ["cast", "creators"] {
            if v[k].is_null() {
                continue;
            }
            let l = v[k].as_array().ok_or(BAD)?.iter().take(30).map(|p| {
                let mut o = Map::new();
                whole(&mut o, p, "tmdbPersonId", false)?;
                text(&mut o, p, "name", true)?;
                text(&mut o, p, "role", false)?;
                art(&mut o, p, "profileUrl")?;
                Ok(Value::Object(o))
            });
            o.insert(k.into(), l.collect::<R<Vec<_>>>().map(Value::Array)?);
        }
        let e = &v["episode"];
        if !e.is_null() {
            let mut x = Map::new();
            text(&mut x, e, "title", false)?;
            text(&mut x, e, "plot", false)?;
            art(&mut x, e, "stillUrl")?;
            match &e["seasonUnknown"] {
                Value::Bool(true) => {
                    x.insert("seasonUnknown".into(), json!(true));
                }
                Value::Null | Value::Bool(_) => {}
                _ => return Err(BAD.into()),
            }
            whole(&mut x, e, "seasonNumber", true)?;
            whole(&mut x, e, "episodeNumber", true)?;
            o.insert("episode".into(), Value::Object(x));
        }
        text(&mut o, v, "enrichedAt", false)?;
        let s = Snapshot(Value::Object(o));
        if s.text().len() > MOST {
            return Err(BIG.into());
        }
        Ok(s)
    }
    pub fn stored(v: &Value) -> Option<Self> {
        let t = v.as_str().filter(|t| t.len() <= MOST)?;
        Self::new(&serde_json::from_str(t).ok()?).ok()
    }
    pub fn text(&self) -> String {
        self.0.to_string()
    }
    pub fn fits(&self, kind: &Value) -> R<()> {
        match (js_text(kind).as_str(), self.0["mediaKind"].as_str()) {
            ("vod", Some("movie")) | ("episode", Some("series")) => Ok(()),
            _ => Err(BAD.into()),
        }
    }
    /// A picture must never be the address of the film itself.
    pub fn differs(&self, stream: &str) -> R<()> {
        let id = |t: &str| {
            let mut u = Url::parse(t.trim()).ok().filter(|u| matches!(u.scheme(), "http" | "https"))?;
            u.set_fragment(None);
            Some(u.to_string())
        };
        let own = id(stream).ok_or(BAD)?;
        let s = &self.0;
        let people = ["cast", "creators"].iter().flat_map(|k| s[*k].as_array().into_iter().flatten()).map(|p| &p["profileUrl"]);
        if [&s["posterUrl"], &s["backdropUrl"], &s["episode"]["stillUrl"]].into_iter().chain(people).filter_map(Value::as_str).any(|u| id(u).as_deref() == Some(own.as_str())) {
            return Err(BAD.into());
        }
        Ok(())
    }
}
#[test]
fn safety() {
    let ok = |u: &str| art_url(&json!(u)).is_ok();
    assert!(ok("https://h/a.jpg") && ok("http://h/images/5") && ok("https://image.tmdb.org/t/x"));
    assert!(!ok("http://h/movie/a/b/5.mkv") && !ok("http://h/a.jpg?token=1") && !ok("http://h/token/a.jpg") && !ok("http://u:p@h/a.jpg"));
    let s = |v: Value| Snapshot::new(&v).map(|s| s.0).map_err(|e| e.message);
    let base = json!({"version":1,"language":"en","mediaKind":"movie","title":" A "});
    assert_eq!(s(base.clone()).unwrap()["title"], "A");
    let mut v = base.clone();
    v["streamUrl"] = json!("x");
    assert!(s(v).is_err());
    let mut v = base;
    v["plot"] = json!("x".repeat(200_000));
    assert_eq!(s(v).unwrap_err(), BIG);
}
