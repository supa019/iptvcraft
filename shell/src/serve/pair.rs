//! Which devices may use the server: links and codes for new ones, the phone that approves a TV, and devices behind
//! Cloudflare Access.
use super::{
    app::Host,
    crypt::{hex, random, same, scrypt, seal, sha_hex, token, unhex, unseal, unurl64, url64, uuid},
    http::{plain, Req, Res},
    people::{place, Limit},
    store::{body, Q},
};
use crate::{
    db::{Db, R},
    desk::{js_text, truthy},
    when,
};
use serde_json::{json, Value};
use std::{collections::HashMap, sync::Mutex};
pub const TABLES: &str = "CREATE TABLE IF NOT EXISTS server_paired_devices (id TEXT PRIMARY KEY, name TEXT NOT NULL, token_digest TEXT NOT NULL UNIQUE, can_approve INTEGER NOT NULL DEFAULT 0, cloudflare INTEGER NOT NULL DEFAULT 0, revoked INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS server_pairing_settings (id INTEGER PRIMARY KEY CHECK(id = 1), password_hash TEXT NOT NULL);";
const LIFE: i64 = 300_000;
const MOST: usize = 100;
const COOKIE: &str = "__Host-iptvcraft-device=";
// Devices paired before the names changed.
const OLD_COOKIE: &str = "__Host-iptvnator-device=";
struct Invite {
    until: i64,
    origin: String,
    cloudflare: bool,
    approver: Option<String>,
}
struct Claim {
    invite: Option<String>,
    secret: String,
    name: String,
    code: String,
    until: i64,
    approved: bool,
}
#[derive(Default)]
struct Open {
    invites: HashMap<String, Invite>,
    claims: HashMap<String, Claim>,
    sessions: HashMap<String, i64>,
}
impl Open {
    fn prune(&mut self) {
        let now = when::now();
        self.invites.retain(|_, i| i.until > now);
        self.claims.retain(|_, c| c.until > now);
    }
    fn full(&self, spare: usize) -> bool {
        self.invites.len() + self.claims.len() + spare >= MOST
    }
    fn claim(&mut self, name: &str, invite: Option<String>) -> Value {
        let (id, secret) = (token(32), token(32));
        let code = format!("{:06}", u64::from_le_bytes(random()) % 1_000_000);
        let until = when::now() + LIFE;
        self.claims.insert(id.clone(), Claim { invite, secret: sha_hex(&secret), name: name.into(), code: code.clone(), until, approved: false });
        json!({"claimId":id,"claimSecret":secret,"confirmationCode":code,"expiresAt":when::iso(until)})
    }
    /// A request that a phone may see and approve.
    fn asked(&mut self, id: &str) -> Option<&mut Claim> {
        self.prune();
        self.claims.get_mut(id).filter(|c| c.invite.is_none() && !c.approved)
    }
    fn owns(&self, id: &Value, secret: &Value) -> bool {
        let (Some(id), Some(s)) = (short(id), short(secret)) else { return false };
        self.claims.get(id).is_some_and(|c| c.until > when::now() && same(c.secret.as_bytes(), sha_hex(s).as_bytes()))
    }
}
pub struct Pairing {
    open: Mutex<Open>,
    key: [u8; 32],
    asks: Limit,
    signs: Limit,
}
impl Default for Pairing {
    fn default() -> Self {
        Pairing { open: Default::default(), key: random(), asks: Default::default(), signs: Default::default() }
    }
}
fn short(v: &Value) -> Option<&str> {
    v.as_str().filter(|t| t.len() <= 128)
}
fn named(v: &Value) -> Option<&str> {
    v.as_str().map(str::trim).filter(|t| !t.is_empty() && t.encode_utf16().count() <= 80)
}
fn key_ok(t: &str) -> bool {
    t.len() == 43 && t.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
}
fn cookie<'a>(r: &'a Req, name: &str) -> &'a str {
    r.text("cookie").split(';').find_map(|p| p.trim().strip_prefix(name)).unwrap_or("")
}
/// `Bearer …`.
pub fn bearer(r: &Req) -> Option<&str> {
    let (k, t) = r.text("authorization").trim().split_once(' ')?;
    Some(t.trim()).filter(|t| k.eq_ignore_ascii_case("bearer") && !t.is_empty())
}
fn shown_key(r: &Req) -> Option<&str> {
    r.header("x-iptvcraft-device-key").or_else(|| r.header("x-iptvnator-device-key"))
}
fn kept_key(r: &Req) -> Option<&str> {
    [OLD_COOKIE, COOKIE].iter().map(|c| cookie(r, c)).find(|k| key_ok(k))
}
fn device_key(r: &Req) -> Option<&str> {
    shown_key(r).filter(|k| key_ok(k)).or_else(|| if shown_key(r).is_some() { None } else { kept_key(r) })
}
fn known(db: &Db, more: &str, v: &str) -> bool {
    db.one(&format!("SELECT EXISTS(SELECT 1 FROM server_paired_devices WHERE {more})"), &[json!(v)]).is_ok_and(|v| v == 1)
}
/// Whether a paired device shows its own token.
pub fn accepts(db: &Db, token: &str) -> bool {
    known(db, "token_digest=? AND cloudflare=0", &sha_hex(token))
}
fn cloudflare_state(db: &Db, key: &str) -> &'static str {
    match db.one("SELECT revoked FROM server_paired_devices WHERE token_digest=? AND cloudflare=1", &[json!(sha_hex(key))]) {
        Ok(v) if v == 0 => "active",
        Ok(Value::Null) | Err(_) => "unknown",
        _ => "revoked",
    }
}
fn cloudflare_error(state: &str) -> Res {
    let code = if state == "revoked" { "revoked" } else { "registration_required" };
    Res::json(403, &json!({"code":code})).with("x-iptvcraft-device-status", code).with("Cache-Control", "no-store")
}
impl Host {
    fn pairs(&self) -> std::sync::MutexGuard<'_, Open> {
        self.pairing.open.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// A browser behind Cloudflare Access keeps its key in a cookie that no script reads.
    pub fn cloudflare_page(&self, r: &Req, mut a: Res) -> Res {
        if kept_key(r).is_none() {
            a.headers.push(("Set-Cookie".into(), format!("{COOKIE}{}; Max-Age=31536000; Path=/; HttpOnly; Secure; SameSite=Lax", token(32))));
        }
        a
    }
    /// None when this device is registered.
    pub fn cloudflare_guard(&self, r: &Req) -> Option<Res> {
        let state = device_key(r).map_or("unknown", |k| cloudflare_state(&self.store.db(), k));
        (state != "active").then(|| cloudflare_error(state))
    }
    fn invite(&self, origin: &str, cloudflare: bool, approver: Option<String>) -> Res {
        let mut o = self.pairs();
        o.prune();
        if o.full(0) {
            return Res::new(429);
        }
        let (id, until) = (token(32), when::now() + LIFE);
        o.invites.insert(id.clone(), Invite { until, origin: origin.into(), cloudflare, approver });
        Res::json(201, &json!({"inviteId":id,"expiresAt":when::iso(until)}))
    }
    fn session(&self, password: &str) -> R<Option<String>> {
        let saved = self.store.db().one("SELECT password_hash FROM server_pairing_settings WHERE id=1", &[])?;
        let Some((salt, hash)) = saved.as_str().and_then(|t| t.split_once(':')) else { return Ok(None) };
        if !unhex(hash).is_some_and(|h| h.len() == 32 && same(&h, &scrypt(password.as_bytes(), salt.as_bytes(), 32))) {
            return Ok(None);
        }
        let mut o = self.pairs();
        let now = when::now();
        o.sessions.retain(|_, u| *u > now);
        if o.sessions.len() >= 100 {
            return Ok(None);
        }
        let (id, iv): ([u8; 32], [u8; 12]) = (random(), random());
        let Some((text, tag)) = seal(&self.pairing.key, &iv, b"", &id) else { return Ok(None) };
        o.sessions.insert(sha_hex(id), now + LIFE);
        Ok(Some(url64(&[&iv[..], &tag, &text].concat())))
    }
    fn signed_in(&self, r: &Req) -> bool {
        let t = cookie(r, "iptvcraft_pairing=");
        let Some(b) = unurl64(t).filter(|b| b.len() == 60 && url64(b) == t) else { return false };
        let Some(id) = unseal(&self.pairing.key, b[..12].try_into().unwrap(), b"", &b[28..], b[12..28].try_into().unwrap()) else { return false };
        self.pairs().sessions.get(&sha_hex(id)).is_some_and(|u| *u > when::now())
    }
    fn devices(&self, invite: Option<String>) -> R<Value> {
        let cloudflare = self.access.is_some();
        let rows = self.store.db().all("SELECT id,name,can_approve AS canApprove FROM server_paired_devices WHERE cloudflare=? AND revoked=0 ORDER BY rowid", &[json!(cloudflare as i32)])?;
        let mut o = self.pairs();
        o.prune();
        let mut v = json!({});
        if let (true, Some(i)) = (cloudflare, invite.filter(|i| key_ok(i))) {
            v["inviteActive"] = json!(o.invites.get(&i).is_some_and(|i| i.cloudflare));
        }
        let mut waiting: Vec<_> = if cloudflare { vec![] } else { o.claims.iter().collect() };
        waiting.sort_by_key(|c| c.1.until);
        v["pending"] = json!(waiting.iter().map(|(id, c)| json!({"claimId":id,"inviteId":c.invite,"name":c.name,"confirmationCode":c.code})).collect::<Vec<_>>());
        v["devices"] = json!(rows.into_iter().map(|mut d| {
            d["canApprove"] = json!(d["canApprove"] == 1);
            d
        }).collect::<Vec<_>>());
        Ok(v)
    }
    fn retract(&self, id: &str) {
        self.pairs().invites.retain(|_, i| i.approver.as_deref() != Some(id));
    }
    fn register(&self, r: &Req, b: &Value) -> Q<Res> {
        let Some(origin) = r.origin.as_deref().filter(|o| self.passed(r) && (shown_key(r).is_some() || r.header("origin") == Some(*o))) else { return Ok(Res::new(403)) };
        let invite = if b["inviteId"].is_null() { "" } else { b["inviteId"].as_str().unwrap_or("?") };
        let (Some(key), Some(name)) = (device_key(r), named(&b["name"])) else { return Ok(Res::new(400)) };
        if !invite.is_empty() && !key_ok(invite) {
            return Ok(Res::new(400));
        }
        if r.instance() != Some(&self.store.id) {
            return Ok(Res::new(409));
        }
        let db = self.store.db();
        let state = cloudflare_state(&db, key);
        let mut now = state;
        if !invite.is_empty() {
            let mut o = self.pairs();
            o.prune();
            let good = o.invites.get(invite).is_some_and(|i| i.cloudflare && i.origin == origin && i.approver.as_ref().map_or(true, |a| known(&db, "id=? AND cloudflare=1 AND revoked=0 AND can_approve=1", a)));
            if good {
                match state {
                    "revoked" => drop(db.run("UPDATE server_paired_devices SET revoked=0,name=? WHERE token_digest=? AND cloudflare=1", &[json!(name), json!(sha_hex(key))])?),
                    "unknown" => drop(db.run("INSERT INTO server_paired_devices(id,name,token_digest,cloudflare) VALUES(?,?,?,1)", &[json!(uuid()), json!(name), json!(sha_hex(key))])?),
                    _ => {}
                }
                o.invites.remove(invite);
                now = "active";
            }
        }
        Ok(if now == "active" { Res::new(204) } else { cloudflare_error(now) })
    }
    fn invite_device(&self, r: &Req) -> Res {
        let (Some(origin), Some(key)) = (r.origin.as_deref(), shown_key(r).filter(|k| key_ok(k))) else { return Res::new(403) };
        if !self.passed(r) {
            return Res::new(403);
        }
        if r.instance() != Some(&self.store.id) {
            return Res::new(409);
        }
        let (approver, state) = {
            let db = self.store.db();
            (db.one("SELECT id FROM server_paired_devices WHERE token_digest=? AND cloudflare=1 AND revoked=0 AND can_approve=1", &[json!(sha_hex(key))]).unwrap_or_default(), cloudflare_state(&db, key))
        };
        match approver.as_str() {
            Some(a) => self.invite(origin, true, Some(a.into())),
            None if state != "active" => cloudflare_error(state),
            None => Res::new(403),
        }
    }
    /// None when the address belongs to something else.
    pub fn pair(&self, r: &Req, path: &str) -> Option<Res> {
        let parts: Vec<String> = path.split('/').filter(|p| !p.is_empty()).map(|p| plain(p).unwrap_or_default()).collect();
        let p: Vec<&str> = parts.iter().map(String::as_str).collect();
        if !matches!(p.first(), Some(&"devices" | &"device-pairing")) {
            return None;
        }
        Some(self.paired(r, &p).unwrap_or_else(Res::from).with("Cache-Control", "no-store"))
    }
    fn paired(&self, r: &Req, p: &[&str]) -> Q<Res> {
        let what = if r.method == "POST" && p[0] == "device-pairing" && p.len() == 2 { p[1] } else { "" };
        let sent = body(r, 4 << 10);
        // One device that waits for its approval holds up no other.
        let own = what == "complete" && sent.as_ref().is_ok_and(|b| self.pairs().owns(&b["claimId"], &b["claimSecret"]));
        let who = if own { sent.as_ref().map(|b| format!("claim:{}", js_text(&b["claimId"]))).unwrap_or_default() } else { place(r.peer) };
        if !r.inside && self.pairing.asks.over(&who, 120) {
            return Ok(Res::text(429, "text/plain; charset=utf-8", "Too many requests, please try again later.").with("Retry-After", "60"));
        }
        let b = sent?;
        let cloudflare = self.access.is_some();
        let secure = |r: &Req| r.origin.is_some() && r.header("origin") == r.origin.as_deref();
        let admin = matches!(what, "browser-settings" | "invite" | "approve") || p[0] == "devices" || p[1..] == ["browser-settings"];
        if admin && !r.inside {
            return Ok(Res::new(403));
        }
        let changed = |n: usize| Res::new(if n > 0 { 204 } else { 404 });
        let id = short(&b["claimId"]).unwrap_or("");
        let shown = || Ok(self.pairs().asked(id).map_or_else(|| Res::new(404), |c| Res::json(200, &json!({"name":c.name,"confirmationCode":c.code}))));
        let allow = || Ok(Res::new(self.pairs().asked(id).map(|c| c.approved = true).map_or(404, |_| 204)));
        match (r.method.as_str(), p, what) {
            ("GET", ["device-pairing", "browser-settings"], _) => {
                let set = truthy(&self.store.db().one("SELECT 1 FROM server_pairing_settings WHERE id=1", &[])?);
                Ok(Res::json(200, &json!({"passwordConfigured":set})))
            }
            (_, _, "browser-settings") => {
                let v = &b["password"];
                if !(b.get("password").is_some_and(Value::is_null) || v.as_str().is_some_and(|t| (12..=128).contains(&t.encode_utf16().count()))) {
                    return Ok(Res::new(400));
                }
                match v.as_str() {
                    None => drop(self.store.db().run("DELETE FROM server_pairing_settings WHERE id=1", &[])?),
                    Some(t) => {
                        let salt = hex(&random::<16>());
                        let hash = hex(&scrypt(t.as_bytes(), salt.as_bytes(), 32));
                        self.store.db().run("INSERT OR REPLACE INTO server_pairing_settings(id,password_hash) VALUES(1,?)", &[json!(format!("{salt}:{hash}"))])?;
                    }
                }
                self.pairs().sessions.clear();
                Ok(Res::new(204))
            }
            (_, _, "start") => {
                let Some(name) = named(&b["name"]) else { return Ok(Res::new(400)) };
                let mut o = self.pairs();
                o.prune();
                if o.full(1) {
                    return Ok(Res::new(429));
                }
                let mut c = o.claim(name, None);
                let origin = self.origin().or(r.lan.clone());
                c["approvalUrl"] = json!(origin.map(|o| format!("{o}/approve-device/{}", js_text(&c["claimId"]))));
                Ok(Res::json(201, &c))
            }
            (_, _, "browser-session") => {
                if !secure(r) {
                    return Ok(Res::new(403));
                }
                if let Some(a) = self.pairing.signs.check(r, 10, json!({"message":"Too many requests, please try again later."})) {
                    return Ok(a);
                }
                let t = b["password"].as_str().filter(|t| (12..=128).contains(&t.encode_utf16().count()));
                let Some(s) = t.map_or(Ok(None), |t| self.session(t))? else { return Ok(Res::new(401)) };
                Ok(Res::new(204).with("Set-Cookie", format!("iptvcraft_pairing={s}; Max-Age=300; Path=/api/v1/device-pairing; HttpOnly; Secure; SameSite=Strict")))
            }
            (_, _, "browser-request" | "browser-approve") => {
                if !secure(r) {
                    return Ok(Res::new(403));
                }
                let request = what == "browser-request";
                if request && !truthy(&self.store.db().one("SELECT 1 FROM server_pairing_settings WHERE id=1", &[])?) {
                    return Ok(Res::new(409));
                }
                if !self.signed_in(r) {
                    return Ok(Res::new(401));
                }
                if request { shown() } else { allow() }
            }
            (_, _, "device-request" | "device-approve") => {
                if !bearer(r).is_some_and(|t| known(&self.store.db(), "token_digest=? AND can_approve=1 AND cloudflare=0", &sha_hex(t))) {
                    return Ok(Res::new(403));
                }
                if what == "device-request" { shown() } else { allow() }
            }
            (_, _, "invite") => {
                let old = (self.mode.is_empty() && b["origin"].is_null()).then_some("");
                let Some(o) = b["origin"].as_str().or(old).filter(|o| o.len() <= 2048 && (!cloudflare || self.origin().as_deref() == Some(*o))) else { return Ok(Res::new(400)) };
                Ok(self.invite(o, cloudflare, None))
            }
            (_, _, "cloudflare") if cloudflare => self.register(r, &b),
            (_, _, "cloudflare-invite") if cloudflare => Ok(self.invite_device(r)),
            (_, _, "claim") => {
                let (Some(i), Some(name)) = (short(&b["inviteId"]), named(&b["name"])) else { return Ok(Res::new(400)) };
                let mut o = self.pairs();
                o.prune();
                let from = r.origin.as_deref().or(r.lan.as_deref()).unwrap_or("");
                if !o.invites.get(i).is_some_and(|x| !x.cloudflare && (x.origin.is_empty() || x.origin == from)) {
                    return Ok(Res::new(404));
                }
                o.invites.remove(i);
                let mut c = o.claim(name, Some(i.into()));
                c.as_object_mut().map(|c| c.shift_remove("expiresAt"));
                Ok(Res::json(201, &c))
            }
            (_, _, "complete") => {
                if short(&b["claimId"]).is_none() || short(&b["claimSecret"]).is_none() {
                    return Ok(Res::new(400));
                }
                let mut o = self.pairs();
                o.prune();
                if !o.owns(&b["claimId"], &b["claimSecret"]) {
                    return Ok(Res::new(404));
                }
                if !o.claims.get(id).is_some_and(|c| c.approved) {
                    return Ok(Res::json(200, &json!({"status":"pending"})));
                }
                let Some(c) = o.claims.remove(id) else { return Ok(Res::new(404)) };
                drop(o);
                let t = token(32);
                self.store.db().run("INSERT INTO server_paired_devices(id,name,token_digest) VALUES(?,?,?)", &[json!(uuid()), json!(c.name), json!(sha_hex(&t))])?;
                Ok(Res::json(200, &json!({"status":"approved","token":t,"instanceId":self.store.id})))
            }
            (_, _, "approve") => {
                if short(&b["claimId"]).is_none() {
                    return Ok(Res::new(400));
                }
                let mut o = self.pairs();
                o.prune();
                Ok(Res::new(o.claims.get_mut(id).map(|c| c.approved = true).map_or(404, |_| 204)))
            }
            ("GET", ["devices"], _) => Ok(Res::json(200, &self.devices(r.arg("invite"))?)),
            ("PUT", ["devices", id, "approval"], _) => {
                let Some(on) = b["canApprove"].as_bool() else { return Ok(Res::new(400)) };
                if cloudflare && !on {
                    self.retract(id);
                }
                Ok(changed(self.store.db().run("UPDATE server_paired_devices SET can_approve=? WHERE id=? AND cloudflare=? AND revoked=0", &[json!(on as i32), json!(id), json!(cloudflare as i32)])? as usize))
            }
            ("DELETE", ["devices", id], _) => {
                if cloudflare {
                    self.retract(id);
                }
                let sql = if cloudflare { "UPDATE server_paired_devices SET revoked=1,can_approve=0 WHERE id=? AND cloudflare=1 AND revoked=0" } else { "DELETE FROM server_paired_devices WHERE id=? AND cloudflare=0" };
                Ok(changed(self.store.db().run(sql, &[json!(id)])? as usize))
            }
            _ => Ok(Res::new(404)),
        }
    }
}
