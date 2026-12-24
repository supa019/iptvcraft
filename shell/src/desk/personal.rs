//! Favorites, history, playback positions, source choices and the cache of film details.
use super::{int, js_text, truthy, Desk, Step};
use crate::{
    db::{marks, Db, Row, R},
    when,
};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// The favorite was saved for exactly this film.
const SURE: &str = "(favorites.tmdb_id IS NULL OR favorites.tmdb_id=x.tmdb_id) AND (favorites.release_year IS NULL OR favorites.release_year=x.release_year)";
/// Nothing speaks against this film.
const FITS: &str = "(favorites.tmdb_id IS NULL OR x.tmdb_id IS NULL OR favorites.tmdb_id=x.tmdb_id) AND (favorites.release_year IS NULL OR x.release_year IS NULL OR favorites.release_year=x.release_year)";
const OWN: &str = "SELECT 1 FROM content x JOIN categories o ON o.id=x.category_id WHERE x.xtream_id=favorites.xtream_id AND x.type=favorites.type AND o.playlist_id=favorites.playlist_id";
fn target(d: Option<&Desk>) -> String {
    let lock = if d.is_some_and(|d| d.locked()) { " AND o.locked=0" } else { "" };
    format!("({}{lock} AND (favorites.identity_conflict=0 OR ({SURE})) AND ({FITS}) ORDER BY ({SURE}) DESC,x.id LIMIT 1)", OWN.replacen("SELECT 1", "SELECT x.id", 1))
}
/// Condition of a favorite that belongs to the content row given twice as value.
fn belongs(check: bool) -> String {
    let more = if check { format!(" AND (favorites.identity_conflict=0 OR ({SURE})) AND ({FITS})") } else { String::new() };
    format!("EXISTS({OWN} AND x.id=?{more})")
}
/// Marks favorites whose number now belongs to another film.
pub fn confirm_favorites(db: &Db, scope: &str, args: &[Value]) -> R<()> {
    let differs = "(favorites.tmdb_id IS NOT NULL AND x.tmdb_id IS NOT NULL AND favorites.tmdb_id!=x.tmdb_id) OR (favorites.release_year IS NOT NULL AND x.release_year IS NOT NULL AND favorites.release_year!=x.release_year)";
    db.run(&format!("UPDATE favorites SET identity_conflict=CASE WHEN EXISTS({OWN} AND ({SURE})) THEN 0 WHEN EXISTS({OWN} AND ({differs})) THEN 1 ELSE identity_conflict END WHERE {scope}"), args)?;
    Ok(())
}
/// Copies title and pictures of the present list into a favorite. `of` names the content row.
fn snapshot(of: &str) -> String {
    ["title", "poster_url", "backdrop_url", "tmdb_id", "release_year", "original_title"]
        .iter()
        .map(|c| {
            let v = if matches!(*c, "tmdb_id" | "release_year") { c.to_string() } else { format!("nullif(trim({c}),'')") };
            format!("{c}=coalesce((SELECT {v} FROM content WHERE id={of}),favorites.{c})")
        })
        .collect::<Vec<_>>()
        .join(",")
}
pub fn reconcile(db: &Db, p: &str, kind: &str) -> R<()> {
    let a = [json!(p), json!(kind)];
    let scope = "favorites.playlist_id=? AND favorites.type=?";
    confirm_favorites(db, scope, &a)?;
    db.run(&format!("UPDATE favorites SET content_id={} WHERE {scope}", target(None)), &a)?;
    db.run(&format!("UPDATE favorites SET {} WHERE {scope} AND EXISTS(SELECT 1 FROM content x WHERE x.id=favorites.content_id AND {SURE})", snapshot("favorites.content_id")), &a)?;
    Ok(())
}
pub fn refresh_favorite(db: &Db, id: &Value) -> R<()> {
    confirm_favorites(db, &belongs(false), &[id.clone()])?;
    db.run(
        &format!("UPDATE favorites SET {} WHERE {} AND EXISTS(SELECT 1 FROM content x WHERE x.id=?1 AND {SURE})", snapshot("?1"), belongs(true).replace("=?", "=?1")),
        &[id.clone()],
    )?;
    Ok(())
}
pub fn is_favorite(db: &Db, id: &Value, p: &Value) -> R<Value> {
    Ok(json!(db.one(&format!("SELECT EXISTS(SELECT 1 FROM favorites WHERE {} AND playlist_id=?)", belongs(true)), &[id.clone(), p.clone()])? == 1))
}
pub fn add_favorite(db: &Db, id: &Value, p: &Value, backdrop: &Value) -> R<Value> {
    let own = [id.clone(), p.clone()];
    if db.one("SELECT c.id FROM content c JOIN categories cat ON c.category_id=cat.id WHERE c.id=? AND cat.playlist_id=?", &own)?.is_null() {
        return Err("Favorite content does not belong to the playlist".into());
    }
    super::shelf::add_metadata(db, id, &json!({"backdropUrl":backdrop}))?;
    db.run("INSERT INTO favorites(content_id,playlist_id,xtream_id,type,title,poster_url,backdrop_url,tmdb_id,release_year,original_title,identity_conflict,added_at,position) SELECT c.id,?2,c.xtream_id,c.type,c.title,c.poster_url,c.backdrop_url,c.tmdb_id,c.release_year,c.original_title,0,CURRENT_TIMESTAMP,0 FROM content c WHERE c.id=?1 ON CONFLICT(playlist_id,type,xtream_id) DO NOTHING", &own)?;
    Ok(if is_favorite(db, id, p)? == true { json!({"success":true}) } else { json!({"success":false,"error":"XTREAM_FAVORITE_IDENTITY_CONFLICT"}) })
}
pub fn remove_favorite(db: &Db, id: &Value, p: &Value) -> R<Value> {
    if id.is_number() {
        db.run(&format!("DELETE FROM favorites WHERE {} AND playlist_id=?", belongs(true)), &[id.clone(), p.clone()])?;
    } else {
        db.run("DELETE FROM favorites WHERE id=? AND playlist_id=?", &[id["favoriteId"].clone(), p.clone()])?;
    }
    Ok(json!({"success":true}))
}
/// Favorites with what the present list knows about them. `d` is None for a backup, which includes locked ones.
pub fn favorites(d: Option<&Desk>, db: &Db, p: Option<&Value>, kind: Option<&str>, limit: Option<i64>) -> R<Value> {
    let same = SURE.replace("x.", "c.");
    let pick = |c: &str, text: bool| {
        let v = if text { format!("nullif(trim(c.{c}),'')") } else { format!("c.{c}") };
        format!("CASE WHEN {same} THEN coalesce({v},favorites.{c}) ELSE favorites.{c} END AS {c}")
    };
    let mut args = vec![];
    let mut scope = "1".to_string();
    if let Some(p) = p {
        scope += " AND favorites.playlist_id=?";
        args.push(p.clone());
    }
    if let Some(k) = kind {
        scope += " AND favorites.type=?";
        args.push(json!(k));
    }
    if d.is_some_and(|d| d.locked()) {
        scope += " AND cat.locked=0";
    }
    let end = limit.map(|n| format!(" LIMIT {n}")).unwrap_or_default();
    let sql = format!(
        "SELECT favorites.id AS favorite_id,c.id AS id,c.category_id AS category_id,{},c.rating AS rating,c.added AS added,{},{},{},{},{},favorites.xtream_id AS xtream_id,favorites.type AS type,c.tv_archive AS tv_archive,c.tv_archive_duration AS tv_archive_duration,p.id AS playlist_id,p.name AS playlist_name,favorites.added_at AS added_at,favorites.position AS position,CASE WHEN s.value IN ('importing','failed','cancelled') THEN 'unknown' WHEN c.id IS NOT NULL THEN 'present' WHEN s.value='completed' THEN 'missing' ELSE 'unknown' END AS catalog_status,CASE WHEN favorites.identity_conflict=1 AND c.id IS NULL THEN 'identity_conflict' ELSE NULL END AS catalog_missing_reason FROM favorites LEFT JOIN content c ON c.id={} LEFT JOIN categories cat ON cat.id=c.category_id JOIN playlists p ON p.id=favorites.playlist_id LEFT JOIN app_state s ON s.key='xtream-import-status:'||favorites.playlist_id||':'||favorites.type WHERE {scope} ORDER BY favorites.position,favorites.added_at DESC{end}",
        pick("title", true), pick("poster_url", true), pick("backdrop_url", true), pick("tmdb_id", false), pick("release_year", false), pick("original_title", true), target(d),
    );
    Ok(json!(db.all(&sql, &args)?))
}
pub fn order_favorites(db: &Db, list: &Value) -> R<Value> {
    for part in list.as_array().map(Vec::as_slice).unwrap_or(&[]).chunks(100) {
        db.tx(|| {
            for u in part {
                let (n, p) = (u["position"].clone(), u["playlist_id"].clone());
                if let Some(f) = u.get("favorite_id") {
                    db.run("UPDATE favorites SET position=? WHERE id=? AND playlist_id=?", &[n, f.clone(), p])?;
                } else if let Some(c) = u.get("content_id") {
                    db.run(&format!("UPDATE favorites SET position=? WHERE {} AND playlist_id=?", belongs(true)), &[n, c.clone(), p])?;
                }
            }
            Ok(())
        })?;
    }
    Ok(json!({"success":true}))
}
fn hash(t: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(t).iter().map(|b| format!("{b:02x}")).collect()
}
pub fn restore_favorites(db: &Db, p: &str, list: &Value, id: &Value, step: &Step) -> R<Value> {
    let Some(list) = list.as_array().filter(|l| !l.is_empty()) else {
        return Ok(json!({"success":true}));
    };
    step.check()?;
    let body = match id {
        Value::String(s) => s.clone(),
        _ => Value::Array(
            list.iter()
                .map(|i| {
                    let s = &i["snapshot"];
                    json!({"contentType":i["contentType"],"xtreamId":i["xtreamId"],"addedAt":i["addedAt"],"position":i["position"],"snapshot":if truthy(s) {
                        json!({"title":s["title"],"posterUrl":s["posterUrl"],"backdropUrl":s["backdropUrl"],"tmdbId":s["tmdbId"],"releaseYear":s["releaseYear"],"originalTitle":s["originalTitle"]})
                    } else { Value::Null }})
                })
                .collect(),
        )
        .to_string(),
    };
    let key = format!("xtream-favorites-restore:{}:{p}:{}:{}", p.chars().count(), if id.is_string() { "backup" } else { "legacy" }, hash(&body));
    db.tx(|| {
        if !super::lists::state(db, &key)?.is_null() {
            return Ok(());
        }
        for (n, i) in list.iter().enumerate() {
            let (x, kind, s) = (int(&i["xtreamId"]).ok_or("Invalid saved favorite identity")?, i["contentType"].as_str().unwrap_or(""), &i["snapshot"]);
            if !matches!(kind, "movie" | "series" | "live") {
                return Err("Invalid saved favorite identity".into());
            }
            let c = db.get("SELECT c.* FROM content c JOIN categories cat ON c.category_id=cat.id WHERE cat.playlist_id=? AND c.xtream_id=? AND c.type=? ORDER BY c.id LIMIT 1", &[p.into(), json!(x), kind.into()])?;
            let (tmdb, year) = super::shelf::identity(s);
            let other = |c: &Row, k: &str, v: Option<i64>| v.is_some_and(|v| c[k].as_i64().is_some_and(|w| w != v));
            let c = c.filter(|c| !other(c, "tmdb_id", tmdb) && !other(c, "release_year", year));
            let sure = c.as_ref().filter(|c| tmdb.is_none_or(|v| c["tmdb_id"] == v) && year.is_none_or(|v| c["release_year"] == v));
            let has = |k: &str| sure.map_or(Value::Null, |c| c[k].clone());
            let or = |a: Value, k: &str| if a.is_null() { has(k) } else { a };
            let text = |k: &str| s[k].as_str().map(str::trim).filter(|t| !t.is_empty()).map(|t| json!(t)).unwrap_or(Value::Null);
            let title = or(text("title"), "title");
            let title = if truthy(&title) { title } else { json!(format!("Saved {kind} #{x}")) };
            db.run(
                "INSERT INTO favorites(playlist_id,xtream_id,type,content_id,identity_conflict,title,poster_url,backdrop_url,tmdb_id,release_year,original_title,added_at,position) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(playlist_id,type,xtream_id) DO NOTHING",
                &[
                    p.into(), json!(x), kind.into(), c.as_ref().map_or(Value::Null, |c| c["id"].clone()), json!(s["catalogMissingReason"] == "identity_conflict"),
                    title, or(s["posterUrl"].clone(), "poster_url"), or(text("backdropUrl"), "backdrop_url"), or(json!(tmdb), "tmdb_id"), or(json!(year), "release_year"),
                    or(text("originalTitle"), "original_title"), if i["addedAt"].is_null() { json!(when::iso_now()) } else { i["addedAt"].clone() },
                    if i["position"].is_null() { json!(n) } else { i["position"].clone() },
                ],
            )?;
        }
        confirm_favorites(db, "favorites.playlist_id=?", &[p.into()])?;
        db.run("INSERT INTO app_state(key,value,updated_at) VALUES(?,'completed',CURRENT_TIMESTAMP)", &[json!(key)])?;
        Ok(())
    })?;
    step.progress("restoring-favorites", list.len(), list.len(), list.len());
    Ok(json!({"success":true}))
}

/// Watch times of a source while its list is replaced.
pub const RECOVERY: &str = "xtream-history-recovery:";
pub fn recovery_key(p: &str) -> String {
    format!("{RECOVERY}{p}")
}
const KINDS: [&str; 3] = ["movie", "live", "series"];
fn key(v: &Value) -> String {
    format!("{}:{}", js_text(&v["contentType"]), js_text(&v["xtreamId"]))
}
fn time(v: &Value) -> i64 {
    let t = v.as_str().unwrap_or("");
    let b = t.as_bytes();
    // SQLite writes UTC without a zone.
    let utc = b.len() >= 19 && b[10] == b' ' && b[19..].iter().all(|c| c.is_ascii_digit() || *c == b'.');
    let text = if utc { format!("{}Z", t.replacen(' ', "T", 1)) } else { t.into() };
    when::parse(&text).unwrap_or(i64::MIN)
}
fn journal(text: &str) -> R<Value> {
    let v: Value = serde_json::from_str(text)?;
    let kind = |x: &Value| x.as_str().is_some_and(|k| KINDS.contains(&k));
    let who = |r: &Value| kind(&r["contentType"]) && r["xtreamId"].is_number();
    let fine = v["version"] == 1
        && v["contentTypes"].as_array().is_some_and(|l| l.iter().all(kind))
        && v["recentlyViewed"].as_array().is_some_and(|l| {
            l.iter().all(|r| who(r) && r.get("liveCategoryXtreamId").is_none_or(|c| int(c).is_some()) && r["viewedAt"].as_str().is_some_and(|t| !t.is_empty()))
        })
        && v.get("cleared").is_none_or(|c| c == true)
        && ["removed", "resolved"].iter().all(|k| v.get(*k).is_none_or(|l| l.as_array().is_some_and(|l| l.iter().all(who))));
    if fine { Ok(v) } else { Err("Catalog history recovery is unreadable.".into()) }
}
fn read_journal(db: &Db, p: &str) -> R<Option<Value>> {
    match super::lists::state(db, &recovery_key(p))? {
        Value::String(t) if !t.is_empty() => journal(&t).map(Some),
        _ => Ok(None),
    }
}
fn write_journal(db: &Db, p: &str, v: &Value) -> R<()> {
    let text = v.to_string();
    journal(&text)?;
    super::lists::write_state(db, &recovery_key(p), &text)
}
fn watched(db: &Db, p: &str, only: Option<&Value>) -> R<Vec<Value>> {
    let mut a = vec![json!(p)];
    a.extend(only.cloned());
    let rows = db.all(
        &format!("SELECT c.type AS contentType,c.xtream_id AS xtreamId,v.viewed_at AS viewedAt,CASE WHEN c.type='live' THEN cat.xtream_id END AS liveCategoryXtreamId FROM recently_viewed v JOIN content c ON v.content_id=c.id JOIN categories cat ON c.category_id=cat.id WHERE v.playlist_id=?{} ORDER BY {CHRONOLOGY},v.id", if only.is_some() { " AND c.id=?" } else { "" }),
        &a,
    )?;
    Ok(rows
        .into_iter()
        .map(|mut r| {
            if r["liveCategoryXtreamId"].is_null() {
                r.remove("liveCategoryXtreamId");
            }
            if r["viewedAt"].is_null() {
                r["viewedAt"] = json!(when::iso_now());
            }
            Value::Object(r)
        })
        .collect())
}
const CHRONOLOGY: &str = "CASE WHEN viewed_at GLOB '[0-9][0-9][0-9][0-9]-*' THEN julianday(viewed_at) END";
/// The latest entry for each film, in the order of first appearance.
fn latest(rows: impl IntoIterator<Item = Value>) -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    let mut at: HashMap<String, usize> = HashMap::new();
    for r in rows {
        match at.get(&key(&r)) {
            Some(&i) => {
                if time(&out[i]["viewedAt"]) <= time(&r["viewedAt"]) {
                    out[i] = r;
                }
            }
            None => {
                at.insert(key(&r), out.len());
                out.push(r);
            }
        }
    }
    out
}
fn part(v: &Value, k: &str) -> Vec<Value> {
    v[k].as_array().cloned().unwrap_or_default()
}
pub fn begin_recovery(db: &Db, p: &str, text: &str) -> R<()> {
    let new = journal(text)?;
    db.tx(|| {
        let old = read_journal(db, p)?.unwrap_or(json!({}));
        let gone: HashSet<String> = part(&old, "removed").iter().map(key).collect();
        let mut all: Vec<Value> = part(&new, "recentlyViewed").into_iter().filter(|r| !truthy(&old["cleared"]) && !gone.contains(&key(r))).collect();
        all.extend(part(&old, "recentlyViewed"));
        all.extend(watched(db, p, None)?);
        let mut kinds = part(&old, "contentTypes");
        for k in part(&new, "contentTypes") {
            if !kinds.contains(&k) {
                kinds.push(k);
            }
        }
        let mut v = old;
        v["version"] = json!(1);
        v["contentTypes"] = json!(kinds);
        v["recentlyViewed"] = json!(latest(all));
        write_journal(db, p, &v)
    })
}
fn drop_key(v: &mut Value, list: &str, k: &str) {
    if let Some(l) = v[list].as_array_mut() {
        l.retain(|r| key(r) != k);
    }
}
fn add_live(db: &Db, p: &str, mut row: Value) -> R<()> {
    let old = read_journal(db, p)?;
    let rows = match &old {
        Some(v) => part(v, "recentlyViewed"),
        None => watched(db, p, None)?,
    };
    let mut rows = latest(rows);
    let k = key(&row);
    let at = rows.iter().position(|r| key(r) == k);
    if let Some(i) = at {
        if time(&row["viewedAt"]) <= time(&rows[i]["viewedAt"]) {
            return Ok(());
        }
        if row.get("liveCategoryXtreamId").is_none() {
            if let Some(c) = rows[i].get("liveCategoryXtreamId") {
                row["liveCategoryXtreamId"] = c.clone();
            }
        }
        rows[i] = row;
    } else {
        rows.push(row);
    }
    let mut v = old.unwrap_or(json!({"version":1,"contentTypes":["live"]}));
    v["recentlyViewed"] = json!(rows);
    for l in ["removed", "resolved"] {
        if v.get(l).is_some() {
            drop_key(&mut v, l, &k);
        }
    }
    write_journal(db, p, &v)
}
fn record(db: &Db, p: &str, id: &Value) -> R<()> {
    let Some(mut v) = read_journal(db, p)? else { return Ok(()) };
    let Some(row) = watched(db, p, Some(id))?.into_iter().next() else { return Ok(()) };
    let k = key(&row);
    let mut list = part(&v, "recentlyViewed");
    if list.iter().find(|r| key(r) == k).is_some_and(|r| time(&r["viewedAt"]) > time(&row["viewedAt"])) {
        return Ok(());
    }
    list.retain(|r| key(r) != k);
    let who = json!({"contentType":row["contentType"],"xtreamId":row["xtreamId"]});
    list.push(row);
    v["recentlyViewed"] = json!(list);
    let mut done = part(&v, "resolved");
    if !done.iter().any(|r| key(r) == k) {
        done.push(who);
    }
    v["resolved"] = json!(done);
    if v.get("removed").is_some() {
        drop_key(&mut v, "removed", &k);
    }
    write_journal(db, p, &v)
}
fn forget(db: &Db, items: &[Value]) -> R<()> {
    let mut done = HashSet::new();
    for i in items {
        let p = js_text(&i["playlistId"]);
        if !done.insert(p.clone()) {
            continue;
        }
        let Some(mut v) = read_journal(db, &p)? else { continue };
        let mut gone = part(&v, "removed");
        let mut list = part(&v, "recentlyViewed");
        let mine = items.iter().filter(|x| js_text(&x["playlistId"]) == p);
        let mut drop = |e: Value| {
            let k = key(&e);
            list.retain(|r| key(r) != k);
            if !gone.iter().any(|r| key(r) == k) {
                gone.push(e);
            }
        };
        let (rows, live): (Vec<&Value>, Vec<&Value>) = mine.partition(|x| x.get("contentId").is_some());
        for x in live {
            drop(json!({"contentType":"live","xtreamId":x["liveXtreamId"]}));
        }
        for x in rows {
            for r in db.all("SELECT c.type AS contentType,c.xtream_id AS xtreamId FROM content c JOIN categories cat ON c.category_id=cat.id WHERE cat.playlist_id=? AND c.id=?", &[json!(p), x["contentId"].clone()])? {
                drop(Value::Object(r));
            }
        }
        v["recentlyViewed"] = json!(list);
        v["removed"] = json!(gone);
        write_journal(db, &p, &v)?;
    }
    Ok(())
}
fn clear_journal(db: &Db, p: &str) -> R<()> {
    if let Some(mut v) = read_journal(db, p)? {
        v["recentlyViewed"] = json!([]);
        v["removed"] = json!([]);
        v["cleared"] = json!(true);
        write_journal(db, p, &v)?;
    }
    Ok(())
}
/// Connects saved watch times with the present list. None without saved times.
fn replay(db: &Db, p: &str) -> R<Option<Vec<Value>>> {
    db.tx(|| {
        let Some(mut v) = read_journal(db, p)? else { return Ok(None) };
        let list = part(&v, "recentlyViewed");
        let mut found: Vec<(Value, i64)> = vec![];
        for r in &list {
            let hits = db.all("SELECT c.id AS id,cat.xtream_id AS category FROM content c JOIN categories cat ON c.category_id=cat.id WHERE cat.playlist_id=? AND c.xtream_id=? AND c.type=? ORDER BY c.id", &[p.into(), r["xtreamId"].clone(), r["contentType"].clone()])?;
            let live = r["contentType"] == "live";
            let only = if live && hits.len() > 1 { None } else { hits.last() };
            let hit = match r.get("liveCategoryXtreamId") {
                Some(c) => hits.iter().filter(|h| live && h["category"] == *c).last().or(only),
                None => only,
            };
            if let Some(id) = hit.and_then(|h| h["id"].as_i64()) {
                found.push((r.clone(), id));
            }
        }
        db.run("DELETE FROM recently_viewed WHERE playlist_id=?", &[p.into()])?;
        for (r, id) in &found {
            db.run("INSERT INTO recently_viewed(content_id,playlist_id,viewed_at) VALUES(?,?,?)", &[json!(id), p.into(), r["viewedAt"].clone()])?;
        }
        let done: Vec<Value> = found.iter().map(|(r, _)| json!({"contentType":r["contentType"],"xtreamId":r["xtreamId"]})).collect();
        v["resolved"] = json!(done);
        write_journal(db, p, &v)?;
        Ok(Some(done))
    })
}
pub fn restore(db: &Db, p: &str, favorites: &Value, recent: &Value, step: &Step) -> R<Value> {
    restore_favorites(db, p, favorites, &Value::Null, step)?;
    step.check()?;
    if let Some(done) = replay(db, p)? {
        step.progress("restoring-recently-viewed", done.len(), done.len(), done.len());
        return Ok(json!({"success":true,"resolvedHistory":done}));
    }
    let mut found = vec![];
    for r in recent.as_array().into_iter().flatten() {
        let id = db.one("SELECT max(c.id) FROM content c JOIN categories cat ON c.category_id=cat.id WHERE cat.playlist_id=? AND c.xtream_id=? AND c.type=?", &[p.into(), r["xtreamId"].clone(), r["contentType"].clone()])?;
        if !id.is_null() {
            found.push((id, r));
        }
    }
    step.check()?;
    db.tx(|| {
        db.run("DELETE FROM recently_viewed WHERE playlist_id=?", &[p.into()])?;
        for (id, r) in &found {
            db.run("INSERT INTO recently_viewed(content_id,playlist_id,viewed_at) VALUES(?,?,?)", &[id.clone(), p.into(), r["viewedAt"].clone()])?;
        }
        Ok(())
    })?;
    if !found.is_empty() {
        step.progress("restoring-recently-viewed", found.len(), found.len(), found.len());
    }
    let done: Vec<Value> = found.iter().map(|(_, r)| json!({"contentType":r["contentType"],"xtreamId":r["xtreamId"]})).collect();
    Ok(json!({"success":true,"resolvedHistory":done}))
}
const SHOWN: &str = "c.id AS id,c.category_id AS category_id,c.title AS title,c.rating AS rating,c.added AS added,c.poster_url AS poster_url,c.backdrop_url AS backdrop_url,c.tmdb_id AS tmdb_id,c.release_year AS release_year,c.original_title AS original_title,c.xtream_id AS xtream_id,c.type AS type,c.tv_archive AS tv_archive,c.tv_archive_duration AS tv_archive_duration";
pub fn recent(db: &Db, p: Option<&Value>, all: bool) -> R<Value> {
    let limit = if all { "" } else { " LIMIT 100" };
    Ok(json!(match p {
        Some(p) => db.all(&format!("SELECT {SHOWN},v.viewed_at AS viewed_at FROM recently_viewed v JOIN content c ON v.content_id=c.id WHERE v.playlist_id=? ORDER BY {CHRONOLOGY} DESC{limit}"), &[p.clone()])?,
        None => db.all(&format!("SELECT {SHOWN},cat.playlist_id AS playlist_id,p.name AS playlist_name,v.viewed_at AS viewed_at FROM recently_viewed v JOIN content c ON v.content_id=c.id JOIN categories cat ON c.category_id=cat.id JOIN playlists p ON cat.playlist_id=p.id ORDER BY {CHRONOLOGY} DESC{limit}"), &[])?,
    }))
}
/// A live channel can be listed in several categories. They share one place in the history.
const COPIES: &str = "playlist_id=?2 AND content_id IN (SELECT ?1 UNION ALL SELECT y.id FROM content x JOIN categories a ON a.id=x.category_id JOIN content y ON y.xtream_id=x.xtream_id AND y.type='live' JOIN categories b ON b.id=y.category_id WHERE x.id=?1 AND x.type='live' AND a.playlist_id=?2 AND b.playlist_id=a.playlist_id AND y.id<>x.id)";
pub fn add_recent(db: &Db, id: &Value, p: &Value, backdrop: &Value, at: &Value) -> R<Value> {
    let at = at.as_str().and_then(when::parse).map(when::iso);
    if !id.is_number() {
        return defer(db, id, p);
    }
    let own = [id.clone(), p.clone()];
    db.tx(|| {
        let newer = if at.is_some() { format!("({CHRONOLOGY})>julianday(?3)") } else { "0".into() };
        let mut a = own.to_vec();
        a.extend(at.iter().map(|t| json!(t)));
        let rows = db.all(&format!("SELECT id,content_id,{newer} AS newer FROM recently_viewed WHERE {COPIES} ORDER BY {CHRONOLOGY} DESC"), &a)?;
        let mut kept = id.clone();
        match rows.first() {
            None => {
                db.run("INSERT INTO recently_viewed(content_id,playlist_id,viewed_at) VALUES(?1,?2,coalesce(?3,CURRENT_TIMESTAMP))", &[id.clone(), p.clone(), json!(at)])?;
            }
            Some(r) => {
                if rows.len() > 1 {
                    db.run(&format!("DELETE FROM recently_viewed WHERE {COPIES} AND id<>?3"), &[id.clone(), p.clone(), r["id"].clone()])?;
                }
                if truthy(&r["newer"]) {
                    kept = r["content_id"].clone();
                } else {
                    db.run("UPDATE recently_viewed SET content_id=?,viewed_at=coalesce(?,CURRENT_TIMESTAMP) WHERE id=?", &[id.clone(), json!(at), r["id"].clone()])?;
                }
            }
        }
        record(db, &js_text(p), &kept)
    })?;
    super::shelf::add_metadata(db, id, &json!({"backdropUrl":backdrop}))?;
    Ok(json!({"success":true}))
}
fn defer(db: &Db, i: &Value, p: &Value) -> R<Value> {
    let (at, x) = (i["viewedAt"].as_str().and_then(when::parse), int(&i["xtreamId"]).filter(|n| *n > 0));
    let (Some(at), Some(x)) = (at, x) else { return Ok(json!({"success":false})) };
    db.tx(|| {
        if db.one("SELECT type FROM playlists WHERE id=?", &[p.clone()])? != "xtream" {
            return Ok(json!({"success":false}));
        }
        let mut c = json!(int(&i["liveCategoryXtreamId"]));
        if c.is_null() && int(&i["categoryRowId"]).is_some() {
            c = db.one("SELECT xtream_id FROM categories WHERE id=? AND playlist_id=? AND type='live'", &[i["categoryRowId"].clone(), p.clone()])?;
        }
        let mut row = json!({"contentType":"live","xtreamId":x,"viewedAt":when::iso(at)});
        if !c.is_null() {
            row["liveCategoryXtreamId"] = c;
        }
        add_live(db, &js_text(p), row)?;
        Ok(json!({"success":true}))
    })
}
pub fn clear_recent(db: &Db, p: Option<&str>) -> R<Value> {
    db.tx(|| {
        if let Some(p) = p {
            db.run("DELETE FROM recently_viewed WHERE content_id IN (SELECT c.id FROM content c JOIN categories cat ON c.category_id=cat.id WHERE cat.playlist_id=?)", &[p.into()])?;
            clear_journal(db, p)
        } else {
            db.run("DELETE FROM recently_viewed", &[])?;
            for k in db.list("SELECT key FROM app_state WHERE key LIKE ? AND value<>''", &[json!(format!("{RECOVERY}%"))])? {
                clear_journal(db, &js_text(&k)[RECOVERY.len()..])?;
            }
            Ok(())
        }
    })?;
    Ok(json!({"success":true}))
}
fn remove(db: &Db, i: &Value) -> R<()> {
    let p = i["playlistId"].clone();
    if let Some(id) = i.get("contentId") {
        db.run(&format!("DELETE FROM recently_viewed WHERE {COPIES}"), &[id.clone(), p])?;
    } else {
        db.run("DELETE FROM recently_viewed WHERE playlist_id=?1 AND content_id IN (SELECT c.id FROM content c JOIN categories cat ON c.category_id=cat.id WHERE cat.playlist_id=?1 AND c.type='live' AND c.xtream_id=?2)", &[p, i["liveXtreamId"].clone()])?;
    }
    Ok(())
}
pub fn remove_recent(db: &Db, items: &[Value]) -> R<()> {
    db.tx(|| {
        forget(db, items)?;
        items.iter().try_for_each(|i| remove(db, i))
    })
}

const PLACE: &str = "SELECT id,playlist_id AS playlistId,content_xtream_id AS contentXtreamId,content_type AS contentType,series_xtream_id AS seriesXtreamId,season_number AS seasonNumber,episode_number AS episodeNumber,position_seconds AS positionSeconds,duration_seconds AS durationSeconds,updated_at AS updatedAt FROM playback_positions WHERE playlist_id=?";
pub fn positions(db: &Db, more: &str, args: &[Value]) -> R<Vec<Row>> {
    db.all(&format!("{PLACE}{more}"), args)
}
fn place(db: &Db, p: &Value, d: &Value) -> R<()> {
    let mut a = vec![p.clone()];
    a.extend(["contentXtreamId", "contentType", "seriesXtreamId", "seasonNumber", "episodeNumber", "positionSeconds", "durationSeconds"].iter().map(|k| d[*k].clone()));
    db.run("INSERT INTO playback_positions(playlist_id,content_xtream_id,content_type,series_xtream_id,season_number,episode_number,position_seconds,duration_seconds,updated_at) VALUES(?,?,?,?,?,?,?,?,CURRENT_TIMESTAMP) ON CONFLICT(content_xtream_id,playlist_id,content_type) DO UPDATE SET series_xtream_id=excluded.series_xtream_id,season_number=excluded.season_number,episode_number=excluded.episode_number,position_seconds=excluded.position_seconds,duration_seconds=excluded.duration_seconds,updated_at=excluded.updated_at", &a)?;
    Ok(())
}
pub fn save_places(db: &Db, p: &Value, list: &[Value]) -> R<Value> {
    let Some(first) = list.first() else { return Ok(json!({"success":true,"count":0})) };
    let kind = if first["playlistType"].is_null() { json!("stalker") } else { first["playlistType"].clone() };
    db.tx(|| {
        if db.one("SELECT 1 FROM playlists WHERE id=?", &[p.clone()])?.is_null() {
            db.run("INSERT INTO playlists(id,name,type,date_created) VALUES(?,'Imported Playlist',?,CURRENT_TIMESTAMP)", &[p.clone(), kind])?;
        }
        list.iter().try_for_each(|d| place(db, p, d))
    })?;
    Ok(json!({"success":true,"count":list.len()}))
}
pub fn clear_places(db: &Db, p: &Value, list: &[Value]) -> R<()> {
    db.tx(|| {
        list.iter().try_for_each(|d| {
            db.run("DELETE FROM playback_positions WHERE playlist_id=? AND content_xtream_id=? AND content_type=?", &[p.clone(), d["contentXtreamId"].clone(), d["contentType"].clone()]).map(|_| ())
        })
    })
}
pub fn replace_places(db: &Db, p: &Value, list: &[Value]) -> R<Value> {
    db.tx(|| {
        db.run("DELETE FROM playback_positions WHERE playlist_id=?", &[p.clone()])?;
        list.iter().try_for_each(|d| place(db, p, d))
    })?;
    Ok(json!({"success":true}))
}

pub fn details(db: &Db, a: &[Value]) -> R<Value> {
    let r = db.get("SELECT media_type AS mediaType,lookup_key AS lookupKey,language,tmdb_id AS tmdbId,payload,fetched_at AS fetchedAt FROM tmdb_metadata WHERE media_type=? AND lookup_key=? AND language=?", &a[..3])?;
    Ok(r.map_or(Value::Null, Value::Object))
}
pub fn save_details(db: &Db, e: &Value) -> R<Value> {
    db.run(
        "INSERT INTO tmdb_metadata(media_type,lookup_key,language,tmdb_id,payload,fetched_at) VALUES(?,?,?,?,?,?) ON CONFLICT(media_type,lookup_key,language) DO UPDATE SET tmdb_id=excluded.tmdb_id,payload=excluded.payload,fetched_at=excluded.fetched_at",
        &[e["mediaType"].clone(), e["lookupKey"].clone(), e["language"].clone(), e["tmdbId"].clone(), e["payload"].clone(), json!(when::iso_now())],
    )?;
    Ok(json!({"success":true}))
}
pub fn details_size(db: &Db) -> R<Row> {
    Ok(db.get("SELECT count(*) AS entries,coalesce(sum(length(CAST(payload AS BLOB))),0) AS bytes FROM tmdb_metadata", &[])?.unwrap_or_default())
}

fn names(v: &Value) -> Vec<Value> {
    v.as_array().into_iter().flatten().filter(|k| k.as_str().is_some_and(|t| !t.is_empty())).cloned().collect()
}
const PIN: &str = "SELECT match_key AS matchKey,playlist_id AS playlistId,content_id AS contentId,portal_type AS portalType,updated_at AS updatedAt FROM vod_source_pins WHERE";
pub fn pin(db: &Db, keys: &Value) -> R<Value> {
    for k in names(keys).into_iter().take(8) {
        if let Some(r) = db.get(&format!("{PIN} match_key=?"), &[k])? {
            return Ok(Value::Object(r));
        }
    }
    Ok(Value::Null)
}
pub fn pins(db: &Db, p: &Value) -> R<Value> {
    Ok(json!(db.all(&format!("{PIN} playlist_id=?"), &[p.clone()])?))
}
fn save_pin(db: &Db, key: &Value, p: &Value, pin: &Value, at: Value) -> R<i64> {
    db.run(
        "INSERT INTO vod_source_pins(match_key,playlist_id,content_id,portal_type,updated_at) VALUES(?,?,?,?,?) ON CONFLICT(match_key) DO UPDATE SET playlist_id=excluded.playlist_id,content_id=excluded.content_id,portal_type=excluded.portal_type,updated_at=excluded.updated_at",
        &[key.clone(), p.clone(), pin["contentId"].clone(), pin["portalType"].clone(), at],
    )
}
pub fn clear_pins(db: &Db, keys: &[Value]) -> R<Value> {
    if keys.is_empty() {
        return Ok(json!({"success":false}));
    }
    db.run(&format!("DELETE FROM vod_source_pins WHERE match_key IN ({})", marks(keys.len())), keys)?;
    Ok(json!({"success":true}))
}
pub fn unpin(db: &Db, keys: &Value) -> R<Value> {
    let mut k = names(keys);
    k.truncate(8);
    clear_pins(db, &k)
}
pub fn set_pin(db: &Db, v: &Value, retire: &Value, alias: &Value) -> R<Value> {
    let mut write: Vec<Value> = vec![];
    for k in names(&json!([v["matchKey"]])).into_iter().chain(names(alias)) {
        if !write.contains(&k) {
            write.push(k);
        }
    }
    write.truncate(8);
    if write.is_empty() {
        return Ok(json!({"success":false}));
    }
    let gone: Vec<Value> = names(retire).into_iter().filter(|k| !write.contains(k)).take(8).collect();
    let now = json!(when::iso_now());
    db.tx(|| {
        for k in &write {
            save_pin(db, k, &v["playlistId"], v, now.clone())?;
        }
        clear_pins(db, &gone)
    })?;
    Ok(json!({"success":true}))
}
pub fn replace_pins(db: &Db, p: &Value, list: &Value) -> R<Value> {
    if names(&json!([p])).is_empty() {
        return Ok(json!({"success":false}));
    }
    db.tx(|| {
        db.run("DELETE FROM vod_source_pins WHERE playlist_id=?", &[p.clone()])?;
        for v in list.as_array().into_iter().flatten() {
            if names(&json!([v["matchKey"]])).is_empty() || int(&v["contentId"]).is_none() {
                continue;
            }
            let at = if v["updatedAt"].is_null() { json!(when::iso_now()) } else { v["updatedAt"].clone() };
            save_pin(db, &v["matchKey"], p, v, at)?;
        }
        Ok(())
    })?;
    Ok(json!({"success":true}))
}
