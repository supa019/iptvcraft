//! Desktop requests answered here instead of in Node. Everything unknown still goes to Node.
mod guide;
pub mod lists;
pub mod m3u;
mod personal;
pub mod quiet;
mod shelf;
use crate::db::{Db, Fail, Row, R};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering::SeqCst},
        Arc, Mutex, MutexGuard, OnceLock,
    },
    time::{Duration, Instant},
};
type Events = Box<dyn Fn(&str, Value) + Send + Sync>;
type Host = Box<dyn Fn(&str, &Value) -> Option<Value> + Send + Sync>;

pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}
/// `String(value)`.
pub fn js_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => match n.as_f64() {
            Some(f) if n.is_f64() => crate::db::num(f).to_string(),
            _ => n.to_string(),
        },
        Value::Array(l) => l.iter().map(|x| if x.is_null() { String::new() } else { js_text(x) }).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".into(),
        v => v.to_string(),
    }
}
/// `parseInt(text, 10)`.
pub fn parse_int(t: &str) -> Option<i64> {
    let t = t.trim_start();
    let (sign, d) = match t.as_bytes().first()? {
        b'-' => (-1.0, &t[1..]),
        b'+' => (1.0, &t[1..]),
        _ => (1.0, t),
    };
    let n = d.bytes().take_while(u8::is_ascii_digit).count();
    d[..n].parse::<f64>().ok().map(|v| (v * sign) as i64)
}
pub fn int(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_f64().filter(|f| f.fract() == 0.0 && f.abs() < 9.1e15).map(|f| f as i64))
}
pub fn bool_field(r: &mut Row, k: &str) {
    if let Some(v) = r.get_mut(k).filter(|v| v.is_number()) {
        *v = json!(*v != 0);
    }
}

/// Progress and cancellation of one long change.
pub struct Step<'a> {
    desk: Option<&'a Desk>,
    base: Value,
    stop: Arc<AtomicBool>,
    last: Mutex<(Option<Instant>, String, Option<(usize, usize, usize)>)>,
    /// Fields of the newest message. An error repeats where the work stood.
    at: Mutex<Value>,
}
impl Step<'_> {
    pub fn silent() -> Self {
        Step { desk: None, base: Value::Null, stop: Default::default(), last: Default::default(), at: Default::default() }
    }
    pub fn check(&self) -> R<()> {
        if self.stop.load(SeqCst) {
            let name = self.base["operation"].as_str().unwrap_or("");
            return Err(Fail { name: "AbortError", message: format!("Operation \"{name}\" was cancelled") });
        }
        Ok(())
    }
    fn send(&self, status: &str, more: Value) {
        let Some(d) = self.desk else { return };
        let mut e = self.base.clone();
        e["status"] = json!(status);
        if let Ok(mut at) = self.at.lock() {
            if matches!(status, "error" | "cancelled") {
                for (k, v) in at.as_object().into_iter().flatten().filter(|(k, _)| *k != "increment") {
                    e[k] = v.clone();
                }
            } else {
                *at = more.clone();
            }
        }
        for (k, v) in more.as_object().into_iter().flatten() {
            e[k] = v.clone();
        }
        d.event("DB_OPERATION_EVENT", e);
    }
    /// At most ten messages a second, but always the first and the last of a phase.
    pub fn progress(&self, phase: &str, current: usize, total: usize, increment: usize) {
        let Ok(mut l) = self.last.lock() else { return };
        let more = increment + l.2.filter(|_| l.1 == phase).map_or(0, |p| p.2);
        if l.1 == phase && current < total && l.0.is_some_and(|t| t.elapsed() < Duration::from_millis(100)) {
            l.2 = Some((current, total, more));
            return;
        }
        *l = (Some(Instant::now()), phase.into(), None);
        self.send("progress", json!({"phase":phase,"current":current,"total":total,"increment":more}));
    }
}
#[derive(Default)]
struct Staged {
    /// What the page wrote as import status meanwhile.
    status: String,
    listed: bool,
    gone: Vec<i64>,
}
pub struct Desk {
    pub data: PathBuf,
    /// The instance of the server whose library this is, instead of the local one.
    paired: Option<String>,
    file: PathBuf,
    write: Mutex<Option<Db>>,
    read: Mutex<Option<Db>>,
    lock: AtomicBool,
    running: Mutex<HashMap<String, Arc<AtomicBool>>>,
    /// Lists that a refresh is about to replace. The old ones stay until the new ones are here.
    staged: Mutex<HashMap<(String, String), Staged>>,
    events: Arc<OnceLock<Events>>,
    /// Dialogs and settings, which belong to the window and to Node.
    host: OnceLock<Host>,
    guide: Arc<guide::Guide>,
    good: OnceLock<bool>,
}
/// An open connection behind its lock.
pub struct Held<'a>(MutexGuard<'a, Option<Db>>);
impl std::ops::Deref for Held<'_> {
    type Target = Db;
    fn deref(&self) -> &Db {
        self.0.as_ref().unwrap()
    }
}
fn open<'a>(slot: &'a Mutex<Option<Db>>, file: &Path) -> R<Held<'a>> {
    let mut g = slot.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        *g = Some(Db::open(file)?);
    }
    Ok(Held(g))
}
/// Tables, indexes and triggers of the present library.
const SCHEMA: &str = include_str!("schema.sql");
const MARKS: [&str; 7] = [
    "migration:tmdb-search-lookup-v2-cache-cleanup:v1",
    "migration:tmdb-search-lookup-v3-cache-cleanup:v1",
    "migration:tmdb-search-lookup-v4-cache-cleanup:v1",
    "migration:content-title-fts-remove-diacritics:v1",
    "migration:content-title-fts-trigram:v1",
    "migration:xtream-content-added-epoch-seconds:v1",
    "migration:epg-program-source-url-backfill:v1",
];
/// Fills a new, empty library.
pub fn create(file: &Path) -> R<()> {
    std::fs::File::create_new(file).map_err(|_| "The library cannot be created")?;
    let db = Db::open(file)?;
    db.tx(|| {
        db.exec(SCHEMA)?;
        for m in MARKS {
            db.run("INSERT INTO app_state(key,value) VALUES(?,'done')", &[json!(m)])?;
        }
        Ok(())
    })?;
    // One plain file, so the caller can move it.
    db.exec("PRAGMA journal_mode=DELETE")
}
fn name_of(sql: &str) -> &str {
    let head = sql.split(['(']).next().unwrap_or("");
    let mut words = head.split_whitespace().skip_while(|w| !matches!(*w, "TABLE" | "INDEX" | "TRIGGER")).skip(1);
    words.next().unwrap_or("").trim_matches('"')
}
/// True when no migration of the original code is waiting. An older library goes through Node once.
fn current(db: &Db) -> R<bool> {
    let have: std::collections::HashSet<String> = db.list("SELECT name FROM sqlite_schema", &[])?.iter().map(js_text).collect();
    for line in SCHEMA.lines() {
        let name = name_of(line);
        // Built while a guide is imported, not at the start.
        if !have.contains(name) && !matches!(name, "idx_epg_programs_dedup_v2" | "idx_epg_programs_start_instant_v1") {
            return Ok(false);
        }
        if line.starts_with("CREATE TABLE") {
            let cols: Vec<String> = db.list(&format!("SELECT name FROM pragma_table_info('{name}')"), &[])?.iter().map(js_text).collect();
            let body = &line[line.find('(').unwrap_or(0) + 1..];
            let mut depth = 0;
            let parts = body.split(|c| {
                depth += (c == '(') as i32 - (c == ')') as i32;
                c == ',' && depth == 0
            });
            for p in parts {
                let col = p.split_whitespace().next().unwrap_or("").trim_matches('"');
                let rule = matches!(col, "FOREIGN" | "PRIMARY" | "CHECK" | "CONSTRAINT" | ")" | "" | ");") || col.starts_with("UNIQUE");
                if !rule && col != "catalog_added" && !cols.iter().any(|c| c == col) {
                    return Ok(false);
                }
            }
        }
    }
    let text = |n: &str| db.one("SELECT sql FROM sqlite_schema WHERE name=? AND type='table'", &[json!(n)]).map(|v| js_text(&v));
    let marked = db.one(&format!("SELECT count(*) FROM app_state WHERE value='done' AND key IN ({})", MARKS.map(|m| format!("'{m}'")).join(",")), &[])?;
    Ok(marked == MARKS.len()
        && text("content_title_fts")?.contains("remove_diacritics")
        && text("favorites")?.contains("SET NULL")
        && text("tmdb_metadata")?.contains("'person'")
        && text("downloads")?.contains("'catchup'")
        && !text("downloads")?.contains("REFERENCES")
        && !have.contains("content_title_fts_next")
        && !have.contains("epg_programs_fts"))
}
/// Brings a library of an older version up to date, as the original code did.
pub fn upgrade(db: &Db) -> R<()> {
    if current(db)? {
        return Ok(());
    }
    // Tables are replaced below. Their neighbours must not notice.
    db.exec("PRAGMA foreign_keys=OFF;PRAGMA legacy_alter_table=ON")?;
    let out = db.tx(|| renew(db));
    db.exec("PRAGMA legacy_alter_table=OFF;PRAGMA foreign_keys=ON")?;
    out?;
    if current(db)? { Ok(()) } else { Err("The library cannot be brought up to date".into()) }
}
fn renew(db: &Db) -> R<()> {
    let names = |sql: &str| -> R<Vec<String>> { Ok(db.list(sql, &[])?.iter().map(js_text).collect()) };
    let columns = |t: &str| names(&format!("SELECT name FROM pragma_table_info('{t}')"));
    for t in names("SELECT name FROM sqlite_schema WHERE type='trigger'")? {
        db.exec(&format!("DROP TRIGGER \"{}\"", t.replace('"', "\"\"")))?;
    }
    db.exec("DROP TABLE IF EXISTS epg_programs_fts;DROP TABLE IF EXISTS content_title_fts_next")?;
    let sql = |t: &str| db.one("SELECT sql FROM sqlite_schema WHERE name=? AND type='table'", &[json!(t)]).map(|v| js_text(&v));
    // Caches that are filled again.
    if !sql("tmdb_metadata")?.contains("'person'") {
        db.exec("DROP TABLE IF EXISTS tmdb_metadata")?;
    }
    let words = !sql("content_title_fts")?.contains("trigram remove_diacritics");
    if words {
        db.exec("DROP TABLE IF EXISTS content_title_fts")?;
    }
    let mut stale = vec![];
    for line in SCHEMA.lines().filter(|l| l.starts_with("CREATE TABLE")) {
        let t = name_of(line);
        let old = columns(t)?;
        if old.is_empty() {
            db.exec(line)?;
            continue;
        }
        db.exec("DROP TABLE IF EXISTS upgrade_probe")?;
        let probe = line.replacen(&format!("\"{t}\""), t, 1).replacen(t, "upgrade_probe", 1);
        db.exec(&probe)?;
        let fresh = columns("upgrade_probe")?;
        let now = sql(t)?;
        let same = fresh.iter().all(|c| c == "catalog_added" || old.contains(c))
            && (t != "favorites" || now.contains("SET NULL"))
            && (t != "downloads" || now.contains("'catchup'") && now.contains("'paused'") && !now.contains("REFERENCES"));
        if !same {
            stale.push((t, probe, fresh.into_iter().filter(|c| old.contains(c)).collect::<Vec<_>>().join(",")));
        }
    }
    db.exec("DROP TABLE IF EXISTS upgrade_probe")?;
    // Entries that stand twice in the lists of a provider. Favorites and history move to the first one.
    let unique = names("SELECT name FROM sqlite_schema WHERE type='index'")?;
    if !["categories_playlist_type_xtream_unique", "content_category_type_xtream_unique"].iter().all(|n| unique.iter().any(|u| u == n)) {
        let hidden = if columns("categories")?.iter().any(|c| c == "hidden") { "coalesce(hidden,0)" } else { "0" };
        db.exec(&"CREATE TEMP TABLE twice AS SELECT id,first_value(id) OVER (PARTITION BY playlist_id,type,xtream_id ORDER BY (SELECT count(*) FROM content c WHERE c.category_id=categories.id) DESC,HIDDEN,id) AS best FROM categories;
            UPDATE content SET category_id=(SELECT best FROM twice WHERE twice.id=category_id) WHERE category_id IN (SELECT id FROM twice WHERE id<>best);
            DELETE FROM categories WHERE id IN (SELECT id FROM twice WHERE id<>best);DROP TABLE twice;
            CREATE TEMP TABLE twice AS SELECT id,best FROM (SELECT id,min(id) OVER (PARTITION BY category_id,type,xtream_id) AS best FROM content) WHERE id<>best;
            UPDATE OR IGNORE favorites SET content_id=(SELECT best FROM twice WHERE twice.id=content_id) WHERE content_id IN (SELECT id FROM twice);
            DELETE FROM favorites WHERE content_id IN (SELECT id FROM twice);
            UPDATE recently_viewed SET viewed_at=(SELECT max(o.viewed_at) FROM recently_viewed o LEFT JOIN twice t ON t.id=o.content_id WHERE o.playlist_id=recently_viewed.playlist_id AND coalesce(t.best,o.content_id)=recently_viewed.content_id) WHERE content_id IN (SELECT best FROM twice);
            UPDATE OR IGNORE recently_viewed SET content_id=(SELECT best FROM twice WHERE twice.id=content_id) WHERE content_id IN (SELECT id FROM twice);
            DELETE FROM recently_viewed WHERE content_id IN (SELECT id FROM twice);
            DELETE FROM content WHERE id IN (SELECT id FROM twice);DROP TABLE twice".replace("HIDDEN", hidden))?;
    }
    for (t, probe, cols) in stale {
        db.exec(&probe)?;
        if t == "favorites" && !cols.split(',').any(|c| c == "xtream_id") {
            let place = if cols.split(',').any(|c| c == "position") { "f.position" } else { "0" };
            db.exec(&format!("INSERT INTO upgrade_probe(id,content_id,playlist_id,xtream_id,type,title,poster_url,backdrop_url,tmdb_id,release_year,original_title,added_at,position)
                SELECT id,cid,playlist_id,xid,kind,title,poster_url,backdrop_url,tmdb_id,release_year,original_title,added_at,place FROM (
                SELECT f.id,c.id AS cid,f.playlist_id,coalesce(c.xtream_id,-f.id) AS xid,coalesce(c.type,'movie') AS kind,coalesce(c.title,'Saved favorite') AS title,c.poster_url,c.backdrop_url,c.tmdb_id,c.release_year,c.original_title,f.added_at,{place} AS place,
                row_number() OVER (PARTITION BY f.playlist_id,c.type,coalesce(c.xtream_id,-f.id) ORDER BY f.id) AS n FROM favorites f LEFT JOIN content c ON c.id=f.content_id) WHERE n=1"))?;
        } else {
            db.exec(&format!("INSERT INTO upgrade_probe({cols}) SELECT {cols} FROM \"{t}\""))?;
        }
        db.exec(&format!("DROP TABLE \"{t}\";ALTER TABLE upgrade_probe RENAME TO \"{t}\""))?;
    }
    db.exec("DELETE FROM recently_viewed WHERE id NOT IN (SELECT id FROM (SELECT id,row_number() OVER (PARTITION BY content_id,playlist_id ORDER BY viewed_at DESC,id) AS n FROM recently_viewed) WHERE n=1)")?;
    let have = names("SELECT name FROM sqlite_schema")?;
    for line in SCHEMA.lines().filter(|l| !l.is_empty() && !l.starts_with("CREATE TABLE")) {
        let n = name_of(line);
        if !have.iter().any(|h| h == n) && !n.starts_with("idx_epg_programs_dedup") && !n.starts_with("idx_epg_programs_start_instant") {
            db.exec(line)?;
        }
    }
    if words {
        db.exec("INSERT INTO content_title_fts(content_title_fts) VALUES('rebuild')")?;
    }
    db.exec("DELETE FROM tmdb_metadata WHERE lookup_key LIKE 'title:%|year:%' AND (lookup_key NOT LIKE 'title:%|year:%|v%' OR lookup_key LIKE '%|v2' OR lookup_key LIKE '%|v3')")?;
    let done = |m: &str| db.one("SELECT value='done' FROM app_state WHERE key=?", &[json!(m)]).map(|v| v == 1);
    if !done(MARKS[5])? {
        db.exec("UPDATE content SET added=CAST(CAST(added AS INTEGER)/1000 AS TEXT) WHERE added IS NOT NULL AND added<>'' AND added NOT GLOB '*[^0-9]*' AND CAST(added AS INTEGER)>=10000000000 AND CAST(added AS INTEGER)/1000<10000000000")?;
    }
    if !done(MARKS[6])? {
        db.exec("UPDATE epg_programs SET source_url=(SELECT c.source_url FROM epg_channels c WHERE c.id=channel_id) WHERE source_url IS NULL AND EXISTS(SELECT 1 FROM epg_channels c WHERE c.id=channel_id AND c.source_url<>'')")?;
    }
    for m in MARKS {
        db.run("INSERT INTO app_state(key,value) VALUES(?,'done') ON CONFLICT(key) DO UPDATE SET value='done',updated_at=datetime('now')", &[json!(m)])?;
    }
    Ok(())
}
#[test]
fn old_library() {
    let dir = std::env::temp_dir().join(format!("iptvcraft-old-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("a.db");
    let _ = std::fs::remove_file(&file);
    std::fs::File::create(&file).unwrap();
    {
        let db = Db::open(&file).unwrap();
        db.exec("PRAGMA foreign_keys=OFF;CREATE TABLE playlists(id TEXT PRIMARY KEY,name TEXT NOT NULL,serverUrl TEXT,username TEXT,password TEXT,date_created TEXT,last_updated TEXT,type TEXT NOT NULL,userAgent TEXT,origin TEXT,referrer TEXT,filePath TEXT,autoRefresh INTEGER,macAddress TEXT,url TEXT,last_usage TEXT);
            CREATE TABLE categories(id INTEGER PRIMARY KEY AUTOINCREMENT,playlist_id TEXT NOT NULL,name TEXT NOT NULL,type TEXT NOT NULL,xtream_id INTEGER NOT NULL,FOREIGN KEY(playlist_id) REFERENCES playlists(id) ON DELETE CASCADE);
            CREATE TABLE content(id INTEGER PRIMARY KEY AUTOINCREMENT,category_id INTEGER NOT NULL,title TEXT NOT NULL,rating TEXT,added TEXT,poster_url TEXT,xtream_id INTEGER NOT NULL,type TEXT NOT NULL,FOREIGN KEY(category_id) REFERENCES categories(id) ON DELETE CASCADE);
            CREATE TABLE recently_viewed(id INTEGER PRIMARY KEY AUTOINCREMENT,content_id INTEGER NOT NULL,playlist_id TEXT NOT NULL,viewed_at TEXT);
            CREATE TABLE favorites(id INTEGER PRIMARY KEY AUTOINCREMENT,content_id INTEGER NOT NULL,playlist_id TEXT NOT NULL,added_at TEXT,FOREIGN KEY(content_id) REFERENCES content(id) ON DELETE CASCADE);
            INSERT INTO playlists(id,name,type) VALUES('p','List','xtream');
            INSERT INTO categories VALUES(1,'p','A','movies',5),(2,'p','A','movies',5);
            INSERT INTO content VALUES(1,1,'Été','7','1700000000000',NULL,9,'movie'),(2,2,'Été','7','1700000000',NULL,9,'movie'),(3,2,'Zwei','7','','',10,'movie');
            INSERT INTO recently_viewed VALUES(1,1,'p','2024-01-01'),(2,2,'p','2024-02-01');
            INSERT INTO favorites VALUES(1,1,'p','x'),(2,2,'p','y'),(3,3,'p','z'),(4,99,'p','w');PRAGMA foreign_keys=ON").unwrap();
        upgrade(&db).unwrap();
        upgrade(&db).unwrap();
        assert!(current(&db).unwrap());
        let n = |s: &str| js_text(&db.one(s, &[]).unwrap());
        assert_eq!(n("SELECT count(*) FROM content"), "2");
        assert_eq!(n("SELECT count(*) FROM categories"), "1");
        assert_eq!(n("SELECT group_concat(xtream_id||title) FROM favorites ORDER BY id"), "9Été,10Zwei,-4Saved favorite");
        assert_eq!(n("SELECT group_concat(viewed_at) FROM recently_viewed"), "2024-02-01");
        assert_eq!(n("SELECT group_concat(added) FROM content WHERE xtream_id=9"), "1700000000");
        assert_eq!(n("SELECT count(*) FROM content_title_fts WHERE content_title_fts MATCH 'ete'"), "1");
        assert!(db.all("PRAGMA foreign_key_check", &[]).unwrap().is_empty());
        db.exec("DELETE FROM playlists").unwrap();
        assert_eq!(n("SELECT count(*) FROM content"), "0");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
/// Changes that a running server passes on to its devices.
pub fn changes(channel: &str) -> bool {
    channel.starts_with("DB_") && !["DB_GET", "DB_HAS", "DB_IS", "DB_LIST", "DB_SEARCH", "DB_GLOBAL", "DB_MATCH", "DB_FIND", "DB_CHECK", "DB_CANCEL", "DB_RECOVER"].iter().any(|p| channel.starts_with(p))
}
/// JSON of the page or a provider. A cut emoji leaves half a character, which only JavaScript accepts.
pub fn parse(text: &[u8]) -> R<Value> {
    match serde_json::from_slice(text) {
        Ok(v) => Ok(v),
        Err(e) if !e.to_string().contains("surrogate") && !e.to_string().contains("hex escape") => Err(e.into()),
        Err(_) => {
            let mut out = Vec::with_capacity(text.len());
            let code = |i: usize| text.get(i..i + 6).filter(|t| t.starts_with(b"\\u")).and_then(|t| u16::from_str_radix(std::str::from_utf8(&t[2..]).ok()?, 16).ok());
            let mut i = 0;
            while i < text.len() {
                let n = if text[i] != b'\\' { 1 } else { if text.get(i + 1) == Some(&b'u') { 6 } else { 2 } };
                match code(i) {
                    Some(0xD800..=0xDBFF) if matches!(code(i + 6), Some(0xDC00..=0xDFFF)) => {
                        out.extend(&text[i..i + 12]);
                        i += 12;
                        continue;
                    }
                    Some(0xD800..=0xDFFF) => out.extend(b"\\ufffd"),
                    _ => out.extend(&text[i..(i + n).min(text.len())]),
                }
                i += n;
            }
            Ok(serde_json::from_slice(&out)?)
        }
    }
}
#[test]
fn halves() {
    let v = |t: &str| parse(t.as_bytes()).unwrap();
    assert_eq!(v(r#"["\\ud83d","a\ud83d","\ud83d\ude00","\ude00x"]"#), json!(["\\ud83d", "a\u{fffd}", "😀", "\u{fffd}x"]));
    assert!(parse(b"{").is_err());
}
/// Values that JSON has no form for.
pub fn unpack(v: &mut Value) {
    match v {
        Value::Array(l) => l.iter_mut().for_each(unpack),
        Value::Object(o) => match o.get("\u{1}craft").and_then(Value::as_str) {
            Some("u") => *v = Value::Null,
            Some("d") => *v = o["v"].as_i64().map_or(Value::Null, |t| json!(crate::when::iso(t))),
            Some("s" | "m") => {
                let mut l = o["v"].take();
                unpack(&mut l);
                *v = l;
            }
            _ => o.values_mut().for_each(unpack),
        },
        _ => {}
    }
}
/// Answer of a request: finished text, or an error.
type Out = R<Vec<u8>>;
impl Desk {
    pub fn new(data: &Path) -> Self {
        let events: Arc<OnceLock<Events>> = Default::default();
        let paired = crate::work::far::instance(data);
        let file = match &paired {
            Some(i) => {
                let root = data.join("server-profiles").join(crate::serve::crypt::sha_hex(i));
                let file = crate::profile::settle(&root);
                if !file.exists() {
                    let _ = std::fs::create_dir_all(root.join("databases"));
                    let _ = create(&file);
                }
                file
            }
            None => crate::profile::db(data),
        };
        Desk {
            data: data.into(),
            paired,
            file,
            write: Default::default(),
            read: Default::default(),
            lock: AtomicBool::new(false),
            running: Default::default(),
            staged: Default::default(),
            guide: Arc::new(guide::Guide::new(events.clone())),
            events,
            host: OnceLock::new(),
            good: OnceLock::new(),
        }
    }
    /// A new page starts with the saved default until it says otherwise.
    pub fn relock(&self) {
        self.lock.store(self.setting("PARENTAL_LOCK_ENABLED") == true, SeqCst);
    }
    /// A value of the settings file that Node writes.
    pub fn setting(&self, key: &str) -> Value {
        std::fs::read(self.data.join("Profile/config.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).map_or(Value::Null, |v| v[key].clone())
    }
    /// Writes one setting. Node does it while it runs.
    pub fn keep(&self, key: &str, value: Value) {
        self.keep_all(vec![(key, value)]);
    }
    pub fn keep_all(&self, set: Vec<(&str, Value)>) {
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.lock();
        let file = self.data.join("Profile/config.json");
        let mut all = match std::fs::read(&file) {
            Ok(b) => match serde_json::from_slice::<Value>(&b) {
                Ok(v) if v.is_object() => v,
                // Never replace settings that cannot be read.
                _ => return,
            },
            Err(_) => json!({}),
        };
        for (k, v) in set {
            all[k] = v;
        }
        if let Ok(b) = serde_json::to_vec_pretty(&all) {
            let _ = crate::profile::replace(&file, &b);
        }
    }
    pub fn paired(&self) -> Option<&str> {
        self.paired.as_deref()
    }
    pub fn ask(&self, to: Host) {
        let _ = self.host.set(to);
    }
    fn host(&self, what: &str, v: Value) -> Option<Value> {
        self.host.get()?(what, &v)
    }
    pub fn listen(&self, to: Events) {
        let _ = self.events.set(to);
    }
    pub fn event(&self, channel: &str, value: Value) {
        if let Some(e) = self.events.get() {
            e(channel, value);
        }
    }
    pub fn locked(&self) -> bool {
        self.lock.load(SeqCst)
    }
    pub fn writer(&self) -> R<Held<'_>> {
        open(&self.write, &self.file)
    }
    pub fn reader(&self) -> R<Held<'_>> {
        open(&self.read, &self.file)
    }
    /// True when this library can be used from here. Checked once more after a migration in Node.
    pub fn usable(&self) -> bool {
        self.good.get().is_some() || {
            let ok = self.reader().and_then(|db| current(&db)).unwrap_or(false) || self.writer().and_then(|db| upgrade(&db)).is_ok();
            if ok {
                let _ = self.good.set(true);
                let _ = self.writer().and_then(|db| guide::prepare(&db));
            }
            ok
        }
    }
    /// True when this module answers the request.
    pub fn knows(&self, channel: &str) -> bool {
        #[cfg(debug_assertions)]
        {
            static FORCED: OnceLock<String> = OnceLock::new();
            let f = FORCED.get_or_init(|| std::env::var("IPTVCRAFT_NODE_FOR").unwrap_or_default());
            if f == "*" || f.split(',').any(|c| c == channel) {
                return false;
            }
        }
        match channel {
            // Not a request of the page.
            "DB_GET_CURRENT_EPG_PROGRAMS" => false,
            c => c.starts_with("DB_") || c == "PARENTAL_LOCK:SET_STATE" || guide::knows(c) || quiet::knows(c) || m3u::knows(c),
        }
    }
    fn staged<T>(&self, p: &str, kind: &str, f: impl FnOnce(Option<&mut Staged>) -> T) -> T {
        let mut s = self.staged.lock().unwrap_or_else(|e| e.into_inner());
        f(s.get_mut(&(p.to_string(), kind.to_string())))
    }
    fn unstage(&self, p: &str, kind: &str) -> Option<Staged> {
        self.staged.lock().unwrap_or_else(|e| e.into_inner()).remove(&(p.to_string(), kind.to_string()))
    }
    /// Runs a long change with its messages to the page.
    fn tracked(&self, name: &str, id: &Value, p: Option<&str>, begin: Value, work: impl FnOnce(&Step) -> R<(Value, Value)>) -> R<Value> {
        let mut base = json!({"operation":name});
        if !id.is_null() {
            base["operationId"] = id.clone();
        }
        if let Some(p) = p {
            base["playlistId"] = json!(p);
        }
        let step = Step { desk: Some(self), base, stop: Default::default(), last: Default::default(), at: Default::default() };
        let key = id.as_str().filter(|t| !t.is_empty()).map(String::from);
        if let (Some(k), Ok(mut r)) = (&key, self.running.lock()) {
            r.insert(k.clone(), step.stop.clone());
        }
        step.send("started", begin);
        let out = work(&step);
        match &out {
            Ok((_, end)) => step.send("completed", end.clone()),
            Err(e) if e.name == "AbortError" => step.send("cancelled", json!({})),
            Err(e) => step.send("error", json!({"error":e.message})),
        }
        if let (Some(k), Ok(mut r)) = (&key, self.running.lock()) {
            r.remove(k);
        }
        out.map(|o| o.0)
    }
    pub fn answer(&self, channel: &str, args: Vec<Value>) -> Out {
        let mut a = args;
        a.resize(a.len().max(8), Value::Null);
        a.iter_mut().for_each(unpack);
        if channel == "DB_GET_CONTENT" {
            let (p, kind) = (js_text(&a[0]), js_text(&a[1]));
            if self.staged(&p, &kind, |s| s.is_some()) {
                return Ok(b"[]".to_vec());
            }
            let mut out = vec![];
            shelf::content(self, &*self.reader()?, &p, &kind, &mut out)?;
            return Ok(out);
        }
        Ok(serde_json::to_vec(&self.value(channel, &a)?)?)
    }
    fn value(&self, channel: &str, a: &[Value]) -> R<Value> {
        let done = || Ok(json!({"success":true}));
        let t = |i: usize| js_text(&a[i]);
        let list = |i: usize| a[i].as_array().map(Vec::as_slice).unwrap_or(&[]);
        let undefined = || Ok(json!({"\u{1}craft":"u"}));
        if guide::knows(channel) {
            return guide::answer(self, channel, a);
        }
        if quiet::knows(channel) {
            return quiet::answer(self, channel, a);
        }
        if m3u::knows(channel) {
            return m3u::answer(self, channel, a);
        }
        match channel {
            "PARENTAL_LOCK:SET_STATE" => {
                self.lock.store(a[0] == true, SeqCst);
                undefined()
            }
            "DB_RECOVER_LEGACY_PLAYLISTS" => undefined(),
            "DB_CANCEL_OPERATION" => {
                if let Ok(r) = self.running.lock() {
                    if let Some(s) = r.get(&t(0)) {
                        s.store(true, SeqCst);
                    }
                }
                Ok(json!({"success":truthy(&a[0])}))
            }
            "DB_HAS_CATEGORIES" | "DB_GET_CATEGORIES" | "DB_GET_ALL_CATEGORIES" => {
                let kind = match a[1].as_str() {
                    Some("movies") => "movie".to_string(),
                    _ => t(1),
                };
                let (empty, gone) = self.staged(&t(0), &kind, |s| s.map_or((false, vec![]), |s| (!s.listed && channel != "DB_GET_ALL_CATEGORIES", s.gone.clone())));
                if empty {
                    return Ok(if channel == "DB_HAS_CATEGORIES" { json!(false) } else { json!([]) });
                }
                let db = self.reader()?;
                if channel == "DB_HAS_CATEGORIES" {
                    return shelf::has_categories(&db, &t(0), &t(1));
                }
                let mut v = shelf::categories(self, &db, &t(0), &t(1), channel == "DB_GET_ALL_CATEGORIES")?;
                if let Some(l) = v.as_array_mut() {
                    l.retain(|c| !gone.contains(&c["id"].as_i64().unwrap_or(0)));
                }
                Ok(v)
            }
            "DB_SAVE_CATEGORIES" => {
                let kind = if a[2] == "movies" { "movie".to_string() } else { t(2) };
                let db = self.writer()?;
                if self.staged(&t(0), &kind, |s| s.is_some()) && !list(1).is_empty() {
                    let mut gone = vec![];
                    let v = shelf::save_categories(&db, a, Some(&mut gone))?;
                    self.staged(&t(0), &kind, |s| {
                        if let Some(s) = s {
                            s.listed = true;
                            s.gone = gone;
                        }
                    });
                    return Ok(v);
                }
                shelf::save_categories(&db, a, None)
            }
            "DB_UPDATE_CATEGORY_VISIBILITY" => shelf::set_visibility(&*self.writer()?, &a[0], &a[1], a[2] == true),
            "DB_SET_CATEGORY_LOCKS" => shelf::set_locks(&*self.writer()?, &t(0), &t(1), &a[2]),
            "DB_HAS_CONTENT" => {
                if self.staged(&t(0), &t(1), |s| s.is_some()) {
                    return Ok(json!(false));
                }
                shelf::has_content(&*self.reader()?, &t(0), &t(1))
            }
            "DB_GET_GLOBAL_RECENTLY_ADDED" => shelf::recently_added(self, &*self.reader()?, a[0].as_str().unwrap_or("all"), if a[1].is_null() { &Value::Null } else { &a[1] }, &a[2]),
            "DB_SAVE_CONTENT" => self.save(a),
            "DB_CLEAR_XTREAM_IMPORT_CACHE" => {
                let (p, kind) = (t(0), t(1));
                let failed = self.staged(&p, &kind, |s| s.map(|s| matches!(s.status.as_str(), "failed" | "cancelled")));
                match failed {
                    // The page clears before it loads anew. The old list waits.
                    Some(false) => done(),
                    // The refresh failed: the old list stays the list.
                    Some(true) => {
                        self.unstage(&p, &kind);
                        done()
                    }
                    None => shelf::clear_cache(&*self.writer()?, &p, &kind),
                }
            }
            "DB_GET_CONTENT_BY_XTREAM_ID" => shelf::by_xtream_id(self, &*self.reader()?, a),
            "DB_SET_CONTENT_METADATA_IF_MISSING" => shelf::add_metadata(&*self.writer()?, &a[0], &a[1]),
            "DB_SEARCH_CONTENT" => shelf::search(self, &*self.reader()?, &t(0), &a[1], &a[2], a[3] == true),
            "DB_GLOBAL_SEARCH" => shelf::search_all(self, &*self.reader()?, a),
            "DB_MATCH_TITLES" => shelf::match_titles(self, &*self.reader()?, &a[0]),
            "DB_FIND_TITLE_SOURCES" => shelf::title_sources(self, &*self.reader()?, &a[0]),

            "DB_MIGRATE_APP_PLAYLISTS" => lists::migrate(&*self.writer()?, &a[0]),
            // The library of a server gets its sources from there only.
            "DB_CREATE_PLAYLIST" if self.paired.is_some() => match lists::one(&*self.reader()?, &js_text(&a[0]["id"]))? {
                Value::Null => Err("Shared source no longer exists".into()),
                _ => Ok(json!({"success":true})),
            },
            "DB_CREATE_PLAYLIST" => lists::create(&*self.writer()?, &a[0]),
            "DB_FAVORITES_LOCAL" | "DB_HISTORY_LOCAL" | "DB_ACTIVITY_LOCAL" => {
                let (kind, name) = match channel {
                    "DB_FAVORITES_LOCAL" => ("favorite", "Favorite"),
                    "DB_HISTORY_LOCAL" => ("history", "History"),
                    _ => ("activity", "Activity"),
                };
                if self.paired.is_none() || a[0]["instanceId"].as_str() != self.paired() {
                    return Err(format!("{name} profile mismatch").into());
                }
                crate::serve::mine::local(&*self.writer()?, kind, &a[0])
            }
            // The sources of the local library, for a page that shows the library of a server.
            "DB_GET_STANDALONE_SOURCES" => {
                let f = crate::profile::db(&self.data);
                if self.paired.is_none() { lists::all(&*self.reader()?) } else if f.exists() { lists::all(&Db::open(&f)?) } else { Ok(json!([])) }
            }
            "DB_UPSERT_APP_PLAYLIST" => lists::upsert(&*self.writer()?, &a[0]),
            "DB_UPSERT_APP_PLAYLISTS" => lists::upsert_all(&*self.writer()?, &a[0]),
            "DB_MUTATE_M3U_FAVORITES" => lists::m3u_favorites(&*self.writer()?, &a[0], &a[1]),
            "DB_TOUCH_M3U_HISTORY" => lists::m3u_history(&*self.writer()?, &a[0], &a[1]),
            "DB_GET_APP_PLAYLISTS" => lists::all(&*self.reader()?),
            "DB_GET_APP_PLAYLIST_METAS" => lists::metas(&*self.reader()?),
            "DB_GET_APP_PLAYLIST" => lists::one(&*self.reader()?, &t(0)),
            "DB_GET_APP_PLAYLIST_FAVORITE_CHANNELS" => lists::favorite_channels(&*self.reader()?, &t(0)),
            "DB_GET_PLAYLIST" => lists::raw(&*self.reader()?, &t(0)),
            "DB_SET_PLAYLIST_SERVER_TIMEZONE" => lists::set_zone(&*self.writer()?, &t(0), &a[1], &a[2]),
            "DB_UPDATE_PLAYLIST" => {
                let db = self.writer()?;
                if a[2].is_null() {
                    return lists::update(&db, &t(0), &a[1]);
                }
                if a[2]["playlistId"] != a[0] || !a[1]["updateDate"].is_number() {
                    return Ok(json!({"success":false}));
                }
                let v = lists::finish_startup(&db, &a[1]["updateDate"], &a[2])?;
                if v["success"] == true {
                    self.unstage(&t(0), "live");
                }
                Ok(v)
            }
            "DB_GET_APP_STATE" => {
                if let Some((p, kind)) = import(&t(0)) {
                    if let Some(v) = self.staged(p, kind, |s| s.map(|s| json!(s.status))) {
                        return Ok(v);
                    }
                }
                lists::state(&*self.reader()?, &t(0))
            }
            "DB_SET_APP_STATE" => {
                let key = t(0);
                if let Some((p, kind)) = import(&key) {
                    let held = self.staged(p, kind, |s| {
                        s.map(|s| {
                            if a[1] != "completed" {
                                s.status = js_text(&a[1]);
                            }
                            a[1] != "completed"
                        })
                    });
                    match held {
                        Some(true) => return done(),
                        Some(false) => {
                            self.unstage(p, kind);
                        }
                        None => {}
                    }
                }
                lists::set_state(&*self.writer()?, &key, &a[1], &a[2])
            }
            "DB_CHECK_XTREAM_CATALOG_CONNECTION" => lists::connection(&*self.reader()?, &a[0]),
            "DB_DELETE_PLAYLIST" => self.tracked("delete-playlist", &a[1], Some(&t(0)), json!({"phase":"deleting-content","current":0}), |s| {
                for k in ["live", "movie", "series"] {
                    self.unstage(&t(0), k);
                }
                Ok((lists::delete(&*self.writer()?, &t(0), s)?, json!({"phase":"deleting-playlist","current":1,"total":1})))
            }),
            "DB_DELETE_ALL_PLAYLISTS" => self.tracked("delete-all-playlists", &a[0], None, json!({"phase":"deleting-favorites","current":0,"total":6}), |s| {
                if let Ok(mut s) = self.staged.lock() {
                    s.clear();
                }
                Ok((lists::delete_all(&*self.writer()?, s)?, json!({"phase":"deleting-playlists","current":6,"total":6})))
            }),
            "DB_DELETE_XTREAM_CONTENT" => self.replace(a),
            "DB_RESTORE_XTREAM_USER_DATA" => {
                let n = list(1).len() + list(2).len();
                self.tracked("restore-xtream-user-data", &a[3], Some(&t(0)), json!({"phase":"restoring-favorites","current":0,"total":n}), |s| {
                    Ok((personal::restore(&*self.writer()?, &t(0), &a[1], &a[2], s)?, json!({"phase":"restoring-recently-viewed","current":n,"total":n})))
                })
            }

            "DB_ADD_FAVORITE" => personal::add_favorite(&*self.writer()?, &a[0], &a[1], &a[2]),
            "DB_REMOVE_FAVORITE" => personal::remove_favorite(&*self.writer()?, &a[0], &a[1]),
            "DB_IS_FAVORITE" => personal::is_favorite(&*self.reader()?, &a[0], &a[1]),
            "DB_GET_FAVORITES" => personal::favorites(Some(self), &*self.reader()?, Some(&a[0]), None, None),
            "DB_GET_FAVORITES_FOR_BACKUP" => personal::favorites(None, &*self.reader()?, Some(&a[0]), None, None),
            "DB_GET_GLOBAL_FAVORITES" => personal::favorites(Some(self), &*self.reader()?, None, Some("live"), Some(300)),
            "DB_GET_ALL_GLOBAL_FAVORITES" => personal::favorites(Some(self), &*self.reader()?, None, None, Some(500)),
            "DB_REORDER_GLOBAL_FAVORITES" => personal::order_favorites(&*self.writer()?, &a[0]),
            "DB_RESTORE_XTREAM_FAVORITES" => personal::restore_favorites(&*self.writer()?, &t(0), &a[1], &a[2], &Step::silent()),

            "DB_GET_RECENTLY_VIEWED" => personal::recent(&*self.reader()?, None, false),
            "DB_GET_RECENT_ITEMS" => personal::recent(&*self.reader()?, Some(&a[0]), a[1]["all"] == true),
            "DB_CLEAR_RECENTLY_VIEWED" => personal::clear_recent(&*self.writer()?, None),
            "DB_CLEAR_PLAYLIST_RECENT_ITEMS" => personal::clear_recent(&*self.writer()?, Some(&t(0))),
            "DB_ADD_RECENT_ITEM" => personal::add_recent(&*self.writer()?, &a[0], &a[1], &a[2], &a[3]),
            "DB_REMOVE_RECENT_ITEM" => {
                personal::remove_recent(&*self.writer()?, &[json!({"contentId":a[0],"playlistId":a[1]})])?;
                done()
            }
            "DB_REMOVE_RECENT_ITEMS_BATCH" => {
                if !list(0).is_empty() {
                    personal::remove_recent(&*self.writer()?, list(0))?;
                }
                Ok(json!({"success":true,"count":list(0).len()}))
            }

            "DB_SAVE_PLAYBACK_POSITION" => {
                personal::save_places(&*self.writer()?, &a[0], &a[1..2])?;
                done()
            }
            "DB_SAVE_PLAYBACK_POSITIONS_BATCH" => personal::save_places(&*self.writer()?, &a[0], list(1)),
            "DB_REPLACE_ALL_PLAYBACK_POSITIONS" => personal::replace_places(&*self.writer()?, &a[0], list(1)),
            "DB_CLEAR_PLAYBACK_POSITION" => {
                personal::clear_places(&*self.writer()?, &a[0], &[json!({"contentXtreamId":a[1],"contentType":a[2]})])?;
                done()
            }
            "DB_CLEAR_PLAYBACK_POSITIONS_BATCH" => {
                personal::clear_places(&*self.writer()?, &a[0], list(1))?;
                Ok(json!({"success":true,"count":list(1).len()}))
            }
            "DB_CLEAR_ALL_PLAYBACK_POSITIONS" => {
                self.writer()?.run("DELETE FROM playback_positions WHERE playlist_id=?", &a[..1])?;
                done()
            }
            "DB_GET_PLAYBACK_POSITION" => Ok(personal::positions(&*self.reader()?, " AND content_xtream_id=? AND content_type=? LIMIT 1", &a[..3])?.into_iter().next().map_or(Value::Null, Value::Object)),
            "DB_GET_SERIES_PLAYBACK_POSITIONS" => Ok(json!(personal::positions(&*self.reader()?, " AND series_xtream_id=? AND content_type='episode'", &a[..2])?)),
            "DB_GET_RECENT_PLAYBACK_POSITIONS" => {
                let n = if a[1].is_null() { json!(20) } else { a[1].clone() };
                Ok(json!(personal::positions(&*self.reader()?, " ORDER BY updated_at DESC LIMIT ?", &[a[0].clone(), n])?))
            }
            "DB_GET_ALL_PLAYBACK_POSITIONS" => Ok(json!(personal::positions(&*self.reader()?, "", &a[..1])?)),

            "DB_GET_TMDB_METADATA" => personal::details(&*self.reader()?, a),
            "DB_SET_TMDB_METADATA" => personal::save_details(&*self.writer()?, &a[0]),
            "DB_GET_TMDB_CACHE_STATS" => Ok(Value::Object(personal::details_size(&*self.reader()?)?)),
            "DB_CLEAR_TMDB_METADATA" => {
                let db = self.writer()?;
                let n = personal::details_size(&db)?["entries"].clone();
                db.run("DELETE FROM tmdb_metadata", &[])?;
                Ok(json!({"success":true,"deleted":n}))
            }

            "DB_GET_VOD_SOURCE_PIN" => personal::pin(&*self.reader()?, &a[0]),
            "DB_LIST_VOD_SOURCE_PINS" => personal::pins(&*self.reader()?, &a[0]),
            "DB_SET_VOD_SOURCE_PIN" => personal::set_pin(&*self.writer()?, &a[0], &a[1], &a[2]),
            "DB_CLEAR_VOD_SOURCE_PIN" => personal::unpin(&*self.writer()?, &a[0]),
            "DB_CLEAR_VOD_SOURCE_PINS_FOR_PLAYLIST" => {
                if a[0].as_str().unwrap_or("").is_empty() {
                    return Ok(json!({"success":false}));
                }
                self.writer()?.run("DELETE FROM vod_source_pins WHERE playlist_id=?", &a[..1])?;
                done()
            }
            "DB_REPLACE_VOD_SOURCE_PINS" => personal::replace_pins(&*self.writer()?, &a[0], &a[1]),
            _ => Err(format!("No handler registered for '{channel}'").into()),
        }
    }
    fn save(&self, a: &[Value]) -> R<Value> {
        let (p, kind) = (js_text(&a[0]), js_text(&a[2]));
        let list = a[1].as_array().map(Vec::as_slice).unwrap_or(&[]);
        self.tracked("save-content", &a[3], Some(&p), json!({"phase":"preparing-content","current":0,"total":list.len()}), |s| {
            let end = |n: &Value| json!({"phase":"saving-content","current":n,"total":n});
            let db = self.writer()?;
            let gone = self.staged(&p, &kind, |s| s.map(|s| s.gone.clone()));
            let Some(gone) = gone else {
                let v = shelf::save_content(&db, &p, list, &kind, s)?;
                if v["count"] != 0 {
                    db.exec("PRAGMA optimize")?;
                }
                return Ok((v.clone(), end(&v["count"])));
            };
            let had = db.one("SELECT count(*) FROM content c JOIN categories cat ON c.category_id=cat.id WHERE cat.playlist_id=? AND c.type=?", &[json!(p), json!(kind)])?;
            // An answer without a single usable item never replaces a list.
            let n = if list.is_empty() && had != 0 {
                had
            } else {
                let r = shelf::refresh_content(&db, &p, list, &kind, &gone, s)?;
                #[cfg(debug_assertions)]
                eprintln!("refresh {kind}: {} kept, {} new, {} changed, {} gone", r.kept, r.added, r.changed, r.removed);
                json!(r.kept + r.added + r.changed)
            };
            self.staged(&p, &kind, |s| {
                if let Some(s) = s {
                    s.gone.clear();
                }
            });
            // Readers use the new list from now on. The page confirms it with the state "completed".
            self.unstage(&p, &kind);
            Ok((json!({"success":true,"count":n}), end(&n)))
        })
    }
    /// The page removes a list before it loads it again. Here the list only waits for its successor.
    fn replace(&self, a: &[Value]) -> R<Value> {
        let p = js_text(&a[0]);
        self.tracked("delete-xtream-content", &a[1], Some(&p), json!({"phase":"collecting-user-data","current":0}), |step| {
            let db = self.writer()?;
            let kinds = lists::kinds(&a[2]);
            if !a[3].is_null() {
                if a[3]["playlistId"] != a[0] || kinds != ["live"] {
                    return Err("Invalid Xtream startup invalidation.".into());
                }
                if !lists::startup_refresh(&db, &a[3])? {
                    return Ok((json!({"success":false,"skipped":true,"favorites":[],"recentlyViewed":[],"hiddenCategories":[]}), json!({"phase":"deleting-categories"})));
                }
            }
            let hidden = db.all("SELECT xtream_id AS xtreamId,type AS categoryType FROM categories WHERE playlist_id=? AND hidden=1", &[json!(p)])?;
            let recent = db.all("SELECT c.xtream_id AS xtreamId,c.type AS contentType,coalesce(v.viewed_at,?) AS viewedAt FROM recently_viewed v JOIN content c ON v.content_id=c.id JOIN categories cat ON c.category_id=cat.id WHERE v.playlist_id=? AND cat.playlist_id=? ORDER BY v.id", &[json!(crate::when::iso_now()), json!(p), json!(p)])?;
            let groups = db.one(&format!("SELECT count(*) FROM categories WHERE playlist_id=? AND type IN ({})", kinds.iter().map(|k| format!("'{}'", shelf::group(k))).collect::<Vec<_>>().join(",")), &[json!(p)])?;
            let names: Vec<String> = kinds.iter().map(|k| format!("'{k}'")).collect();
            personal::confirm_favorites(&db, "favorites.playlist_id=?", &[json!(p)])?;
            let filled = db.list(&format!("SELECT DISTINCT c.type FROM content c JOIN categories cat ON c.category_id=cat.id WHERE cat.playlist_id=? AND c.type IN ({})", names.join(",")), &[json!(p)])?;
            for k in &kinds {
                if filled.iter().any(|f| f == k) && lists::state(&db, &format!("xtream-import-status:{p}:{k}"))? == "completed" {
                    let mut s = self.staged.lock().unwrap_or_else(|e| e.into_inner());
                    s.insert((p.clone(), k.to_string()), Staged { status: "idle".into(), ..Default::default() });
                } else {
                    db.run("UPDATE app_state SET value='idle' WHERE key=?", &[json!(format!("xtream-import-status:{p}:{k}"))])?;
                    shelf::delete_kind(&db, &p, &[k], step)?;
                }
            }
            Ok((json!({"success":true,"favorites":[],"recentlyViewed":recent,"hiddenCategories":hidden}), json!({"phase":"deleting-categories","current":groups,"total":groups})))
        })
    }
}
fn import(key: &str) -> Option<(&str, &str)> {
    key.strip_prefix("xtream-import-status:")?.rsplit_once(':')
}
/// Answers requests from the standard input, one JSON object per line. See checks/compare.cjs. Debug builds only.
#[cfg(debug_assertions)]
pub fn serve(data: &Path) -> R<()> {
    use std::io::{BufRead, Write};
    let file = crate::profile::db(data);
    if !file.exists() {
        create(&file)?;
    }
    let desk = Desk::new(data);
    let line = |v: Value| {
        let _ = writeln!(std::io::stdout().lock(), "{v}");
    };
    desk.listen(Box::new(move |c, v| line(json!({"event":c,"value":v}))));
    line(json!({"usable":desk.usable()}));
    let (desk, portal) = (Arc::new(desk), Arc::new(crate::portal::Portal::default()));
    let say = move |n: Value, out: R<Vec<u8>>| {
        let out = out.and_then(|b| Ok(serde_json::from_slice::<Box<serde_json::value::RawValue>>(&b)?));
        match out {
            Ok(v) => {
                let _ = writeln!(std::io::stdout().lock(), "{{\"n\":{n},\"ok\":{v}}}");
            }
            Err(e) => line(json!({"n":n,"error":{"name":e.name,"message":e.message}})),
        }
    };
    let mut open = vec![];
    for l in std::io::stdin().lock().lines() {
        let Ok(l) = l else { break };
        let mut v = parse(l.as_bytes())?;
        let (n, c) = (v["n"].clone(), js_text(&v["channel"]));
        let mut args = v["args"].as_array_mut().map(std::mem::take).unwrap_or_default();
        if crate::portal::knows(&c) {
            let (desk, portal) = (desk.clone(), portal.clone());
            open.push(tauri::async_runtime::spawn(async move {
                say(n, portal.answer(&desk, &c, args.first_mut().map(Value::take).unwrap_or_default()).await);
            }));
        } else if desk.knows(&c) {
            if c.ends_with("FETCH_EPG") || c.ends_with("FORCE_FETCH") || m3u::knows(&c) {
                let (desk, say) = (desk.clone(), say.clone());
                std::thread::spawn(move || say(n, desk.answer(&c, args)));
            } else {
                say(n, desk.answer(&c, args));
            }
        } else {
            say(n, Err(format!("unknown {c}").into()));
        }
    }
    for t in open {
        t.abort();
    }
    Ok(())
}
