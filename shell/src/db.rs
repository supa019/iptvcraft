//! Typed access to the library through the SQLite of Windows. One connection per user of it.
use serde_json::{json, Map, Value};
use std::{
    marker::PhantomData,
    cell::{Cell, RefCell},
    collections::HashMap,
    ffi::{c_char, c_void, CStr, CString},
    path::Path,
    ptr::{null, null_mut},
};
type Raw = *mut c_void;
type Func = unsafe extern "C" fn(Raw, i32, *mut Raw);
#[link(name = "winsqlite3")]
extern "C" {
    fn sqlite3_open_v2(file: *const c_char, db: *mut Raw, flags: i32, vfs: *const c_char) -> i32;
    fn sqlite3_close_v2(db: Raw) -> i32;
    fn sqlite3_errmsg(db: Raw) -> *const c_char;
    fn sqlite3_busy_timeout(db: Raw, ms: i32) -> i32;
    fn sqlite3_changes(db: Raw) -> i32;
    fn sqlite3_last_insert_rowid(db: Raw) -> i64;
    fn sqlite3_get_autocommit(db: Raw) -> i32;
    fn sqlite3_prepare_v2(db: Raw, sql: *const u8, n: i32, out: *mut Raw, tail: *mut *const u8) -> i32;
    fn sqlite3_step(s: Raw) -> i32;
    fn sqlite3_reset(s: Raw) -> i32;
    fn sqlite3_clear_bindings(s: Raw) -> i32;
    fn sqlite3_finalize(s: Raw) -> i32;
    fn sqlite3_bind_parameter_count(s: Raw) -> i32;
    fn sqlite3_bind_null(s: Raw, i: i32) -> i32;
    fn sqlite3_bind_int64(s: Raw, i: i32, v: i64) -> i32;
    fn sqlite3_bind_double(s: Raw, i: i32, v: f64) -> i32;
    fn sqlite3_bind_text(s: Raw, i: i32, v: *const u8, n: i32, free: isize) -> i32;
    fn sqlite3_column_count(s: Raw) -> i32;
    fn sqlite3_column_name(s: Raw, i: i32) -> *const c_char;
    fn sqlite3_column_type(s: Raw, i: i32) -> i32;
    fn sqlite3_column_int64(s: Raw, i: i32) -> i64;
    fn sqlite3_column_double(s: Raw, i: i32) -> f64;
    fn sqlite3_column_text(s: Raw, i: i32) -> *const u8;
    fn sqlite3_column_bytes(s: Raw, i: i32) -> i32;
    fn sqlite3_create_function_v2(
        db: Raw,
        name: *const c_char,
        args: i32,
        flags: i32,
        app: Raw,
        run: Option<Func>,
        step: Option<Func>,
        done: Option<unsafe extern "C" fn(Raw)>,
        drop: Option<unsafe extern "C" fn(Raw)>,
    ) -> i32;
    fn sqlite3_value_type(v: Raw) -> i32;
    fn sqlite3_value_text(v: Raw) -> *const u8;
    fn sqlite3_value_bytes(v: Raw) -> i32;
    fn sqlite3_result_double(c: Raw, v: f64);
    fn sqlite3_result_null(c: Raw);
    fn sqlite3_result_text(c: Raw, v: *const u8, n: i32, free: isize);
}
const COPY: isize = -1;

/// An error as the page knows it.
#[derive(Debug, Clone)]
pub struct Fail {
    pub name: &'static str,
    pub message: String,
}
impl From<&str> for Fail {
    fn from(s: &str) -> Self {
        Fail { name: "Error", message: s.into() }
    }
}
impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Self {
        Fail { name: "Error", message: e.to_string() }
    }
}
impl From<String> for Fail {
    fn from(message: String) -> Self {
        Fail { name: "Error", message }
    }
}
impl From<serde_json::Error> for Fail {
    fn from(e: serde_json::Error) -> Self {
        Fail { name: "SyntaxError", message: e.to_string() }
    }
}
pub type R<T> = Result<T, Fail>;
pub type Row = Map<String, Value>;

/// Numbers as JavaScript writes them: 5, not 5.0.
pub fn num(v: f64) -> Value {
    if v.fract() == 0.0 && v.abs() < 9e15 {
        json!(v as i64)
    } else {
        json!(v)
    }
}

pub struct Db {
    raw: Raw,
    kept: RefCell<HashMap<String, Raw>>,
    depth: Cell<u32>,
}
// SQLite runs in serialized mode and every owner keeps its connection behind a lock.
unsafe impl Send for Db {}
impl Drop for Db {
    fn drop(&mut self) {
        unsafe {
            for (_, s) in self.kept.borrow_mut().drain() {
                sqlite3_finalize(s);
            }
            sqlite3_close_v2(self.raw);
        }
    }
}
struct Use<'a>(PhantomData<&'a Db>, Raw, bool);
impl Drop for Use<'_> {
    fn drop(&mut self) {
        unsafe {
            if self.2 {
                sqlite3_reset(self.1);
                sqlite3_clear_bindings(self.1);
            } else {
                sqlite3_finalize(self.1);
            }
        }
    }
}
pub struct Cells(Raw);
impl Cells {
    pub fn int(&self, i: i32) -> i64 {
        unsafe { sqlite3_column_int64(self.0, i) }
    }
    pub fn null(&self, i: i32) -> bool {
        unsafe { sqlite3_column_type(self.0, i) == 5 }
    }
    pub fn text(&self, i: i32) -> &str {
        unsafe {
            let p = sqlite3_column_text(self.0, i);
            if p.is_null() {
                return "";
            }
            let b = std::slice::from_raw_parts(p, sqlite3_column_bytes(self.0, i) as usize);
            std::str::from_utf8(b).unwrap_or("")
        }
    }
    pub fn value(&self, i: i32) -> Value {
        match unsafe { sqlite3_column_type(self.0, i) } {
            1 => json!(self.int(i)),
            2 => num(unsafe { sqlite3_column_double(self.0, i) }),
            3 => Value::String(self.text(i).into()),
            _ => Value::Null,
        }
    }
}
impl Db {
    pub fn open(path: &Path) -> R<Self> {
        let name = CString::new(path.to_str().ok_or("path")?).map_err(|_| "path")?;
        let mut raw = null_mut();
        let code = unsafe { sqlite3_open_v2(name.as_ptr(), &mut raw, 2, null()) };
        let db = Db { raw, kept: Default::default(), depth: Cell::new(0) };
        if code != 0 {
            return Err("The library cannot be opened".into());
        }
        unsafe { sqlite3_busy_timeout(raw, 5000) };
        db.function(c"xmltv_legacy_epoch", epoch)?;
        db.function(c"epg_fold_channel_key", fold)?;
        db.exec("PRAGMA foreign_keys=ON;PRAGMA journal_mode=WAL;PRAGMA synchronous=NORMAL;PRAGMA cache_size=-8000;PRAGMA temp_store=MEMORY;PRAGMA mmap_size=268435456;")?;
        Ok(db)
    }
    fn function(&self, name: &CStr, f: Func) -> R<()> {
        // UTF-8, deterministic, usable in indexes.
        let code = unsafe {
            sqlite3_create_function_v2(self.raw, name.as_ptr(), 1, 1 | 0x800 | 0x200000, null_mut(), Some(f), None, None, None)
        };
        if code == 0 { Ok(()) } else { Err(self.fail()) }
    }
    fn fail(&self) -> Fail {
        let m = unsafe { CStr::from_ptr(sqlite3_errmsg(self.raw)) };
        Fail { name: "Error", message: m.to_string_lossy().into_owned() }
    }
    fn prepare(&self, sql: &[u8]) -> R<(Raw, usize)> {
        let (mut s, mut tail) = (null_mut(), null());
        let code = unsafe { sqlite3_prepare_v2(self.raw, sql.as_ptr(), sql.len() as i32, &mut s, &mut tail) };
        if code != 0 {
            #[cfg(debug_assertions)]
            eprintln!("SQL {}", String::from_utf8_lossy(sql));
            return Err(self.fail());
        }
        Ok((s, tail as usize - sql.as_ptr() as usize))
    }
    pub fn exec(&self, sql: &str) -> R<()> {
        let mut rest = sql.as_bytes();
        while !rest.is_empty() {
            let (s, used) = self.prepare(rest)?;
            rest = &rest[used..];
            if s.is_null() {
                continue;
            }
            let done = Use(PhantomData, s, false);
            loop {
                match unsafe { sqlite3_step(done.1) } {
                    100 => {}
                    101 => break,
                    _ => return Err(self.fail()),
                }
            }
        }
        Ok(())
    }
    fn statement(&self, sql: &str, args: &[Value]) -> R<Use<'_>> {
        let found = self.kept.borrow_mut().remove(sql);
        let s = match found {
            Some(s) => s,
            None => self.prepare(sql.as_bytes())?.0,
        };
        let held = Use(PhantomData, s, false);
        let count = unsafe { sqlite3_bind_parameter_count(s) } as usize;
        if count != args.len() {
            return Err("Wrong number of values".into());
        }
        for (i, v) in args.iter().enumerate() {
            let i = i as i32 + 1;
            let code = unsafe {
                match v {
                    Value::Null => sqlite3_bind_null(s, i),
                    Value::Bool(b) => sqlite3_bind_int64(s, i, *b as i64),
                    Value::Number(n) => match n.as_i64() {
                        Some(n) => sqlite3_bind_int64(s, i, n),
                        None => {
                            let f = n.as_f64().unwrap_or(0.0);
                            if f.fract() == 0.0 && f.abs() < 9e15 {
                                sqlite3_bind_int64(s, i, f as i64)
                            } else {
                                sqlite3_bind_double(s, i, f)
                            }
                        }
                    },
                    Value::String(t) => sqlite3_bind_text(s, i, t.as_ptr(), t.len() as i32, COPY),
                    _ => return Err("Unsupported value".into()),
                }
            };
            if code != 0 {
                return Err(self.fail());
            }
        }
        Ok(held)
    }
    fn keep(&self, sql: &str, held: Use) {
        let mut kept = self.kept.borrow_mut();
        // Lists with a varying number of values are not worth keeping.
        if sql.len() < 4000 && kept.len() < 80 && !kept.contains_key(sql) {
            let s = held.1;
            drop(Use(PhantomData, s, true));
            std::mem::forget(held);
            kept.insert(sql.into(), s);
        }
    }
    /// Calls `each` for every row until it returns false.
    pub fn each(&self, sql: &str, args: &[Value], mut each: impl FnMut(&Cells) -> R<bool>) -> R<()> {
        let s = self.statement(sql, args)?;
        loop {
            match unsafe { sqlite3_step(s.1) } {
                100 => {
                    if !each(&Cells(s.1))? {
                        break;
                    }
                }
                101 => break,
                _ => return Err(self.fail()),
            }
        }
        self.keep(sql, s);
        Ok(())
    }
    pub fn all(&self, sql: &str, args: &[Value]) -> R<Vec<Row>> {
        let mut out = vec![];
        let mut names: Vec<String> = vec![];
        self.each(sql, args, |c| {
            if names.is_empty() {
                names = columns(c);
            }
            out.push(names.iter().enumerate().map(|(i, n)| (n.clone(), c.value(i as i32))).collect());
            Ok(true)
        })?;
        Ok(out)
    }
    /// Rows as one JSON array, written without an intermediate tree.
    pub fn json(&self, sql: &str, args: &[Value], out: &mut Vec<u8>) -> R<usize> {
        let mut names: Vec<String> = vec![];
        let mut n = 0;
        out.push(b'[');
        self.each(sql, args, |c| {
            if names.is_empty() {
                names = columns(c).iter().map(|n| format!("{}:", Value::from(n.as_str()))).collect();
            }
            if n > 0 {
                out.push(b',');
            }
            n += 1;
            for (i, name) in names.iter().enumerate() {
                out.push(if i == 0 { b'{' } else { b',' });
                out.extend_from_slice(name.as_bytes());
                if unsafe { sqlite3_column_type(c.0, i as i32) } == 3 {
                    serde_json::to_writer(&mut *out, c.text(i as i32))?;
                } else {
                    serde_json::to_writer(&mut *out, &c.value(i as i32))?;
                }
            }
            out.push(b'}');
            Ok(true)
        })?;
        out.push(b']');
        Ok(n)
    }
    pub fn get(&self, sql: &str, args: &[Value]) -> R<Option<Row>> {
        let mut out = None;
        self.each(sql, args, |c| {
            out = Some(columns(c).into_iter().enumerate().map(|(i, n)| (n, c.value(i as i32))).collect());
            Ok(false)
        })?;
        Ok(out)
    }
    /// First column of the first row, Null without a row.
    pub fn one(&self, sql: &str, args: &[Value]) -> R<Value> {
        let mut out = Value::Null;
        self.each(sql, args, |c| {
            out = c.value(0);
            Ok(false)
        })?;
        Ok(out)
    }
    /// First column of all rows.
    pub fn list(&self, sql: &str, args: &[Value]) -> R<Vec<Value>> {
        let mut out = vec![];
        self.each(sql, args, |c| {
            out.push(c.value(0));
            Ok(true)
        })?;
        Ok(out)
    }
    /// Runs a change and returns the number of changed rows.
    pub fn run(&self, sql: &str, args: &[Value]) -> R<i64> {
        self.each(sql, args, |_| Ok(true))?;
        Ok(unsafe { sqlite3_changes(self.raw) } as i64)
    }
    pub fn last(&self) -> i64 {
        unsafe { sqlite3_last_insert_rowid(self.raw) }
    }
    /// All or nothing. Inner calls join the outer transaction through a savepoint.
    pub fn tx<T>(&self, work: impl FnOnce() -> R<T>) -> R<T> {
        let depth = self.depth.get();
        self.exec(&if depth == 0 { "BEGIN IMMEDIATE".into() } else { format!("SAVEPOINT s{depth}") })?;
        self.depth.set(depth + 1);
        let out = work();
        self.depth.set(depth);
        match out {
            Ok(v) => {
                if let Err(e) = self.exec(&if depth == 0 { "COMMIT".into() } else { format!("RELEASE s{depth}") }) {
                    if depth == 0 {
                        let _ = self.exec("ROLLBACK");
                    }
                    return Err(e);
                }
                Ok(v)
            }
            Err(e) => {
                if depth == 0 {
                    if unsafe { sqlite3_get_autocommit(self.raw) } == 0 {
                        let _ = self.exec("ROLLBACK");
                    }
                } else {
                    let _ = self.exec(&format!("ROLLBACK TO s{depth};RELEASE s{depth}"));
                }
                Err(e)
            }
        }
    }
}
fn columns(c: &Cells) -> Vec<String> {
    unsafe {
        (0..sqlite3_column_count(c.0))
            .map(|i| CStr::from_ptr(sqlite3_column_name(c.0, i)).to_string_lossy().into_owned())
            .collect()
    }
}
/// `?,?,?` for a list of values.
pub fn marks(n: usize) -> String {
    let mut s = "?,".repeat(n);
    s.pop();
    s
}
unsafe fn argument<'a>(args: *mut Raw) -> Option<&'a str> {
    let v = *args;
    if sqlite3_value_type(v) != 3 {
        return None;
    }
    let p = sqlite3_value_text(v);
    std::str::from_utf8(std::slice::from_raw_parts(p, sqlite3_value_bytes(v) as usize)).ok()
}
unsafe extern "C" fn epoch(c: Raw, _: i32, args: *mut Raw) {
    match argument(args).and_then(crate::when::guide) {
        Some(ms) => sqlite3_result_double(c, ms as f64 / 1000.0),
        None => sqlite3_result_null(c),
    }
}
unsafe extern "C" fn fold(c: Raw, _: i32, args: *mut Raw) {
    match argument(args) {
        Some(t) => {
            let t = t.to_lowercase();
            sqlite3_result_text(c, t.as_ptr(), t.len() as i32, COPY)
        }
        None => sqlite3_result_null(c),
    }
}
