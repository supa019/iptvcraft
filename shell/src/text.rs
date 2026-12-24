//! Title and search text, with the same results as the pinned desktop code.
use regex::Regex;
use std::sync::LazyLock;
use windows_sys::Win32::Globalization::{NormalizeString, NormalizationC, NormalizationD, NormalizationKD};
fn form(kind: i32, text: &str) -> String {
    if text.is_ascii() {
        return text.into();
    }
    let from: Vec<u16> = text.encode_utf16().collect();
    let mut size = from.len() * 4 + 16;
    for _ in 0..4 {
        let mut to = vec![0u16; size];
        let n = unsafe { NormalizeString(kind, from.as_ptr(), from.len() as i32, to.as_mut_ptr(), size as i32) };
        if n > 0 {
            return String::from_utf16_lossy(&to[..n as usize]);
        }
        size *= 4;
    }
    text.into()
}
pub fn nfc(t: &str) -> String {
    form(NormalizationC, t)
}
pub fn nfd(t: &str) -> String {
    form(NormalizationD, t)
}
pub fn nfkd(t: &str) -> String {
    form(NormalizationKD, t)
}
fn no_accents(t: &str) -> String {
    t.chars().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).collect()
}
/// Length as JavaScript counts it.
pub fn size(t: &str) -> usize {
    t.encode_utf16().count()
}
macro_rules! re {
    ($name:ident, $text:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).unwrap());
    };
}
re!(NOT_WORD, r"[^\p{L}\p{N}]+");
fn words(t: &str) -> String {
    if t.is_ascii() {
        let mut out = String::with_capacity(t.len());
        for w in t.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()) {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(w);
        }
        return out;
    }
    NOT_WORD.replace_all(t, " ").trim().to_string()
}
/// Text for comparing a title with a search.
pub fn matched(t: &str) -> String {
    words(&no_accents(&nfkd(t)).to_lowercase())
}
fn stored(t: &str) -> String {
    words(&no_accents(&nfc(&t.to_lowercase())))
}
fn unique(list: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for v in list {
        if !v.is_empty() && !out.contains(&v) {
            out.push(v);
        }
    }
    out
}
pub type Groups = Vec<Vec<String>>;
pub fn groups(t: &str) -> Groups {
    let (a, b) = (stored(t), matched(t));
    let a: Vec<&str> = a.split(' ').filter(|w| !w.is_empty()).collect();
    let b: Vec<&str> = b.split(' ').filter(|w| !w.is_empty()).collect();
    (0..a.len().max(b.len()))
        .map(|i| unique([a.get(i), b.get(i)].into_iter().flatten().map(|w| w.to_string())))
        .collect()
}
pub fn short(g: &[String]) -> bool {
    g.iter().any(|t| size(t) <= 2)
}
fn first_up(t: &str, rest: impl Fn(&str) -> String, up: impl Fn(&str) -> String) -> String {
    let n = t.chars().next().map_or(0, char::len_utf8);
    up(&t[..n]) + &rest(&t[n..])
}
fn cases(t: &str) -> Vec<String> {
    let lower = t.to_lowercase();
    let folded = no_accents(&lower);
    let mut all = vec![
        t.to_string(),
        lower,
        folded.clone(),
        t.to_uppercase(),
        first_up(t, |r| r.to_lowercase(), |c| c.to_uppercase()),
    ];
    if folded.contains('i') {
        let turkish = |c: &str| c.replace('i', "İ").to_uppercase();
        all.push(turkish(&folded));
        all.push(first_up(&folded, |r| r.to_string(), turkish));
    }
    unique(all)
}
fn escape(t: &str) -> String {
    let mut out = String::new();
    for c in t.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}
fn variants(term: &str) -> Vec<String> {
    let mut all = vec![term.to_string()];
    all.extend(groups(term).into_iter().flatten());
    unique(unique(all).iter().flat_map(|v| cases(v.trim())))
}
pub fn like(term: &str, prefix: bool) -> Vec<String> {
    variants(term).iter().map(|v| if prefix { format!("{}%", escape(v)) } else { format!("%{}%", escape(v)) }).collect()
}
pub fn glob_prefix(term: &str) -> Vec<String> {
    variants(term).iter().map(|v| format!("{v}*")).collect()
}
fn either(quoted: Vec<String>) -> String {
    if quoted.len() <= 1 {
        quoted.into_iter().next().unwrap_or_default()
    } else {
        format!("({})", quoted.join(" OR "))
    }
}
fn quote(t: &str) -> String {
    format!("\"{}\"", t.replace('"', "\"\""))
}
fn both(parts: impl Iterator<Item = String>) -> String {
    parts.filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" AND ")
}
pub fn title_query(term: &str) -> String {
    both(groups(term).iter().map(|g| either(g.iter().filter(|t| size(t) >= 3).map(|t| quote(t)).collect())))
}
pub fn starts_short(term: &str) -> bool {
    groups(term).first().is_some_and(|g| short(g))
}
fn trimmed(word: &str) -> &str {
    let edge = |c: char| !c.is_alphanumeric();
    // Marks are not letters here, so check with the pattern where it matters.
    let w = word.trim_matches(|c| edge(c) || NOT_WORD.is_match(c.encode_utf8(&mut [0; 4])));
    w
}
fn compound(word: &str) -> bool {
    size(word) >= 3 && NOT_WORD.is_match(word)
}
pub struct Plan {
    pub compound: Option<String>,
    pub groups: Groups,
}
pub fn plans(term: &str) -> Vec<Plan> {
    term.split_whitespace()
        .map(trimmed)
        .filter(|w| !w.is_empty())
        .filter_map(|w| {
            let g = groups(w);
            (!g.is_empty()).then(|| Plan { compound: compound(w).then(|| w.into()), groups: g })
        })
        .collect()
}
fn compound_forms(word: &str) -> Vec<String> {
    unique([word.to_string(), no_accents(&nfkd(word))]).into_iter().filter(|w| size(w) >= 3).collect()
}
pub fn compound_like(word: &str) -> Vec<String> {
    unique(compound_forms(word).iter().flat_map(|w| cases(w))).iter().map(|v| format!("%{}%", escape(v))).collect()
}
pub fn compound_query(term: &str) -> String {
    let found = unique(term.split_whitespace().map(trimmed).filter(|w| compound(w)).map(String::from));
    both(found.iter().map(|w| either(unique(compound_forms(w).iter().map(|v| v.to_lowercase())).iter().map(|v| quote(v)).collect())))
}
/// Rank of a title for a search, lower is better. `search` comes from `matched`.
pub fn score(title: &str, search: &str) -> Option<i64> {
    let title = matched(title);
    if title.is_empty() || search.is_empty() {
        return None;
    }
    let want: Vec<&str> = search.split(' ').collect();
    let first = size(want[0]);
    if first <= 2 && !title.starts_with(want[0]) {
        return (want.len() > 1 && format!(" {title} ").contains(&format!(" {search} "))).then_some(40);
    }
    if title == search {
        return Some(0);
    }
    if title.starts_with(search) && (want.len() > 1 || first <= 2) {
        return Some(10);
    }
    let has: Vec<&str> = title.split(' ').collect();
    if has.iter().any(|t| t.starts_with(search)) {
        return Some(20);
    }
    if want.iter().all(|w| has.iter().any(|t| t.starts_with(w))) {
        return Some(30);
    }
    if title.contains(search) {
        return Some(40);
    }
    want.iter().all(|w| title.contains(w)).then_some(50)
}

const PIPE: &str = "[|¦│┃❘∣⏐⎪︱︳丨｜]";
const QUALITY: &[&str] = &[
    "4k", "uhd", "fhd", "hd", "sd", "hdr", "hevc", "h264", "h265", "x264", "x265", "480p", "720p", "1080p", "2160p",
    "multi", "multisub", "vostfr", "vf", "dubbed",
];
const TRAILING: &[&str] = &[
    "AF", "AL", "ALB", "AR", "BY", "DE", "DUB", "EN", "ENG", "ES", "ESP", "EXYU", "FR", "FRA", "GE", "GR", "HU", "IN",
    "IR", "IS", "IT", "ITA", "KA", "KU", "LAT", "ML", "MSUB", "MULTI", "NL", "PL", "PT", "RO", "RU", "SC", "SE", "SUB",
    "SUBS", "SW", "TA", "TL", "TR", "TUR",
];
const LEADING: &[&str] = &[
    "AMZ", "BG", "BL", "BN", "BR", "CA", "CH", "CN", "D+", "DK", "EU", "EX", "ID", "IL", "ISR", "JP", "KD", "KN", "KO",
    "LA", "LT", "MA", "MY", "NF", "NRC", "OSN", "P+", "PH", "PK", "QC", "QFR", "SO", "SOM", "STH", "TG", "TH", "TM",
    "TOD", "TOP", "VO", "VP",
];
/// `(?=[0-9+]*[A-Z])[A-Z0-9+]{min,max}` repeated around separators. The pattern engine has no look-ahead.
fn segment(t: &str, min: usize, max: usize) -> Vec<usize> {
    let n = t.bytes().take_while(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b'+').count();
    let first = t.bytes().take(n).position(|b| b.is_ascii_uppercase());
    // The look-ahead only needs a capital somewhere in the run of allowed characters.
    if first.is_none() {
        return vec![];
    }
    (min..=max.min(n)).rev().collect()
}
fn pipe(t: &str) -> Option<&str> {
    let c = t.chars().next()?;
    PIPE[1..PIPE.len() - 1].contains(c).then(|| &t[c.len_utf8()..])
}
/// End of `A-B` or `A-B-C`, longest reading first.
fn joined(t: &str) -> Vec<usize> {
    let mut out = vec![];
    for a in segment(t, 2, 5) {
        let Some(r) = t[a..].strip_prefix('-') else { continue };
        for b in segment(r, 2, 6) {
            let one = a + 1 + b;
            if let Some(r) = t[one..].strip_prefix('-') {
                out.extend(segment(r, 2, 6).into_iter().map(|c| one + 1 + c));
            }
            out.push(one);
        }
    }
    out
}
fn spaces(t: &str) -> usize {
    t.len() - t.trim_start().len()
}
/// Length of a provider or language tag at the start.
fn language(t: &str) -> Option<usize> {
    let mut a = joined(t);
    a.extend(segment(t, 2, 3));
    for n in a {
        let s = spaces(&t[n..]);
        if let Some(r) = t[n + s..].strip_prefix('-') {
            if spaces(r) > 0 {
                return Some(n + s + 1 + spaces(r));
            }
        }
    }
    let mut b = joined(t);
    b.extend(segment(t, 2, 5));
    for n in b {
        let s = spaces(&t[n..]);
        if let Some(r) = pipe(&t[n + s..]) {
            return Some(t.len() - r.len() + spaces(r));
        }
    }
    for n in segment(t, 2, 3) {
        let s = spaces(&t[n..]);
        if let Some(r) = t[n + s..].strip_prefix(':') {
            if spaces(r) > 0 {
                return Some(n + s + 1 + spaces(r));
            }
        }
    }
    None
}
fn wrapped(t: &str) -> Option<usize> {
    let r = pipe(t.trim_start())?;
    for n in segment(r, 2, 5) {
        if let Some(e) = pipe(&r[n..]) {
            return Some(t.len() - e.len() + spaces(e));
        }
    }
    None
}
fn known_prefix(token: &str) -> bool {
    let up = token.to_uppercase();
    let is = |v: &str| TRAILING.contains(&v) || LEADING.contains(&v) || QUALITY.contains(&v.to_lowercase().as_str());
    is(&up) || up.split_once('-').is_some_and(|(h, _)| is(h))
}
const SEASON_TEXT: &str = "season|сезон|staffel|temporada|saison";
re!(SEASON, &format!(r"(?i)(?:^|\s)(?:s[0-9]{{1,2}}|(?:{SEASON_TEXT})\s*[0-9]{{1,2}}|[0-9]{{1,2}}\s*(?:st|nd|rd|th|й|и|я|ой|ои)?\s+(?:{SEASON_TEXT}))$"));
re!(BRACKETS, r"\[[^\]\[]*\]|\([^()]*\)|\{[^{}]*\}");
re!(DOUBLE_DASH, r"[-–]{2}[A-Za-z]{2,5}\s*$");
re!(UNDERSCORE, r"_([A-Za-z]{2,5})\s*$");
re!(DASH, r"-([A-Za-z]{2,5})\s*$");
re!(TAIL, r"\s([A-Z]{2,5})\s*$");
re!(LOWER, r"\p{Ll}");
re!(LETTER, r"\p{L}");
re!(YEAR, r"(?:^|\s)(19[0-9]{2}|20[0-9]{2})$");
re!(BRACKET_YEAR, r"[(\[{]\s*(19[0-9]{2}|20[0-9]{2})\s*[)\]}]");
fn tail_once(t: &str) -> &str {
    let t = t.trim_end();
    let cut = |r: &Regex| t[..r.find(t).unwrap().start()].trim_end();
    let tag = |w: &str| {
        let up = w.to_uppercase();
        TRAILING.contains(&up.as_str()) && up != "IN" && (w == w.to_lowercase() || w == up)
    };
    if DOUBLE_DASH.is_match(t) {
        return cut(&DOUBLE_DASH);
    }
    if let Some(m) = UNDERSCORE.captures(t) {
        if t.matches('_').count() == 1 && tag(&m[1]) {
            return cut(&UNDERSCORE);
        }
    }
    if !LOWER.is_match(t) {
        return t;
    }
    if DASH.captures(t).is_some_and(|m| tag(&m[1])) {
        return cut(&DASH);
    }
    if TAIL.captures(t).is_some_and(|m| TRAILING.contains(&&m[1])) {
        return cut(&TAIL);
    }
    t
}
fn rest(t: &str) -> String {
    let mut t = t;
    for _ in 0..3 {
        let next = tail_once(t);
        let same = next == t;
        t = next;
        if same {
            break;
        }
    }
    let folded = no_accents(&nfd(t)).to_lowercase().replace('ς', "σ");
    NOT_WORD
        .replace_all(&folded, " ")
        .split(' ')
        .filter(|w| !w.is_empty() && !QUALITY.contains(w))
        .collect::<Vec<_>>()
        .join(" ")
}
fn no_season(t: &str) -> String {
    let s = SEASON.replace(t, "");
    let s = s.trim();
    if s.is_empty() { t.into() } else { s.into() }
}
#[derive(Debug, PartialEq)]
pub struct Keys {
    pub exact: String,
    pub base: String,
    pub year: Option<i64>,
}
pub fn keys(raw: &str) -> Keys {
    let t = &raw[wrapped(raw).unwrap_or(0)..];
    let t = BRACKETS.replace_all(t, " ");
    let clean = match language(&t) {
        None => rest(&t),
        Some(n) => {
            let cut = rest(&t[n..]);
            let token = t[..n].trim_end_matches(|c: char| c.is_whitespace() || c == '-' || c == ':' || PIPE[1..PIPE.len() - 1].contains(c));
            if LETTER.is_match(&SEASON.replace(&cut, "")) || known_prefix(token) { cut } else { rest(&t) }
        }
    };
    let exact = no_season(&clean);
    let year = YEAR.captures(&clean).and_then(|m| m[1].parse().ok());
    let cut = YEAR.replace(&clean, "");
    let base = cut.split_whitespace().collect::<Vec<_>>().join(" ");
    if year.is_none() || base.is_empty() {
        return Keys { base: exact.clone(), exact, year: None };
    }
    Keys { exact, base: no_season(&base), year }
}
pub fn bracket_year(t: &str) -> Option<i64> {
    BRACKET_YEAR.captures(t)?[1].parse().ok()
}
pub fn years_agree(a: Option<i64>, b: Option<i64>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => (a - b).abs() <= 1,
        _ => true,
    }
}
fn meta(c: char) -> bool {
    matches!(c, '*' | '?' | '[' | ']' | '^' | '-')
}
fn single(t: &str) -> Option<char> {
    let mut c = t.chars();
    let one = c.next()?;
    c.next().is_none().then_some(one)
}
/// Body of a pattern that ignores case, and accents when asked. None when the word cannot be written as one.
pub fn any_case(token: &str, accents: bool) -> Option<String> {
    if token.is_empty() || token.contains(meta) {
        return None;
    }
    let forms = |c: char| {
        let s = c.to_string();
        [s.clone(), s.to_lowercase(), s.to_uppercase(), s.to_uppercase().to_lowercase()]
    };
    let mut out = String::new();
    for c in token.chars() {
        let mut set: Vec<char> = vec![];
        for f in forms(c) {
            let f = single(&f).filter(|c| !meta(*c))?;
            if !set.contains(&f) {
                set.push(f);
            }
        }
        // Letters that share a capital, such as the two forms of sigma.
        let up = c.to_uppercase().to_string();
        for r in [65..=591u32, 880..=1023, 1024..=1279, 7296..=7311, 7680..=8191] {
            for m in r.filter_map(char::from_u32) {
                if !set.contains(&m) && m.to_uppercase().to_string() == up {
                    set.push(m);
                }
            }
        }
        if accents {
            let low = c.to_lowercase().to_string();
            for a in (192..=591u32).chain(7680..=7935).filter_map(char::from_u32) {
                let base: String = nfd(&a.to_string()).chars().filter(|m| LETTER.is_match(m.encode_utf8(&mut [0; 4]))).collect();
                if single(&base).is_some_and(|b| b.is_ascii_alphabetic()) && base.to_lowercase() == low {
                    for f in forms(a) {
                        if let Some(f) = single(&f).filter(|f| !meta(*f) && !set.contains(f)) {
                            set.push(f);
                        }
                    }
                }
            }
        }
        if set.len() == 1 {
            out.push(c);
        } else {
            out.push('[');
            out.extend(set);
            out.push(']');
        }
    }
    Some(out)
}
