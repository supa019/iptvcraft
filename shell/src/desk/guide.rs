//! The programme guide: reading XMLTV sources, matching channels, schedules and search.
use super::{js_text, truthy, Desk, Events};
use crate::{
    db::{Cells, Db, Fail, R},
    net, when,
    xml::{Token, Xml},
};
use serde_json::{json, Map, Value};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering::SeqCst},
        Arc, Condvar, Mutex, MutexGuard, OnceLock,
    },
    time::{Duration, Instant},
};

pub fn knows(channel: &str) -> bool {
    matches!(
        channel,
        "EPG_SET_ENABLED" | "EPG_RECONCILE_SOURCES" | "FETCH_EPG" | "GET_CHANNEL_PROGRAMS" | "GET_CURRENT_PROGRAMS_BATCH" | "EPG_GET_CHANNELS" | "EPG_GET_CHANNEL_METADATA" | "EPG_GET_PROGRAMS_FOR_CHANNELS"
            | "EPG_GET_PROGRAM_COVERAGE" | "EPG_FORCE_FETCH" | "EPG_CANCEL_FETCH" | "EPG_OPEN_FILE_DIALOG" | "EPG_CLEAR_ALL" | "EPG_CLEAR_SOURCE" | "EPG_CHECK_FRESHNESS" | "EPG_MAPPING_GET" | "EPG_MAPPING_SET"
            | "EPG_MAPPING_GET_BATCH" | "EPG_MAPPING_DELETE" | "EPG_CHANNEL_SEARCH" | "DB_SEARCH_EPG_PROGRAMS"
    )
}

// ---- Times in the library. Old guides hold them in many forms. ----
fn timestamp(t: &str, native: &str, old: &str) -> String {
    let n = |v: &str| native.replace('@', v);
    let colon = format!("CASE WHEN substr({t},-5) GLOB '[+-][0-9][0-9][0-9][0-9]' THEN rtrim(substr({t},1,length({t})-5),char(9,10,13,32))||substr({t},-5,3)||':'||substr({t},-2) END");
    let old = old.replace('@', t);
    format!(
        "CASE WHEN ({t} GLOB '????-??-??[T ]??:??*' AND (substr({t},9,2)<'29' OR date(substr({t},1,10),'+0 days')=substr({t},1,10))) AND substr({t},12,2)<'24' AND NOT ({t} GLOB '*.[0-9][0-9][0-9][0-9]*') THEN COALESCE({},{},{old}) ELSE {old} END",
        n(t),
        n(&colon)
    )
}
fn epoch(t: &str) -> String {
    timestamp(t, "unixepoch(@,'subsec')", "xmltv_legacy_epoch(@)")
}
fn instant(t: &str) -> String {
    timestamp(t, "julianday(@)", "julianday(xmltv_legacy_epoch(@),'unixepoch')")
}
fn utc(instant: &str) -> String {
    format!("strftime('%Y-%m-%dT%H:%M:%fZ',{instant})")
}
const SLACK: i64 = 2 * 86_400_000;
fn iso(ms: i64) -> String {
    when::iso(ms.clamp(-62_167_219_200_000, 253_402_300_799_999))
}

/// A statement whose values are numbered while it is written.
#[derive(Default)]
struct Ask(Vec<Value>);
impl Ask {
    fn add(&mut self, v: impl Into<Value>) -> String {
        self.0.push(v.into());
        format!("?{}", self.0.len())
    }
    fn list<T: Into<Value> + Clone>(&mut self, l: &[T]) -> String {
        l.iter().map(|v| self.add(v.clone())).collect::<Vec<_>>().join(",")
    }
}
fn starts(upper: &str, a: &mut Ask) -> [String; 3] {
    let day = upper[..10].replace('-', "") + "~";
    [
        format!("start<{}", a.add(upper)),
        format!("start BETWEEN {} AND {}", a.add(format!("{}0", &upper[..4])), a.add(day)),
        "start BETWEEN char(160) AND char(65280)".into(),
    ]
}
fn below(upper: &str, channels: &str, a: &mut Ask) -> String {
    let and = if channels.is_empty() { String::new() } else { format!("{channels} AND ") };
    format!("({})", starts(upper, a).map(|r| format!("({and}{r})")).join(" OR "))
}
#[derive(Clone, Copy, PartialEq)]
enum Scope {
    Sources,
    /// Rows from before sources were kept.
    Old,
}
fn programs_of(sources: &[String], s: Scope, a: &mut Ask) -> String {
    match s {
        Scope::Old => " AND (source_url IS NULL OR source_url='')".into(),
        _ if sources.is_empty() => String::new(),
        _ => format!(" AND source_url IN ({})", a.list(sources)),
    }
}
#[derive(Clone)]
struct Programme {
    channel: String,
    start: i64,
    title: String,
    value: Value,
}
const FIELDS: &str = "channel_id,title,description,category,icon_url,rating,episode_num";
/// A row of start, stop and FIELDS. None when it ends before it begins.
fn programme(c: &Cells) -> Option<Programme> {
    let (from, to) = (when::parse(c.text(0))?, when::parse(c.text(1))?);
    (to > from).then(|| Programme {
        channel: c.text(2).into(),
        start: from,
        title: c.text(3).into(),
        value: json!({"start":c.text(0),"stop":c.text(1),"channel":c.text(2),"title":c.value(3),"desc":c.value(4),"category":c.value(5),"iconUrl":c.value(6),"rating":c.value(7),"episodeNum":c.value(8)}),
    })
}
fn trimmed(v: &Value) -> Vec<String> {
    let mut seen = HashSet::new();
    v.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::trim).filter(|t| !t.is_empty() && seen.insert(t.to_string())).map(String::from).collect()
}
fn instant_ms(v: &Value) -> Option<i64> {
    v.as_f64().filter(|f| f.is_finite() && f.abs() <= 8.64e15).map(|f| f as i64)
}

// ---- Channels ----
#[derive(Clone)]
struct Candidate {
    id: String,
    name: String,
    icon: Value,
    active: bool,
}
#[derive(Default)]
struct Index {
    all: Vec<Candidate>,
    id: HashMap<String, usize>,
    low_id: HashMap<String, usize>,
    name: HashMap<String, usize>,
    low_name: HashMap<String, usize>,
}
impl Index {
    fn add(&mut self, list: Vec<Candidate>) {
        for c in list {
            let n = self.all.len();
            let better = |m: &mut HashMap<String, usize>, k: String, all: &[Candidate]| match m.get(&k) {
                Some(&o) if all[o].active || !c.active => {}
                _ => {
                    m.insert(k, n);
                }
            };
            let low = c.id.to_lowercase();
            better(&mut self.id, c.id.clone(), &self.all);
            if self.low_id.get(&low).is_none_or(|&o| self.all[o].id == c.id) {
                better(&mut self.low_id, low, &self.all);
            }
            better(&mut self.name, c.name.clone(), &self.all);
            better(&mut self.low_name, c.name.to_lowercase(), &self.all);
            self.all.push(c);
        }
    }
    fn named(&self, name: &str) -> Option<&Candidate> {
        let (exact, low) = (self.name.get(name), self.low_name.get(&name.to_lowercase()));
        let pick = match (exact, low) {
            (Some(&e), Some(&l)) if !self.all[e].active && self.all[l].active => Some(l),
            (Some(&e), _) => Some(e),
            (None, l) => l.copied(),
        };
        pick.map(|i| &self.all[i])
    }
    fn find(&self, key: &str) -> Option<&Candidate> {
        self.id.get(key).or_else(|| self.low_id.get(&key.to_lowercase())).map(|&i| &self.all[i]).or_else(|| self.named(key))
    }
}
enum Match<'a> {
    Name(&'a str),
    Keys(&'a [String]),
}
fn candidates(db: &Db, sources: &[String], scope: Scope, want: Match) -> R<Vec<Candidate>> {
    if scope == Scope::Old && sources.is_empty() {
        return Ok(vec![]);
    }
    if let Match::Keys(k) = &want {
        if k.is_empty() {
            return Ok(vec![]);
        }
    }
    let mut a = Ask::default();
    let scoped = !sources.is_empty() && scope == Scope::Sources;
    let list = if scoped { a.list(sources) } else { String::new() };
    let pick = |own: &str, other: &str| if scoped { format!("CASE WHEN s.channel_id IS NOT NULL THEN {own} ELSE {other} END") } else { other.to_string() };
    let name = pick("s.display_name", "c.display_name");
    let live = if scoped {
        format!("CASE WHEN c.source_url IN ({list}) AND c.updated_at IS NOT NULL AND NOT EXISTS (SELECT 1 FROM epg_channel_sources x WHERE x.channel_id=c.id) THEN 1 ELSE 0 END")
    } else {
        "c.updated_at IS NOT NULL".into()
    };
    let active = if scope == Scope::Old { "0".into() } else { pick("s.updated_at IS NOT NULL", &live) };
    let mut all = None;
    let mut cond = match want {
        Match::Name(n) => {
            let n = a.add(n);
            let near = if scoped {
                format!(" AND c.id IN (SELECT channel_id FROM epg_channel_sources WHERE display_name={n} AND source_url IN ({list}) UNION ALL SELECT id FROM epg_channels WHERE display_name={n})")
            } else {
                String::new()
            };
            format!("{name}={n}{near}")
        }
        Match::Keys(k) if k.len() > 500 => {
            all = Some((k.iter().cloned().collect::<HashSet<_>>(), k.iter().map(|k| k.to_lowercase()).collect::<HashSet<_>>()));
            "1=1".into()
        }
        Match::Keys(k) => {
            let raw = a.list(k);
            let low = k.iter().map(|k| k.to_lowercase()).collect::<HashSet<_>>().into_iter().collect::<Vec<_>>();
            let low = a.list(&low);
            let fold = if k.iter().all(|k| k.is_ascii()) { "LOWER" } else { "epg_fold_channel_key" };
            format!("(c.id IN ({raw}) OR {name} IN ({raw}) OR {fold}(c.id) IN ({low}) OR {fold}({name}) IN ({low}))")
        }
    };
    let of = match scope {
        Scope::Old => Some("(c.source_url IS NULL OR c.source_url='')".to_string()),
        _ if scoped => Some(format!("(s.channel_id IS NOT NULL OR c.source_url IN ({list}) OR EXISTS (SELECT 1 FROM epg_programs p WHERE p.channel_id=c.id AND p.source_url IN ({list})))")),
        _ => None,
    };
    if let Some(of) = of {
        cond = format!("({cond}) AND {of}");
    }
    let join = if scoped { format!("LEFT JOIN epg_channel_sources s ON s.channel_id=c.id AND s.source_url IN ({list})") } else { String::new() };
    let icon = pick("s.icon_url", "c.icon_url");
    let mut out = vec![];
    db.each(&format!("SELECT c.id,{name},{icon},{active} FROM epg_channels c {join} WHERE {cond}"), &a.0, |c| {
        let x = Candidate { id: c.text(0).into(), name: c.text(1).into(), icon: c.value(2), active: c.int(3) != 0 };
        if all.as_ref().is_none_or(|(raw, low)| raw.contains(&x.id) || raw.contains(&x.name) || low.contains(&x.id.to_lowercase()) || low.contains(&x.name.to_lowercase())) {
            out.push(x);
        }
        Ok(true)
    })?;
    Ok(out)
}
fn indexed(db: &Db, keys: &[String], sources: &[String]) -> R<Index> {
    let mut i = Index::default();
    i.add(candidates(db, sources, Scope::Sources, Match::Keys(keys))?);
    let missing: Vec<String> = keys.iter().filter(|k| i.find(k).is_none()).cloned().collect();
    if !sources.is_empty() && !missing.is_empty() {
        i.add(candidates(db, sources, Scope::Old, Match::Keys(&missing))?);
    }
    Ok(i)
}
fn mappings(db: &Db, keys: &[String]) -> R<HashMap<String, String>> {
    let mut out = HashMap::new();
    let mut keep = |c: &Cells| {
        out.insert(c.text(0).to_string(), c.text(1).to_string());
        Ok(true)
    };
    if keys.len() > 1000 && db.one("SELECT count(*) FROM (SELECT 1 FROM epg_channel_mappings LIMIT 1001)", &[])?.as_i64() <= Some(1000) {
        db.each("SELECT channel_key,epg_channel_id FROM epg_channel_mappings", &[], keep)?;
        let want: HashSet<&String> = keys.iter().collect();
        out.retain(|k, _| want.contains(k));
        return Ok(out);
    }
    for part in keys.chunks(10_000) {
        let mut a = Ask::default();
        let list = a.list(part);
        db.each(&format!("SELECT channel_key,epg_channel_id FROM epg_channel_mappings WHERE channel_key IN ({list})"), &a.0, &mut keep)?;
    }
    Ok(out)
}
fn current(db: &Db, ids: &[String], now: i64, sources: &[String], scope: Scope) -> R<Vec<Programme>> {
    let mut out = vec![];
    if ids.is_empty() || scope == Scope::Old && sources.is_empty() {
        return Ok(out);
    }
    let (from, to) = (instant("start"), instant("stop"));
    for part in ids.chunks(10_000) {
        let mut a = Ask::default();
        let channels = format!("channel_id IN ({})", a.list(part));
        let scoped = !sources.is_empty();
        let near = below(&iso(now + SLACK), if scoped { "" } else { &channels }, &mut a);
        let head = if scoped { format!("{channels} AND ") } else { String::new() };
        let after = a.add(iso(now - SLACK));
        let at = format!("julianday({})", a.add(iso(now)));
        let of = programs_of(sources, scope, &mut a);
        let max = a.add(part.len() as i64);
        db.each(
            &format!("SELECT {},{},{FIELDS} FROM epg_programs WHERE {head}{near} AND (stop>{after} OR stop<'0') AND {from}<={at} AND {to}>={at} AND {to}>{from}{of} GROUP BY channel_id LIMIT {max}", utc(&from), utc(&to)),
            &a.0,
            |c| {
                out.extend(programme(c));
                Ok(true)
            },
        )?;
    }
    Ok(out)
}
fn currents(db: &Db, ids: &[String], o: &Value) -> R<HashMap<String, Value>> {
    let mut out: HashMap<String, Value> = HashMap::new();
    if ids.len() > 500 && db.one("SELECT 1 FROM epg_programs LIMIT 1", &[])?.is_null() {
        return Ok(out);
    }
    let now = instant_ms(&o["nowMs"]).unwrap_or_else(when::now);
    let sources = trimmed(&o["sourceUrls"]);
    for scope in [Scope::Sources, Scope::Old] {
        let open: Vec<String> = ids.iter().filter(|i| !out.contains_key(*i)).cloned().collect();
        for p in current(db, &open, now, &sources, scope)? {
            out.entry(p.channel).or_insert(p.value);
        }
    }
    let open: Vec<String> = ids.iter().filter(|i| !out.contains_key(*i)).cloned().collect();
    if open.is_empty() {
        return Ok(out);
    }
    let index = indexed(db, &open, &sources)?;
    let found: Vec<(String, String)> = open.iter().filter_map(|k| index.find(k).map(|c| (k.clone(), c.id.clone()))).collect();
    let mut hit: HashSet<String> = HashSet::new();
    for round in 0..3 {
        if round == 2 && sources.is_empty() {
            break;
        }
        let mut seen = HashSet::new();
        let want: Vec<String> = found.iter().filter(|(k, id)| if round == 1 { !hit.contains(id) } else { !out.contains_key(k) }).map(|(_, id)| id.clone()).filter(|id| seen.insert(id.clone())).collect();
        let (of, scope): (&[String], _) = match round {
            0 => (&sources, Scope::Sources),
            1 => (&sources, Scope::Old),
            _ => (&[], Scope::Sources),
        };
        for p in current(db, &want, now, of, scope)? {
            for (k, _) in found.iter().filter(|(_, id)| *id == p.channel) {
                out.entry(k.clone()).or_insert_with(|| p.value.clone());
            }
            hit.insert(p.channel);
        }
    }
    Ok(out)
}
fn schedule(db: &Db, id: &str, sources: &[String], now: i64, days: f64, scope: Scope) -> R<Vec<Programme>> {
    let (from, to) = (instant("start"), instant("stop"));
    let read = |past: Option<bool>, limit: usize| -> R<Vec<Programme>> {
        let mut a = Ask::default();
        let channel = a.add(id);
        let of = programs_of(sources, scope, &mut a);
        let at = format!("julianday({})", a.add(iso(now)));
        let ended = format!("max({to})<{at}");
        let (when, order) = match past {
            None => (format!("NOT ({ended})"), "asc"),
            Some(false) => (ended, "desc"),
            Some(true) => (format!("{ended} AND {from}>={at}-{}", a.add(days)), "desc"),
        };
        let limit = if limit > 0 { format!(" LIMIT {limit}") } else { String::new() };
        let mut out = vec![];
        db.each(
            &format!("SELECT {},{},{FIELDS} FROM epg_programs WHERE channel_id={channel} AND {to}>{from}{of} GROUP BY channel_id,{from},title HAVING {when} ORDER BY {from} {order}{limit}", utc(&from), utc(&to)),
            &a.0,
            |c| {
                out.extend(programme(c));
                Ok(true)
            },
        )?;
        Ok(out)
    };
    let mut next = read(None, 500)?;
    let room = 500 - next.len().min(250);
    let mut past = if days > 0.0 { read(Some(true), 0)? } else { vec![] };
    if past.len() < room {
        past = read(Some(false), room)?;
    }
    next.truncate(500 - past.len().min(room));
    past.append(&mut next);
    past.sort_by_key(|p| p.start);
    Ok(past)
}
fn unique(list: Vec<Programme>) -> Value {
    let mut seen = HashSet::new();
    list.into_iter().filter(|p| seen.insert((p.channel.clone(), p.start, p.title.clone()))).map(|p| p.value).collect()
}
fn mapped(db: &Db, key: &str) -> R<Option<String>> {
    let v = db.one("SELECT epg_channel_id FROM epg_channel_mappings WHERE channel_key=? LIMIT 1", &[json!(key)])?;
    let v = if v.is_null() {
        db.one(
            "SELECT m.epg_channel_id FROM content c JOIN categories g ON c.category_id=g.id JOIN epg_channel_mappings m ON m.channel_key='xtream:'||g.playlist_id||':'||c.xtream_id WHERE c.epg_channel_id=? ORDER BY g.playlist_id,c.xtream_id LIMIT 1",
            &[json!(key)],
        )?
    } else {
        v
    };
    Ok(v.as_str().map(String::from))
}
fn channel_programs(db: &Db, key: &str, o: &Value) -> R<Value> {
    let key = key.trim();
    if key.is_empty() {
        return Ok(json!([]));
    }
    let sources = trimmed(&o["sourceUrls"]);
    let id = mapped(db, key).unwrap_or(None).filter(|m| !m.is_empty()).unwrap_or_else(|| key.into());
    let now = instant_ms(&o["nowMs"]).unwrap_or_else(when::now);
    let days = o["archiveDays"].as_f64().unwrap_or(0.0);
    let read = |id: &str| {
        let l = schedule(db, id, &sources, now, days, Scope::Sources)?;
        if !l.is_empty() || sources.is_empty() { Ok(l) } else { schedule(db, id, &sources, now, days, Scope::Old) }
    };
    let l = read(&id)?;
    if !l.is_empty() {
        return Ok(unique(l));
    }
    // The same id in other letters, then the name.
    for scope in [Scope::Sources, Scope::Old] {
        if scope == Scope::Old && sources.is_empty() {
            break;
        }
        let mut a = Ask::default();
        let i = a.add(id.as_str());
        let of = match scope {
            Scope::Old => " AND (source_url IS NULL OR source_url='')".to_string(),
            _ if sources.is_empty() => String::new(),
            _ => {
                let l = a.list(&sources);
                format!(" AND (source_url IN ({l}) OR EXISTS (SELECT 1 FROM epg_programs p WHERE p.channel_id=epg_channels.id AND p.source_url IN ({l})))")
            }
        };
        if let Some(found) = db.one(&format!("SELECT id FROM epg_channels WHERE id={i} COLLATE NOCASE{of} LIMIT 1"), &a.0)?.as_str() {
            let l = read(found)?;
            if !l.is_empty() {
                return Ok(unique(l));
            }
            break;
        }
    }
    for scope in [Scope::Sources, Scope::Old] {
        let pick = |list| {
            let mut i = Index::default();
            i.add(list);
            i.named(&id).cloned()
        };
        let exact = pick(candidates(db, &sources, scope, Match::Name(&id))?);
        let found = match exact {
            Some(e) if e.active || scope == Scope::Old => Some(e),
            _ => pick(candidates(db, &sources, scope, Match::Keys(std::slice::from_ref(&id)))?),
        };
        if let Some(c) = found {
            return Ok(unique(read(&c.id)?));
        }
    }
    Ok(json!([]))
}
struct Window {
    ids: Vec<String>,
    from: i64,
    to: i64,
    sources: Vec<String>,
}
fn window(v: &Value, ids: Vec<String>, max: usize) -> Option<Window> {
    let (from, to) = (instant_ms(&v["fromMs"])?, instant_ms(&v["toMs"])?);
    let mut ids = ids.iter().map(|t| json!(t)).collect::<Value>();
    ids = json!(trimmed(&ids));
    let mut ids = trimmed(&ids);
    ids.truncate(max);
    let mut sources = trimmed(&v["sourceUrls"]);
    sources.truncate(50);
    (from < to && !ids.is_empty()).then_some(Window { ids, from, to, sources })
}
impl Window {
    fn overlap(&self, a: &mut Ask) -> String {
        let (from, to) = (instant("start"), instant("stop"));
        let of = if self.sources.is_empty() { String::new() } else { format!(" AND (source_url IN ({}) OR source_url IS NULL OR source_url='')", a.list(&self.sources)) };
        format!("(stop>{} OR stop<'0') AND {from}<julianday({}) AND {to}>julianday({}) AND {to}>{from}{of}", a.add(iso(self.from - SLACK)), a.add(iso(self.to)), a.add(iso(self.from)))
    }
    /// The guide channel of each asked one.
    fn resolve(&self, db: &Db) -> R<Vec<(String, String)>> {
        let i = indexed(db, &self.ids, &self.sources)?;
        Ok(self.ids.iter().filter_map(|k| i.find(k).map(|c| (k.clone(), c.id.clone()))).collect())
    }
    fn programs(&self, db: &Db) -> R<HashMap<String, Vec<Programme>>> {
        let found = self.resolve(db)?;
        let mut out: HashMap<String, Vec<Programme>> = self.ids.iter().map(|i| (i.clone(), vec![])).collect();
        let ids: Vec<String> = found.iter().map(|f| f.1.clone()).collect::<HashSet<_>>().into_iter().collect();
        if ids.is_empty() {
            return Ok(out);
        }
        let mut a = Ask::default();
        let channels = format!("channel_id IN ({})", a.list(&ids));
        let near = below(&iso(self.to + SLACK), &channels, &mut a);
        let over = self.overlap(&mut a);
        let (from, to) = (instant("start"), instant("stop"));
        let (mut by, mut seen): (HashMap<String, Vec<Programme>>, HashSet<_>) = Default::default();
        db.each(
            &format!("SELECT {},{},{FIELDS} FROM epg_programs WHERE {near} AND {over} GROUP BY channel_id,{from},title HAVING max({to}) IS NOT NULL ORDER BY {from}", utc(&from), utc(&to)),
            &a.0,
            |c| {
                if let Some(p) = programme(c).filter(|p| !p.title.is_empty()) {
                    if seen.insert((p.channel.clone(), p.start, p.title.clone())) {
                        by.entry(p.channel.clone()).or_default().push(p);
                    }
                }
                Ok(true)
            },
        )?;
        for (k, id) in found {
            out.insert(k, by.get(&id).cloned().unwrap_or_default());
        }
        Ok(out)
    }
    fn covered(&self, db: &Db) -> R<HashSet<String>> {
        let found = self.resolve(db)?;
        let ids: Vec<String> = found.iter().map(|f| f.1.clone()).collect::<HashSet<_>>().into_iter().collect();
        if ids.is_empty() {
            return Ok(HashSet::new());
        }
        let mut a = Ask::default();
        let list = a.list(&ids);
        let over = self.overlap(&mut a);
        let probes = starts(&iso(self.to + SLACK), &mut a).map(|r| format!("(SELECT 1 FROM epg_programs WHERE channel_id=epg_channels.id AND {r} AND {over} ORDER BY start DESC LIMIT 1)")).join(",");
        let have: HashSet<String> = db.list(&format!("SELECT id FROM epg_channels WHERE id IN ({list}) AND COALESCE({probes},0)"), &a.0)?.iter().map(js_text).collect();
        Ok(found.into_iter().filter(|(_, id)| have.contains(id)).map(|(k, _)| k).collect())
    }
}

// ---- Search ----
const START_INDEX: &str = "idx_epg_programs_start_instant_v1";
/// The indexed expression, as the library itself has it, for the programmes `p`.
fn start_at() -> &'static str {
    static ONE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ONE.get_or_init(|| {
        let line = super::SCHEMA.lines().find(|l| l.contains(START_INDEX)).unwrap_or("");
        let head = "ON epg_programs(";
        let body = line.find(head).map_or("", |i| &line[i + head.len()..]).trim_end().trim_end_matches(';').strip_suffix(')').unwrap_or("");
        regex::Regex::new(r"\bstart\b").unwrap().replace_all(body, "p.start").into_owned()
    })
}
fn search(db: &Db, term: &str, limit: i64) -> R<Value> {
    if limit == 0 {
        return Ok(json!([]));
    }
    let text = json!(format!("%{term}%"));
    let hits = "(p.title LIKE ?1 OR p.description LIKE ?1 OR p.category LIKE ?1)";
    let has = !db.one("SELECT 1 FROM sqlite_schema WHERE type='index' AND name=?", &[json!(START_INDEX)])?.is_null();
    let order = "ORDER BY start_at NULLS LAST,id";
    let sql = if has {
        let s = start_at();
        format!("SELECT p.id,{s} AS start_at FROM epg_programs p INDEXED BY {START_INDEX} WHERE {s} IS NOT NULL AND {hits} UNION ALL SELECT p.id,xmltv_legacy_epoch(p.start) AS start_at FROM epg_programs p INDEXED BY {START_INDEX} WHERE {s} IS NULL AND {hits} {order}")
    } else {
        format!("SELECT p.id,{} AS start_at FROM epg_programs p WHERE {hits} {order}", epoch("p.start"))
    };
    let (from, to) = (epoch("p.start"), epoch("p.stop"));
    let shape = format!("SELECT p.source_url,p.channel_id AS channel,strftime('%Y-%m-%dT%H:%M:%fZ',?1,'unixepoch') AS start,strftime('%Y-%m-%dT%H:%M:%fZ',{to},'unixepoch') AS stop,p.title,p.description AS \"desc\",p.category,p.icon_url AS iconUrl,p.rating,p.episode_num AS episodeNum,COALESCE(s.display_name,c.display_name) AS channelName FROM epg_programs p LEFT JOIN epg_channels c ON p.channel_id=c.id LEFT JOIN epg_channel_sources s ON p.channel_id=s.channel_id AND p.source_url=s.source_url");
    let clean = |mut r: Map<String, Value>| {
        let source = r.shift_remove("source_url").unwrap_or_default();
        let ends = when::parse(&js_text(&r["stop"])) > when::parse(&js_text(&r["start"]));
        if !ends {
            r["stop"] = json!("");
        }
        let stop = r.shift_remove("stop").unwrap_or_default();
        r.insert("stop".into(), stop);
        (r, source)
    };
    let mut out: Vec<Map<String, Value>> = vec![];
    let mut slots: HashMap<String, (usize, Value)> = HashMap::new();
    let (mut at, mut full) = (Value::Null, false);
    db.each(&sql, std::slice::from_ref(&text), |c| {
        if c.null(1) {
            return Ok(false);
        }
        let start = c.value(1);
        if start != at {
            at = start.clone();
            slots.clear();
        }
        let Some((r, source)) = db.get(&format!("{shape} WHERE p.id=?2"), &[start, c.value(0)])?.map(clean) else { return Ok(true) };
        let key = json!([source, r["channel"], r["title"]]).to_string();
        let ends = r["stop"] != "";
        if let Some((i, _)) = slots.get(&key) {
            if ends && out[*i]["stop"] == "" {
                out[*i] = r;
            }
            return Ok(true);
        }
        slots.insert(key, (out.len(), source));
        out.push(r);
        full = out.len() as i64 == limit;
        Ok(!full)
    })?;
    // Another copy of the last programmes may know when they end.
    if full {
        for (i, source) in slots.into_values() {
            if out[i]["stop"] == "" {
                let v = [at.clone(), out[i]["channel"].clone(), source, out[i]["title"].clone(), text.clone()];
                let hits = hits.replace("?1", "?5");
                if let Some(r) = db.get(&format!("{shape} WHERE p.channel_id=?2 AND p.source_url IS ?3 AND p.title=?4 AND p.stop<>'' AND {hits} AND {from}=?1 AND {to}>?1 ORDER BY p.id LIMIT 1"), &v)? {
                    out[i] = clean(r).0;
                }
            }
        }
    }
    Ok(json!(out))
}
/// A search index for a small guide costs nothing at the start. A large one gets by without.
pub fn prepare(db: &Db) -> R<()> {
    if db.one("SELECT 1 FROM sqlite_schema WHERE type='index' AND name=?", &[json!(START_INDEX)])?.is_null() && db.one("SELECT 1 FROM epg_programs LIMIT 1 OFFSET 10000", &[])?.is_null() {
        if let Some(l) = super::SCHEMA.lines().find(|l| l.contains(START_INDEX)) {
            db.exec(l)?;
        }
    }
    Ok(())
}

// ---- Import ----
#[derive(Clone, Copy, PartialEq, Debug)]
enum Stage {
    Waiting,
    Running,
    /// Too late to cancel.
    Saving,
    Done,
    Cancelled,
}
struct Job {
    url: String,
    generation: i64,
    id: i64,
    stage: Stage,
    stop: Arc<AtomicBool>,
    error: Option<String>,
    moved: Instant,
    /// The newest message, for a page that asks again.
    last: Value,
}
#[derive(Default)]
struct State {
    off: bool,
    generation: i64,
    ids: i64,
    all: i64,
    own: HashMap<String, i64>,
    requested: HashSet<String>,
    fetched: HashSet<String>,
    jobs: HashMap<i64, Job>,
    line: VecDeque<i64>,
}
impl State {
    fn of(&self, url: &str) -> i64 {
        self.all.max(self.own.get(url).copied().unwrap_or(0))
    }
    fn retire(&mut self, url: &str) {
        self.generation += 1;
        self.own.insert(url.into(), self.generation);
    }
    fn job(&self, url: &str) -> Option<&Job> {
        self.jobs.values().filter(|j| j.url == url && !matches!(j.stage, Stage::Done | Stage::Cancelled)).max_by_key(|j| j.id)
    }
}
#[derive(Default)]
pub struct Guide {
    state: Mutex<State>,
    turn: Condvar,
    /// Held while guides are removed.
    clearing: Mutex<()>,
    events: Arc<OnceLock<Events>>,
}
const IDLE: Duration = Duration::from_secs(300);
/// The settings key of files that the user allowed.
const TRUSTED: &str = "TRUSTED_LOCAL_EPG_SOURCES";
const REFUSED: &str = "Reading this local file was not allowed. Retry to be asked again.";
fn message(url: &str, generation: i64, id: Option<i64>, status: &str, more: Value) -> Value {
    let mut v = json!({"url":url,"generation":generation,"status":status});
    if let Some(id) = id {
        v["importId"] = json!(id);
    }
    for (k, x) in more.as_object().into_iter().flatten() {
        v[k] = x.clone();
    }
    v
}
/// The file of a local source, None for an address.
fn local(url: &str) -> Option<PathBuf> {
    let t = url.trim();
    let low = t.to_ascii_lowercase();
    if low.starts_with("http://") || low.starts_with("https://") {
        return None;
    }
    if low.starts_with("file://") {
        return tauri::Url::parse(t).ok()?.to_file_path().ok();
    }
    let b = t.as_bytes();
    let drive = b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/');
    (drive || t.starts_with("\\\\") || t.starts_with('/')).then(|| std::path::absolute(t).ok()).flatten()
}
fn insecure(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true"))
}
/// Gzip files may consist of several parts and end with leftovers.
struct Gzip<S: BufRead>(Option<flate2::bufread::GzDecoder<S>>);
impl<S: BufRead> Read for Gzip<S> {
    fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
        loop {
            let Some(d) = &mut self.0 else { return Ok(0) };
            let n = d.read(to)?;
            if n > 0 || to.is_empty() {
                return Ok(n);
            }
            let mut rest = self.0.take().unwrap().into_inner();
            if rest.fill_buf()?.first() == Some(&0x1f) {
                self.0 = Some(flate2::bufread::GzDecoder::new(rest));
            }
        }
    }
}
type Source = Box<dyn Read>;
/// Unpacks by what the file begins with, not by its name.
fn unpacked(src: Source) -> std::io::Result<Source> {
    let mut head = [0; 6];
    let (mut src, mut n) = (src, 0);
    while n < 6 {
        match src.read(&mut head[n..])? {
            0 => break,
            k => n += k,
        }
    }
    let all = std::io::Cursor::new(head[..n].to_vec()).chain(src);
    Ok(if head.starts_with(&[0x1f, 0x8b]) {
        Box::new(Gzip(Some(flate2::bufread::GzDecoder::new(BufReader::with_capacity(65536, all)))))
    } else if head == [0xFD, b'7', b'z', b'X', b'Z', 0] {
        Box::new(crate::xz::Xz::new(BufReader::with_capacity(65536, all)))
    } else {
        Box::new(all)
    })
}
/// What went wrong with a source, with a code and host when the page offers a way out.
struct Broken {
    text: String,
    code: Option<(&'static str, String)>,
}
impl<T: ToString> From<T> for Broken {
    fn from(t: T) -> Self {
        Broken { text: t.to_string(), code: None }
    }
}
fn host(url: &str) -> String {
    tauri::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_lowercase)).unwrap_or_default()
}
fn source(url: &str, o: &Value) -> Result<Source, Broken> {
    if let Some(p) = local(url) {
        let m = std::fs::metadata(&p).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => format!("EPG file not found: {}", p.display()),
            _ => e.to_string(),
        })?;
        if !m.is_file() {
            return Err(format!("EPG source is not a file: {}", p.display()).into());
        }
        return Ok(unpacked(Box::new(std::fs::File::open(p).map_err(|e| e.to_string())?)).map_err(|e| e.to_string())?);
    }
    let mut trust = trimmed(&o["trustedInsecureTlsHosts"]);
    if insecure("IPTVCRAFT_ALLOW_INSECURE_TLS") {
        trust.push(host(url));
    }
    let near = insecure("IPTVCRAFT_ALLOW_PRIVATE_NETWORK_URLS") || o["trustedPrivateNetworkEpgUrls"].as_array().is_some_and(|l| l.iter().any(|t| js_text(t).trim() == url));
    let ask = net::Ask {
        url: url.into(),
        headers: vec![("Accept".into(), "application/json, text/plain, */*".into()), ("User-Agent".into(), crate::portal::AGENT.into()), ("Accept-Encoding".into(), "gzip, deflate".into())],
        timeout: IDLE.as_millis() as u64,
        local: near,
        local_redirect: near,
        steps: true,
        raw: true,
        trust,
        ..Default::default()
    };
    let s = net::begin(&ask).map_err(|e| {
        if e.code == net::UNSAFE && (e.message.contains("private") || e.message.contains("local network")) {
            Broken { text: "EPG source points to private network and was blocked.".into(), code: Some(("epg-private-network-blocked", host(url))) }
        } else if e.code == "ERR_TLS_CERT" {
            Broken { text: "Certificate for this source host is invalid.".into(), code: Some(("invalid-tls-certificate", host(url))) }
        } else {
            e.message.into()
        }
    })?;
    if !(200..300).contains(&s.status) {
        return Err(format!("Request failed with status code {}", s.status).into());
    }
    let ends = |u: &str| tauri::Url::parse(u).is_ok_and(|u| [".gz", ".xz"].iter().any(|x| u.path().to_lowercase().ends_with(x)));
    let has = |h: &str, l: &[&str]| s.header(h).is_some_and(|v| l.iter().any(|x| v.to_lowercase().contains(x)));
    let packed = ends(url) || ends(s.url.as_str()) || has("content-type", &["application/gzip", "application/x-gzip", "application/x-xz", "application/xz"]) || has("content-disposition", &[".gz", ".xz"]);
    let codings: Vec<String> = s.header("content-encoding").unwrap_or("").to_lowercase().split(',').map(|c| c.trim().to_string()).collect();
    let mut src: Source = Box::new(s);
    for c in codings.iter().rev() {
        src = match c.as_str() {
            "gzip" => Box::new(Gzip(Some(flate2::bufread::GzDecoder::new(BufReader::with_capacity(65536, src))))),
            "deflate" => Box::new(flate2::read::ZlibDecoder::new(src)),
            "br" => return Err("This source is packed in a way that nobody asked for (br).".into()),
            _ => src,
        };
    }
    Ok(if packed { unpacked(src).map_err(|e| e.to_string())? } else { src })
}
const TEMP: &str = "PRAGMA temp_store=FILE;PRAGMA temp.cache_size=-2048;PRAGMA cache_size=-32000;
CREATE TEMP TABLE new_channels(sequence INTEGER PRIMARY KEY,channel_id TEXT NOT NULL,name TEXT NOT NULL,icon TEXT,url TEXT,names TEXT NOT NULL);
CREATE INDEX temp.new_channels_id ON new_channels(channel_id);
CREATE TEMP TABLE new_programmes(sequence INTEGER PRIMARY KEY,channel_id TEXT NOT NULL,start TEXT NOT NULL,stop TEXT NOT NULL,title TEXT NOT NULL,description TEXT,category TEXT,icon_url TEXT,rating TEXT,episode_num TEXT,start_at REAL NOT NULL,stop_at REAL,UNIQUE(channel_id,start_at,title));
CREATE TEMP TABLE new_matches(sequence INTEGER NOT NULL,priority INTEGER NOT NULL,cached_id INTEGER NOT NULL,start TEXT NOT NULL,stop TEXT NOT NULL,PRIMARY KEY(sequence,priority)) WITHOUT ROWID;
CREATE TEMP TABLE new_coverage(channel_id TEXT NOT NULL,start_at REAL NOT NULL,stop_at REAL NOT NULL,PRIMARY KEY(channel_id,start_at)) WITHOUT ROWID;";
/// The unbroken spans of time that the new guide knows about.
const COVERAGE: &str = "CREATE INDEX temp.new_programmes_time ON new_programmes(channel_id,start_at,stop_at);
INSERT INTO temp.new_coverage(channel_id,start_at,stop_at)
WITH ordered AS (SELECT channel_id,start_at,stop_at,MAX(stop_at) OVER (PARTITION BY channel_id ORDER BY start_at,stop_at,sequence ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING) AS prior_stop FROM temp.new_programmes WHERE stop_at IS NOT NULL),
grouped AS (SELECT channel_id,start_at,stop_at,SUM(prior_stop IS NULL OR start_at>prior_stop) OVER (PARTITION BY channel_id ORDER BY start_at,stop_at RANGE UNBOUNDED PRECEDING) AS part FROM ordered)
SELECT channel_id,MIN(start_at),MAX(stop_at) FROM grouped GROUP BY channel_id,part;";
fn covers(channel: &str, from: &str, to: &str) -> String {
    format!("(SELECT v.stop_at FROM temp.new_coverage v WHERE v.channel_id={channel} AND v.start_at<=COALESCE({to},{from}) AND ({to} IS NULL OR v.start_at<{to}) ORDER BY v.start_at DESC LIMIT 1)>{from}")
}
const LISTED: &str = "EXISTS (SELECT 1 FROM epg_channel_sources h WHERE h.channel_id=o.channel_id AND h.source_url=?1 AND h.updated_at IS NOT NULL)";
/// Channels shared with other sources take the names these know.
fn restore(db: &Db, url: &str, cutoff: Option<i64>) -> R<()> {
    let kept = match cutoff {
        Some(c) => format!("OR EXISTS (SELECT 1 FROM epg_programs p WHERE p.channel_id=s.channel_id AND p.source_url=?1 AND COALESCE({}>={c},0))", epoch("p.start")),
        None => String::new(),
    };
    let from = |col: &str| format!("(SELECT {col} FROM epg_channel_sources s WHERE s.channel_id=epg_channels.id AND (s.source_url!=?1 {kept}) ORDER BY s.updated_at IS NULL,s.write_order DESC,s.updated_at DESC,s.source_url LIMIT 1)");
    db.run(
        &format!(
            "UPDATE epg_channels SET display_name=COALESCE({},id),icon_url={},url={},updated_at={},source_url=COALESCE({},(SELECT source_url FROM epg_programs WHERE channel_id=epg_channels.id AND source_url!=?1 ORDER BY source_url LIMIT 1),?1) WHERE source_url=?1 OR id IN (SELECT channel_id FROM epg_channel_sources WHERE source_url=?1) OR id IN (SELECT channel_id FROM epg_programs WHERE source_url=?1)",
            from("display_name"), from("icon_url"), from("url"), from("updated_at"), from("source_url")
        ),
        &[json!(url)],
    )?;
    Ok(())
}
const ORPHANS: &str = "DELETE FROM epg_channels WHERE source_url=?1 AND NOT EXISTS (SELECT 1 FROM epg_programs p WHERE p.channel_id=epg_channels.id) AND NOT EXISTS (SELECT 1 FROM epg_channel_sources s WHERE s.channel_id=epg_channels.id)";
const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%SZ','now')";

/// Reads one source into temporary tables and then changes the library in one step.
struct Import<'a> {
    db: Db,
    url: &'a str,
    /// Tells the page and answers whether the work may go on.
    step: &'a mut dyn FnMut(&str, i64, i64, Option<i64>) -> bool,
}
#[derive(Default)]
struct Draft {
    channel: bool,
    id: String,
    names: Vec<String>,
    icon: Option<String>,
    url: Option<String>,
    start: String,
    stop: Option<String>,
    title: Option<String>,
    desc: Option<String>,
    category: Option<String>,
    rating: Option<(String, usize)>,
    episode: Option<(String, usize)>,
}
fn date(t: &str) -> String {
    when::guide(t).map(when::iso).unwrap_or_default()
}
const STOPPED: &str = "cancelled";
impl Import<'_> {
    fn read(&mut self, src: Source) -> Result<(i64, i64), Broken> {
        let mut xml = Xml::new(src);
        let (mut channels, mut programmes) = (0, 0);
        let mut draft: Option<Draft> = None;
        let mut text = String::new();
        let get = |a: &mut Vec<(String, String)>, k: &str| a.iter_mut().find(|(n, _)| n == k).map(|(_, v)| std::mem::take(v));
        // One transaction for the temporary tables. The library itself stays free meanwhile.
        self.db.exec("BEGIN").map_err(|e| e.message)?;
        while let Some(token) = xml.next()? {
            match token {
                Token::Text(t) => {
                    if draft.is_some() {
                        text += &t;
                    }
                }
                Token::Open(name, mut a) => {
                    text.clear();
                    match (name.as_str(), &mut draft) {
                        ("channel", _) => draft = Some(Draft { channel: true, id: get(&mut a, "id").unwrap_or_default(), ..Default::default() }),
                        ("programme", _) => {
                            let stop = get(&mut a, "stop").unwrap_or_default();
                            let stop = if stop.trim().is_empty() { Some(String::new()) } else { Some(date(&stop)).filter(|s| !s.is_empty()) };
                            draft = Some(Draft { id: get(&mut a, "channel").unwrap_or_default(), start: date(&get(&mut a, "start").unwrap_or_default()), stop, ..Default::default() });
                        }
                        ("icon", Some(d)) if d.icon.is_none() => d.icon = Some(get(&mut a, "src").unwrap_or_default()),
                        ("rating", Some(d)) => d.rating.get_or_insert_default().1 += 1,
                        ("episode-num", Some(d)) => d.episode.get_or_insert_default().1 += 1,
                        _ => {}
                    }
                }
                Token::Close(name) => {
                    let t = text.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}').to_string();
                    text.clear();
                    let Some(d) = &mut draft else { continue };
                    match name.as_str() {
                        "display-name" if d.channel => d.names.push(t),
                        "url" if d.channel && !t.is_empty() => {
                            d.url.get_or_insert(t);
                        }
                        "title" => {
                            d.title.get_or_insert(t);
                        }
                        "desc" => {
                            d.desc.get_or_insert(t);
                        }
                        "category" => {
                            d.category.get_or_insert(t);
                        }
                        // Only the first of several counts.
                        "value" if xml.inside("rating") => {
                            if let Some(r) = d.rating.as_mut().filter(|r| r.1 == 1) {
                                r.0 = t;
                            }
                        }
                        "episode-num" => {
                            if let Some(e) = d.episode.as_mut().filter(|e| e.1 == 1) {
                                e.0 = t;
                            }
                        }
                        "channel" if d.channel => {
                            channels += 1;
                            let d = draft.take().unwrap();
                            let first = d.names.first().filter(|n| !n.is_empty()).unwrap_or(&d.id).clone();
                            let mut seen = HashSet::new();
                            let mut names: Vec<&str> = d.names.iter().map(|n| n.trim()).filter(|n| !n.is_empty() && seen.insert(*n)).collect();
                            if names.is_empty() {
                                names.push(first.trim());
                            }
                            self.db.run("INSERT INTO new_channels(channel_id,name,icon,url,names) VALUES(?,?,?,?,?)", &[json!(d.id), json!(first), json!(d.icon.filter(|i| !i.is_empty())), json!(d.url), json!(json!(names).to_string())]).map_err(|e| e.message)?;
                            if channels % 100 == 0 && !(self.step)("parsing", channels, programmes, None) {
                                return Err(STOPPED.into());
                            }
                        }
                        "programme" if !d.channel => {
                            programmes += 1;
                            let d = draft.take().unwrap();
                            if let (false, Some(stop)) = (d.start.is_empty(), &d.stop) {
                                self.programme(&d, stop).map_err(|e| e.message)?;
                            }
                            if programmes % 1000 == 0 && !(self.step)("parsing", channels, programmes, None) {
                                return Err(STOPPED.into());
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        self.db.exec("COMMIT").map_err(|e| e.message)?;
        (self.step)("parsing", channels, programmes, None);
        if channels == 0 {
            return Err("EPG parse produced 0 channels \u{2014} feed may be unreachable or unsupported".into());
        }
        Ok((channels, programmes))
    }
    fn programme(&self, d: &Draft, stop: &str) -> R<()> {
        let some = |t: &Option<String>| json!(t.as_ref().filter(|t| !t.is_empty()));
        let first = |t: &Option<(String, usize)>| json!(t.as_ref().map(|t| &t.0).filter(|t| !t.is_empty()));
        let title = d.title.as_deref().filter(|t| !t.is_empty()).unwrap_or("Unknown");
        self.db.run(
            "INSERT INTO new_programmes(channel_id,start,stop,title,description,category,icon_url,rating,episode_num,start_at,stop_at) SELECT ?1,?2,?3,?4,?5,?6,?7,?8,?9,unixepoch(?2,'subsec'),unixepoch(?3,'subsec') WHERE unixepoch(?2,'subsec') IS NOT NULL AND (?3='' OR unixepoch(?2,'subsec')<unixepoch(?3,'subsec')) ON CONFLICT(channel_id,start_at,title) DO UPDATE SET stop=CASE WHEN excluded.stop_at IS NULL AND stop_at IS NOT NULL THEN stop ELSE excluded.stop END,description=excluded.description,category=excluded.category,icon_url=excluded.icon_url,rating=excluded.rating,episode_num=excluded.episode_num,start=excluded.start,stop_at=COALESCE(excluded.stop_at,stop_at)",
            &[json!(d.id), json!(d.start), json!(stop), json!(title), some(&d.desc), some(&d.category), some(&d.icon), first(&d.rating), first(&d.episode)],
        )?;
        Ok(())
    }
    fn save(&mut self, channels: i64) -> Result<i64, Broken> {
        let text = |e: Fail| e.message;
        let total = self.db.one("SELECT count(*) FROM new_programmes", &[]).map_err(text)?.as_i64().unwrap_or(0);
        if !(self.step)("saving", channels, total, Some(if total >= 10_000 { 0 } else { -2 })) {
            return Err(STOPPED.into());
        }
        self.db.exec(COVERAGE).map_err(text)?;
        let (db, url, step) = (&self.db, self.url, &mut *self.step);
        let mut go = |at: Option<i64>| if step("saving", channels, total, at) { Ok(()) } else { Err(Fail::from(STOPPED)) };
        db.tx(|| {
            go(None)?;
            self::channels(db, url)?;
            go(None)?;
            settle(db, url)?;
            let mut at = 0;
            while at < total {
                go((at > 0).then_some(at))?;
                db.run(
                    "INSERT INTO epg_programs(channel_id,start,stop,title,description,category,icon_url,rating,episode_num,source_url) SELECT channel_id,start,stop,title,description,category,icon_url,rating,episode_num,?3 FROM temp.new_programmes n WHERE sequence>?1 AND sequence<=?2 AND EXISTS (SELECT 1 FROM temp.new_channels c WHERE c.channel_id=n.channel_id) ORDER BY sequence ON CONFLICT(channel_id,start,title,source_url) DO UPDATE SET stop=COALESCE(NULLIF(excluded.stop,''),epg_programs.stop),description=excluded.description,category=excluded.category,icon_url=excluded.icon_url,rating=excluded.rating,episode_num=excluded.episode_num WHERE (excluded.stop<>'' AND epg_programs.stop IS NOT excluded.stop) OR epg_programs.description IS NOT excluded.description OR epg_programs.category IS NOT excluded.category OR epg_programs.icon_url IS NOT excluded.icon_url OR epg_programs.rating IS NOT excluded.rating OR epg_programs.episode_num IS NOT excluded.episode_num",
                    &[json!(at), json!(at + 10_000), json!(url)],
                )?;
                at += 10_000;
            }
            // From here the change can no longer be stopped.
            go(Some(-1))
        })
        .map_err(text)?;
        Ok(total)
    }
}
fn channels(db: &Db, url: &str) -> R<()> {
    let u = json!(url);
    let one = std::slice::from_ref(&u);
    db.exec("DROP INDEX IF EXISTS idx_epg_programs_dedup")?;
    let day = 86_400_000;
    let cutoff = (when::now().div_euclid(day) - 7) * day / 1000;
    db.run("UPDATE epg_channel_sources SET updated_at=NULL WHERE source_url=?1 AND updated_at IS NOT NULL", one)?;
    restore(db, url, Some(cutoff))?;
    db.run(
        &format!(
            "DELETE FROM epg_programs AS o WHERE source_url=?1 AND NOT COALESCE({}>={cutoff},0) AND NOT EXISTS (SELECT 1 FROM temp.new_programmes n JOIN temp.new_channels c ON c.channel_id=n.channel_id WHERE n.channel_id=o.channel_id AND n.title=o.title AND n.start_at={} AND n.stop_at IS NULL)",
            epoch("start"),
            epoch("o.start")
        ),
        one,
    )?;
    db.run("DELETE FROM epg_channel_sources WHERE source_url=?1 AND NOT EXISTS (SELECT 1 FROM epg_programs p WHERE p.channel_id=epg_channel_sources.channel_id AND p.source_url=epg_channel_sources.source_url)", one)?;
    db.run("DELETE FROM epg_channel_names WHERE source_url=?1", one)?;
    db.run(ORPHANS, one)?;
    let list = db.all("SELECT channel_id,name,icon,url,names FROM new_channels ORDER BY sequence", &[])?;
    for c in list {
        let base = [c["channel_id"].clone(), c["name"].clone(), c["icon"].clone(), c["url"].clone(), u.clone()];
        db.run(&format!("INSERT INTO epg_channels(id,display_name,icon_url,url,source_url,updated_at) VALUES(?,?,?,?,?,{NOW}) ON CONFLICT(id) DO UPDATE SET display_name=excluded.display_name,icon_url=excluded.icon_url,url=excluded.url,updated_at={NOW}"), &base)?;
        db.run(&format!("INSERT INTO epg_channel_sources(channel_id,display_name,icon_url,url,source_url,updated_at,write_order) VALUES(?1,?2,?3,?4,?5,{NOW},(SELECT COALESCE(MAX(write_order),0)+1 FROM epg_channel_sources WHERE channel_id=?1)) ON CONFLICT(channel_id,source_url) DO UPDATE SET display_name=excluded.display_name,icon_url=excluded.icon_url,url=excluded.url,updated_at=excluded.updated_at,write_order=excluded.write_order"), &base)?;
        let names: Vec<String> = serde_json::from_str(&js_text(&c["names"]))?;
        for n in names.iter().filter(|n| !n.is_empty()) {
            db.run("INSERT OR IGNORE INTO epg_channel_names(channel_id,source_url,display_name) VALUES(?,?,?)", &[c["channel_id"].clone(), u.clone(), json!(n)])?;
        }
    }
    Ok(())
}
/// Brings stored programmes in line with the new ones: same start and stop, no doubles, nothing old inside a known span.
fn settle(db: &Db, url: &str) -> R<()> {
    let u = json!(url);
    let one = std::slice::from_ref(&u);
    let stop = epoch("o.stop");
    db.run(
        &format!(
            "INSERT INTO temp.new_matches(sequence,priority,cached_id,start,stop) WITH m AS (SELECT n.sequence,o.id,o.channel_id,o.start AS cached_start,o.stop AS cached_stop,n.start,n.start_at,n.stop_at,{stop} AS cached_stop_at FROM epg_programs o JOIN temp.new_programmes n ON n.channel_id=o.channel_id AND n.title=o.title AND n.start_at={} WHERE o.source_url=?1 AND {LISTED}),
c AS (SELECT *,CASE WHEN stop_at IS NOT NULL THEN cached_stop WHEN cached_stop_at>start_at THEN strftime('%Y-%m-%dT%H:%M:%fZ',cached_stop_at,'unixepoch') ELSE '' END AS stop,ROW_NUMBER() OVER (PARTITION BY sequence ORDER BY CASE WHEN stop_at IS NULL AND cached_stop_at>start_at THEN COALESCE({},0) ELSE 0 END,COALESCE(cached_stop_at>start_at,0) DESC,CASE WHEN stop_at IS NULL AND cached_stop_at>start_at THEN cached_stop_at END DESC,cached_start=start DESC,id DESC) AS priority FROM m)
SELECT sequence,priority,id,start,stop FROM c WHERE priority>1 OR start<>cached_start OR stop<>cached_stop",
            epoch("o.start"),
            covers("m.channel_id", "m.start_at", "m.cached_stop_at")
        ),
        one,
    )?;
    db.exec("DELETE FROM epg_programs WHERE id IN (SELECT cached_id FROM temp.new_matches WHERE priority>1);UPDATE epg_programs AS o SET start=m.start,stop=m.stop FROM temp.new_matches AS m WHERE o.id=m.cached_id AND m.priority=1 AND (o.start IS NOT m.start OR o.stop IS NOT m.stop);")?;
    db.run(
        &format!(
            "WITH stored AS (SELECT id,channel_id,title,start,{} AS start_at,{stop} AS stop_at FROM epg_programs o WHERE source_url=?1 AND {LISTED}),
cached AS (SELECT *,CASE WHEN stop_at>start_at THEN stop_at END AS end_at FROM stored WHERE start_at IS NOT NULL)
DELETE FROM epg_programs WHERE id IN (SELECT k.id FROM cached k WHERE NOT EXISTS (SELECT 1 FROM temp.new_programmes n WHERE n.channel_id=k.channel_id AND n.start_at=k.start_at AND n.start=k.start AND n.title=k.title AND (n.stop_at IS NOT NULL OR k.end_at IS NULL)) AND {})",
            epoch("o.start"),
            covers("k.channel_id", "k.start_at", "k.end_at")
        ),
        one,
    )?;
    if db.one("SELECT 1 FROM sqlite_schema WHERE type='index' AND name='idx_epg_programs_dedup_v2'", &[])?.is_null() {
        let (a, b) = (epoch("start"), epoch("stop"));
        db.exec(&format!("DELETE FROM epg_programs WHERE id IN (SELECT id FROM (SELECT id,ROW_NUMBER() OVER (PARTITION BY channel_id,start,title,source_url ORDER BY CASE WHEN {b}>{a} THEN {b} END DESC,id) AS priority FROM epg_programs) WHERE priority>1);CREATE UNIQUE INDEX idx_epg_programs_dedup_v2 ON epg_programs(channel_id,start,title,source_url);"))?;
    }
    Ok(())
}

// ---- Requests ----
impl Guide {
    pub fn new(events: Arc<OnceLock<Events>>) -> Self {
        Guide { events, ..Default::default() }
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn tell(&self, v: Value) {
        if let Some(e) = self.events.get() {
            e("EPG_PROGRESS_UPDATE", v);
        }
    }
    /// Marks a job, tells the page and then wakes everybody who waits for it.
    fn end(&self, id: i64, stage: Stage, error: Option<String>, last: Option<Value>) {
        let mut s = self.state();
        s.line.retain(|x| *x != id);
        let Some(j) = s.jobs.get_mut(&id).filter(|j| !matches!(j.stage, Stage::Done | Stage::Cancelled)) else { return };
        let good = matches!(stage, Stage::Done) && error.is_none() && last.is_some();
        j.stage = stage;
        j.error = error;
        j.stop.store(true, SeqCst);
        let url = j.url.clone();
        if good {
            s.fetched.insert(url);
        }
        // Before the answer, or the page would hear of the end too late.
        if let Some(v) = last {
            self.tell(v);
        }
        drop(s);
        self.turn.notify_all();
    }
    fn finished(&self, id: i64) -> (Stage, Option<String>) {
        let mut s = self.state();
        loop {
            match s.jobs.get(&id) {
                None => return (Stage::Cancelled, None),
                Some(j) if matches!(j.stage, Stage::Done | Stage::Cancelled) => return (j.stage, j.error.clone()),
                _ => s = self.turn.wait(s).unwrap_or_else(|e| e.into_inner()),
            }
        }
    }
    fn fresh(&self, desk: &Desk, urls: &[Value], hours: f64) -> (Vec<Value>, Vec<Value>) {
        let limit = when::iso(when::now() - (hours * 3_600_000.0) as i64);
        let read = || -> R<_> {
            let db = desk.reader()?;
            let (mut stale, mut fresh) = (vec![], vec![]);
            for u in urls.iter().filter(|u| u.as_str().is_some_and(|t| !t.trim().is_empty())) {
                let at = db.one("SELECT updated_at FROM epg_channel_sources WHERE source_url=? AND updated_at IS NOT NULL LIMIT 1", &[u.clone()])?;
                if at.as_str().is_some_and(|t| !t.is_empty() && t >= limit.as_str()) {
                    self.state().fetched.insert(js_text(u));
                    fresh.push(u.clone());
                } else {
                    stale.push(u.clone());
                }
            }
            Ok((stale, fresh))
        };
        read().unwrap_or_else(|_| (urls.to_vec(), vec![]))
    }
    fn fetch(self: &Arc<Self>, desk: &Desk, urls: &Value, options: &Value, force: bool) -> Value {
        let urls = trimmed_all(urls);
        if urls.is_empty() {
            return json!({"success":false,"message":"No valid URLs provided"});
        }
        let asked: Vec<i64> = {
            let mut s = self.state();
            urls.iter().map(|u| {
                s.requested.insert(u.clone());
                s.of(u)
            }).collect()
        };
        drop(self.clearing.lock());
        let gone = || json!({"success":false,"cancelled":true,"skipped":[]});
        let own: HashMap<&String, i64> = urls.iter().zip(asked).collect();
        let present = |u: &str| own.get(&u.to_string()) == Some(&self.state().of(u));
        let list: Vec<Value> = urls.iter().filter(|u| present(u)).map(|u| json!(u)).collect();
        if list.is_empty() {
            return gone();
        }
        let (stale, fresh) = if force { (list, vec![]) } else { self.fresh(desk, &list, 12.0) };
        if stale.is_empty() {
            return if fresh.is_empty() { gone() } else { json!({"success":true,"message":"All EPG data is fresh","skipped":fresh}) };
        }
        let (mut known, mut todo) = (0, vec![]);
        for u in stale.iter().filter_map(Value::as_str).filter(|u| present(u)) {
            if !force && self.state().fetched.contains(u) {
                known += 1;
            } else {
                todo.push(u.to_string());
            }
        }
        if todo.is_empty() {
            return if fresh.is_empty() && known == 0 { gone() } else { json!({"success":true,"skipped":fresh}) };
        }
        let mut line = 0;
        let mut jobs = vec![];
        for u in &todo {
            let mut s = self.state();
            let generation = own[u];
            if let Some(j) = s.job(u).filter(|j| j.generation == generation) {
                let (id, last) = (j.id, j.last.clone());
                drop(s);
                self.tell(last);
                jobs.push((id, false));
                continue;
            }
            line += 1;
            s.ids += 1;
            let id = s.ids;
            let last = message(u, generation, Some(id), "queued", json!({"queuePosition":line}));
            s.jobs.insert(id, Job { url: u.clone(), generation, id, stage: Stage::Waiting, stop: Default::default(), error: None, moved: Instant::now(), last: last.clone() });
            s.line.push_back(id);
            drop(s);
            self.tell(last);
            jobs.push((id, true));
        }
        let (mut errors, mut cancelled) = (vec![], 0);
        for (id, mine) in jobs {
            if mine {
                self.work(desk, id, options);
            }
            let (stage, error) = self.finished(id);
            // Others may still ask how it went.
            self.state().jobs.retain(|k, j| *k + 50 > id || !matches!(j.stage, Stage::Done | Stage::Cancelled));
            match (stage, error) {
                (Stage::Cancelled, _) => cancelled += 1,
                (_, Some(e)) if mine => errors.push(e),
                _ => {}
            }
        }
        if !errors.is_empty() {
            return json!({"success":!fresh.is_empty()||known>0||errors.len()+cancelled<todo.len(),"message":errors.join("; "),"skipped":fresh});
        }
        if cancelled == todo.len() && fresh.is_empty() && known == 0 {
            return json!({"success":false,"cancelled":true,"skipped":fresh});
        }
        json!({"success":true,"skipped":fresh})
    }
    /// One source after another. Returns when this one is done or cancelled.
    fn work(self: &Arc<Self>, desk: &Desk, id: i64, options: &Value) {
        let (url, generation) = {
            let s = self.state();
            let Some(j) = s.jobs.get(&id) else { return };
            (j.url.clone(), j.generation)
        };
        let fail = |e: Broken| self.fail(&url, generation, id, e);
        if let Some(p) = local(&url) {
            let p = p.display().to_string();
            let trusted = || desk.setting(TRUSTED).as_array().is_some_and(|l| l.iter().any(|t| *t == p.as_str()));
            if !trusted() {
                let ask = json!({"message":"Read this file as an EPG source?","detail":format!("{p}\n\nIPTVCraft will read the XMLTV guide data in this file. Only allow files you added yourself."),"buttons":["Allow","Cancel"],"defaultId":0,"cancelId":1});
                if desk.host("message", ask) != Some(json!(0)) {
                    return fail(REFUSED.into());
                }
                self.trust(desk, &p);
            }
        }
        {
            let mut s = self.state();
            loop {
                if s.off {
                    drop(s);
                    self.end(id, Stage::Done, None, None);
                    return;
                }
                if !s.jobs.get(&id).is_some_and(|j| j.stage == Stage::Waiting) {
                    return;
                }
                if s.line.front() == Some(&id) {
                    break;
                }
                s = self.turn.wait(s).unwrap_or_else(|e| e.into_inner());
            }
            if let Some(j) = s.jobs.get_mut(&id) {
                j.stage = Stage::Running;
                j.moved = Instant::now();
                j.last = message(&url, generation, Some(id), "loading", json!({"phase":"parsing","stats":{"totalChannels":0,"totalPrograms":0}}));
            }
        }
        let first = self.state().jobs.get(&id).map(|j| j.last.clone()).unwrap_or_default();
        self.tell(first);
        let (g, file, o, u) = (self.clone(), desk.file.clone(), options.clone(), url.clone());
        let run = std::thread::Builder::new().name("guide".into()).spawn(move || g.import(&file, &u, generation, id, &o));
        if run.is_err() {
            return fail("The guide cannot be read now".into());
        }
        // A source that hangs is given up. Its thread ends with the network timeout.
        let mut s = self.state();
        while let Some(j) = s.jobs.get(&id).filter(|j| matches!(j.stage, Stage::Running | Stage::Saving)) {
            let left = IDLE.saturating_sub(j.moved.elapsed());
            if left.is_zero() {
                drop(s);
                return fail("EPG fetch timed out after 300s without progress".into());
            }
            s = self.turn.wait_timeout(s, left).unwrap_or_else(|e| e.into_inner()).0;
        }
    }
    fn fail(&self, url: &str, generation: i64, id: i64, e: Broken) {
        let mut more = json!({"error":e.text});
        if let Some((c, h)) = e.code {
            more["errorCode"] = json!(c);
            more["errorHost"] = json!(h);
        }
        self.end(id, Stage::Done, Some(e.text), Some(message(url, generation, Some(id), "error", more)));
    }
    fn import(&self, file: &Path, url: &str, generation: i64, id: i64, options: &Value) {
        let Some(stop) = self.state().jobs.get(&id).map(|j| j.stop.clone()) else { return };
        let mut shown = Instant::now() - Duration::from_secs(1);
        let mut step = |phase: &str, channels: i64, programmes: i64, saved: Option<i64>| {
            if stop.load(SeqCst) {
                return false;
            }
            let mut s = self.state();
            let Some(j) = s.jobs.get_mut(&id) else { return false };
            j.moved = Instant::now();
            if saved == Some(-1) {
                j.stage = Stage::Saving;
                return true;
            }
            if phase == "saving" && saved.is_none() || phase == "parsing" && channels + programmes == 0 {
                return true;
            }
            let mut more = json!({"phase":phase,"stats":{"totalChannels":channels,"totalPrograms":programmes}});
            if let Some(n) = saved.filter(|n| *n >= 0) {
                more["committedPrograms"] = json!(n);
            }
            j.last = message(url, generation, Some(id), "loading", more);
            let last = j.last.clone();
            drop(s);
            if phase == "saving" || shown.elapsed() > Duration::from_millis(100) {
                shown = Instant::now();
                self.tell(last);
            }
            true
        };
        let done = (|| -> Result<(i64, i64), Broken> {
            let src = source(url, options)?;
            let db = Db::open(file).map_err(|e| e.message)?;
            db.exec(TEMP).map_err(|e| e.message)?;
            let mut i = Import { db, url, step: &mut step };
            let (channels, _) = i.read(src)?;
            Ok((channels, i.save(channels)?))
        })();
        match done {
            Ok((c, p)) => {
                let last = message(url, generation, Some(id), "complete", json!({"stats":{"totalChannels":c,"totalPrograms":p}}));
                self.end(id, Stage::Done, None, Some(last));
            }
            Err(e) => self.fail(url, generation, id, e),
        }
    }
    fn trust(&self, desk: &Desk, path: &str) {
        let mut l = desk.setting(TRUSTED).as_array().cloned().unwrap_or_default();
        if !l.iter().any(|t| *t == path) {
            l.push(json!(path));
            desk.keep(TRUSTED, json!(l));
        }
    }
    fn cancel(&self, url: &str, only: Option<i64>) {
        let url = url.trim();
        let mut s = self.state();
        let Some(j) = s.job(url).filter(|j| only.is_none_or(|o| o == j.id)) else { return };
        let (id, generation) = (j.id, j.generation);
        if j.stage == Stage::Saving {
            drop(s);
            self.finished(id);
            return;
        }
        if s.of(url) == generation {
            s.retire(url);
        }
        drop(s);
        self.end(id, Stage::Cancelled, None, Some(message(url, generation, Some(id), "cancelled", json!({}))));
    }
    /// Stops imports of one source or of all and waits for one that is just being saved.
    fn retire(&self, url: Option<&str>) {
        let hit: Vec<(i64, i64, String)> = {
            let mut s = self.state();
            match url {
                Some(u) => {
                    s.retire(u);
                    s.fetched.remove(u);
                }
                None => {
                    s.generation += 1;
                    s.all = s.generation;
                    s.fetched.clear();
                }
            }
            s.jobs.values().filter(|j| url.is_none_or(|u| u == j.url) && !matches!(j.stage, Stage::Done | Stage::Cancelled)).map(|j| (j.id, j.generation, j.url.clone())).collect()
        };
        for (id, generation, u) in hit {
            if self.state().jobs.get(&id).is_some_and(|j| j.stage == Stage::Saving) {
                self.finished(id);
            } else {
                self.end(id, Stage::Cancelled, None, Some(message(&u, generation, Some(id), "cancelled", json!({}))));
            }
        }
    }
    fn clear(&self, desk: &Desk, url: Option<&str>) -> R<()> {
        let url = url.map(str::trim);
        if url == Some("") {
            return Ok(());
        }
        let _one = self.clearing.lock();
        self.retire(url);
        let db = desk.writer()?;
        db.tx(|| match url {
            None => db.exec("DELETE FROM epg_programs;DELETE FROM epg_channel_names;DELETE FROM epg_channel_sources;DELETE FROM epg_channels;"),
            Some(u) => {
                restore(&db, u, None)?;
                let u = [json!(u)];
                for t in ["epg_programs", "epg_channel_names", "epg_channel_sources"] {
                    db.run(&format!("DELETE FROM {t} WHERE source_url=?"), &u)?;
                }
                db.run(ORPHANS, &u).map(|_| ())
            }
        })
    }
    /// Removes guides that no setting and no playlist asks for.
    fn reconcile(&self, desk: &Desk, urls: &Value) -> R<()> {
        let mut active: HashSet<String> = trimmed(urls).into_iter().collect();
        let mut have: Vec<String> = vec![];
        {
            let db = desk.reader()?;
            let done = |k: &str| db.one("SELECT value FROM app_state WHERE key=?", &[k.into()]).map(|v| v == "1");
            if !done("m3u-playlists-indexeddb-to-sqlite-v1")? && !(desk.paired().is_some() && done("source-sync-initialized")?) {
                return Err("EPG source reconciliation requires migrated playlists".into());
            }
            for l in db.list("SELECT epg_urls FROM playlists WHERE type LIKE 'm3u-%'", &[])? {
                let l: Value = l.as_str().filter(|t| !t.is_empty()).map_or(Ok(json!([])), serde_json::from_str)?;
                if !l.as_array().is_some_and(|l| l.iter().all(Value::is_string)) {
                    return Err("Invalid saved playlist EPG ownership".into());
                }
                active.extend(trimmed(&l));
            }
            for t in ["epg_channels", "epg_programs", "epg_channel_sources"] {
                have.extend(db.list(&format!("SELECT DISTINCT source_url FROM {t}"), &[])?.iter().filter_map(Value::as_str).map(String::from));
            }
        }
        have.extend(self.state().requested.iter().cloned());
        let mut seen = HashSet::new();
        have.retain(|u| !u.trim().is_empty() && !active.contains(u.trim()) && seen.insert(u.clone()));
        for u in &have {
            let generation = self.state().of(u.trim());
            self.tell(message(u, generation, None, "cancelled", json!({})));
        }
        for u in have {
            self.clear(desk, Some(&u))?;
            self.state().requested.remove(u.trim());
        }
        Ok(())
    }
}
/// Not empty, trimmed, with doubles.
fn trimmed_all(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).map(String::from).collect()
}
fn channels_list(db: &Db) -> R<Value> {
    let (mut order, mut names): (Vec<String>, HashMap<String, Vec<String>>) = Default::default();
    for sql in ["SELECT id,display_name FROM epg_channels ORDER BY display_name", "SELECT channel_id,display_name FROM epg_channel_names ORDER BY display_name"] {
        db.each(sql, &[], |c| {
            let l = names.entry(c.text(0).into()).or_insert_with(|| {
                order.push(c.text(0).into());
                vec![]
            });
            if !l.iter().any(|n| n == c.text(1)) {
                l.push(c.text(1).into());
            }
            Ok(true)
        })?;
    }
    let mut all: Vec<(String, String)> = order.into_iter().flat_map(|id| names.remove(&id).unwrap_or_default().into_iter().map(move |n| (id.clone(), n))).collect();
    all.sort_by(|a, b| when::compare(&a.1, &b.1).then_with(|| when::compare(&a.0, &b.0)));
    Ok(all.into_iter().map(|(id, n)| json!({"id":id,"displayName":n})).collect())
}
pub fn answer(desk: &Desk, channel: &str, a: &[Value]) -> R<Value> {
    let (g, v) = (&desk.guide, &a[0]);
    let done = || Ok(json!({"success":true}));
    let words = |v: &Value| -> Vec<String> { v.as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect() };
    // Asked under the names of the page, answered by the names of the guide.
    let resolved = |ids: &[String]| -> R<Vec<String>> {
        let m = mappings(&*desk.reader()?, ids)?;
        Ok(ids.iter().map(|i| m.get(i).unwrap_or(i).clone()).collect())
    };
    let back = |ids: Vec<String>, real: Vec<String>, mut found: HashMap<String, Value>| -> Value {
        let mut out = Map::new();
        for (i, r) in ids.into_iter().zip(real) {
            let v = found.get(&r).cloned().unwrap_or_default();
            out.insert(i, v);
        }
        found.clear();
        Value::Object(out)
    };
    Ok(match channel {
        "EPG_SET_ENABLED" | "EPG_RECONCILE_SOURCES" => {
            let on = if channel == "EPG_SET_ENABLED" { Some(*v != false) } else { v["epgEnabled"].as_bool() };
            if let Some(on) = on {
                g.state().off = !on;
                if !on {
                    g.retire(None);
                }
            }
            if channel == "EPG_SET_ENABLED" {
                return Ok(json!({"\u{1}craft":"u"}));
            }
            g.reconcile(desk, &v["urls"])?;
            return done();
        }
        "FETCH_EPG" => g.fetch(desk, &v["url"], &v["options"], false),
        "EPG_FORCE_FETCH" => {
            let (url, o) = if v.is_string() { (v, &Value::Null) } else { (&v["url"], &v["options"]) };
            g.fetch(desk, &json!([url]), o, true)
        }
        "EPG_CANCEL_FETCH" => {
            let url = if v.is_string() { v } else { &v["url"] };
            g.cancel(url.as_str().unwrap_or(""), v["importId"].as_i64());
            return done();
        }
        "EPG_CLEAR_ALL" => {
            g.clear(desk, None)?;
            return done();
        }
        "EPG_CLEAR_SOURCE" => {
            g.clear(desk, Some(&js_text(&v["sourceUrl"])))?;
            return done();
        }
        "EPG_CHECK_FRESHNESS" => {
            let (stale, fresh) = g.fresh(desk, v["urls"].as_array().map(Vec::as_slice).unwrap_or(&[]), v["maxAgeHours"].as_f64().unwrap_or(12.0));
            json!({"staleUrls":stale,"freshUrls":fresh})
        }
        "EPG_OPEN_FILE_DIALOG" => {
            let filters = json!([{"name":"XMLTV","extensions":["xml","gz","xz","xmltv"]},{"name":"All Files","extensions":["*"]}]);
            let p = desk.host("open", json!({"title":"IPTVCraft","initial":"","filters":filters})).and_then(|l| l[0].as_str().map(String::from));
            if let Some(p) = &p {
                g.trust(desk, p);
            }
            json!(p)
        }
        "GET_CHANNEL_PROGRAMS" => match channel_programs(&*desk.reader()?, &js_text(&v["channelId"]), &v["options"]) {
            Err(_) if v["options"]["rejectOnError"] == true => return Err("XMLTV schedule unavailable".into()),
            r => r.unwrap_or(json!([])),
        },
        "GET_CURRENT_PROGRAMS_BATCH" => {
            let ids = words(&v["channelIds"]);
            let real = resolved(&ids).unwrap_or_else(|_| ids.clone());
            let want = trimmed(&json!(real));
            let found = currents(&*desk.reader()?, &want, &v["options"]).unwrap_or_default();
            back(ids, real, found)
        }
        "EPG_GET_CHANNEL_METADATA" => {
            let ids = words(&v["channelIds"]);
            let real = resolved(&ids).unwrap_or_else(|_| ids.clone());
            let want = trimmed(&json!(real));
            let sources = trimmed(&v["options"]["sourceUrls"]);
            let index = indexed(&*desk.reader()?, &want, &sources).unwrap_or_default();
            let found = want.iter().filter_map(|k| index.find(k).map(|c| (k.clone(), json!({"id":c.id,"displayName":c.name,"iconUrl":c.icon})))).collect();
            back(ids, real, found)
        }
        "EPG_GET_CHANNELS" => json!({"channels":channels_list(&*desk.reader()?).unwrap_or(json!([])),"programs":[]}),
        "EPG_GET_PROGRAMS_FOR_CHANNELS" => {
            let ids = words(&v["channelIds"]);
            let real = resolved(&ids).unwrap_or_else(|_| ids.clone());
            let mut out = Map::new();
            if let Some(w) = window(v, real.clone(), 100) {
                let found = w.programs(&*desk.reader()?).unwrap_or_default();
                for (i, r) in ids.into_iter().zip(&real) {
                    if w.ids.iter().any(|x| x == r.trim()) {
                        out.insert(i, found.get(r.trim()).into_iter().flatten().map(|p| p.value.clone()).collect());
                    }
                }
            }
            Value::Object(out)
        }
        "EPG_GET_PROGRAM_COVERAGE" => {
            let ids = words(&v["channelIds"]);
            let real = resolved(&ids)?;
            let Some(w) = window(v, real.clone(), 2000) else { return Ok(json!([])) };
            let have = w.covered(&*desk.reader()?)?;
            let mut seen = HashSet::new();
            ids.into_iter().zip(real).filter(|(i, r)| have.contains(r.trim()) && seen.insert(i.clone())).map(|(i, _)| json!(i)).collect()
        }
        "EPG_MAPPING_GET" => json!(desk
            .reader()?
            .get("SELECT id,channel_key AS channelKey,epg_channel_id AS epgChannelId,playlist_id AS playlistId FROM epg_channel_mappings WHERE channel_key=? LIMIT 1", &[v["channelKey"].clone()])
            .unwrap_or(None)),
        "EPG_MAPPING_GET_BATCH" => json!(mappings(&*desk.reader()?, &words(&v["channelKeys"])).unwrap_or_default()),
        "EPG_MAPPING_SET" | "EPG_MAPPING_DELETE" => {
            let db = desk.writer()?;
            let r = if channel == "EPG_MAPPING_SET" {
                db.run("INSERT INTO epg_channel_mappings(channel_key,epg_channel_id,playlist_id) VALUES(?,?,?) ON CONFLICT(channel_key) DO UPDATE SET epg_channel_id=excluded.epg_channel_id,playlist_id=excluded.playlist_id,updated_at=datetime('now')", &[v["channelKey"].clone(), v["epgChannelId"].clone(), v["playlistId"].clone()])
            } else {
                db.run("DELETE FROM epg_channel_mappings WHERE channel_key=?", &[v["channelKey"].clone()])
            };
            json!({"success":r.is_ok()})
        }
        "EPG_CHANNEL_SEARCH" => {
            let t = js_text(&v["searchTerm"]);
            if !truthy(&v["searchTerm"]) || t.trim().is_empty() {
                return Ok(json!([]));
            }
            let like: String = t.trim().chars().flat_map(|c| matches!(c, '\\' | '%' | '_').then_some('\\').into_iter().chain([c])).collect();
            let limit = if v["limit"].is_null() { json!(50) } else { v["limit"].clone() };
            json!(desk.reader()?.all("SELECT id,display_name AS displayName,icon_url AS iconUrl FROM epg_channels WHERE display_name LIKE ?1 ESCAPE '\\' OR id LIKE ?1 ESCAPE '\\' ORDER BY display_name LIMIT ?2", &[json!(format!("%{like}%")), limit]).unwrap_or_default())
        }
        "DB_SEARCH_EPG_PROGRAMS" => {
            let t = js_text(v);
            if t.trim().is_empty() {
                return Ok(json!([]));
            }
            let limit = if a[1].is_null() { Some(50) } else { super::int(&a[1]) }.ok_or("Invalid EPG search limit")?;
            search(&*desk.reader()?, t.trim(), limit)?
        }
        _ => return Err(format!("unknown {channel}").into()),
    })
}
