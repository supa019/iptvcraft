//! Profiles of a household with their PINs, and the transfer of a key for film data between devices.
use super::{
    crypt::{random, same, scrypt, token, unurl64, url64, uuid},
    http::{Req, Res},
    mine::{profile_id, scope},
    store::{body, fault, matches, no, Store, Q},
};
use crate::{
    db::{Db, Row},
    desk::{js_text, truthy},
    when,
};
use serde_json::{json, Value};
use std::{collections::HashMap, net::IpAddr, sync::Mutex};
/// Counts requests of one address in one minute.
#[derive(Default)]
pub struct Limit(Mutex<HashMap<String, (u32, i64)>>);
/// An address, for IPv6 the network it stands in.
pub fn place(ip: IpAddr) -> String {
    match ip {
        IpAddr::V6(a) => a.octets()[..7].iter().map(|b| format!("{b:02x}")).collect(),
        a => a.to_string(),
    }
}
impl Limit {
    pub fn over(&self, key: &str, most: u32) -> bool {
        let now = when::now();
        let mut m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if m.len() > 512 {
            m.retain(|_, v| v.1 > now);
        }
        let e = m.entry(key.into()).or_insert((0, now + 60_000));
        if e.1 <= now {
            *e = (0, now + 60_000);
        }
        e.0 += 1;
        e.0 > most
    }
    /// The answer for one who asks too often.
    pub fn check(&self, r: &Req, most: u32, v: Value) -> Option<Res> {
        self.over(&place(r.peer), most).then(|| Res::json(429, &v).with("Cache-Control", "no-store").with("Retry-After", "60"))
    }
}
const DEFAULT: &str = "default";
const MOST: usize = 12;
const COLOURS: [&str; 12] = ["#3b82f6", "#14b8a6", "#22c55e", "#f59e0b", "#f97357", "#e11d74", "#8b5cf6", "#dc2626", "#06b6d4", "#84cc16", "#64748b", "#92400e"];
#[derive(Default)]
struct Tries {
    at: Vec<i64>,
    until: i64,
}
#[derive(Default)]
pub struct Pins {
    tries: Mutex<HashMap<String, Tries>>,
    limit: Limit,
}
fn pin_ok(t: &str) -> bool {
    (4..=8).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit())
}
fn pin_hash(pin: &str) -> String {
    let salt: [u8; 16] = random();
    format!("scrypt:16384:8:1:{}:{}", url64(&salt), url64(&scrypt(pin.as_bytes(), &salt, 32)))
}
fn pin_fits(pin: &str, saved: &str) -> bool {
    let p: Vec<&str> = saved.split(':').collect();
    let ["scrypt", "16384", "8", "1", salt, key] = p[..] else { return false };
    let (Some(salt), Some(key)) = (unurl64(salt), unurl64(key)) else { return false };
    key.len() == 32 && same(&scrypt(pin.as_bytes(), &salt, 32), &key)
}
fn shown(r: &Row) -> Value {
    let mut p = json!({"id":r["id"],"scope":format!("profile:{}", js_text(&r["id"])),"name":r["name"],"colour":r["colour"]});
    if truthy(&r["emoji"]) {
        p["emoji"] = r["emoji"].clone();
    }
    p["hasPin"] = json!(truthy(&r["pin_hash"]));
    p["kids"] = json!(truthy(&r["kids"]));
    p["sortOrder"] = r["sort_order"].clone();
    p
}
/// A single picture character, which may be made of several.
fn emoji(t: &str) -> bool {
    let c: Vec<u32> = t.chars().map(|c| c as u32).collect();
    let picture = |c: u32| matches!(c, 0xA9 | 0xAE | 0x203C | 0x2049 | 0x2122 | 0x2139 | 0x2190..=0x21FF | 0x2300..=0x23FF | 0x24C2 | 0x25A0..=0x27BF | 0x2934 | 0x2935 | 0x2B00..=0x2BFF | 0x3030 | 0x303D | 0x3297 | 0x3299 | 0x1F000..=0x1F1E5 | 0x1F200..=0x1F3FA | 0x1F400..=0x1FAFF);
    let flag = |c: u32| (0x1F1E6..=0x1F1FF).contains(&c);
    let add = |c: u32| matches!(c, 0xFE0E | 0xFE0F | 0x20E3 | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F);
    if c.is_empty() || t.encode_utf16().count() > 32 {
        return false;
    }
    if c.len() == 2 && c.iter().all(|c| flag(*c)) || c.len() == 1 && flag(c[0]) {
        return true;
    }
    // A digit, # or * inside a key.
    if c.last() == Some(&0x20E3) {
        return c.len() <= 3 && matches!(c[0], 0x23 | 0x2A | 0x30..=0x39) && c[1..].iter().all(|c| add(*c));
    }
    c.split(|c| *c == 0x200D).all(|p| p.first().is_some_and(|c| picture(*c)) && p[1..].iter().all(|c| add(*c)))
}
impl Store {
    fn person(db: &Db, id: &str) -> Q<Option<Row>> {
        Ok(db.get("SELECT id,name,colour,emoji,pin_hash,kids,sort_order FROM server_profiles WHERE id=? AND household_id='default'", &[id.into()])?)
    }
    fn first_person(db: &Db) -> Q<Value> {
        let mut p = match Store::person(db, DEFAULT)? {
            Some(r) => shown(&r),
            None => json!({"id":DEFAULT,"scope":"shared","name":"Default","colour":COLOURS[0],"hasPin":false,"kids":false}),
        };
        p["scope"] = json!("shared");
        p["sortOrder"] = json!(-1);
        Ok(p)
    }
    fn people(db: &Db) -> Q<Vec<Value>> {
        let mut l = vec![Store::first_person(db)?];
        l.extend(db.all("SELECT id,name,colour,emoji,pin_hash,kids,sort_order FROM server_profiles WHERE household_id='default' AND id!='default' ORDER BY sort_order,created_at", &[])?.iter().map(shown));
        Ok(l)
    }
    fn found(db: &Db, id: &str) -> Q<Value> {
        if id == DEFAULT {
            return Store::first_person(db);
        }
        Store::person(db, id)?.map(|r| shown(&r)).ok_or_else(|| fault(404, "profile_missing", "The profile does not exist."))
    }
    fn pin_of(db: &Db, id: &str) -> Q<Option<String>> {
        Ok(Store::person(db, id)?.and_then(|r| r["pin_hash"].as_str().map(String::from)))
    }
    fn home(db: &Db) -> Q<(bool, i64)> {
        Ok(db.get("SELECT enabled,revision FROM server_profile_households WHERE household_id='default'", &[])?.map_or((false, 0), |r| (truthy(&r["enabled"]), r["revision"].as_i64().unwrap_or(0))))
    }
    fn touch(db: &Db) -> crate::db::R<i64> {
        db.run("INSERT INTO server_profile_households(household_id,revision,updated_at) VALUES('default',1,?) ON CONFLICT(household_id) DO UPDATE SET revision=revision+1,updated_at=excluded.updated_at", &[json!(when::iso_now())]).map(|n| n as i64)
    }
    /// Whether a personal scope may be used now.
    pub fn requires_scope(&self, db: &Db, s: &Value) -> Q<()> {
        if s.is_null() || s == "shared" {
            return Ok(());
        }
        if !Store::home(db)?.0 {
            return no(409, "profiles_disabled", "Profiles are turned off for this household.");
        }
        let id = scope(s).and_then(|s| Some(s.as_str()?.strip_prefix("profile:")?.to_string()));
        match id {
            Some(id) if Store::person(db, &id)?.is_some() => Ok(()),
            _ => no(409, "profile_missing", "The profile no longer exists."),
        }
    }
    fn try_pin(&self, id: &str, pin: &Value, saved: &str) -> Q<()> {
        if pin.is_null() {
            return no(403, "pin_required", "This profile has a PIN. Send it as currentPin.");
        }
        // One at a time, so nobody gets more tries by asking in parallel.
        let mut all = self.pins.tries.lock().unwrap_or_else(|e| e.into_inner());
        let now = when::now();
        let t = all.entry(id.into()).or_default();
        if t.until > now {
            let mut f = fault(429, "pin_locked", "Too many wrong PINs. Try again shortly.");
            f.wait = Some((t.until - now + 999) / 1000);
            return Err(f);
        }
        if t.until > 0 {
            t.at.clear();
            t.until = 0;
        }
        t.at.retain(|a| *a > now - 900_000);
        if pin.as_str().is_some_and(|p| pin_ok(p) && pin_fits(p, saved)) {
            all.remove(id);
            return Ok(());
        }
        t.at.push(when::now());
        if t.at.len() >= 5 {
            t.until = when::now() + 30_000;
        }
        no(403, "wrong_pin", "Wrong PIN.")
    }
    pub(super) fn profiles(&self, r: &Req, p: &[&str]) -> Option<Q<Res>> {
        const SHOW: &str = "ETag, Retry-After";
        let named = |v: &Value| {
            let t = v.as_str().unwrap_or("").trim();
            if t.is_empty() || t.encode_utf16().count() > 32 || t.chars().any(|c| c.is_ascii_control()) { no(400, "invalid_profile_name", "A profile name has 1 to 32 characters.") } else { Ok(t.to_string()) }
        };
        let coloured = |v: Option<&Value>| {
            let Some(v) = v else { return Ok(None) };
            let t = v.as_str().unwrap_or("").to_lowercase();
            if t.len() == 7 && t.starts_with('#') && t[1..].bytes().all(|b| b.is_ascii_hexdigit()) { Ok(Some(t)) } else { no(400, "invalid_profile_colour", "A profile colour is #rrggbb.") }
        };
        let pictured = |v: Option<&Value>| match v {
            None => Ok(None),
            Some(Value::Null) => Ok(Some(Value::Null)),
            Some(v) if v.as_str().is_some_and(emoji) => Ok(Some(v.clone())),
            _ => no(400, "invalid_profile_emoji", "A profile emoji is a single emoji."),
        };
        let pinned = |v: Option<&Value>| match v {
            None => Ok(None),
            Some(Value::String(s)) if pin_ok(s) => Ok(Some(s.clone())),
            _ => no(400, "invalid_pin", "A PIN has 4 to 8 digits."),
        };
        let child = |v: Option<&Value>| match v {
            None => Ok(None),
            Some(Value::Bool(b)) => Ok(Some(*b)),
            _ => no(400, "invalid_body", "kids is true or false."),
        };
        let no_both = |kids: bool, pin: bool| if kids && pin { no(400, "kids_profile_pin", "A kids profile uses the parental lock, not a profile PIN.") } else { Ok(()) };
        let list = |db: &Db| {
            let (on, n) = Store::home(db)?;
            let tag = format!("\"profiles-{n}\"");
            let same = matches!(r.method.as_str(), "GET" | "HEAD") && matches(r.header("if-none-match"), &tag);
            let a = if same { Res::new(304) } else { Res::json(200, &json!({"enabled":on,"revision":n,"profiles":Store::people(db)?})) };
            Ok(a.with("ETag", tag).with("Cache-Control", "no-cache"))
        };
        let free = |db: &Db, name: &str, but: &str| {
            let n = name.to_lowercase();
            if Store::people(db)?.iter().any(|p| p["id"] != but && js_text(&p["name"]).to_lowercase() == n) { no(409, "profile_name_taken", "Another profile already has this name.") } else { Ok(()) }
        };
        let room = |db: &Db, name: &str| {
            if Store::people(db)?.len() >= MOST {
                return no(409, "profile_limit", "A household has at most 12 profiles.");
            }
            free(db, name, "")
        };
        let work = || {
            self.verified(r, "Verify the server identity before changing profiles.")?;
            let b = body(r, 4 << 10)?;
            let object = || if b.is_object() { Ok(()) } else { no(400, "invalid_body", "Expected a JSON object.") };
            let post = r.method == "POST";
            let asks = b.get("pin").is_some() || b.get("currentPin").is_some();
            if post && p.len() == 2 || asks && matches!(r.method.as_str(), "POST" | "PATCH" | "DELETE") {
                if let Some(a) = self.pins.limit.check(r, 30, json!({"code":"pin_rate_limited","message":"Too many PIN attempts. Try again shortly."})) {
                    return Ok(a);
                }
            }
            match (r.method.as_str(), p) {
                ("GET" | "HEAD", []) => list(&self.db()),
                ("PATCH", []) => {
                    object()?;
                    let Some(on) = b["enabled"].as_bool() else { return no(400, "invalid_profiles_setting", "Expected { enabled: boolean }.") };
                    let db = self.db();
                    if Store::home(&db)?.0 != on {
                        db.run("INSERT INTO server_profile_households(household_id,enabled,revision,updated_at) VALUES('default',?,1,?) ON CONFLICT(household_id) DO UPDATE SET enabled=excluded.enabled,revision=revision+1,updated_at=excluded.updated_at", &[json!(on as i32), json!(when::iso_now())])?;
                    }
                    list(&db)
                }
                ("PUT", ["order"]) => {
                    object()?;
                    let ids: Option<Vec<&str>> = b["ids"].as_array().filter(|l| l.len() <= MOST).and_then(|l| l.iter().map(Value::as_str).collect());
                    let Some(ids) = ids else { return no(400, "invalid_profile_order", "Expected { ids: string[] }.") };
                    let ids = ids.strip_prefix(&[DEFAULT]).unwrap_or(&ids);
                    let db = self.db();
                    let mut have: Vec<String> = Store::people(&db)?.iter().skip(1).map(|p| js_text(&p["id"])).collect();
                    let mut want: Vec<String> = ids.iter().map(|i| i.to_string()).collect();
                    have.sort();
                    want.sort();
                    if have != want {
                        return no(409, "profile_order_mismatch", "Send every profile id once; the list may be out of date.");
                    }
                    db.tx(|| {
                        for (i, id) in ids.iter().enumerate() {
                            db.run("UPDATE server_profiles SET sort_order=? WHERE household_id='default' AND id=?", &[json!(i), json!(id)])?;
                        }
                        Store::touch(&db).map(drop)
                    })?;
                    list(&db)
                }
                ("POST", []) => {
                    object()?;
                    let name = named(&b["name"])?;
                    let (colour, picture, pin, kids) = (coloured(b.get("colour"))?, pictured(b.get("emoji"))?, pinned(b.get("pin"))?, child(b.get("kids"))?.unwrap_or(false));
                    no_both(kids, pin.is_some())?;
                    room(&self.db(), &name)?;
                    let hash = pin.as_deref().map(pin_hash);
                    let db = self.db();
                    room(&db, &name)?;
                    let (id, now) = (uuid(), json!(when::iso_now()));
                    let order = db.one("SELECT coalesce(max(sort_order),-1)+1 FROM server_profiles WHERE household_id='default' AND id!='default'", &[])?;
                    let used: Vec<String> = Store::people(&db)?.iter().map(|p| js_text(&p["colour"])).collect();
                    let colour = colour.unwrap_or_else(|| COLOURS.iter().find(|c| !used.iter().any(|u| u == *c)).unwrap_or(&COLOURS[order.as_u64().unwrap_or(0) as usize % 12]).to_string());
                    db.tx(|| {
                        db.run("INSERT INTO server_profiles(id,household_id,name,colour,emoji,pin_hash,kids,sort_order,created_at,updated_at) VALUES(?,'default',?,?,?,?,?,?,?,?)", &[json!(id), json!(name), json!(colour), picture.clone().unwrap_or_default(), json!(hash), json!(kids as i32), order.clone(), now.clone(), now.clone()])?;
                        Store::touch(&db).map(drop)
                    })?;
                    Ok(Res::json(201, &Store::found(&db, &id)?))
                }
                ("PATCH", [id]) => {
                    let had = Store::found(&self.db(), id)?;
                    object()?;
                    let name = b.get("name").map(named).transpose()?;
                    let (colour, picture) = (coloured(b.get("colour"))?, pictured(b.get("emoji"))?);
                    let change = b.get("pin");
                    let pin = change.filter(|p| !p.is_null()).map_or(Ok(None), |p| pinned(Some(p)))?;
                    let kids = child(b.get("kids"))?;
                    if kids == Some(true) && *id == DEFAULT {
                        return no(400, "default_profile_kids", "The Default profile cannot be a kids profile.");
                    }
                    let saved = Store::pin_of(&self.db(), id)?;
                    let both = |had: &Value, saved: &Option<String>| no_both(kids.unwrap_or(had["kids"] == true), if change.is_some() { pin.is_some() } else { saved.is_some() });
                    both(&had, &saved)?;
                    if let (true, Some(s)) = (change.is_some(), &saved) {
                        self.try_pin(id, &b["currentPin"], s)?;
                    }
                    let hash = pin.as_deref().map(pin_hash);
                    let db = self.db();
                    let had = Store::found(&db, id)?;
                    let now_saved = Store::pin_of(&db, id)?;
                    if change.is_some() && now_saved != saved {
                        return no(409, "pin_changed", "The PIN changed in the meantime. Try again.");
                    }
                    both(&had, &now_saved)?;
                    if let Some(n) = &name {
                        free(&db, n, id)?;
                    }
                    let now = json!(when::iso_now());
                    let set = [json!(id), json!(name.unwrap_or_else(|| js_text(&had["name"]))), json!(colour.unwrap_or_else(|| js_text(&had["colour"]))), picture.unwrap_or_else(|| had["emoji"].clone()), json!(if change.is_some() { hash } else { now_saved }), json!(kids.unwrap_or(had["kids"] == true) as i32), had["sortOrder"].clone(), now.clone(), now];
                    db.tx(|| {
                        db.run("INSERT INTO server_profiles(id,household_id,name,colour,emoji,pin_hash,kids,sort_order,created_at,updated_at) VALUES(?,'default',?,?,?,?,?,?,?,?) ON CONFLICT(household_id,id) DO UPDATE SET name=excluded.name,colour=excluded.colour,emoji=excluded.emoji,pin_hash=excluded.pin_hash,kids=excluded.kids,updated_at=excluded.updated_at", &set)?;
                        Store::touch(&db).map(drop)
                    })?;
                    Ok(Res::json(200, &Store::found(&db, id)?))
                }
                ("DELETE", [id]) => {
                    if *id == DEFAULT {
                        return no(400, "default_profile", "The Default profile cannot be deleted.");
                    }
                    if !b.is_null() {
                        object()?;
                    }
                    Store::found(&self.db(), id)?;
                    let saved = Store::pin_of(&self.db(), id)?;
                    if let Some(s) = &saved {
                        self.try_pin(id, &b["currentPin"], s)?;
                    }
                    let db = self.db();
                    if Store::pin_of(&db, id)? != saved {
                        return no(409, "pin_changed", "The PIN changed in the meantime. Try again.");
                    }
                    if !profile_id(id) {
                        Store::found(&db, "")?;
                    }
                    let s = [json!(format!("profile:{id}"))];
                    db.tx(|| {
                        db.run("DELETE FROM server_profiles WHERE household_id='default' AND id=?", &[json!(id)])?;
                        for (t, w) in [("activity_server_states", "address,'$.scope'"), ("activity_server_receipts", "receipt_key,'$[1]'"), ("favorite_server_states", "address,'$.scope'"), ("favorite_server_receipts", "receipt_key,'$[1]'"), ("history_server_states", "scope_key,'$[4]'"), ("history_server_receipts", "scope_key,'$[4]'")] {
                            db.run(&format!("DELETE FROM {t} WHERE json_extract({w})=?"), &s)?;
                        }
                        Store::touch(&db).map(drop)
                    })?;
                    self.pins.tries.lock().unwrap_or_else(|e| e.into_inner()).remove(*id);
                    Ok(Res::new(204))
                }
                ("POST", [id, "unlock"]) => {
                    Store::found(&self.db(), id)?;
                    object()?;
                    let saved = Store::pin_of(&self.db(), id)?;
                    if let Some(s) = saved {
                        self.try_pin(id, &b["pin"], &s)?;
                        if Store::pin_of(&self.db(), id)? != Some(s) {
                            return no(403, "wrong_pin", "Wrong PIN.");
                        }
                    }
                    Ok(Res::json(200, &json!({"unlocked":true})))
                }
                _ => no(404, "not_found", "Not found."),
            }
        };
        let mut a = work().unwrap_or_else(Res::from);
        a.default("Cache-Control", "no-store");
        a.set("Access-Control-Expose-Headers", SHOW);
        Some(Ok(a))
    }
}
#[derive(Default)]
struct Transfer {
    receiver: String,
    sender: String,
    until: i64,
    key: Option<String>,
}
#[derive(Default)]
pub struct Transfers {
    open: Mutex<Vec<Transfer>>,
    starts: Limit,
    codes: Limit,
}
const LETTERS: &[u8] = b"23456789ABCDEFGHJKMNPQRSTVWXYZ";
/// Letters that nobody confuses.
pub fn letters(n: usize) -> String {
    let mut o = String::new();
    while o.len() < n {
        // Values above the last whole round would make some letters more likely.
        o.extend(random::<16>().iter().filter(|b| **b < 240).map(|b| LETTERS[*b as usize % 30] as char));
    }
    o[..n].into()
}
impl Store {
    pub(super) fn transfer(&self, r: &Req) -> Option<Q<Res>> {
        if r.method != "POST" {
            return Some(no(404, "not_found", "Not found."));
        }
        const LIFE: i64 = 300_000;
        let work = || {
            self.verified(r, "The server identity changed.")?;
            let b = body(r, 4 << 10)?;
            let (what, t) = (b["action"].as_str().unwrap_or(""), b["transferToken"].as_str().unwrap_or(""));
            let code = t.len() == 4 && t.bytes().all(|b| LETTERS.contains(&b));
            let long = t.len() == 32 && t.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b));
            let sender = matches!(what, "check" | "send");
            let busy = json!({"code":"transfer_busy"});
            let over = if what == "start" { self.keys.starts.check(r, 6, busy) } else if sender && code { self.keys.codes.check(r, 12, busy) } else { None };
            if let Some(a) = over {
                return Ok(a);
            }
            let mut l = self.keys.open.lock().unwrap_or_else(|e| e.into_inner());
            l.retain(|s| s.until > when::now());
            if what == "start" {
                if l.len() >= 32 {
                    return no(429, "transfer_busy", "Too many transfers. Try again shortly.");
                }
                let make = || if b["codeFormat"] == "short" { letters(4) } else { token(24) };
                let mut s = make();
                while l.iter().any(|x| x.sender == s) {
                    s = make();
                }
                let n = Transfer { receiver: token(24), sender: s, until: when::now() + LIFE, key: None };
                let v = json!({"receiverToken":n.receiver,"senderToken":n.sender,"expiresInMs":LIFE});
                l.push(n);
                return Ok(Res::json(201, &v));
            }
            let at = (long || sender && code).then(|| l.iter().position(|s| same(if sender { s.sender.as_bytes() } else { s.receiver.as_bytes() }, t.as_bytes()))).flatten();
            let Some(at) = at else { return no(410, "transfer_closed", "This transfer code is invalid, expired or already used.") };
            Ok(Res::json(200, &match what {
                "check" | "status" => json!({"status":if l[at].key.is_some() { "ready" } else { "waiting" }}),
                "send" if l[at].key.is_some() => return no(409, "transfer_used", "A key has already been sent."),
                "send" => {
                    let k = b["apiKey"].as_str().filter(|k| !k.is_empty() && k.len() <= 2048 && k.bytes().all(|b| (b'!'..=b'~').contains(&b)));
                    let Some(k) = k else { return no(400, "invalid_transfer", "Invalid transfer request.") };
                    l[at].key = Some(k.into());
                    json!({"status":"ready"})
                }
                "claim" => {
                    if l[at].key.is_none() {
                        return no(409, "transfer_waiting", "No key has been sent yet.");
                    }
                    json!({"apiKey":l.remove(at).key})
                }
                "cancel" => {
                    l.remove(at);
                    json!({"status":"cancelled"})
                }
                _ => return no(400, "invalid_transfer", "Invalid transfer request."),
            }))
        };
        Some(Ok(work().unwrap_or_else(Res::from).with("Cache-Control", "no-store")))
    }
}
#[test]
fn people() {
    assert!(emoji("😀") && emoji("👨‍👩‍👧") && emoji("🇩🇪") && emoji("1️⃣") && emoji("👍🏽"));
    assert!(!emoji("a") && !emoji("😀😀") && !emoji("") && !emoji("1"));
    assert!(pin_fits("4826", &pin_hash("4826")) && !pin_fits("4827", &pin_hash("4826")));
    assert_eq!(letters(4).len(), 4);
}
