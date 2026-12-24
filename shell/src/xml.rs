//! Reads XML as a stream. As strict as the original reader: a damaged guide is refused, never half used.
use std::io::Read;
type R<T> = Result<T, String>;
pub enum Token {
    Open(String, Vec<(String, String)>),
    Text(String),
    Close(String),
}
pub struct Xml<S> {
    src: S,
    buf: Vec<u8>,
    at: usize,
    ended: bool,
    began: bool,
    open: Vec<String>,
    root: bool,
    closing: bool,
}
fn char_ok(c: char) -> bool {
    !(c < ' ' && !matches!(c, '\t' | '\n' | '\r') || matches!(c, '\u{fffe}' | '\u{ffff}'))
}
fn name_ok(n: &str) -> bool {
    let start = |c: char| c.is_ascii_alphabetic() || matches!(c, '_' | ':') || c as u32 > 0xBF && c != '×' && c != '÷';
    n.chars().next().is_some_and(start) && n.chars().all(|c| start(c) || c.is_ascii_digit() || matches!(c, '-' | '.' | '·'))
}
fn space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}
fn plain(raw: &[u8]) -> R<String> {
    let t = String::from_utf8_lossy(raw);
    if !t.chars().all(char_ok) {
        return Err("disallowed character.".into());
    }
    Ok(if t.contains('\r') { t.replace("\r\n", "\n").replace('\r', "\n") } else { t.into_owned() })
}
fn decoded(raw: &[u8]) -> R<String> {
    let t = plain(raw)?;
    if !t.contains('&') {
        return Ok(t);
    }
    let mut out = String::with_capacity(t.len());
    let mut rest = t.as_str();
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        let end = rest.find(';').ok_or("disallowed character in entity name.")?;
        let name = &rest[..end];
        rest = &rest[end + 1..];
        out.push(match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            n => {
                let n = n.strip_prefix('#').ok_or("undefined entity.")?;
                let code = match n.strip_prefix('x') {
                    Some(h) => u32::from_str_radix(h, 16),
                    None => n.parse(),
                };
                code.ok().and_then(char::from_u32).filter(|c| char_ok(*c) && *c != '\0').ok_or("malformed character entity.")?
            }
        });
    }
    out.push_str(rest);
    Ok(out)
}
impl<S: Read> Xml<S> {
    pub fn new(src: S) -> Self {
        Xml { src, buf: vec![], at: 0, ended: false, began: false, open: vec![], root: false, closing: false }
    }
    pub fn inside(&self, name: &str) -> bool {
        self.open.iter().any(|n| n == name)
    }
    fn more(&mut self) -> R<bool> {
        if self.ended {
            return Ok(false);
        }
        if self.at > 0 {
            self.buf.drain(..self.at);
            self.at = 0;
        }
        let have = self.buf.len();
        if have > 64 << 20 {
            return Err("One entry of this guide is too large.".into());
        }
        self.buf.resize(have + 65536, 0);
        let n = loop {
            match self.src.read(&mut self.buf[have..]) {
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                r => break r.map_err(|e| e.to_string()),
            }
        };
        self.buf.truncate(have + *n.as_ref().unwrap_or(&0));
        let n = n?;
        self.ended = n == 0;
        Ok(n > 0)
    }
    fn need(&mut self, n: usize) -> R<bool> {
        while self.buf.len() - self.at < n {
            if !self.more()? {
                return Ok(false);
            }
        }
        Ok(true)
    }
    /// Where `end` begins, counted from the present place.
    fn find(&mut self, from: usize, end: &[u8]) -> R<Option<usize>> {
        let mut i = from;
        loop {
            let b = &self.buf[self.at..];
            while i + end.len() <= b.len() {
                match b[i..].iter().position(|c| *c == end[0]) {
                    Some(p) if b[i + p..].starts_with(end) => return Ok(Some(i + p)),
                    Some(p) if i + p + end.len() > b.len() => {
                        i += p;
                        break;
                    }
                    Some(p) => i += p + 1,
                    None => i = b.len(),
                }
            }
            if !self.more()? {
                return Ok(None);
            }
        }
    }
    /// The end of a tag, which is no `>` within quotes.
    fn tag(&mut self) -> R<usize> {
        let (mut i, mut quote) = (1, 0);
        loop {
            while let Some(&c) = self.buf.get(self.at + i) {
                match c {
                    b'<' => return Err("disallowed character.".into()),
                    _ if quote != 0 => {
                        if c == quote {
                            quote = 0;
                        }
                    }
                    b'"' | b'\'' => quote = c,
                    b'>' => return Ok(i),
                    _ => {}
                }
                i += 1;
            }
            if !self.more()? {
                return Err("unclosed tag.".into());
            }
        }
    }
    fn close(&mut self) -> Token {
        self.closing = false;
        Token::Close(self.open.pop().unwrap_or_default())
    }
    /// The element of the last Close is no longer among the open ones.
    pub fn next(&mut self) -> R<Option<Token>> {
        if self.closing {
            return Ok(Some(self.close()));
        }
        if !self.began {
            self.began = true;
            if self.need(3)? && self.buf.starts_with(b"\xEF\xBB\xBF") {
                self.at = 3;
            }
            if self.need(6)? && self.buf[self.at..].starts_with(b"<?xml") && space(self.buf[self.at + 5]) {
                self.at += self.find(0, b"?>")?.ok_or("unexpected end.")? + 2;
            }
        }
        loop {
            if !self.need(1)? {
                return match self.open.last() {
                    Some(n) => Err(format!("unclosed tag: {n}")),
                    None if !self.root => Err("document must contain a root element.".into()),
                    None => Ok(None),
                };
            }
            if self.buf[self.at] != b'<' {
                let end = self.find(0, b"<")?.unwrap_or(self.buf.len() - self.at);
                let raw = &self.buf[self.at..self.at + end];
                self.at += end;
                if self.open.is_empty() {
                    if raw.iter().all(|b| space(*b)) {
                        continue;
                    }
                    return Err("text data outside of root node.".into());
                }
                if raw.windows(3).any(|w| w == b"]]>") {
                    return Err("the string \"]]>\" is disallowed in char data.".into());
                }
                return Ok(Some(Token::Text(decoded(raw)?)));
            }
            self.need(9)?;
            let b = &self.buf[self.at..];
            if b.starts_with(b"<!--") {
                let end = self.find(4, b"--")?.ok_or("unexpected end.")?;
                if !self.need(end + 3)? || self.buf[self.at + end + 2] != b'>' {
                    return Err("malformed comment.".into());
                }
                self.at += end + 3;
            } else if b.starts_with(b"<![CDATA[") {
                let end = self.find(9, b"]]>")?.ok_or("unexpected end.")?;
                let t = plain(&self.buf[self.at + 9..self.at + end])?;
                self.at += end + 3;
                if self.open.is_empty() {
                    return Err("text data outside of root node.".into());
                }
                return Ok(Some(Token::Text(t)));
            } else if b.starts_with(b"<?") {
                let end = self.find(2, b"?>")?.ok_or("unexpected end.")?;
                if self.buf[self.at + 2..].starts_with(b"xml") && self.buf.get(self.at + 5).is_some_and(|c| space(*c) || *c == b'?') {
                    return Err("an XML declaration must be at the start of the document.".into());
                }
                self.at += end + 2;
            } else if b.starts_with(b"<!DOCTYPE") {
                if self.root {
                    return Err("inappropriately located doctype declaration.".into());
                }
                let (mut i, mut quote, mut depth) = (9, 0, 0);
                loop {
                    if !self.need(i + 1)? {
                        return Err("unexpected end.".into());
                    }
                    let c = self.buf[self.at + i];
                    match c {
                        _ if quote != 0 => {
                            if c == quote {
                                quote = 0;
                            }
                        }
                        b'"' | b'\'' => quote = c,
                        b'[' => depth += 1,
                        b']' => depth -= 1,
                        b'>' if depth == 0 => break,
                        _ => {}
                    }
                    i += 1;
                }
                self.at += i + 1;
            } else if b.starts_with(b"</") {
                let end = self.find(2, b">")?.ok_or("unexpected end.")?;
                let name = String::from_utf8_lossy(&self.buf[self.at + 2..self.at + end]).trim_end_matches([' ', '\t', '\n', '\r']).to_string();
                self.at += end + 1;
                if self.open.last() != Some(&name) {
                    return Err("unexpected close tag.".into());
                }
                return Ok(Some(self.close()));
            } else {
                let end = self.tag()?;
                let raw = &self.buf[self.at + 1..self.at + end];
                self.at += end + 1;
                let (raw, alone) = raw.strip_suffix(b"/").map_or((raw, false), |r| (r, true));
                let cut = raw.iter().position(|b| space(*b)).unwrap_or(raw.len());
                let name = String::from_utf8_lossy(&raw[..cut]).into_owned();
                if !name_ok(&name) {
                    return Err("disallowed character in tag name.".into());
                }
                if self.open.is_empty() && self.root {
                    return Err("documents may contain only one root.".into());
                }
                let mut list: Vec<(String, String)> = vec![];
                let mut rest = &raw[cut..];
                loop {
                    let gap = rest.iter().take_while(|b| space(**b)).count();
                    if gap == rest.len() {
                        break;
                    }
                    if gap == 0 {
                        return Err("no whitespace between attributes.".into());
                    }
                    rest = &rest[gap..];
                    let eq = rest.iter().position(|b| *b == b'=').ok_or("attribute without value.")?;
                    let key = String::from_utf8_lossy(&rest[..eq]).trim_end().to_string();
                    rest = rest[eq + 1..].trim_ascii_start();
                    let q = *rest.first().filter(|b| matches!(b, b'"' | b'\'')).ok_or("unquoted attribute value.")?;
                    let end = rest[1..].iter().position(|b| *b == q).ok_or("unquoted attribute value.")?;
                    if !name_ok(&key) {
                        return Err("disallowed character in attribute name.".into());
                    }
                    if list.iter().any(|(k, _)| *k == key) {
                        return Err(format!("duplicate attribute: {key}."));
                    }
                    let raw = &rest[1..end + 1];
                    let value = if raw.iter().any(|b| matches!(b, b'\n' | b'\r' | b'\t')) {
                        let one = String::from_utf8_lossy(raw).replace("\r\n", " ").replace(['\n', '\r', '\t'], " ");
                        decoded(one.as_bytes())?
                    } else {
                        decoded(raw)?
                    };
                    list.push((key, value));
                    rest = &rest[end + 2..];
                }
                self.root = true;
                self.open.push(name.clone());
                self.closing = alone;
                return Ok(Some(Token::Open(name, list)));
            }
        }
    }
}
#[test]
fn reads() {
    // One byte at a time, so every border falls between two reads once.
    struct Drip<'a>(&'a [u8]);
    impl Read for Drip<'_> {
        fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
            let n = self.0.len().min(1);
            to[..n].copy_from_slice(&self.0[..n]);
            self.0 = &self.0[n..];
            Ok(n)
        }
    }
    let all = |t: &str| -> R<String> {
        let mut x = Xml::new(Drip(t.as_bytes()));
        let mut out = String::new();
        while let Some(t) = x.next()? {
            out += &match t {
                Token::Open(n, a) => format!("<{n}{}>", a.iter().map(|(k, v)| format!(" {k}={v}")).collect::<String>()),
                Token::Text(t) => t,
                Token::Close(n) => format!("</{n}>"),
            };
        }
        Ok(out)
    };
    let t = "\u{feff}<?xml version='1.0'?>\n<!DOCTYPE tv [<!ELEMENT a \">\">]><!-- x --><tv a = \"1&amp;>\" b='\n'><é/>x &#x41;&lt;<![CDATA[<&]]><!--c-->\r\n</tv >\n";
    assert_eq!(all(t).unwrap(), "<tv a=1&> b= ><é></é>x A<<&\n</tv>");
    for bad in ["", "x", "<a>", "<a></b>", "<a>&nbsp;</a>", "<a>a & b</a>", "<a b=1/>", "<a b='1'c='2'/>", "<a b='1' b='2'/>", "<a/><b/>", "<a>]]></a>", "<a><!-- -- --></a>", "<a>\u{1}</a>", "<a", "<a b='<'/>", "<a>&#0;</a>", " <?xml version='1.0'?><a/>", "<1/>", "<a><![CDATA[x</a>"] {
        assert!(all(bad).is_err(), "{bad}");
    }
}
