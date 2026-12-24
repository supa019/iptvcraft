//! Reads .xz files (LZMA2), the one packing of guides that nothing in this program knows yet.
use std::io::{Error, ErrorKind, Read, Result};
fn bad(m: &str) -> Error {
    Error::new(ErrorKind::InvalidData, m.to_string())
}
/// The arithmetic decoder of one chunk.
struct Range<'a> {
    data: &'a [u8],
    at: usize,
    range: u32,
    code: u32,
}
impl Range<'_> {
    fn new(data: &[u8]) -> Result<Range<'_>> {
        if data.len() < 5 {
            return Err(bad("xz chunk"));
        }
        Ok(Range { data, at: 5, range: !0, code: u32::from_be_bytes(data[1..5].try_into().unwrap()) })
    }
    fn normal(&mut self) {
        if self.range < 1 << 24 {
            self.range <<= 8;
            // Missing bytes are noticed at the end of the chunk.
            self.code = self.code << 8 | *self.data.get(self.at).unwrap_or(&0) as u32;
            self.at += 1;
        }
    }
    fn bit(&mut self, p: &mut u16) -> usize {
        self.normal();
        let bound = (self.range >> 11) * *p as u32;
        if self.code < bound {
            self.range = bound;
            *p += (2048 - *p) >> 5;
            0
        } else {
            self.range -= bound;
            self.code -= bound;
            *p -= *p >> 5;
            1
        }
    }
    fn tree(&mut self, p: &mut [u16], bits: u32) -> usize {
        let mut m = 1;
        for _ in 0..bits {
            m = m << 1 | self.bit(&mut p[m]);
        }
        m - (1 << bits)
    }
    fn back(&mut self, p: &mut [u16], bits: u32) -> usize {
        let (mut m, mut out) = (1, 0);
        for i in 0..bits {
            let b = self.bit(&mut p[m]);
            m = m << 1 | b;
            out |= b << i;
        }
        out
    }
    fn direct(&mut self, bits: u32) -> usize {
        let mut out = 0;
        for _ in 0..bits {
            self.normal();
            self.range >>= 1;
            let one = self.code >= self.range;
            if one {
                self.code -= self.range;
            }
            out = out << 1 | one as usize;
        }
        out
    }
}
struct Length {
    pick: [u16; 2],
    low: [[u16; 8]; 16],
    mid: [[u16; 8]; 16],
    high: [u16; 256],
}
impl Length {
    fn new() -> Self {
        Length { pick: [1024; 2], low: [[1024; 8]; 16], mid: [[1024; 8]; 16], high: [1024; 256] }
    }
    fn read(&mut self, r: &mut Range, pos: usize) -> usize {
        if r.bit(&mut self.pick[0]) == 0 {
            2 + r.tree(&mut self.low[pos], 3)
        } else if r.bit(&mut self.pick[1]) == 0 {
            10 + r.tree(&mut self.mid[pos], 3)
        } else {
            18 + r.tree(&mut self.high, 8)
        }
    }
}
struct Lzma {
    props: (u32, u32, u32),
    state: usize,
    rep: [usize; 4],
    literal: Vec<u16>,
    matched: [[u16; 16]; 12],
    repeated: [u16; 12],
    first: [u16; 12],
    second: [u16; 12],
    third: [u16; 12],
    long: [[u16; 16]; 12],
    slot: [[u16; 64]; 4],
    near: [u16; 128],
    align: [u16; 16],
    size: Length,
    again: Length,
}
impl Lzma {
    fn new(props: (u32, u32, u32)) -> Self {
        Lzma {
            props,
            state: 0,
            rep: [0; 4],
            literal: vec![1024; 0x300 << (props.0 + props.1)],
            matched: [[1024; 16]; 12],
            repeated: [1024; 12],
            first: [1024; 12],
            second: [1024; 12],
            third: [1024; 12],
            long: [[1024; 16]; 12],
            slot: [[1024; 64]; 4],
            near: [1024; 128],
            align: [1024; 16],
            size: Length::new(),
            again: Length::new(),
        }
    }
    /// Adds `size` bytes to `out`. `base` is where the dictionary began, `gone` the bytes already cut off there.
    fn run(&mut self, data: &[u8], size: usize, out: &mut Vec<u8>, gone: usize) -> Result<()> {
        let mut r = Range::new(data)?;
        let (lc, lp, pb) = self.props;
        let end = out.len() + size;
        while out.len() < end {
            let place = gone + out.len();
            let pos = place & ((1 << pb) - 1);
            let s = self.state;
            if r.bit(&mut self.matched[s][pos]) == 0 {
                let before = out.last().copied().unwrap_or(0) as usize;
                let group = ((place & ((1 << lp) - 1)) << lc) + (before >> (8 - lc));
                let p = &mut self.literal[0x300 * group..][..0x300];
                let mut m = 1;
                if s >= 7 {
                    let at = out.len().checked_sub(self.rep[0] + 1).ok_or_else(|| bad("xz distance"))?;
                    let mut like = out[at] as usize;
                    while m < 0x100 {
                        let want = like >> 7 & 1;
                        like <<= 1;
                        let b = r.bit(&mut p[((1 + want) << 8) + m]);
                        m = m << 1 | b;
                        if b != want {
                            break;
                        }
                    }
                }
                while m < 0x100 {
                    m = m << 1 | r.bit(&mut p[m]);
                }
                out.push(m as u8);
                self.state = if s < 4 { 0 } else if s < 10 { s - 3 } else { s - 6 };
                continue;
            }
            let length;
            if r.bit(&mut self.repeated[s]) == 0 {
                self.rep = [0, self.rep[0], self.rep[1], self.rep[2]];
                length = self.size.read(&mut r, pos);
                self.state = if s < 7 { 7 } else { 10 };
                let slot = r.tree(&mut self.slot[(length - 2).min(3)], 6);
                self.rep[0] = if slot < 4 {
                    slot
                } else {
                    let bits = (slot >> 1) as u32 - 1;
                    let base = (2 | slot & 1) << bits;
                    if slot < 14 {
                        base + r.back(&mut self.near[base - slot..], bits)
                    } else {
                        base + (r.direct(bits - 4) << 4) + r.back(&mut self.align, 4)
                    }
                };
            } else {
                if r.bit(&mut self.first[s]) == 0 {
                    if r.bit(&mut self.long[s][pos]) == 0 {
                        self.state = if s < 7 { 9 } else { 11 };
                        let at = out.len().checked_sub(self.rep[0] + 1).ok_or_else(|| bad("xz distance"))?;
                        out.push(out[at]);
                        continue;
                    }
                } else {
                    let n = if r.bit(&mut self.second[s]) == 0 { 1 } else { 2 + r.bit(&mut self.third[s]) };
                    self.rep[..=n].rotate_right(1);
                }
                length = self.again.read(&mut r, pos);
                self.state = if s < 7 { 8 } else { 11 };
            }
            let from = out.len().checked_sub(self.rep[0] + 1).ok_or_else(|| bad("xz distance"))?;
            if out.len() + length > end {
                return Err(bad("xz length"));
            }
            for i in from..from + length {
                out.push(out[i]);
            }
        }
        r.normal();
        if r.at != data.len() || r.code != 0 {
            return Err(bad("xz chunk"));
        }
        Ok(())
    }
}
fn crc64(sum: u64, data: &[u8]) -> u64 {
    static TABLE: std::sync::OnceLock<[u64; 256]> = std::sync::OnceLock::new();
    let t = TABLE.get_or_init(|| std::array::from_fn(|i| (0..8).fold(i as u64, |c, _| c >> 1 ^ if c & 1 == 1 { 0xC96C5795D7870F42 } else { 0 })));
    !data.iter().fold(!sum, |c, b| c >> 8 ^ t[(c as u8 ^ b) as usize])
}
enum At {
    Stream,
    Block,
    Chunk,
    End,
}
pub struct Xz<R> {
    src: R,
    at: At,
    /// Kind of check after each block and its value so far.
    check: u8,
    sum: (flate2::Crc, u64),
    read: u64,
    dict: usize,
    lzma: Option<Lzma>,
    out: Vec<u8>,
    given: usize,
    gone: usize,
    any: bool,
}
impl<R: Read> Xz<R> {
    pub fn new(src: R) -> Self {
        Xz { src, at: At::Stream, check: 0, sum: (flate2::Crc::new(), 0), read: 0, dict: 0, lzma: None, out: vec![], given: 0, gone: 0, any: false }
    }
    fn take(&mut self, n: usize) -> Result<Vec<u8>> {
        let mut b = vec![0; n];
        self.src.read_exact(&mut b)?;
        self.read += n as u64;
        Ok(b)
    }
    fn stream(&mut self) -> Result<()> {
        // Zeros in groups of four may stand between two streams.
        let mut head = [0; 12];
        loop {
            let mut n = 0;
            while n < 4 {
                match self.src.read(&mut head[n..4])? {
                    0 if n == 0 && self.any => {
                        self.at = At::End;
                        return Ok(());
                    }
                    0 => return Err(ErrorKind::UnexpectedEof.into()),
                    k => n += k,
                }
            }
            if head[..4] != [0; 4] || !self.any {
                break;
            }
        }
        self.src.read_exact(&mut head[4..])?;
        if head[..7] != [0xFD, b'7', b'z', b'X', b'Z', 0, 0] {
            return Err(bad("xz header"));
        }
        self.check = head[7] & 15;
        self.any = true;
        self.at = At::Block;
        Ok(())
    }
    fn block(&mut self) -> Result<()> {
        self.read = 0;
        let size = self.take(1)?[0] as usize * 4;
        if size == 0 {
            // The index and the footer. Their numbers repeat what was already checked.
            let number = |x: &mut Self| -> Result<u64> {
                let mut v = 0;
                for i in 0..9 {
                    let b = x.take(1)?[0];
                    v |= ((b & 127) as u64) << (7 * i);
                    if b < 128 {
                        return Ok(v);
                    }
                }
                Err(bad("xz index"))
            };
            for _ in 0..number(self)? * 2 {
                number(self)?;
            }
            let pad = (4 - self.read % 4) % 4;
            self.take(pad as usize + 4)?;
            if !self.take(12)?.ends_with(b"YZ") {
                return Err(bad("xz footer"));
            }
            self.at = At::Stream;
            return Ok(());
        }
        let head = self.take(size + 3)?;
        let flags = head[0];
        let mut at = 1;
        for _ in 0..(flags >> 6 & 1) + (flags >> 7) {
            while *head.get(at).ok_or_else(|| bad("xz block"))? > 127 {
                at += 1;
            }
            at += 1;
        }
        if flags & 3 != 0 || head.get(at..at + 2) != Some(&[0x21, 1]) {
            return Err(bad("This kind of xz file is not supported"));
        }
        let d = head[at + 2] as u32;
        if d > 40 {
            return Err(bad("xz block"));
        }
        self.dict = if d == 40 { u32::MAX as usize } else { (2 | d as usize & 1) << (d / 2 + 11) };
        if self.dict > 1 << 28 {
            return Err(bad("This xz file needs too much memory"));
        }
        self.sum = (flate2::Crc::new(), 0);
        self.read = 0;
        self.lzma = None;
        self.at = At::Chunk;
        Ok(())
    }
    fn chunk(&mut self) -> Result<()> {
        let kind = self.take(1)?[0];
        if kind == 0 {
            let pad = (4 - self.read % 4) % 4;
            self.take(pad as usize)?;
            let size = [0, 4, 4, 4, 8, 8, 8, 16, 16, 16, 32, 32, 32, 64, 64, 64][self.check as usize];
            let sum = self.take(size)?;
            if self.check == 1 && sum != self.sum.0.sum().to_le_bytes() || self.check == 4 && sum != self.sum.1.to_le_bytes() {
                return Err(bad("The xz file is damaged"));
            }
            self.at = At::Block;
            return Ok(());
        }
        if self.out.len() > self.dict + (8 << 20) {
            let cut = self.out.len() - self.dict;
            self.out.drain(..cut);
            self.gone += cut;
        }
        if kind == 1 || kind >= 0xE0 {
            self.out.clear();
            self.gone = 0;
        }
        self.given = self.out.len();
        let head = self.take(if kind < 3 { 2 } else if kind >= 0xC0 { 5 } else { 4 })?;
        let two = |i: usize| (head[i] as usize) << 8 | head[i + 1] as usize;
        if kind < 3 {
            let b = self.take(two(0) + 1)?;
            self.out.extend(b);
        } else if kind < 0x80 {
            return Err(bad("xz chunk"));
        } else {
            let (size, packed) = (((kind as usize & 31) << 16) + two(0) + 1, two(2) + 1);
            if kind >= 0xC0 {
                let p = head[4] as u32;
                let props = (p % 9, p / 9 % 5, p / 45);
                if p >= 225 || props.0 + props.1 > 4 {
                    return Err(bad("xz settings"));
                }
                self.lzma = Some(Lzma::new(props));
            } else if kind >= 0xA0 {
                self.lzma = self.lzma.as_ref().map(|l| Lzma::new(l.props));
            }
            let data = self.take(packed)?;
            let l = self.lzma.as_mut().ok_or_else(|| bad("xz chunk"))?;
            l.run(&data, size, &mut self.out, self.gone)?;
        }
        let new = &self.out[self.given..];
        match self.check {
            1 => self.sum.0.update(new),
            4 => self.sum.1 = crc64(self.sum.1, new),
            _ => {}
        }
        Ok(())
    }
}
impl<R: Read> Read for Xz<R> {
    fn read(&mut self, to: &mut [u8]) -> Result<usize> {
        while self.given == self.out.len() {
            match self.at {
                At::Stream => self.stream()?,
                At::Block => self.block()?,
                At::Chunk => self.chunk()?,
                At::End => return Ok(0),
            }
        }
        let n = to.len().min(self.out.len() - self.given);
        to[..n].copy_from_slice(&self.out[self.given..self.given + n]);
        self.given += n;
        Ok(n)
    }
}
