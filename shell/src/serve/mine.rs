//! Personal lists of the server: favorites, recently viewed and progress. Every change is an operation with its own
//! number. One that arrives twice has the same answer both times.
use super::{
    http::{Req, Res},
    store::{body, fresh, no, Fault, Store, Q},
};
use crate::{
    db::Db,
    desk::{int, js_text, truthy},
    when,
};
use serde_json::{json, Map, Value};
macro_rules! tables {
    ($n:literal) => {
        concat!(
            "CREATE TABLE IF NOT EXISTS ", $n, "_local_records (address_key TEXT PRIMARY KEY NOT NULL, instance_id TEXT NOT NULL, pending_count INTEGER NOT NULL, address TEXT NOT NULL, source_id TEXT NOT NULL, value TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS ", $n, "_local_pending ON ", $n, "_local_records (instance_id) WHERE pending_count > 0;
CREATE TABLE IF NOT EXISTS ", $n, "_server_states (address_key TEXT PRIMARY KEY NOT NULL, address TEXT NOT NULL, instance_id TEXT NOT NULL, source_id TEXT NOT NULL, source_incarnation TEXT NOT NULL, value TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS ", $n, "_server_source ON ", $n, "_server_states (instance_id, source_id, source_incarnation, address_key);
CREATE TABLE IF NOT EXISTS ", $n, "_server_receipts (receipt_key TEXT PRIMARY KEY NOT NULL, command TEXT NOT NULL, result TEXT NOT NULL);
"
        )
    };
}
pub const TABLES: &str = concat!(
    tables!("activity"),
    tables!("favorite"),
    "CREATE TABLE IF NOT EXISTS history_local_records (scope_key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS history_server_states (scope_key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS history_server_receipts (receipt_key TEXT PRIMARY KEY NOT NULL, scope_key TEXT NOT NULL, command TEXT NOT NULL, applied INTEGER NOT NULL, revision INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS history_server_clocks (instance_id TEXT PRIMARY KEY NOT NULL, viewed_at INTEGER NOT NULL);"
);
/// None when something does not have the form it must have.
type P<T> = Option<T>;
const LAST: i64 = 9_007_199_254_740_991;
/// A name without control characters or space around it.
fn token(v: &Value) -> P<Value> {
    let t = v.as_str()?;
    let trimmed = t.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    (!t.is_empty() && t.encode_utf16().count() <= 1024 && trimmed == t && !t.chars().any(|c| c < ' ')).then(|| v.clone())
}
fn count(v: &Value) -> P<i64> {
    int(v).filter(|n| (0..=LAST).contains(n))
}
fn one_of(v: &Value, l: &[&str]) -> P<Value> {
    l.iter().any(|x| v == x).then(|| v.clone())
}
pub fn profile_id(t: &str) -> bool {
    t.len() == 36 && t.bytes().enumerate().all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { matches!(b, b'0'..=b'9' | b'a'..=b'f') })
}
pub fn scope(v: &Value) -> P<Value> {
    let t = v.as_str()?;
    (t == "shared" || t.strip_prefix("profile:").is_some_and(profile_id)).then(|| v.clone())
}
/// Which film or episode an address of the progress means.
fn film(c: &Value) -> P<(Value, Vec<Value>)> {
    let p = one_of(&c["provider"], &["xtream", "stalker"])?;
    let id = token(&c["id"])?;
    if c["kind"] == "vod" {
        return Some((json!({"provider":p,"kind":"vod","id":id}), vec![p, json!("vod"), id]));
    }
    one_of(&c["kind"], &["episode"])?;
    let s = token(&c["seriesId"])?;
    let mut o = json!({"provider":p,"kind":"episode","id":id,"seriesId":s});
    let mut f = vec![p.clone(), json!("episode"), s, id];
    if p == "stalker" {
        let more = [("mode", one_of(&c["mode"], &["regular", "embedded", "lazy"])?), ("seasonKey", token(&c["seasonKey"])?), ("episodeNumber", json!(count(&c["episodeNumber"])?))];
        for (k, v) in more {
            f.push(v.clone());
            o[k] = v;
        }
    }
    Some((o, f))
}
/// What a favorite or an entry of recently viewed means.
fn reference(r: &Value) -> P<Value> {
    if r["provider"] == "m3u" {
        let h = r["urlHash"].as_str()?;
        let good = r["version"] == 1 && h.len() == 64 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        return good.then(|| json!({"provider":"m3u","version":1,"urlHash":h}));
    }
    let p = one_of(&r["provider"], &["xtream", "stalker"])?;
    let id = token(&r["id"])?;
    let t = id.as_str()?;
    if t.contains(|c: char| "/?#@".contains(c) || c.is_whitespace() || c == '\u{feff}') {
        return None;
    }
    if p == "xtream" {
        let n: i64 = t.parse().ok()?;
        if t.starts_with(['0', '+', '-']) || n > LAST {
            return None;
        }
        return Some(json!({"provider":p,"kind":one_of(&r["kind"], &["live", "movie", "series"])?,"id":id}));
    }
    let kind = one_of(&r["kind"], &["live", "movie", "series", "radio"])?;
    let mode = r.get("mode");
    if (kind == "series") != mode.is_some() {
        return None;
    }
    let mut o = json!({"provider":p,"kind":kind,"id":id});
    if let Some(m) = mode {
        o["mode"] = one_of(m, &["regular", "embedded", "lazy"])?;
    }
    Some(o)
}
/// An address and its key. `activity` tells progress from favorites.
fn address(a: &Value, activity: bool) -> P<(Value, String)> {
    let s = scope(&a["scope"])?;
    let [i, d, c] = [token(&a["instanceId"])?, token(&a["sourceId"])?, token(&a["sourceIncarnation"])?];
    let (content, key) = if activity {
        let (o, f) = film(&a["content"])?;
        let mut k = vec![json!("activity-v1"), i.clone(), d.clone(), c.clone(), s.clone()];
        k.extend(f);
        (o, json!(k))
    } else {
        let r = reference(&a["content"])?;
        (r.clone(), json!([i, s, d, c, r]))
    };
    Some((json!({"instanceId":i,"scope":s,"sourceId":d,"sourceIncarnation":c,"content":content}), key.to_string()))
}
fn snapshot(v: &Value) -> P<Value> {
    if !v.is_object() && !v.is_array() {
        return None;
    }
    let mut o = Map::new();
    for k in ["title", "categoryId", "tmdbId", "releaseYear"] {
        if v[k].is_null() {
            continue;
        }
        let t = v[k].as_str()?;
        if t.encode_utf16().count() > if k == "title" { 512 } else { 128 } || t.chars().any(|c| c < ' ') {
            return None;
        }
        if matches!(k, "tmdbId" | "releaseYear") && (t.is_empty() || !t.bytes().all(|b| b.is_ascii_digit()) || t.parse::<i64>().map_or(true, |n| n > LAST)) {
            return None;
        }
        o.insert(k.into(), json!(t));
    }
    if let Some(b) = v.get("identityConflict") {
        o.insert("identityConflict".into(), json!(b.as_bool()?));
    }
    if let Some(b) = v.get("stalkerSeriesCatalog") {
        o.insert("stalkerSeriesCatalog".into(), one_of(b, &["series"])?);
    }
    if let Some(b) = v.get("episodes") {
        let l = b.as_array().filter(|l| l.len() <= 2000)?;
        o.insert("episodes".into(), json!(l.iter().map(count).collect::<P<Vec<_>>>()?));
    }
    Some(Value::Object(o))
}
fn favorite(v: &Value) -> P<Value> {
    let mut o = json!({"operationId":token(&v["operationId"])?,"deviceId":token(&v["deviceId"])?,"expectedRevision":count(&v["expectedRevision"])?,"member":v["member"].as_bool()?});
    if let Some(s) = v.get("snapshot") {
        o["snapshot"] = snapshot(s)?;
    }
    Some(o)
}
fn viewed(v: &Value) -> P<Value> {
    let kind = one_of(&v["kind"], &["touch", "remove", "clear"])?;
    let mut o = json!({"operationId":token(&v["operationId"])?,"deviceId":token(&v["deviceId"])?,"kind":kind,"baseRevision":count(&v["baseRevision"])?,"viewedAt":count(&v["viewedAt"]).filter(|n| *n <= 8_640_000_000_000_000)?});
    if let Some(a) = v.get("after") {
        o["after"] = token(a)?;
    }
    if kind == "clear" {
        return (v.get("reference").is_none() && v.get("snapshot").is_none()).then_some(o);
    }
    o["reference"] = reference(&v["reference"])?;
    if truthy(&v["snapshot"]) {
        let mut s = snapshot(&v["snapshot"])?;
        // An address is no title. It could hold a password.
        if s["title"].as_str().is_some_and(|t| t.contains("://")) {
            s.as_object_mut()?.shift_remove("title");
        }
        o["snapshot"] = s;
    }
    Some(o)
}
fn resume(v: &Value) -> P<Value> {
    let mut o = json!({"positionSeconds":count(&v["positionSeconds"])?});
    if let Some(d) = v.get("durationSeconds") {
        o["durationSeconds"] = json!(count(d).filter(|n| *n > 0)?);
    }
    Some(o)
}
fn place(v: &Value) -> P<Value> {
    let mut o = json!({"contentXtreamId":count(&v["contentXtreamId"])?});
    for k in ["seriesXtreamId", "seasonNumber", "episodeNumber"] {
        if let Some(n) = v.get(k) {
            o[k] = json!(count(n)?);
        }
    }
    if let Some(t) = v.get("title") {
        o["title"] = json!(t.as_str().filter(|t| t.encode_utf16().count() <= 512)?);
    }
    if let Some(t) = v.get("playedAt") {
        o["playedAt"] = json!(when::iso(t.as_str().filter(|t| t.len() <= 27).and_then(when::parse)?));
    }
    Some(o)
}
fn progress(v: &Value) -> P<Value> {
    let kind = one_of(&v["kind"], &["checkpoint", "import", "begin", "reset", "mark-watched"])?;
    let mut o = json!({"operationId":token(&v["operationId"])?,"deviceId":token(&v["deviceId"])?});
    if truthy(&v["positionMetadata"]) {
        o["positionMetadata"] = place(&v["positionMetadata"])?;
    }
    o["kind"] = kind.clone();
    if kind == "checkpoint" {
        o["generation"] = json!(count(&v["generation"])?);
        o["sessionId"] = token(&v["sessionId"])?;
        o["sequence"] = json!(count(&v["sequence"])?);
        o["resume"] = resume(&v["resume"])?;
        return Some(o);
    }
    o["expectedRevision"] = json!(count(&v["expectedRevision"]).filter(|n| *n < LAST)?);
    if kind == "begin" {
        o["sessionId"] = token(&v["sessionId"])?;
    }
    if kind == "import" {
        o["watched"] = json!(v["watched"].as_bool()?);
        o["resume"] = if v.get("resume")?.is_null() { Value::Null } else { resume(&v["resume"])? };
    }
    Some(o)
}
fn add_favorite(state: Value, op: &Value) -> P<Value> {
    if op["expectedRevision"] != state["revision"] {
        return Some(json!({"status":"conflict","state":state}));
    }
    let mut s = json!({"revision":count(&json!(count(&state["revision"])? + 1))?,"member":op["member"]});
    if let Some(x) = op.get("snapshot").or(state.get("snapshot")) {
        s["snapshot"] = x.clone();
    }
    Some(json!({"status":"applied","state":s}))
}
fn add_progress(state: Value, op: &Value) -> P<Value> {
    let clash = |why: &str| Some(json!({"status":"conflict","reason":why,"state":state}));
    let next = |k: &str| count(&json!(count(&state[k])? + 1)).map(|n| json!(n));
    let mut s = state.clone();
    if let Some(m) = op.get("positionMetadata") {
        s["positionMetadata"] = m.clone();
    }
    if op["kind"] == "checkpoint" {
        let own = &state["owner"];
        if op["generation"] != state["generation"] || op["sessionId"] != own["sessionId"] || op["deviceId"] != own["deviceId"] {
            return clash("session");
        }
        if op["sequence"].as_i64() <= own["sequence"].as_i64() {
            return clash("sequence");
        }
        let r = &op["resume"];
        // Ninety percent is seen.
        let seen = r["durationSeconds"].as_f64().is_some_and(|d| (r["positionSeconds"].as_f64().unwrap_or(0.) / d * 100. + 0.5).floor() >= 90.);
        s["revision"] = next("revision")?;
        s["owner"]["sequence"] = op["sequence"].clone();
        s["resume"] = r.clone();
        if state["watched"] != true {
            s["watched"] = json!(seen);
            s["watchedOrigin"] = if seen { json!("automatic") } else { Value::Null };
        }
        return Some(json!({"status":"applied","state":s}));
    }
    if op["expectedRevision"] != state["revision"] {
        return clash("revision");
    }
    s["revision"] = next("revision")?;
    s["generation"] = next("generation")?;
    s["owner"] = Value::Null;
    let mut set = |r: Option<Value>, w: bool, o: Value| {
        if let Some(r) = r {
            s["resume"] = r;
        }
        s["watched"] = json!(w);
        s["watchedOrigin"] = o;
    };
    match op["kind"].as_str()? {
        "begin" => s["owner"] = json!({"deviceId":op["deviceId"],"sessionId":op["sessionId"],"sequence":0}),
        "mark-watched" => set(None, true, json!("manual")),
        "reset" => set(Some(Value::Null), false, Value::Null),
        _ => {
            let w = op["watched"] == true;
            set(Some(op["resume"].clone()), w, if w { json!("legacy-unknown") } else { Value::Null });
        }
    }
    Some(json!({"status":"applied","state":s}))
}
/// The form in which an operation is compared with one of the same number.
fn canonical(op: &Value, played: bool) -> Value {
    let m = &op["positionMetadata"];
    let mut l = vec![op["kind"].clone(), op["operationId"].clone(), op["deviceId"].clone(), m["contentXtreamId"].clone(), m["title"].clone(), m["seriesXtreamId"].clone(), m["seasonNumber"].clone(), m["episodeNumber"].clone()];
    if played && !m["playedAt"].is_null() {
        l.push(m["playedAt"].clone());
    }
    let r = &op["resume"];
    match op["kind"].as_str().unwrap_or("") {
        "import" => l.extend([op["expectedRevision"].clone(), r["positionSeconds"].clone(), r["durationSeconds"].clone(), op["watched"].clone()]),
        "checkpoint" => l.extend([op["generation"].clone(), op["sessionId"].clone(), op["sequence"].clone(), r["positionSeconds"].clone(), r["durationSeconds"].clone()]),
        k => {
            l.push(op["expectedRevision"].clone());
            if k == "begin" {
                l.push(op["sessionId"].clone());
            }
        }
    }
    json!(l)
}
fn empty(activity: bool) -> Value {
    if activity { json!({"revision":0,"generation":0,"owner":null,"resume":null,"watched":false,"watchedOrigin":null}) } else { json!({"revision":0,"member":false}) }
}
fn saved(v: Value) -> P<Value> {
    v.as_str().and_then(|t| serde_json::from_str(t).ok())
}
const REUSED: &str = "operation_reused";
impl Store {
    fn authorize(&self, db: &Db, a: &Value, activity: bool) -> Q<()> {
        self.requires_scope(db, &a["scope"])?;
        if a["instanceId"] != self.id.as_str() {
            return no(409, "instance_changed", "Server identity changed.");
        }
        let c = self.context(db, a["sourceId"].as_str().unwrap_or(""), activity)?;
        if c["sourceIncarnation"] != a["sourceIncarnation"] || c["provider"] != a["content"]["provider"] {
            return no(409, "source_changed", "Source identity changed.");
        }
        Ok(())
    }
    pub fn state_of(&self, db: &Db, a: &Value, activity: bool) -> Q<Value> {
        let (a, key) = address(a, activity).ok_or_else(|| invalid(activity))?;
        self.authorize(db, &a, activity)?;
        self.kept(db, &key, activity)
    }
    fn kept(&self, db: &Db, key: &str, activity: bool) -> Q<Value> {
        let t = if activity { "activity" } else { "favorite" };
        Ok(saved(db.one(&format!("SELECT value FROM {t}_server_states WHERE address_key=?"), &[key.into()])?).unwrap_or_else(|| empty(activity)))
    }
    pub fn operate(&self, db: &Db, a: &Value, op: &Value, activity: bool) -> Q<Value> {
        let t = if activity { "activity" } else { "favorite" };
        let (a, key) = address(a, activity).ok_or_else(|| invalid(activity))?;
        let op = if activity { progress(op) } else { favorite(op) }.ok_or_else(|| invalid(activity))?;
        let mut out = Ok(Value::Null);
        let work = || {
            self.authorize(db, &a, activity)?;
            let receipt = json!([a["instanceId"], a["scope"], op["deviceId"], op["operationId"]]).to_string();
            let form = |played| json!([key, if activity { canonical(&op, played) } else { op.clone() }]).to_string();
            let command = form(true);
            if let Some(r) = db.get(&format!("SELECT command,result FROM {t}_server_receipts WHERE receipt_key=?"), &[json!(receipt)])? {
                // Receipts from before the time of playing was part of them.
                if r["command"] != command && !(activity && r["command"] == form(false)) {
                    return no(409, REUSED, if activity { "Activity operation ID was already used." } else { "Favorite operation ID was already used." });
                }
                return Ok(saved(r["result"].clone()).unwrap_or_default());
            }
            let state = self.kept(db, &key, activity)?;
            let r = if activity { add_progress(state, &op) } else { add_favorite(state, &op) };
            let mut r = r.ok_or_else(|| invalid(activity))?;
            if r["status"] == "applied" {
                if activity {
                    r["state"]["updatedAt"] = json!(when::iso_now());
                }
                db.run(
                    &format!("INSERT INTO {t}_server_states(address_key,address,instance_id,source_id,source_incarnation,value) VALUES(?,?,?,?,?,?) ON CONFLICT(address_key) DO UPDATE SET value=excluded.value"),
                    &[json!(key), json!(a.to_string()), a["instanceId"].clone(), a["sourceId"].clone(), a["sourceIncarnation"].clone(), json!(r["state"].to_string())],
                )?;
            }
            db.run(&format!("INSERT INTO {t}_server_receipts(receipt_key,command,result) VALUES(?,?,?)"), &[json!(receipt), json!(command), json!(r.to_string())])?;
            Ok::<_, Fault>(r)
        };
        // An error of ours keeps its code while the changes are undone.
        let kept = db.tx(|| {
            out = work();
            if out.is_ok() { Ok(()) } else { Err("undone".into()) }
        });
        match kept {
            Err(e) if out.is_ok() => Err(e.into()),
            _ => out,
        }
    }
    pub fn entries(&self, db: &Db, id: &str, cursor: &str, scope: &Value, activity: bool) -> Q<Value> {
        let t = if activity { "activity" } else { "favorite" };
        let c = self.context(db, id, activity)?;
        let (s, i) = (&c["sourceId"], &c["sourceIncarnation"]);
        let head = if activity { json!(["activity-v1", self.id, s, i, scope]) } else { json!([self.id, scope, s, i]) }.to_string();
        let head = &head[..head.len() - 1];
        let from = format!("{head},");
        let rows = db.all(
            &format!("SELECT address,value,address_key FROM {t}_server_states WHERE instance_id=? AND source_id=? AND source_incarnation=? AND address_key>? AND address_key<? ORDER BY address_key LIMIT 101"),
            &[json!(self.id), s.clone(), i.clone(), json!(if cursor > from.as_str() { cursor } else { &from }), json!(format!("{head}-"))],
        )?;
        let mut v = json!({"entries":rows.iter().take(100).map(|r| json!({"address":saved(r["address"].clone()),"state":saved(r["value"].clone())})).collect::<Vec<_>>()});
        if rows.len() > 100 {
            v["cursor"] = rows[99]["address_key"].clone();
        }
        Ok(v)
    }
    fn history_scope(&self, v: &Value) -> P<(Value, String)> {
        let personal = if v["personalScope"].is_null() { json!("shared") } else { scope(&v["personalScope"])? };
        let mut s = json!({"instanceId":token(&v["instanceId"])?,"sourceId":token(&v["sourceId"])?,"sourceIncarnation":token(&v["sourceIncarnation"])?,"provider":one_of(&v["provider"], &["m3u", "xtream", "stalker"])?});
        let mut k = vec![s["instanceId"].clone(), s["sourceId"].clone(), s["sourceIncarnation"].clone(), s["provider"].clone()];
        if personal != "shared" {
            k.push(personal.clone());
            s["personalScope"] = personal;
        }
        Some((s, json!(k).to_string()))
    }
    fn history_allowed(&self, db: &Db, s: &Value) -> Q<()> {
        self.requires_scope(db, if s["personalScope"].is_null() { &Value::Null } else { &s["personalScope"] })?;
        let c = self.context(db, s["sourceId"].as_str().unwrap_or(""), false)?;
        if s["instanceId"] != self.id.as_str() || c["sourceIncarnation"] != s["sourceIncarnation"] || c["provider"] != s["provider"] {
            return no(409, "source_changed", "History source identity changed.");
        }
        Ok(())
    }
    fn history(&self, db: &Db, key: &str) -> Q<Value> {
        Ok(saved(db.one("SELECT value FROM history_server_states WHERE scope_key=?", &[key.into()])?).unwrap_or_else(|| json!({"revision":0,"cleared":0,"items":[]})))
    }
    /// The clock of the server never goes back.
    fn moment(&self, db: &Db, id: &Value) -> Q<i64> {
        let mut was = db.one("SELECT viewed_at FROM history_server_clocks WHERE instance_id=?", &[id.clone()])?;
        if was.is_null() {
            was = db.one("SELECT max(json_extract(i.value,'$.viewedAt')) FROM history_server_states s,json_each(s.value,'$.items') i WHERE json_extract(s.scope_key,'$[0]')=?", &[id.clone()])?;
        }
        let now = when::now().max(was.as_i64().unwrap_or(0) + 1);
        db.run("INSERT INTO history_server_clocks VALUES(?,?) ON CONFLICT(instance_id) DO UPDATE SET viewed_at=excluded.viewed_at", &[id.clone(), json!(now)])?;
        Ok(now)
    }
    pub fn view(&self, db: &Db, s: &Value, op: &Value) -> Q<Value> {
        let bad = || super::store::fault(400, "invalid_history", "Invalid history request.");
        let (s, key) = self.history_scope(s).ok_or_else(bad)?;
        let op = viewed(op).ok_or_else(bad)?;
        let stuck = || no(409, "history_conflict", "History operation cannot be applied.");
        let mut out = Ok(Value::Null);
        let work = || {
            self.history_allowed(db, &s)?;
            if !op["reference"].is_null() && op["reference"]["provider"] != s["provider"] {
                return stuck();
            }
            let receipt = |id: &Value| json!(json!([s["instanceId"], op["deviceId"], id]).to_string());
            let command = json!([key, op]).to_string();
            if let Some(r) = db.get("SELECT command,applied FROM history_server_receipts WHERE receipt_key=?", &[receipt(&op["operationId"])])? {
                return if r["command"] == command { Ok(json!({"applied":r["applied"] != 0,"state":self.history(db, &key)?})) } else { stuck() };
            }
            let mut base = op["baseRevision"].as_i64().unwrap_or(0);
            if !op["after"].is_null() {
                let before = db.get("SELECT revision,scope_key,applied,command FROM history_server_receipts WHERE receipt_key=?", &[receipt(&op["after"])])?;
                let Some(b) = before.filter(|b| b["scope_key"] == key) else { return stuck() };
                let prior = saved(b["command"].clone()).unwrap_or_default()[1].take();
                let same = !op["reference"].is_null() && prior["reference"] == op["reference"];
                if b["applied"] != 0 && (prior["kind"] == "clear" || prior["kind"] == "remove" && same) {
                    base = base.max(b["revision"].as_i64().unwrap_or(0));
                }
            }
            let mut state = self.history(db, &key)?;
            let revision = state["revision"].as_i64().unwrap_or(0);
            if base > revision {
                return stuck();
            }
            let now = self.moment(db, &s["instanceId"])?;
            let items = state["items"].as_array().cloned().unwrap_or_default();
            let old = items.iter().find(|i| i["reference"] == op["reference"]);
            let removed = old.map_or(0, |o| o["removedAt"].as_i64().unwrap_or(0));
            let applied = !(op["kind"] == "touch" && base < state["cleared"].as_i64().unwrap_or(0).max(removed));
            if applied {
                let n = revision + 1;
                state["revision"] = json!(n);
                if op["kind"] == "clear" {
                    state["cleared"] = json!(n);
                } else {
                    let gone = op["kind"] == "remove";
                    let mut i = json!({"reference":op["reference"]});
                    if let Some(x) = op.get("snapshot").or(old.and_then(|o| o.get("snapshot"))) {
                        i["snapshot"] = x.clone();
                    }
                    i["revision"] = json!(n);
                    i["removedAt"] = json!(if gone { n } else { removed });
                    i["removed"] = json!(gone);
                    i["viewedAt"] = json!(now);
                    let mut l: Vec<Value> = items.into_iter().filter(|x| x["reference"] != op["reference"]).collect();
                    l.push(i);
                    state["items"] = json!(l);
                }
                db.run("INSERT INTO history_server_states VALUES(?,?) ON CONFLICT(scope_key) DO UPDATE SET value=excluded.value", &[json!(key), json!(state.to_string())])?;
            }
            db.run("INSERT INTO history_server_receipts VALUES(?,?,?,?,?)", &[receipt(&op["operationId"]), json!(key), json!(command), json!(applied as i32), state["revision"].clone()])?;
            Ok::<_, Fault>(json!({"applied":applied,"state":state}))
        };
        let kept = db.tx(|| {
            out = work();
            if out.is_ok() { Ok(()) } else { Err("undone".into()) }
        });
        match kept {
            Err(_) if out.is_ok() => stuck(),
            _ => out,
        }
    }
    fn asked_scope(&self, db: &Db, r: &Req) -> Q<Value> {
        let l: Vec<String> = r.args().into_iter().filter(|a| a.0 == "scope").map(|a| a.1).collect();
        let s = match &l[..] {
            [] => return Ok(json!("shared")),
            [one] => scope(&json!(one)),
            _ => None,
        };
        let Some(s) = s else { return no(400, "invalid_scope", "Invalid profile scope.") };
        self.requires_scope(db, &s)?;
        Ok(s)
    }
    pub(super) fn personal(&self, r: &Req, p: &[&str]) -> Option<Q<Res>> {
        let activity = p[0] == "activity";
        const LIMIT: usize = 64 << 10;
        Some((|| {
            self.verified(r, "Verify the server identity before syncing personal lists.")?;
            let page = matches!(r.method.as_str(), "GET" | "HEAD");
            Ok(fresh(&match p {
                ["history", "sources", id] if page => {
                    let db = self.db();
                    let personal = self.asked_scope(&db, r)?;
                    let mut s = self.context(&db, id, false)?;
                    s["instanceId"] = json!(self.id);
                    if personal != "shared" {
                        s["personalScope"] = personal;
                    }
                    let key = self.history_scope(&s).ok_or_else(|| invalid(false))?.1;
                    json!({"scope":s,"state":self.history(&db, &key)?})
                }
                ["history", "operations"] if r.method == "POST" => {
                    let b = body(r, LIMIT)?;
                    self.view(&self.db(), &b["scope"], &b["operation"])?
                }
                [_, "sources", id] if page => self.context(&self.db(), id, activity)?,
                [_, "sources", id, "items"] if page => {
                    let cursor = r.arg("cursor").unwrap_or_default();
                    if cursor.len() > 65_536 {
                        return no(400, "invalid_cursor", "Invalid cursor.");
                    }
                    let db = self.db();
                    let scope = self.asked_scope(&db, r)?;
                    self.entries(&db, id, &cursor, &scope, activity)?
                }
                [_, "read"] if r.method == "POST" => {
                    let b = body(r, LIMIT)?;
                    self.state_of(&self.db(), &b["address"], activity)?
                }
                [_, "operations"] if r.method == "POST" => {
                    let b = body(r, LIMIT)?;
                    self.operate(&self.db(), &b["address"], &b["operation"], activity)?
                }
                _ => return no(404, "not_found", "Not found."),
            }))
        })())
    }
}
fn invalid(activity: bool) -> Fault {
    if activity { super::store::fault(400, "invalid_activity", "Invalid activity request.") } else { super::store::fault(400, "invalid_favorite", "Invalid favorite request.") }
}
/// The copies of a paired computer: what it changed itself, and what still has to reach the server.
pub fn local(db: &Db, kind: &str, q: &Value) -> crate::db::R<Value> {
    db.exec(TABLES)?;
    let bad = |t: &str| -> crate::db::R<Value> { Err(format!("Invalid {kind} storage request: {t}").into()) };
    if token(&q["instanceId"]).is_none() {
        return bad("instance");
    }
    let (op, activity) = (js_text(&q["operation"]), kind == "activity");
    if kind == "history" {
        let s = &q["scope"];
        let fine = ["instanceId", "sourceId", "sourceIncarnation"].iter().all(|k| token(&s[*k]).is_some()) && one_of(&s["provider"], &["m3u", "xtream", "stalker"]).is_some() && (s["personalScope"].is_null() || scope(&s["personalScope"]).is_some());
        if !fine || s["instanceId"] != q["instanceId"] {
            return bad("scope");
        }
        let mut k = vec![s["instanceId"].clone(), s["sourceId"].clone(), s["sourceIncarnation"].clone(), s["provider"].clone()];
        if !s["personalScope"].is_null() && s["personalScope"] != "shared" {
            k.push(s["personalScope"].clone());
        }
        let key = json!(json!(k).to_string());
        let read = || db.one("SELECT value FROM history_local_records WHERE scope_key=?", &[key.clone()]);
        return match op.as_str() {
            "read" => Ok(saved(read()?).unwrap_or_default()),
            "commit" => db.tx(|| {
                let old = read()?;
                if normal(old) != q["expected"] {
                    return Ok(json!({"conflict":true}));
                }
                let v = &q["value"];
                let ops = |k: &str| v[k].as_array().into_iter().flatten();
                let own = |o: &Value| viewed(o).is_some_and(|o| o["reference"].is_null() || o["reference"]["provider"] == s["provider"]);
                let good = count(&v["base"]["revision"]).is_some() && v["base"]["items"].is_array() && v["pending"].is_array() && v["local"].is_array() && ops("pending").all(|p| own(&p["operation"])) && ops("local").chain(ops("archive")).all(own);
                if !good {
                    return Err("History storage failed".into());
                }
                db.run("INSERT INTO history_local_records VALUES(?,?) ON CONFLICT(scope_key) DO UPDATE SET value=excluded.value", &[key.clone(), json!(v.to_string())])?;
                Ok(json!({"value":v}))
            }),
            _ => bad("operation"),
        };
    }
    let t = format!("{kind}_local_records");
    match op.as_str() {
        "pending" => {
            let l = db.list(&format!("SELECT value FROM {t} WHERE instance_id=? AND pending_count>0 ORDER BY address_key"), &[q["instanceId"].clone()])?;
            return Ok(json!(l.into_iter().filter_map(saved).flat_map(|v| v["pending"].as_array().cloned().unwrap_or_default()).collect::<Vec<_>>()));
        }
        "list" => {
            let l = db.all(&format!("SELECT address,value FROM {t} WHERE instance_id=? AND source_id=?"), &[q["instanceId"].clone(), q["sourceId"].clone()])?;
            return Ok(json!(l.into_iter().map(|r| json!({"address":saved(r["address"].clone()),"record":saved(r["value"].clone())})).collect::<Vec<_>>()));
        }
        _ => {}
    }
    let Some((a, key)) = address(&q["address"], activity).filter(|a| a.0["instanceId"] == q["instanceId"]) else { return bad("address") };
    let read = || db.one(&format!("SELECT value FROM {t} WHERE address_key=?"), &[json!(key)]);
    match op.as_str() {
        "read" => Ok(saved(read()?).unwrap_or_default()),
        "commit" => db.tx(|| {
            let old = read()?;
            if normal(old) != q["expected"] {
                return Ok(json!({"conflict":true}));
            }
            let v = &q["value"];
            let mut ids = std::collections::HashSet::new();
            let good = v["state"].is_object()
                && v["pending"].as_array().is_some_and(|l| {
                    l.iter().all(|p| {
                        let o = &p["operation"];
                        address(&p["address"], activity).is_some_and(|x| x.1 == key) && token(&o["operationId"]).is_some() && token(&o["deviceId"]).is_some() && ids.insert(json!([o["deviceId"], o["operationId"]]).to_string())
                    })
                });
            if !good {
                return Err(format!("{}{} storage failed", kind[..1].to_uppercase(), &kind[1..]).into());
            }
            let n = v["pending"].as_array().map_or(0, Vec::len);
            db.run(&format!("INSERT INTO {t}(address_key,instance_id,pending_count,address,source_id,value) VALUES(?,?,?,?,?,?) ON CONFLICT(address_key) DO UPDATE SET value=excluded.value,pending_count=excluded.pending_count"), &[json!(key), q["instanceId"].clone(), json!(n), json!(a.to_string()), a["sourceId"].clone(), json!(v.to_string())])?;
            Ok(json!({"value":v}))
        }),
        _ => bad("operation"),
    }
}
/// The page compares with the text it read.
fn normal(v: Value) -> Value {
    saved(v).map_or(Value::Null, |v| json!(v.to_string()))
}
