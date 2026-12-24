use serde_json::{json, Value};
use std::{
    ffi::{c_char, c_void, CStr, CString},
    path::Path,
    ptr::{null, null_mut},
};
type Handle = *mut c_void;
type Row = unsafe extern "C" fn(Handle, i32, *mut *mut c_char, *mut *mut c_char) -> i32;
#[link(name = "winsqlite3")]
extern "C" {
    fn sqlite3_open_v2(file: *const c_char, db: *mut Handle, flags: i32, vfs: *const c_char)
        -> i32;
    fn sqlite3_exec(
        db: Handle,
        sql: *const c_char,
        cb: Row,
        data: Handle,
        error: *mut *mut c_char,
    ) -> i32;
    fn sqlite3_close(db: Handle) -> i32;

}
struct Db(Handle);
impl Drop for Db {
    fn drop(&mut self) {
        unsafe {
            sqlite3_close(self.0);
        }
    }
}
type Result<T> = std::result::Result<T, &'static str>;
unsafe extern "C" fn row(
    ctx: Handle,
    count: i32,
    values: *mut *mut c_char,
    _: *mut *mut c_char,
) -> i32 {
    if count != 1 || values.is_null() || (*values).is_null() {
        return 1;
    }
    let Ok(text) = CStr::from_ptr(*values).to_str() else {
        return 1;
    };
    (*(ctx as *mut Vec<String>)).push(text.to_owned());
    0
}
impl Db {
    fn open(path: &Path, create: bool) -> Result<Self> {
        let name = CString::new(path.to_str().ok_or("path")?).map_err(|_| "path")?;
        let mut handle = null_mut();
        let status = unsafe {
            sqlite3_open_v2(
                name.as_ptr(),
                &mut handle,
                if create { 6 } else { 2 },
                null(),
            )
        };
        let db = Self(handle);
        if status != 0 {
            return Err("open");
        }
        db.run("PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON;")?;
        Ok(db)
    }
    fn run(&self, sql: &str) -> Result<Vec<String>> {
        let mut rows: Vec<String> = vec![];
        let query = CString::new(sql).map_err(|_| "invalid")?;
        // sqlite3_exec invokes row synchronously and never retains the vector.
        let code = unsafe {
            sqlite3_exec(
                self.0,
                query.as_ptr(),
                row,
                &mut rows as *mut _ as Handle,
                null_mut(),
            )
        };
        if code != 0 {
            if cfg!(debug_assertions) && std::env::var_os("IPTVCRAFT_FIXTURE_DIAG").is_some() {
                eprintln!("SQLite status {code}");
            }
            return Err("database");
        }
        Ok(rows)
    }
    fn one(&self, sql: &str) -> Result<String> {
        let mut rows = self.run(sql)?;
        if rows.len() != 1 {
            return Err("missing");
        }
        Ok(rows.remove(0))
    }
}
pub fn startup(path: &Path) -> Result<()> {
    let db = Db::open(path, false).map_err(|_| "Invalid database")?;
    if db.one("SELECT count(*) FROM sqlite_schema WHERE type='table' AND name IN ('playlists','categories','content','playback_positions')").map_err(|_|"Invalid database")?!="4"{return Err("Invalid database")}
    Ok(())
}
/// Moves a pending write-ahead log of this application's own closed profile into its database.
pub fn settle(path: &Path) -> Result<()> {
    let db = Db::open(path, false)?;
    // The application turns the log on again when it opens the file.
    if db.one("PRAGMA journal_mode=DELETE")? != "delete" {
        return Err("busy");
    }
    Ok(())
}
pub fn prepare(path: &Path, create: bool) -> Result<()> {
    let db = Db::open(path, create)?;
    if db.one("PRAGMA quick_check")? != "ok" {
        return Err("integrity");
    }
    if !create {
        for table in ["playlists", "categories", "content", "playback_positions"] {
            if db.one(&format!(
                "SELECT type FROM sqlite_schema WHERE name='{table}'"
            ))? != "table"
            {
                return Err("schema");
            }
        }
        db.run("SELECT p.id,p.name,c.title,c.category_id,a.playlist_id,a.hidden,b.position_seconds FROM playlists p,content c,categories a,playback_positions b LIMIT 0")?;
    }
    db.run("BEGIN IMMEDIATE;")?;
    if create {
        db.run(include_str!("../../../../iptvnator/libs/shared/database/src/lib/testing/fixtures/v0.24.0-schema.sql"))?;
    }
    db.run("CREATE TABLE IF NOT EXISTS app_state(key TEXT PRIMARY KEY,value TEXT NOT NULL,updated_at TEXT DEFAULT CURRENT_TIMESTAMP);")?;
    for (table, col, ty) in [
        ("categories", "locked", "INTEGER DEFAULT 0"),
        ("categories", "provider_order", "INTEGER"),
        ("playlists", "auto_import_epg", "INTEGER"),
        ("content", "catalog_added", "INTEGER"),
    ] {
        if db.one(&format!(
            "SELECT count(*) FROM pragma_table_info('{table}') WHERE name='{col}'"
        ))? == "0"
        {
            db.run(&format!("ALTER TABLE {table} ADD COLUMN {col} {ty}"))?;
        }
    }
    db.run("CREATE VIRTUAL TABLE IF NOT EXISTS content_title_fts USING fts5(title,content='content',content_rowid='id',tokenize='trigram'); INSERT INTO content_title_fts(content_title_fts) VALUES('rebuild'); COMMIT;")?;
    if db.one("PRAGMA integrity_check")? != "ok" || !db.run("PRAGMA foreign_key_check")?.is_empty()
    {
        return Err("integrity");
    }
    Ok(())
}
fn literal(text: &str) -> Result<String> {
    if text.len() > 2048 || text.contains('\0') {
        return Err("invalid");
    }
    Ok(format!("'{}'", text.replace('\'', "''")))
}
pub fn counts(path: &Path) -> Result<Value> {
    let db = Db::open(path, false)?;
    let mut result = json!({});
    for name in [
        "playlists",
        "categories",
        "content",
        "playback_positions",
        "app_state",
        "favorites",
        "recently_viewed",
    ] {
        if db.one(&format!(
            "SELECT count(*) FROM sqlite_schema WHERE type='table' AND name='{name}'"
        ))? == "1"
        {
            result[name] = json!(db
                .one(&format!("SELECT count(*) FROM {name}"))?
                .parse::<u64>()
                .map_err(|_| "count")?);
        }
    }
    Ok(result)
}
pub fn search(path: &Path, text: &str, playlist: Option<&str>, unlocked: bool) -> Result<Value> {
    let text = text.trim();
    if text.is_empty() || text.len() > 256 {
        return Err("invalid");
    }
    let db = Db::open(path, false)?;
    let filter = if text.chars().count() < 3 {
        format!("instr(lower(c.title),lower({}))>0", literal(text)?)
    } else {
        let phrase = format!("\"{}\"", text.replace('"', "\"\""));
        format!(
            "c.id IN (SELECT rowid FROM content_title_fts WHERE content_title_fts MATCH {})",
            literal(&phrase)?
        )
    };
    let scope = match playlist {
        Some(p) => format!(" AND a.playlist_id={}", literal(p)?),
        None => String::new(),
    };
    let lock = if unlocked { "" } else { " AND a.locked=0" };
    let rows=db.run(&format!("SELECT json_object('id',c.id,'title',c.title,'playlistId',a.playlist_id,'categoryId',a.id,'type',c.type) FROM content c JOIN categories a ON c.category_id=a.id WHERE a.hidden=0 AND {filter}{scope}{lock} ORDER BY c.title COLLATE NOCASE,c.id LIMIT 100"))?;
    let values = rows
        .into_iter()
        .map(|s| serde_json::from_str(&s).map_err(|_| "row"))
        .collect::<Result<Vec<Value>>>()?;
    Ok(Value::Array(values))
}
pub fn verify(path: &Path, pin: &str) -> Result<bool> {
    if !(4..=8).contains(&pin.len()) || !pin.bytes().all(|c| c.is_ascii_digit()) {
        return Err("invalid");
    }
    let db = Db::open(path, false)?;
    let record = db.one("SELECT value FROM app_state WHERE key='parental-lock:pin'")?;
    Ok(super::pin::matches(&record, pin))
}

pub fn protected(path: &Path) -> Result<bool> {
    Ok(Db::open(path, false)?
        .one("SELECT count(*) FROM app_state WHERE key='parental-lock:pin'")?
        != "0")
}
// Removing the PIN also removes the locks. Nothing could open them again.
pub fn protect(path: &Path, pin: Option<&str>) -> Result<()> {
    let db = Db::open(path, false)?;
    let Some(pin) = pin else {
        db.run("BEGIN IMMEDIATE; UPDATE categories SET locked=0; DELETE FROM app_state WHERE key IN ('parental-lock:pin','parental-lock:locks'); COMMIT;")?;
        return Ok(());
    };
    if !(4..=8).contains(&pin.len()) || !pin.bytes().all(|c| c.is_ascii_digit()) {
        return Err("invalid");
    }
    let value = literal(&super::pin::record(pin).ok_or("pin")?)?;
    db.run(&format!("INSERT INTO app_state(key,value) VALUES('parental-lock:pin',{value}) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=CURRENT_TIMESTAMP"))?;
    Ok(())
}
pub fn lock_group(path: &Path, playlist: &str, group: &str, locked: bool) -> Result<Value> {
    let db = Db::open(path, false)?;
    let (id, name) = (literal(playlist)?, literal(group)?);
    db.run(&format!(
        "UPDATE categories SET locked={} WHERE playlist_id={id} AND name={name}",
        locked as u8
    ))?;
    if !locked {
        // Imported M3U locks live in one JSON document.
        let raw = db.one(
            "SELECT coalesce((SELECT value FROM app_state WHERE key='parental-lock:locks'),'{}')",
        )?;
        let mut locks: Value = serde_json::from_str(&raw).map_err(|_| "state")?;
        if let Some(list) = locks[playlist]["m3u"].as_array_mut() {
            list.retain(|v| v != group);
            let text = literal(&locks.to_string())?;
            db.run(&format!(
                "UPDATE app_state SET value={text} WHERE key='parental-lock:locks'"
            ))?;
        }
    }
    Ok(json!(true))
}
pub fn connection(path: &Path, playlist: &str) -> Result<Value> {
    let db = Db::open(path, false)?;
    let row = db.one(&format!("SELECT json_object('kind',type,'url',coalesce(serverUrl,portal_url,url),'username',username,'password',password,'mac',macAddress,'agent',userAgent,'referer',referrer,'origin',origin) FROM playlists WHERE id={}",literal(playlist)?))?;
    serde_json::from_str(&row).map_err(|_| "row")
}

pub fn state(path: &Path, key: &str, value: Option<Value>) -> Result<Value> {
    if !matches!(key, "settings" | "liveTv" | "windowZoom") {
        return Err("invalid");
    }
    let db = Db::open(path, false)?;
    let key = literal(key)?;
    if let Some(value) = value {
        let text = literal(&value.to_string())?;
        db.run(&format!("INSERT INTO app_state(key,value) VALUES({key},{text}) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=CURRENT_TIMESTAMP"))?;
    }
    match db
        .run(&format!("SELECT value FROM app_state WHERE key={key}"))?
        .first()
    {
        Some(s) => serde_json::from_str(s).map_err(|_| "state"),
        None => Ok(Value::Null),
    }
}
// Publish a complete source in one SQLite statement. A failed refresh cannot erase its predecessor.
pub fn sources(path: &Path, id: Option<String>, snapshot: Option<Value>) -> Result<Value> {
    let db = Db::open(path, false)?;
    db.run(
        "CREATE TABLE IF NOT EXISTS portable_sources(id TEXT PRIMARY KEY,snapshot TEXT NOT NULL)",
    )?;
    let Some(id) = id else {
        let rows = db.run("SELECT snapshot FROM portable_sources ORDER BY id")?;
        return rows
            .iter()
            .map(|s| serde_json::from_str(s).map_err(|_| "snapshot"))
            .collect::<Result<Vec<Value>>>()
            .map(Value::Array);
    };
    if id.is_empty() || id.len() > 120 || id.chars().any(char::is_control) {
        return Err("invalid");
    }
    let key = literal(&id)?;
    if let Some(value) = snapshot {
        if value["config"]["id"] != id
            || !value["updated"].is_u64()
            || !value["items"].is_array()
            || !matches!(
                value["config"]["kind"].as_str(),
                Some("m3u" | "xtream" | "stalker" | "xmltv")
            )
        {
            return Err("invalid");
        }
        let text = value.to_string();
        if text.len() > 256 * 1024 * 1024 {
            return Err("limit");
        }
        // serde_json escapes control bytes including NUL. Double SQL string delimiters.
        db.run(&format!("INSERT INTO portable_sources(id,snapshot) VALUES({key},'{}') ON CONFLICT(id) DO UPDATE SET snapshot=excluded.snapshot",text.replace('\'',"''")))?;
    } else {
        db.run(&format!("DELETE FROM portable_sources WHERE id={key}"))?;
    }
    Ok(json!(true))
}
// Desktop versions can move large M3U documents out of the playlists row.
fn m3u_catalog(db: &Db, unlocked: bool) -> Result<Vec<Value>> {
    let split = db.one(
        "SELECT count(*) FROM sqlite_schema WHERE type='table' AND name='playlist_payloads'",
    )? == "1";
    let payload = if split {
        "coalesce((SELECT payload FROM playlist_payloads WHERE playlist_id=p.id),p.payload)"
    } else {
        "p.payload"
    };
    let documents=db.run(&format!("SELECT json_array(p.id,p.name,{payload},p.favorites,p.recently_viewed) FROM playlists p WHERE type IN ('m3u-text','m3u-url','m3u-file')"))?;
    if documents.is_empty() {
        return Ok(vec![]);
    }
    let raw = db.one(
        "SELECT coalesce((SELECT value FROM app_state WHERE key='parental-lock:locks'),'{}')",
    )?;
    let Ok(Value::Object(locks)) = serde_json::from_str::<Value>(&raw) else {
        return Ok(vec![]);
    };
    let mut result = vec![];
    for document in documents {
        let row: Value = serde_json::from_str(&document).map_err(|_| "document")?;
        let Some(id) = row[0].as_str() else { continue };
        let Ok(data) = serde_json::from_str::<Value>(row[2].as_str().unwrap_or("")) else {
            continue;
        };
        let Some(entries) = data["playlist"]["items"].as_array() else {
            continue;
        };
        let array = |v: &Value| {
            serde_json::from_str::<Vec<Value>>(v.as_str().unwrap_or("[]")).unwrap_or_default()
        };
        let favorites = array(&row[3]);
        let history = array(&row[4]);
        let locked = match locks.get(id) {
            Some(config) => match config["m3u"].as_array() {
                Some(list) if list.iter().all(Value::is_string) => list.as_slice(),
                _ => continue,
            },
            None => &[],
        };
        for entry in entries {
            let Some(url) = entry["url"].as_str() else {
                continue;
            };
            let group = entry["group"]["title"]
                .as_str()
                .or(entry["group"].as_str())
                .unwrap_or("");
            if data["hiddenGroupTitles"]
                .as_array()
                .is_some_and(|list| list.iter().any(|v| v == group))
            {
                continue;
            }
            let private = locked.iter().any(|v| v == group);
            if private && !unlocked {
                continue;
            }
            let Some(title) = entry["name"].as_str().or(entry["tvg"]["name"].as_str()) else {
                continue;
            };
            result.push(json!({"id":url,"url":url,"title":title,"playlist":id,"source":row[1],"group":group,
 "type":if entry["radio"]==true||entry["radio"]=="true"{"radio"}else{"live"},
 "locked":private,"logo":entry["tvg"]["logo"],"epg":entry["tvg"]["id"],
 "favoriteOrder":favorites.iter().position(|v|v==url),"recentOrder":history.iter().position(|v|v==url||v["url"]==url)}));
        }
    }
    Ok(result)
}
pub fn catalog(path: &Path, unlocked: bool) -> Result<Value> {
    let db = Db::open(path, false)?;
    let rows = |sql: &str| -> Result<Value> {
        db.run(sql)?
            .iter()
            .map(|s| serde_json::from_str(s).map_err(|_| "row"))
            .collect::<Result<Vec<Value>>>()
            .map(Value::Array)
    };
    let lock = if unlocked { "" } else { " AND a.locked=0" };
    let items=rows(&format!("SELECT json_object('id',c.id,'title',c.title,'type',c.type,'group',a.name,'source',p.name,'playlist',p.id,'providerId',c.xtream_id,'epg',c.epg_channel_id,'year',c.release_year,'tmdb',c.tmdb_id,'logo',c.poster_url,'url',c.direct_source,'added',c.added,'days',CASE WHEN c.tv_archive=1 THEN c.tv_archive_duration END,'locked',a.locked) FROM content c JOIN categories a ON a.id=c.category_id JOIN playlists p ON p.id=a.playlist_id WHERE a.hidden=0{lock} ORDER BY c.id"))?;
    let available = |table: &str, sql: &str| -> Result<Value> {
        if db.one(&format!(
            "SELECT count(*) FROM sqlite_schema WHERE type='table' AND name='{table}'"
        ))? == "0"
        {
            return Ok(json!([]));
        }
        rows(sql)
    };
    let favorites=available("favorites","SELECT json_array(playlist_id,content_id) FROM favorites ORDER BY position,added_at DESC,id")?;
    let history=available("recently_viewed","SELECT json_array(playlist_id,content_id) FROM recently_viewed ORDER BY viewed_at DESC,id DESC")?;
    let progress=rows("SELECT json_object('playlist',playlist_id,'providerId',content_xtream_id,'series',series_xtream_id,'season',season_number,'episode',episode_number,'seconds',position_seconds,'duration',duration_seconds) FROM playback_positions ORDER BY updated_at DESC")?;
    Ok(
        json!({"items":items,"m3u":m3u_catalog(&db,unlocked)?,"favorites":favorites,"history":history,"progress":progress}),
    )
}
pub fn workspace(path: &Path, value: Option<Value>) -> Result<Value> {
    let db = Db::open(path, false)?;
    db.run(
        "CREATE TABLE IF NOT EXISTS portable_workspace(id INTEGER PRIMARY KEY,body TEXT NOT NULL)",
    )?;
    if let Some(v) = value {
        if !v.is_object() {
            return Err("invalid");
        }
        let text = v.to_string();
        if text.len() > 16 * 1024 * 1024 {
            return Err("limit");
        }
        db.run(&format!("INSERT INTO portable_workspace VALUES(1,'{}') ON CONFLICT(id) DO UPDATE SET body=excluded.body",text.replace('\'',"''")))?;
        return Ok(json!(true));
    }
    serde_json::from_str(
        &db.one("SELECT coalesce((SELECT body FROM portable_workspace WHERE id=1),'{}')")?,
    )
    .map_err(|_| "state")
}
