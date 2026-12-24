//! Dates as the pinned desktop code reads and writes them.
use std::{
    sync::OnceLock,
    time::{SystemTime, UNIX_EPOCH},
};
const DAY: i64 = 86_400_000;
pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}
/// Days since 1970 of a calendar date, None when the date does not exist.
fn days(y: i64, m: i64, d: i64) -> Option<i64> {
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let long = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if !(1..=12).contains(&m) || d < 1 || d > long[m as usize - 1] {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let of = y - era * 400;
    let day = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    Some(era * 146_097 + of * 365 + of / 4 - of / 100 + day - 719_468)
}
/// Year, month, day, hour, minute, second and millisecond in UTC.
pub fn parts(ms: i64) -> [i64; 7] {
    let (z, t) = (ms.div_euclid(DAY) + 719_468, ms.rem_euclid(DAY));
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    [y, m, doy - (153 * mp + 2) / 5 + 1, t / 3_600_000, t / 60_000 % 60, t / 1000 % 60, t % 1000]
}
/// 2026-12-23T10:00:00.000Z
pub fn iso(ms: i64) -> String {
    let [y, m, d, h, n, s, f] = parts(ms);
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{n:02}:{s:02}.{f:03}Z")
}
pub fn iso_now() -> String {
    iso(now())
}
struct Read<'a>(&'a [u8]);
impl Read<'_> {
    fn number(&mut self, n: usize) -> Option<i64> {
        let t = self.0.get(..n)?;
        if !t.iter().all(u8::is_ascii_digit) {
            return None;
        }
        self.0 = &self.0[n..];
        Some(t.iter().fold(0, |a, b| a * 10 + (b - b'0') as i64))
    }
    fn next(&mut self, c: u8) -> Option<()> {
        let ok = self.0.first() == Some(&c);
        if ok {
            self.0 = &self.0[1..];
        }
        ok.then_some(())
    }
}
/// Now as 20260131-235959 in local time.
pub fn local_stamp() -> String {
    use windows_sys::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::GetLocalTime};
    let mut t: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut t) };
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}
fn local_offset(ms: i64) -> i64 {
    use windows_sys::Win32::{Foundation::SYSTEMTIME, System::Time::TzSpecificLocalTimeToSystemTime};
    let p = parts(ms);
    let t = SYSTEMTIME {
        wYear: p[0] as u16,
        wMonth: p[1] as u16,
        wDayOfWeek: 0,
        wDay: p[2] as u16,
        wHour: p[3] as u16,
        wMinute: p[4] as u16,
        wSecond: p[5] as u16,
        wMilliseconds: p[6] as u16,
    };
    let mut u = t;
    if unsafe { TzSpecificLocalTimeToSystemTime(std::ptr::null(), &t, &mut u) } == 0 {
        return 0;
    }
    let utc = days(u.wYear as i64, u.wMonth as i64, u.wDay as i64).unwrap_or(0) * DAY
        + (u.wHour as i64 * 3600 + u.wMinute as i64 * 60 + u.wSecond as i64) * 1000
        + u.wMilliseconds as i64;
    ms - utc
}
/// `Date.parse` for the forms this application writes. Without a zone a time is local.
pub fn parse(text: &str) -> Option<i64> {
    let mut r = Read(text.trim().as_bytes());
    let y = r.number(4)?;
    r.next(b'-')?;
    let m = r.number(2)?;
    r.next(b'-')?;
    let day = days(y, m, r.number(2)?)? * DAY;
    if r.0.is_empty() {
        return Some(day);
    }
    r.next(b'T').or_else(|| r.next(b' '))?;
    let h = r.number(2)?;
    r.next(b':')?;
    let n = r.number(2)?;
    let (mut s, mut f) = (0, 0);
    if r.next(b':').is_some() {
        s = r.number(2)?;
        if r.next(b'.').is_some() {
            let size = r.0.iter().take_while(|b| b.is_ascii_digit()).count();
            let mut t = String::from_utf8_lossy(&r.0[..size]).into_owned();
            r.0 = &r.0[size..];
            t.truncate(3);
            f = format!("{t:0<3}").parse().ok()?;
        }
    }
    if h > 24 || n > 59 || s > 59 || h == 24 && n + s + f > 0 {
        return None;
    }
    let at = day + ((h * 60 + n) * 60 + s) * 1000 + f;
    if r.0.is_empty() {
        return Some(at - local_offset(at));
    }
    if r.next(b'Z').is_some() {
        return r.0.is_empty().then_some(at);
    }
    let sign = if r.next(b'+').is_some() { 1 } else { r.next(b'-').map(|_| -1)? };
    let h = r.number(2)?;
    let _ = r.next(b':');
    let n = r.number(2)?;
    (r.0.is_empty() && h < 24 && n < 60).then_some(at - sign * (h * 60 + n) * 60_000)
}
const NAMED: [(&str, i64); 13] = [
    ("Z", 0), ("UT", 0), ("UTC", 0), ("GMT", 0), ("BST", 60), ("EST", -300), ("EDT", -240),
    ("CST", -360), ("CDT", -300), ("MST", -420), ("MDT", -360), ("PST", -480), ("PDT", -420),
];
/// Zone of a guide time in minutes, with an optional comment in brackets.
fn zone(text: &str) -> Option<i64> {
    let t = text.trim_start();
    if t.is_empty() {
        return text.is_empty().then_some(0);
    }
    let up = t.to_ascii_uppercase();
    let comment = |rest: &str| {
        let r = rest.trim_start();
        if r.is_empty() {
            return rest.is_empty();
        }
        if !r.starts_with('(') || !r.ends_with(')') {
            return false;
        }
        let mut depth = 0;
        for c in r.chars() {
            match c {
                '(' => depth += 1,
                ')' if depth > 0 => depth -= 1,
                c if depth == 0 && !c.is_whitespace() => return false,
                _ => {}
            }
        }
        depth == 0
    };
    let mut o = up.as_str();
    for p in ["GMT", "UTC"] {
        if let Some(r) = up.strip_prefix(p) {
            if r.trim_start().starts_with(['+', '-']) {
                o = r.trim_start();
            }
        }
    }
    if o.starts_with(['+', '-']) {
        let sign = if o.starts_with('-') { -1 } else { 1 };
        let b = &o.as_bytes()[1..];
        let digit = |i: usize| b.get(i).filter(|c| c.is_ascii_digit()).map(|c| (c - b'0') as i64);
        // The longest reading that leaves nothing but a comment wins.
        for wide in [2, 1] {
            let hour = if wide == 2 {
                match (digit(0), digit(1)) {
                    (Some(a), Some(c)) if a * 10 + c < 24 => a * 10 + c,
                    _ => continue,
                }
            } else {
                digit(0)?
            };
            let end = |used: usize, minute: i64| {
                (minute < 60 && comment(&t[t.len() - b.len() + used..])).then_some(sign * (hour * 60 + minute))
            };
            if b.get(wide) == Some(&b':') {
                if let (Some(a), Some(c)) = (digit(wide + 1), digit(wide + 2)) {
                    if let Some(v) = end(wide + 3, a * 10 + c) {
                        return Some(v);
                    }
                }
                if let Some(v) = digit(wide + 1).and_then(|a| end(wide + 2, a)) {
                    return Some(v);
                }
            } else if let (Some(a), Some(c)) = (digit(wide), digit(wide + 1)) {
                if let Some(v) = end(wide + 2, a * 10 + c) {
                    return Some(v);
                }
            }
            if let Some(v) = end(wide, 0) {
                return Some(v);
            }
        }
        return None;
    }
    NAMED
        .iter()
        .find(|(n, _)| up.strip_prefix(n).is_some_and(|_| comment(&t[n.len()..])))
        .map(|(_, m)| *m)
}
/// A programme time from an XMLTV guide in milliseconds.
pub fn guide(input: &str) -> Option<i64> {
    let v = input.trim();
    let digits = v.bytes().take_while(u8::is_ascii_digit).count();
    let mut r = Read(v.as_bytes());
    let (day, h, n, s, f);
    if digits >= 12 {
        day = days(r.number(4)?, r.number(2)?, r.number(2)?);
        h = r.number(2)?;
        n = r.number(2)?;
        s = r.number(2).unwrap_or(0);
        f = 0;
    } else {
        let y = r.number(4)?;
        r.next(b'-')?;
        let m = r.number(2)?;
        r.next(b'-')?;
        day = days(y, m, r.number(2)?);
        if r.0.is_empty() {
            return day.map(|d| d * DAY);
        }
        let gap = std::str::from_utf8(r.0).ok()?;
        let rest = gap.trim_start_matches(|c: char| c == 'T' || c == 't' || c.is_whitespace());
        if rest.len() == gap.len() {
            return None;
        }
        r.0 = rest.as_bytes();
        h = r.number(2)?;
        r.next(b':')?;
        n = r.number(2)?;
        let mut at = (0, 0);
        if r.0.len() > 2 && r.0[0] == b':' && r.0[1].is_ascii_digit() && r.0[2].is_ascii_digit() {
            r.next(b':');
            at.0 = r.number(2)?;
            if r.0.len() > 1 && r.0[0] == b'.' && r.0[1].is_ascii_digit() {
                r.next(b'.');
                let size = r.0.iter().take_while(|b| b.is_ascii_digit()).count();
                let t: String = r.0[..size.min(3)].iter().map(|b| *b as char).collect();
                r.0 = &r.0[size..];
                at.1 = format!("{t:0<3}").parse().ok()?;
            }
        }
        (s, f) = at;
    }
    if h > 24 || n > 59 || s > 59 || h == 24 && n + s > 0 {
        return None;
    }
    let off = zone(std::str::from_utf8(r.0).ok()?)?;
    Some(day? * DAY + ((h * 60 + n - off) * 60 + s) * 1000 + f)
}
/// Offset and rules of IANA zones come from the ICU of Windows.
pub fn icu() -> Option<&'static Icu> {
    static ONE: OnceLock<Option<Icu>> = OnceLock::new();
    ONE.get_or_init(Icu::load).as_ref()
}
type Compare = unsafe extern "C" fn(*const core::ffi::c_void, *const u16, i32, *const u16, i32) -> i32;
pub struct Icu {
    order: usize,
    compare: Compare,
}
impl Icu {
    fn load() -> Option<Self> {
        use windows_sys::Win32::System::LibraryLoader::*;
        unsafe {
            let name: Vec<u16> = "icu.dll\0".encode_utf16().collect();
            let lib = LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if lib.is_null() {
                return None;
            }
            let open: unsafe extern "C" fn(*const u8, *mut i32) -> usize =
                std::mem::transmute(GetProcAddress(lib, c"ucol_open".as_ptr().cast())?);
            let compare: Compare = std::mem::transmute(GetProcAddress(lib, c"ucol_strcoll".as_ptr().cast())?);
            let mut status = 0;
            let order = open(std::ptr::null(), &mut status);
            (status <= 0 && order != 0).then_some(Icu { order, compare })
        }
    }
    /// `localeCompare` of the page.
    pub fn compare(&self, a: &str, b: &str) -> std::cmp::Ordering {
        let (a, b): (Vec<u16>, Vec<u16>) = (a.encode_utf16().collect(), b.encode_utf16().collect());
        unsafe { (self.compare)(self.order as _, a.as_ptr(), a.len() as i32, b.as_ptr(), b.len() as i32) }.cmp(&0)
    }
}
pub fn compare(a: &str, b: &str) -> std::cmp::Ordering {
    icu().map_or_else(|| a.to_lowercase().cmp(&b.to_lowercase()), |i| i.compare(a, b))
}

#[test]
fn dates() {
    for t in ["1970-01-01T00:00:00.000Z", "2024-02-29T23:59:59.999Z", "1999-12-31T00:00:00.001Z", "2100-03-01T12:00:00.000Z"] {
        assert_eq!(iso(parse(t).unwrap()), t);
    }
    assert!(parse("2023-02-29").is_none());
    let same = |a: &str, b: &str| assert_eq!(guide(a).map(iso).unwrap_or_default(), b, "{a}");
    same("20240101120000 +0100", "2024-01-01T11:00:00.000Z");
    same("202401011200 -5", "2024-01-01T17:00:00.000Z");
    same("20240101120000", "2024-01-01T12:00:00.000Z");
    same("20240101240000 Z", "2024-01-02T00:00:00.000Z");
    same("20240101120000 est (New York)", "2024-01-01T17:00:00.000Z");
    same("20240101120000 GMT+05:30", "2024-01-01T06:30:00.000Z");
    same("2024-01-01 12:00", "2024-01-01T12:00:00.000Z");
    same("2024-01-01T12:00:00.123456+02:00", "2024-01-01T10:00:00.123Z");
    same("2024-01-01", "2024-01-01T00:00:00.000Z");
    for bad in ["20240230120000", "20240101250000", "hello", "20240101120000 XYZ", "", "20240101120000 +0100 junk", "2024-01-01x"] {
        same(bad, "");
    }
}
