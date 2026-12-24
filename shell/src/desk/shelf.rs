//! Categories, lists and search of the library.
use super::{bool_field, int, js_text, parse_int, truthy, Desk, Step};
use crate::{
    db::{marks, num, Db, Row, R},
    text, when,
};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

pub const FIELDS: &str = "c.id AS id,c.category_id AS category_id,c.title AS title,c.rating AS rating,c.added AS added,c.poster_url AS poster_url,c.epg_channel_id AS epg_channel_id,c.tv_archive AS tv_archive,c.tv_archive_duration AS tv_archive_duration,c.direct_source AS direct_source,c.xtream_id AS xtream_id,c.type AS type";
/// Kinds a source leaves out in its settings are not shown.
fn enabled(playlist: &str, kind: &str) -> String {
    format!("EXISTS(SELECT 1 FROM playlists s WHERE s.id={playlist} AND CASE WHEN json_valid(s.payload) THEN CASE WHEN json_type(s.payload,'$.xtreamContentTypes')='array' THEN EXISTS(SELECT 1 FROM json_each(s.payload,'$.xtreamContentTypes') t WHERE t.value={kind}) ELSE 1 END ELSE 1 END)")
}
impl Desk {
    pub fn unlocked(&self) -> &'static str {
        if self.locked() { " AND cat.locked=0" } else { "" }
    }
}
pub fn group(kind: &str) -> &'static str {
    match kind {
        "movie" => "movies",
        "series" => "series",
        _ => "live",
    }
}
pub fn has_categories(db: &Db, p: &str, kind: &str) -> R<Value> {
    Ok(json!(db.one("SELECT EXISTS(SELECT 1 FROM categories WHERE playlist_id=? AND type=?)", &[p.into(), kind.into()])? == 1))
}
pub fn has_content(db: &Db, p: &str, kind: &str) -> R<Value> {
    Ok(json!(db.one("SELECT EXISTS(SELECT 1 FROM content c JOIN categories cat ON c.category_id=cat.id WHERE cat.playlist_id=? AND c.type=?)", &[p.into(), kind.into()])? == 1))
}
pub fn categories(d: &Desk, db: &Db, p: &str, kind: &str, all: bool) -> R<Value> {
    let tail = if all {
        "ORDER BY name COLLATE NOCASE".to_string()
    } else {
        format!("AND cat.hidden=0{} ORDER BY coalesce(cat.provider_order,cat.id),cat.id", d.unlocked())
    };
    let mut rows = db.all(
        &format!("SELECT id,playlist_id,name,type,xtream_id,hidden,locked FROM categories cat WHERE cat.playlist_id=? AND cat.type=? {tail}"),
        &[p.into(), kind.into()],
    )?;
    for r in &mut rows {
        bool_field(r, "hidden");
        bool_field(r, "locked");
    }
    Ok(json!(rows))
}
/// The list of one kind as finished text. Movies and series come newest first.
pub fn content(d: &Desk, db: &Db, p: &str, kind: &str, out: &mut Vec<u8>) -> R<()> {
    let order = if kind == "live" { "c.id" } else { "c.added DESC" };
    db.json(
        &format!("SELECT {FIELDS} FROM content c JOIN categories cat ON c.category_id=cat.id WHERE cat.playlist_id=? AND c.type=? AND {}{} ORDER BY {order}", enabled("cat.playlist_id", "c.type"), d.unlocked()),
        &[p.into(), kind.into()],
        out,
    )?;
    Ok(())
}
pub fn recently_added(d: &Desk, db: &Db, kind: &str, limit: &Value, source: &Value) -> R<Value> {
    let limit = limit.as_f64().map_or(200, |n| (n.trunc() as i64).clamp(1, 200));
    let kinds: &[&str] = match kind {
        "vod" => &["movie"],
        "series" => &["series"],
        _ => &["movie", "series"],
    };
    let last = ((when::now() + 86_400_000) / 1000).to_string();
    let mut rows: Vec<Row> = vec![];
    for k in kinds {
        let mut args = vec![json!(k), json!(last)];
        let own = if truthy(source) {
            args.push(source.clone());
            " AND p.type=?"
        } else {
            ""
        };
        args.push(json!(limit));
        rows.extend(db.all(
            &format!("SELECT {FIELDS},c.added AS added_at,p.id AS playlist_id,p.name AS playlist_name FROM content c JOIN categories cat ON c.category_id=cat.id JOIN playlists p ON cat.playlist_id=p.id WHERE {} AND c.type=? AND cat.hidden=0{} AND c.added<>'' AND c.added<=?{own} ORDER BY c.added DESC LIMIT ?", enabled("cat.playlist_id", "c.type"), d.unlocked()),
            &args,
        )?);
    }
    if kinds.len() > 1 {
        let at = |r: &Row| r["added"].as_str().and_then(|t| t.trim().parse::<f64>().ok()).unwrap_or(0.0);
        rows.sort_by(|a, b| at(b).total_cmp(&at(a)));
        rows.truncate(limit as usize);
    }
    Ok(json!(rows))
}
/// Provider category id, as a number.
fn category_id(v: &Value) -> Option<i64> {
    parse_int(&js_text(v))
}
fn visibility(db: &Db, p: &str) -> R<Vec<Value>> {
    let Value::String(raw) = db.one("SELECT value FROM app_state WHERE key=?", &[json!(format!("xtream-category-visibility:{p}"))])? else {
        return Ok(vec![]);
    };
    let v: Value = serde_json::from_str(&raw)?;
    let good = |r: &Value| {
        matches!(r["categoryType"].as_str(), Some("live" | "movies" | "series")) && r["xtreamId"].is_number() && r["hidden"].is_boolean()
    };
    match v["categories"].as_array() {
        Some(rows) if v["version"] == 1 && rows.iter().all(good) => Ok(rows.clone()),
        _ => Err("Explicit category visibility is unreadable.".into()),
    }
}
pub struct Saved {
    pub kept: usize,
    pub added: usize,
    pub changed: usize,
    pub removed: usize,
}
/// Saves the categories of one kind. A refresh passes `gone`, keeps the rows that stay and collects the others there.
pub fn save_categories(db: &Db, a: &[Value], gone: Option<&mut Vec<i64>>) -> R<Value> {
    let fresh = gone.is_some();
    let (p, kind) = (js_text(&a[0]), js_text(&a[2]));
    let Some(list) = a[1].as_array().filter(|l| !l.is_empty()) else {
        return Ok(json!({"success":true}));
    };
    if !fresh && has_categories(db, &p, &kind)? == true {
        return Ok(json!({"success":true}));
    }
    let ids = |v: &Value| -> HashSet<i64> { v.as_array().into_iter().flatten().filter_map(Value::as_i64).collect() };
    let (hidden, locked) = (ids(&a[3]), ids(&a[4]));
    let mut kept: Option<HashMap<i64, Value>> = a[5].as_array().map(|l| l.iter().filter_map(|x| Some((x[0].as_i64()?, x[1].clone()))).collect());
    db.tx(|| {
        let own: HashMap<i64, bool> = visibility(db, &p)?
            .iter()
            .filter(|r| r["categoryType"] == kind.as_str())
            .filter_map(|r| Some((r["xtreamId"].as_i64()?, r["hidden"] == true)))
            .collect();
        let mut seen = HashSet::new();
        for (order, c) in list.iter().enumerate() {
            let Some(id) = category_id(&c["category_id"]) else { continue };
            let row = kept.as_mut().and_then(|k| k.remove(&id)).unwrap_or(Value::Null);
            // Refresh keeps the place the provider gives a category.
            let order = if kept.is_some() || fresh { json!(order) } else { Value::Null };
            let hide = own.get(&id).copied().unwrap_or(hidden.contains(&id));
            if !seen.insert(id) {
                continue;
            }
            if c["category_name"].is_null() {
                return Err("NOT NULL constraint failed: categories.name".into());
            }
            let name = match &c["category_name"] {
                Value::String(s) => json!(s),
                v => json!(js_text(v)),
            };
            if fresh {
                let hide = own.get(&id).copied().or(hidden.contains(&id).then_some(true));
                let n = db.run(
                    "UPDATE categories SET name=?1,provider_order=?2,hidden=coalesce(?3,hidden) WHERE playlist_id=?4 AND type=?5 AND xtream_id=?6 AND (name IS NOT ?1 OR provider_order IS NOT ?2 OR hidden IS NOT coalesce(?3,hidden))",
                    &[name.clone(), order.clone(), json!(hide), json!(p), json!(kind), json!(id)],
                )?;
                if n > 0 || db.one("SELECT 1 FROM categories WHERE playlist_id=? AND type=? AND xtream_id=?", &[json!(p), json!(kind), json!(id)])? == 1 {
                    continue;
                }
            }
            db.run(
                "INSERT INTO categories(id,playlist_id,name,type,xtream_id,hidden,locked,provider_order) VALUES(?,?,?,?,?,?,?,?) ON CONFLICT(playlist_id,type,xtream_id) DO NOTHING",
                &[row, json!(p), name, json!(kind), json!(id), json!(hide), json!(locked.contains(&id)), order],
            )?;
        }
        if let Some(gone) = gone {
            // They go together with their items in `refresh_content`.
            *gone = db
                .all("SELECT id,xtream_id FROM categories WHERE playlist_id=? AND type=?", &[json!(p), json!(kind)])?
                .iter()
                .filter(|r| !seen.contains(&r["xtream_id"].as_i64().unwrap_or(0)))
                .filter_map(|r| r["id"].as_i64())
                .collect();
        }
        Ok(json!({"success":true}))
    })
}
pub fn set_visibility(db: &Db, ids: &Value, hidden: &Value, explicit: bool) -> R<Value> {
    let ids: Vec<Value> = ids.as_array().cloned().unwrap_or_default();
    if ids.is_empty() {
        return Ok(json!({"success":true}));
    }
    if !explicit {
        for part in ids.chunks(1000) {
            let mut a = vec![json!(truthy(hidden))];
            a.extend_from_slice(part);
            db.run(&format!("UPDATE categories SET hidden=? WHERE id IN ({})", marks(part.len())), &a)?;
        }
        return Ok(json!({"success":true}));
    }
    if !hidden.is_boolean() {
        return Err("Invalid category visibility.".into());
    }
    let mut asked: Vec<Value> = vec![];
    for i in ids {
        if !asked.contains(&i) {
            asked.push(i);
        }
    }
    db.tx(|| {
        let mut groups: Vec<(String, Vec<Value>)> = vec![];
        for part in asked.chunks(1000) {
            let rows = db.all(&format!("SELECT playlist_id,type,xtream_id FROM categories WHERE id IN ({})", marks(part.len())), part)?;
            if rows.len() != part.len() {
                return Err("Selected categories are no longer available.".into());
            }
            let mut a = vec![hidden.clone()];
            a.extend_from_slice(part);
            db.run(&format!("UPDATE categories SET hidden=? WHERE id IN ({})", marks(part.len())), &a)?;
            for r in rows {
                let p = js_text(&r["playlist_id"]);
                let v = json!({"categoryType":r["type"],"xtreamId":r["xtream_id"],"hidden":hidden});
                match groups.iter_mut().find(|g| g.0 == p) {
                    Some(g) => g.1.push(v),
                    None => groups.push((p, vec![v])),
                }
            }
        }
        for (p, changed) in groups {
            let mut all: Vec<Value> = visibility(db, &p)?;
            for v in changed {
                match all.iter_mut().find(|o| o["categoryType"] == v["categoryType"] && o["xtreamId"] == v["xtreamId"]) {
                    Some(o) => *o = v,
                    None => all.push(v),
                }
            }
            super::lists::write_state(db, &format!("xtream-category-visibility:{p}"), &json!({"version":1,"categories":all}).to_string())?;
        }
        Ok(json!({"success":true,"explicitRecorded":true}))
    })
}
pub fn set_locks(db: &Db, p: &str, kind: &str, ids: &Value) -> R<Value> {
    db.tx(|| {
        db.run("UPDATE categories SET locked=0 WHERE playlist_id=? AND type=?", &[p.into(), kind.into()])?;
        for id in ids.as_array().into_iter().flatten().filter_map(int) {
            db.run("UPDATE categories SET locked=1 WHERE playlist_id=? AND type=? AND xtream_id=?", &[p.into(), kind.into(), json!(id)])?;
        }
        Ok(json!({"success":true}))
    })
}
fn first<'a>(v: &'a Value, names: &[&str]) -> &'a Value {
    names.iter().map(|n| &v[*n]).find(|v| truthy(v)).unwrap_or(&Value::Null)
}
fn or_empty(v: &Value) -> String {
    if truthy(v) { js_text(v) } else { String::new() }
}
fn added(v: &Value) -> String {
    let n = match v {
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::String(s) if !s.trim().is_empty() && s.trim().bytes().all(|b| b.is_ascii_digit()) => s.trim().parse().unwrap_or(0.0),
        _ => 0.0,
    };
    let ms = if n >= 1e10 { n } else { n * 1000.0 };
    if ms <= 0.0 || ms > (when::now() + 86_400_000) as f64 {
        return String::new();
    }
    ((ms / 1000.0).floor() as i64).to_string()
}
type Item = [Value; 11];
/// Column values of one item of a provider list: category, id, kind, then the shown data.
fn item(s: &Value, kind: &str, categories: &HashMap<i64, i64>) -> Option<Item> {
    let series = kind == "series";
    let raw = &s["category_id"];
    let cat = *categories.get(&if series && !truthy(raw) { 0 } else { category_id(raw)? })?;
    let id = if series { &s["series_id"] } else { &s["stream_id"] };
    let title = first(s, if series { &["title", "name"] } else { &["name", "title"] });
    let title = if truthy(title) {
        js_text(title)
    } else {
        format!("Unknown {} {}", if series { "Series" } else { "Stream" }, if id.is_null() { String::new() } else { js_text(id) }).trim().to_string()
    };
    let live = kind == "live";
    let text = |v: &Value| {
        let t = if v.is_null() { String::new() } else { js_text(v).trim().to_string() };
        if live && !t.is_empty() { json!(t) } else { Value::Null }
    };
    let count = |v: &Value| if live { json!(if v.is_null() { 0 } else { parse_int(&js_text(v)).unwrap_or(0) }) } else { Value::Null };
    Some([
        json!(cat),
        json!(if truthy(id) { parse_int(&js_text(id)) } else { Some(0) }),
        json!(kind),
        json!(title),
        json!(or_empty(first(s, &["rating", "rating_imdb"]))),
        json!(added(first(s, if series { &["last_modified", "added"] } else { &["added", "last_modified"] }))),
        json!(or_empty(first(s, &["stream_icon", "poster", "cover"]))),
        text(&s["epg_channel_id"]),
        count(&s["tv_archive"]),
        count(&s["tv_archive_duration"]),
        text(&s["direct_source"]),
    ])
}
const INSERT: &str = "INSERT INTO content(category_id,xtream_id,type,title,rating,added,poster_url,epg_channel_id,tv_archive,tv_archive_duration,direct_source) VALUES(?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(category_id,type,xtream_id) DO NOTHING";
const BATCH: usize = 5000;
fn own_categories(db: &Db, p: &str, kind: &str) -> R<HashMap<i64, i64>> {
    Ok(db
        .all("SELECT id,xtream_id FROM categories WHERE playlist_id=? AND type=?", &[p.into(), group(kind).into()])?
        .iter()
        .filter_map(|r| Some((r["xtream_id"].as_i64()?, r["id"].as_i64()?)))
        .collect())
}
/// First import of one kind.
pub fn save_content(db: &Db, p: &str, list: &[Value], kind: &str, step: &Step) -> R<Value> {
    let count = db.one("SELECT count(*) FROM content c JOIN categories cat ON c.category_id=cat.id WHERE cat.playlist_id=? AND cat.type=? AND c.type=?", &[p.into(), group(kind).into(), kind.into()])?;
    if count != 0 {
        return Ok(json!({"success":true,"count":count}));
    }
    let map = own_categories(db, p, kind)?;
    let rows: Vec<Item> = list.iter().filter_map(|s| item(s, kind, &map)).collect();
    super::lists::write_state(db, &format!("xtream-import-status:{p}:{kind}"), "importing")?;
    // Few long transactions and a larger cache write each index page less often.
    db.exec("PRAGMA cache_size=-64000")?;
    let mut done = 0;
    let out = rows.chunks(4 * BATCH).try_for_each(|long| {
        db.tx(|| {
            for part in long.chunks(BATCH) {
                step.check()?;
                for r in part {
                    db.run(INSERT, r)?;
                }
                done += part.len();
                step.progress("saving-content", done, rows.len(), part.len());
            }
            step.check()
        })
    });
    db.exec("PRAGMA cache_size=-8000;PRAGMA shrink_memory;")?;
    out?;
    Ok(json!({"success":true,"count":done}))
}
/// A refresh in one transaction that writes only what is new, changed or gone. Readers see the old list until it ends.
pub fn refresh_content(db: &Db, p: &str, list: &[Value], kind: &str, gone: &[i64], step: &Step) -> R<Saved> {
    let mut map = own_categories(db, p, kind)?;
    map.retain(|_, id| !gone.contains(id));
    let rows: Vec<Item> = list.iter().filter_map(|s| item(s, kind, &map)).collect();
    drop(map);
    // Present items by category and provider number, with a fingerprint of the shown data.
    let mut old: HashMap<(i64, i64), (i64, u64)> = HashMap::new();
    let print = |v: &[Value]| {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for x in v {
            match x {
                Value::Null => 0u8.hash(&mut h),
                Value::String(s) => s.hash(&mut h),
                v => v.as_i64().hash(&mut h),
            }
        }
        h.finish()
    };
    db.each(
        "SELECT c.id,c.category_id,c.xtream_id,c.title,c.rating,c.added,c.poster_url,c.epg_channel_id,c.tv_archive,c.tv_archive_duration,c.direct_source FROM content c JOIN categories cat ON c.category_id=cat.id WHERE cat.playlist_id=? AND cat.type=? AND c.type=?",
        &[p.into(), group(kind).into(), kind.into()],
        |c| {
            let v: Vec<Value> = (3..11).map(|i| c.value(i)).collect();
            old.insert((c.int(1), c.int(2)), (c.int(0), print(&v)));
            Ok(true)
        },
    )?;
    let mut out = Saved { kept: 0, added: 0, changed: 0, removed: 0 };
    db.tx(|| {
        let (mut fresh, mut seen) = (vec![], HashSet::new());
        for (n, r) in rows.iter().enumerate() {
            let key = (r[0].as_i64().unwrap_or(0), r[1].as_i64().unwrap_or(0));
            if !seen.insert(key) {
                continue;
            }
            match old.remove(&key) {
                Some((_, h)) if h == print(&r[3..]) => out.kept += 1,
                Some((id, _)) => {
                    let mut a = r[3..].to_vec();
                    a.push(json!(id));
                    // Posters that were filled in later stay when the provider has none.
                    db.run("UPDATE content SET title=?,rating=?,added=?,poster_url=?,epg_channel_id=?,tv_archive=?,tv_archive_duration=?,direct_source=? WHERE id=?", &a)?;
                    out.changed += 1;
                }
                None => fresh.push(r),
            }
            if n % BATCH == BATCH - 1 {
                step.check()?;
                step.progress("saving-content", n + 1, rows.len(), BATCH);
            }
        }
        // An item that only moved to another category keeps its row and with it the history.
        let mut moved: HashMap<i64, Vec<i64>> = HashMap::new();
        for ((_, x), (id, _)) in &old {
            moved.entry(*x).or_default().push(*id);
        }
        for r in fresh {
            let had = r[1].as_i64().and_then(|x| moved.get_mut(&x)).and_then(Vec::pop);
            if let Some(id) = had {
                let mut a = r[3..].to_vec();
                a.extend([r[0].clone(), json!(id)]);
                db.run("UPDATE content SET title=?,rating=?,added=?,poster_url=?,epg_channel_id=?,tv_archive=?,tv_archive_duration=?,direct_source=?,category_id=? WHERE id=?", &a)?;
                out.changed += 1;
            } else {
                db.run(INSERT, r)?;
                out.added += 1;
            }
        }
        for id in moved.into_values().flatten() {
            db.run("DELETE FROM content WHERE id=?", &[json!(id)])?;
            out.removed += 1;
        }
        for id in gone {
            db.run("DELETE FROM categories WHERE id=?", &[json!(id)])?;
        }
        step.check()
    })?;
    Ok(out)
}
pub fn clear_cache(db: &Db, p: &str, kind: &str) -> R<Value> {
    super::personal::confirm_favorites(db, "favorites.playlist_id=? AND favorites.type=?", &[p.into(), kind.into()])?;
    delete_kind(db, p, &[kind], &Step::silent())?;
    Ok(json!({"success":true}))
}
/// Deletes in portions, so the other lists stay usable meanwhile.
pub fn delete_kind(db: &Db, p: &str, kinds: &[&str], step: &Step) -> R<()> {
    let names: Vec<String> = kinds.iter().map(|k| format!("'{}'", group(k))).collect();
    let own = format!("playlist_id=? AND type IN ({})", names.join(","));
    let total = db.one(&format!("SELECT count(*) FROM content WHERE category_id IN (SELECT id FROM categories WHERE {own})"), &[p.into()])?.as_i64().unwrap_or(0) as usize;
    let mut done = 0;
    loop {
        step.check()?;
        let n = db.tx(|| db.run(&format!("DELETE FROM content WHERE id IN (SELECT c.id FROM content c JOIN categories cat ON c.category_id=cat.id WHERE cat.playlist_id=? AND cat.type IN ({}) LIMIT {BATCH})", names.join(",")), &[p.into()]))? as usize;
        if n == 0 {
            break;
        }
        done += n;
        step.progress("deleting-content", done, total, n);
    }
    let total = db.one(&format!("SELECT count(*) FROM categories WHERE {own}"), &[p.into()])?.as_i64().unwrap_or(0) as usize;
    if total > 0 {
        step.check()?;
        let n = db.tx(|| db.run(&format!("DELETE FROM categories WHERE {own}"), &[p.into()]))? as usize;
        step.progress("deleting-categories", n, total, n);
    }
    Ok(())
}
/// tmdb id and year when they are usable.
pub fn identity(v: &Value) -> (Option<i64>, Option<i64>) {
    let n = |v: &Value| match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
    .filter(|n| n.fract() == 0.0)
    .map(|n| n as i64);
    (n(&v["tmdbId"]).filter(|n| *n > 0), n(&v["releaseYear"]).filter(|n| (1900..=2099).contains(n)))
}
pub fn by_xtream_id(d: &Desk, db: &Db, a: &[Value]) -> R<Value> {
    let mut sql = "c.xtream_id=? AND cat.playlist_id=?".to_string();
    let mut args = vec![a[0].clone(), a[1].clone()];
    if a[5] == true {
        sql += d.unlocked();
    }
    if truthy(&a[2]) {
        sql += " AND c.type=?";
        args.push(a[2].clone());
    }
    let category = if a[4].is_null() {
        None
    } else {
        match int(&a[4]).filter(|n| *n > 0) {
            Some(n) => Some(n),
            None => return Ok(Value::Null),
        }
    };
    let (tmdb, year) = if a[3].is_object() { identity(&a[3]) } else { (None, None) };
    for (col, v) in [("tmdb_id", tmdb), ("release_year", year)] {
        if let Some(v) = v {
            sql += &format!(" AND (c.{col} IS NULL OR c.{col}={v})");
        }
    }
    let find = |extra: &str, more: &[Value], tail: &str| {
        let mut all = args.clone();
        all.extend_from_slice(more);
        db.all(&format!("SELECT {FIELDS},c.tmdb_id AS tmdb_id,c.release_year AS release_year FROM content c JOIN categories cat ON c.category_id=cat.id WHERE {sql}{extra} {tail}"), &all)
    };
    let one = |r: Vec<Row>| r.into_iter().next().map_or(Value::Null, Value::Object);
    let (extra, more) = match category {
        Some(c) => (" AND c.category_id=?", vec![json!(c)]),
        None => ("", vec![]),
    };
    if category.is_some() && a[6] == true {
        let hit = one(find(extra, &more, "LIMIT 1")?);
        if !hit.is_null() {
            return Ok(hit);
        }
        let other = find("", &[], "LIMIT 2")?;
        return Ok(if other.len() == 1 { one(other) } else { Value::Null });
    }
    if tmdb.is_some() || year.is_some() {
        let sure = [("tmdb_id", tmdb), ("release_year", year)].iter().filter_map(|(c, v)| v.map(|v| format!("c.{c}={v}"))).collect::<Vec<_>>().join(" AND ");
        return Ok(one(find(extra, &more, &format!("ORDER BY ({sure}) DESC,c.id LIMIT 1"))?));
    }
    Ok(one(find(extra, &more, "LIMIT 1")?))
}
/// Fills in details that the library does not have yet.
pub fn add_metadata(db: &Db, id: &Value, patch: &Value) -> R<Value> {
    let (tmdb, year) = identity(patch);
    let t = |k: &str| patch[k].as_str().map(str::trim).filter(|t| !t.is_empty()).map(|t| json!(t));
    let cols: Vec<(&str, bool, Value)> = [
        ("backdrop_url", true, t("backdropUrl")),
        ("tmdb_id", false, tmdb.map(|n| json!(n))),
        ("release_year", false, year.map(|n| json!(n))),
        ("original_title", true, t("originalTitle")),
    ]
    .into_iter()
    .filter_map(|(c, s, v)| Some((c, s, v?)))
    .collect();
    if cols.is_empty() {
        return Ok(json!({"success":true}));
    }
    let set: Vec<String> = cols.iter().map(|(c, ..)| format!("{c}=coalesce(nullif({c},''),?)")).collect();
    let none: Vec<String> = cols.iter().map(|(c, s, _)| if *s { format!("({c} IS NULL OR {c}='')") } else { format!("{c} IS NULL") }).collect();
    let mut a: Vec<Value> = cols.into_iter().map(|c| c.2).collect();
    a.push(id.clone());
    db.run(&format!("UPDATE content SET {} WHERE id=? AND ({})", set.join(","), none.join(" OR ")), &a)?;
    super::personal::refresh_favorite(db, id)?;
    Ok(json!({"success":true}))
}

fn any_like(column: &str, patterns: &[String], args: &mut Vec<Value>) -> String {
    args.extend(patterns.iter().map(|p| json!(p)));
    let one = format!("{column} LIKE ? ESCAPE '\\'");
    format!("({})", vec![one; patterns.len()].join(" OR "))
}
/// Conditions of a search without an index.
fn scan(column: &str, term: &str, args: &mut Vec<Value>, patterns: impl Fn(&str, bool) -> Vec<String>, compound: impl Fn(&str) -> Vec<String>) -> Vec<String> {
    let mut index = 0;
    text::plans(term)
        .iter()
        .map(|p| {
            let all: Vec<String> = p
                .groups
                .iter()
                .map(|g| {
                    let prefix = index == 0 && text::short(g);
                    index += 1;
                    any_like(column, &g.iter().flat_map(|t| patterns(t, prefix)).collect::<Vec<_>>(), args)
                })
                .collect();
            let all = all.join(" AND ");
            match &p.compound {
                None => format!("({all})"),
                Some(w) => format!("(({all}) OR {})", any_like(column, &compound(w), args)),
            }
        })
        .collect()
}
fn index_ready(db: &Db) -> R<bool> {
    Ok(db.one("SELECT value FROM app_state WHERE key='migration:content-title-fts-trigram:v1'", &[])? == "done")
}
struct Search<'a> {
    d: &'a Desk,
    db: &'a Db,
    term: &'a str,
    kinds: Vec<Value>,
    visible: bool,
}
impl Search<'_> {
    fn end(&self) -> String {
        format!("{}{}", if self.visible { " AND cat.hidden=0" } else { "" }, self.d.unlocked())
    }
    fn fts(&self, playlist: Option<&str>, query: &str, residual: Vec<Vec<String>>, limit: usize) -> R<Vec<Row>> {
        if query.is_empty() {
            return Ok(vec![]);
        }
        let mut args = vec![json!(query)];
        let (more, join, own) = match playlist {
            Some(p) => {
                args.push(json!(p));
                ("", "", " AND cat.playlist_id=?")
            }
            None => (",cat.playlist_id AS playlist_id,p.name AS playlist_name", " JOIN playlists p ON cat.playlist_id=p.id", ""),
        };
        args.extend(self.kinds.iter().cloned());
        let rest: String = residual.iter().map(|g| format!(" AND {}", any_like("c.title", g, &mut args))).collect();
        args.push(json!(limit));
        self.db.all(
            &format!("SELECT {FIELDS}{more} FROM content_title_fts JOIN content c ON c.id=content_title_fts.rowid JOIN categories cat ON c.category_id=cat.id{join} WHERE content_title_fts MATCH ?{own} AND {} AND c.type IN ({}){rest}{} ORDER BY rank,c.title LIMIT ?", enabled("cat.playlist_id", "c.type"), marks(self.kinds.len()), self.end()),
            &args,
        )
    }
    fn plain(&self, playlist: Option<&str>, limit: usize) -> R<Vec<Row>> {
        let mut args = self.kinds.clone();
        let conditions: String = scan("c.title", self.term, &mut args, text::like, text::compound_like).iter().map(|c| format!(" AND {c}")).collect();
        let (more, join, own, order) = match playlist {
            Some(p) => {
                args.push(json!(p));
                ("", "", " AND cat.playlist_id=?", "")
            }
            None => (",cat.playlist_id AS playlist_id,p.name AS playlist_name", " JOIN playlists p ON cat.playlist_id=p.id", "", " ORDER BY c.title"),
        };
        args.push(json!(limit));
        self.db.all(
            &format!("SELECT {FIELDS}{more} FROM content c JOIN categories cat ON c.category_id=cat.id{join} WHERE c.type IN ({}) AND {}{conditions}{own}{}{order} LIMIT ?", marks(self.kinds.len()), enabled("cat.playlist_id", "c.type"), self.end()),
            &args,
        )
    }
    /// Short first words use the title index.
    fn by_start(&self, limit: usize) -> R<Vec<Row>> {
        let mut args = self.kinds.clone();
        let mut conditions = String::new();
        for (i, g) in text::groups(self.term).iter().enumerate() {
            if i == 0 && text::short(g) {
                let p: Vec<String> = g.iter().flat_map(|t| text::glob_prefix(t)).collect();
                conditions += &format!(" AND ({})", vec!["c.title GLOB ?"; p.len()].join(" OR "));
                args.extend(p.into_iter().map(Value::from));
            } else {
                conditions += &format!(" AND {}", any_like("c.title", &g.iter().flat_map(|t| text::like(t, false)).collect::<Vec<_>>(), &mut args));
            }
        }
        args.push(json!(limit));
        self.db.all(
            &format!("SELECT {FIELDS},cat.playlist_id AS playlist_id,p.name AS playlist_name FROM content c INDEXED BY idx_content_title JOIN categories cat ON c.category_id=cat.id JOIN playlists p ON cat.playlist_id=p.id WHERE c.type IN ({}) AND {}{conditions}{} ORDER BY c.title LIMIT ?", marks(self.kinds.len()), enabled("cat.playlist_id", "c.type"), self.end()),
            &args,
        )
    }
}
fn kinds(v: &Value) -> Vec<Value> {
    v.as_array().into_iter().flatten().filter(|k| k.is_string()).cloned().collect()
}
pub fn search(d: &Desk, db: &Db, p: &str, term: &Value, types: &Value, visible: bool) -> R<Value> {
    let term = term.as_str().unwrap_or("");
    let s = Search { d, db, term, kinds: kinds(types), visible };
    let wanted = text::matched(term);
    if s.kinds.is_empty() || wanted.is_empty() {
        return Ok(json!([]));
    }
    let query = text::title_query(term);
    let rows = if !text::starts_short(term) && !query.is_empty() && index_ready(db)? {
        let rest = text::groups(term).iter().filter(|g| text::short(g)).map(|g| g.iter().flat_map(|t| text::like(t, false)).collect()).collect();
        s.fts(Some(p), &query, rest, 200).or_else(|_| s.plain(Some(p), 200))?
    } else {
        s.plain(Some(p), 200)?
    };
    let found: Vec<Row> = rows.into_iter().filter(|r| text::score(r["title"].as_str().unwrap_or(""), &wanted).is_some()).take(50).collect();
    Ok(json!(found))
}
/// Largest number of candidates a search over all sources looks at.
const MOST: usize = 5000;
pub fn search_all(d: &Desk, db: &Db, a: &[Value]) -> R<Value> {
    let term = a[0].as_str().unwrap_or("");
    let s = Search { d, db, term, kinds: kinds(&a[1]), visible: a[2] == true };
    let wanted = text::matched(term);
    if s.kinds.is_empty() || wanted.is_empty() {
        return Ok(json!([]));
    }
    let from = |k: &str| a[3].as_array().is_none_or(|l| l.is_empty() || l.iter().any(|s| s == k));
    let page = |k: &str| a[4][k].as_f64().map(f64::trunc);
    let limit = page("limit").map_or(LIMIT, |n| (n.max(1.0) as usize).min(500));
    let offset = page("offset").map_or(0, |n| n.max(0.0) as usize);
    let mut found: Vec<(i64, Row)> = vec![];
    if from("xtream") {
        let query = text::title_query(term);
        let rows = if text::starts_short(term) {
            let mut rows = s.by_start(MOST)?;
            let whole = text::compound_query(term);
            if !whole.is_empty() {
                let rest = text::plans(term).into_iter().filter(|p| p.compound.is_none()).flat_map(|p| p.groups).map(|g| g.iter().flat_map(|t| text::like(t, false)).collect()).collect();
                match s.fts(None, &whole, rest, MOST) {
                    Ok(more) => {
                        let mut seen = HashSet::new();
                        rows.extend(more);
                        rows.retain(|r| seen.insert(r["id"].as_i64()));
                    }
                    Err(_) => rows = s.plain(None, MOST)?,
                }
            }
            rows
        } else if !query.is_empty() {
            s.fts(None, &query, vec![], MOST).or_else(|_| s.plain(None, MOST))?
        } else {
            s.plain(None, MOST)?
        };
        for mut r in rows {
            if let Some(n) = text::score(r["title"].as_str().unwrap_or(""), &wanted) {
                r.insert("source_type".into(), "xtream".into());
                r.insert("content_type".into(), r["type"].clone());
                found.push((n, r));
            }
        }
    }
    if s.kinds.iter().any(|k| k == "live") && from("m3u") {
        channels(db, term, &wanted, s.visible, &mut found)?;
    }
    let t = |r: &Row, k: &str| js_text(&r[k]);
    found.sort_by(|(m, a), (n, b)| {
        m.cmp(n)
            .then_with(|| when::compare(&t(a, "playlist_name"), &t(b, "playlist_name")))
            .then_with(|| when::compare(&t(a, "playlist_id"), &t(b, "playlist_id")))
            .then_with(|| when::compare(&t(a, "title"), &t(b, "title")))
            .then_with(|| when::compare(&t(a, "id"), &t(b, "id")))
    });
    Ok(json!(found.into_iter().skip(offset).take(limit).map(|f| f.1).collect::<Vec<_>>()))
}
const LIMIT: usize = 50;
fn trim(v: &Value) -> String {
    v.as_str().map(|s| s.trim().to_string()).unwrap_or_default()
}
/// Channels of M3U sources. Their documents are searched as text before one is opened.
fn channels(db: &Db, term: &str, wanted: &str, visible: bool, found: &mut Vec<(i64, Row)>) -> R<()> {
    let mut args = vec![];
    let conditions: String = scan("coalesce(p.payload,m.payload)", term, &mut args, |t, _| text::like(t, false), text::compound_like).iter().map(|c| format!(" AND {c}")).collect();
    let ids = db.all(
        &format!("SELECT p.id AS id,p.name AS name FROM playlists p LEFT JOIN playlist_payloads m ON m.playlist_id=p.id WHERE p.type IN ('m3u-file','m3u-text','m3u-url') AND coalesce(p.payload,m.payload) IS NOT NULL{conditions} ORDER BY p.name,p.id"),
        &args,
    )?;
    let mut left = MOST;
    for row in ids {
        let raw = db.one("SELECT coalesce(p.payload,m.payload) FROM playlists p LEFT JOIN playlist_payloads m ON m.playlist_id=p.id WHERE p.id=?", &[row["id"].clone()])?;
        let Ok(doc) = serde_json::from_str::<Value>(raw.as_str().unwrap_or("")) else { continue };
        let hidden: HashSet<String> = doc["hiddenGroupTitles"].as_array().into_iter().flatten().map(trim).filter(|t| !t.is_empty()).collect();
        let Some(items) = doc["playlist"]["items"].as_array().or(doc["items"].as_array()) else { continue };
        for c in items {
            let (url, name) = (trim(&c["url"]), trim(&c["name"]));
            let title = trim(&c["group"]["title"]);
            if url.is_empty() || name.is_empty() || visible && hidden.contains(&title) {
                continue;
            }
            let tvg = |k: &str| trim(&c["tvg"][k]);
            let Some(score) = [&name, &tvg("name"), &title].iter().filter_map(|t| text::score(t, wanted)).min() else { continue };
            let id = Some(trim(&c["id"])).filter(|t| !t.is_empty()).unwrap_or(url.clone());
            let (logo, radio) = (tvg("logo"), trim(&c["radio"]));
            let mut channel = json!({
                "id":id,"url":url,"name":name,"group":{"title":title},
                "tvg":{"id":tvg("id"),"name":tvg("name"),"url":tvg("url"),"logo":logo,"rec":tvg("rec")},
                "http":{"referrer":trim(&c["http"]["referrer"]),"user-agent":trim(&c["http"]["user-agent"]),"origin":trim(&c["http"]["origin"])},"radio":radio,
            });
            for k in ["epgParams", "timeshift", "catchup"] {
                if let Some(v) = c.get(k) {
                    channel[k] = v.clone();
                }
            }
            let r = json!({
                "source_type":"m3u","content_type":"live","playlist_id":row["id"],"playlist_name":row["name"],"channel_id":id,"stream_url":url,
                "group_title":title,"radio":radio,"poster_url":if logo.is_empty() { Value::Null } else { json!(logo) },"channel":channel,
                "id":format!("{}::{id}", js_text(&row["id"])),"category_id":"m3u","title":name,"rating":null,"added":null,"xtream_id":-1,"type":"live",
            });
            if let Value::Object(r) = r {
                found.push((score, r));
            }
            left -= 1;
            if left == 0 {
                return Ok(());
            }
        }
    }
    Ok(())
}
fn tokens(base: &str) -> String {
    base.split(' ').filter(|t| text::size(t) >= 3).map(|t| format!("\"{t}\"")).collect::<Vec<_>>().join(" AND ")
}
pub fn match_titles(d: &Desk, db: &Db, titles: &Value) -> R<Value> {
    let mut asked: Vec<&str> = vec![];
    for t in titles.as_array().into_iter().flatten().filter_map(Value::as_str) {
        if !t.trim().is_empty() && !asked.contains(&t) {
            asked.push(t);
        }
    }
    let mut out = vec![];
    for t in asked.into_iter().take(200) {
        let wanted = text::keys(t).exact;
        let query = tokens(&wanted);
        if query.is_empty() {
            continue;
        }
        let sql = format!("SELECT c.title AS title,c.xtream_id AS xtream_id,c.type AS type,cat.xtream_id AS category,cat.playlist_id AS playlist_id,p.name AS playlist_name FROM content_title_fts JOIN content c ON c.id=content_title_fts.rowid JOIN categories cat ON c.category_id=cat.id JOIN playlists p ON cat.playlist_id=p.id WHERE content_title_fts MATCH ? AND c.type IN ('movie','series') AND cat.hidden=0{} ORDER BY rank,c.title LIMIT 24", d.unlocked());
        let Ok(rows) = db.all(&sql, &[json!(query)]) else { continue };
        for r in rows {
            let k = text::keys(&js_text(&r["title"]));
            let exact = k.exact == wanted;
            if exact || k.base != k.exact && k.base == wanted {
                out.push(json!({"queryTitle":t,"playlistId":r["playlist_id"],"playlistName":r["playlist_name"],"categoryId":r["category"],"xtreamId":r["xtream_id"],"type":r["type"],"trailingYear":if exact { None } else { k.year }}));
            }
        }
    }
    Ok(json!(out))
}
/// The same movie in other sources.
pub fn title_sources(d: &Desk, db: &Db, q: &Value) -> R<Value> {
    let raw = q["title"].as_str().unwrap_or("");
    let wanted = text::keys(raw);
    if wanted.base.is_empty() {
        return Ok(json!([]));
    }
    let year = q["year"].as_i64().or(wanted.year).or_else(|| text::bracket_year(raw));
    let (mut own, mut more) = (String::new(), vec![]);
    let (skip, keep) = (q["excludePlaylistId"].as_str().filter(|s| !s.is_empty()), &q["keepContentId"]);
    if let Some(p) = skip {
        more.push(json!(p));
        own = " AND cat.playlist_id<>?".into();
        if keep.is_number() {
            more.push(keep.clone());
            own = " AND (cat.playlist_id<>? OR c.xtream_id=?)".into();
        }
    }
    let query = tokens(&wanted.base);
    let columns = "SELECT c.title AS title,c.xtream_id AS xtream_id,c.poster_url AS poster_url,cat.xtream_id AS category,cat.playlist_id AS playlist_id,p.name AS playlist_name,";
    let joins = "JOIN categories cat ON c.category_id=cat.id JOIN playlists p ON cat.playlist_id=p.id WHERE";
    let kind = format!("c.type='movie' AND cat.hidden=0 AND p.type='xtream'{}", d.unlocked());
    let rows = if query.is_empty() {
        let mut args = vec![];
        let mut by_base: Vec<(String, &str)> = vec![];
        for r in raw.split_whitespace() {
            let b = text::keys(r).base;
            if !b.is_empty() && !by_base.iter().any(|x| x.0 == b) {
                by_base.push((b, r));
            }
        }
        let mut conditions = String::new();
        for t in wanted.base.split(' ').filter(|t| !t.is_empty()) {
            let r = by_base.iter().find(|x| x.0 == t).map_or(t, |x| x.1);
            let plain = r.bytes().all(|b| (0x20..=0x7e).contains(&b)) && t.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
            if plain {
                args.push(json!(format!("*[^a-z0-9]{}[^a-z0-9]*", text::any_case(t, true).unwrap_or(t.into()))));
                conditions += " AND ' '||lower(c.title)||' ' GLOB ?";
            } else {
                let any = text::any_case(r, false);
                conditions += if any.is_some() { " AND (c.title GLOB ? OR instr(lower(c.title),?)>0 OR instr(c.title,?)>0)" } else { " AND (instr(lower(c.title),?)>0 OR instr(c.title,?)>0)" };
                args.extend(any.map(|p| json!(format!("*{p}*"))));
                args.extend([json!(t), json!(r)]);
            }
        }
        args.extend(more);
        db.all(&format!("{columns}cat.name AS names FROM content c {joins} {kind}{conditions}{own} ORDER BY length(c.title),c.title"), &args)
    } else {
        let mut args = vec![json!(query)];
        args.extend(more);
        db.all(&format!("{columns}group_concat(cat.name,char(31)) AS names FROM content_title_fts JOIN content c ON c.id=content_title_fts.rowid {joins} content_title_fts MATCH ? AND {kind}{own} GROUP BY cat.playlist_id,c.xtream_id ORDER BY rank,c.title LIMIT 60"), &args)
    };
    let Ok(rows) = rows else { return Ok(json!([])) };
    let key = |r: &Row| (js_text(&r["playlist_id"]), r["xtream_id"].as_i64());
    let mut names: HashMap<_, Vec<String>> = HashMap::new();
    for r in &rows {
        let all = names.entry(key(r)).or_default();
        for n in js_text(&r["names"]).split('\u{1f}').map(str::trim) {
            if !n.is_empty() && !all.iter().any(|x| x == n) {
                all.push(n.into());
            }
        }
    }
    let (mut out, mut seen) = (vec![], HashSet::new());
    for r in &rows {
        if skip.is_some_and(|p| r["playlist_id"] == p) && num(r["xtream_id"].as_f64().unwrap_or(0.0)) != *keep {
            continue;
        }
        let title = js_text(&r["title"]);
        let (k, bracket) = (text::keys(&title), text::bracket_year(&title));
        let own = k.year.or(bracket);
        let exact = !k.exact.is_empty() && k.exact == wanted.exact && text::years_agree(bracket, year);
        if !(exact || k.base == wanted.base && text::years_agree(own, year)) || !seen.insert(key(r)) {
            continue;
        }
        out.push(json!({"playlistId":r["playlist_id"],"playlistName":r["playlist_name"],"categoryId":r["category"],"xtreamId":r["xtream_id"],"title":r["title"],"posterUrl":r["poster_url"],"matchConfidence":if exact { "exact" } else { "fuzzy" },"year":own,"categoryNames":names.get(&key(r))}));
    }
    Ok(json!(out))
}
