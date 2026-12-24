//! Keys, passwords and signatures. The ciphers are the ones of Windows.
use sha2::{Digest, Sha256};
use windows_sys::Win32::Security::Cryptography::*;
pub use crate::work::random;
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}
pub fn unhex(t: &str) -> Option<Vec<u8>> {
    (t.len() % 2 == 0 && t.is_ascii()).then(|| (0..t.len()).step_by(2).map(|i| u8::from_str_radix(&t[i..i + 2], 16).ok()).collect::<Option<_>>()).flatten()
}
pub fn sha(b: impl AsRef<[u8]>) -> [u8; 32] {
    Sha256::digest(b.as_ref()).into()
}
pub fn sha_hex(b: impl AsRef<[u8]>) -> String {
    hex(&sha(b))
}
/// Takes as long for every wrong value.
pub fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}
/// Base64 for addresses, without fill.
pub fn url64(b: &[u8]) -> String {
    crate::backend::encode(b).trim_end_matches('=').replace('+', "-").replace('/', "_")
}
pub fn unurl64(t: &str) -> Option<Vec<u8>> {
    crate::backend::decode(&t.replace('-', "+").replace('_', "/"))
}
pub fn token(n: usize) -> String {
    let b: [u8; 64] = random();
    url64(&b[..n])
}
pub fn uuid() -> String {
    let mut b: [u8; 16] = random();
    b[6] = b[6] & 15 | 64;
    b[8] = b[8] & 63 | 128;
    let h = hex(&b);
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}
fn hmac(key: &[u8], text: &[&[u8]]) -> [u8; 32] {
    let mut k = [0; 64];
    if key.len() > 64 { k[..32].copy_from_slice(&sha(key)) } else { k[..key.len()].copy_from_slice(key) }
    let pad = |x: u8| k.map(|b| b ^ x);
    let mut inner = Sha256::new_with_prefix(pad(0x36));
    text.iter().for_each(|t| inner.update(t));
    Sha256::new_with_prefix(pad(0x5c)).chain_update(inner.finalize()).finalize().into()
}
/// One round of PBKDF2.
fn stretch(pass: &[u8], salt: &[u8], n: usize) -> Vec<u8> {
    let mut out: Vec<u8> = (1..=n.div_ceil(32) as u32).flat_map(|i| hmac(pass, &[salt, &i.to_be_bytes()])).collect();
    out.truncate(n);
    out
}
fn salsa(b: &mut [u32; 16]) {
    let mut x = *b;
    const STEPS: [[usize; 4]; 8] = [[4, 0, 12, 8], [9, 5, 1, 13], [14, 10, 6, 2], [3, 15, 11, 7], [1, 0, 3, 2], [6, 5, 4, 7], [11, 10, 9, 8], [12, 15, 14, 13]];
    for _ in 0..4 {
        for [a, b, d, c] in STEPS {
            x[a] ^= x[b].wrapping_add(x[d]).rotate_left(7);
            x[c] ^= x[a].wrapping_add(x[b]).rotate_left(9);
            x[d] ^= x[c].wrapping_add(x[a]).rotate_left(13);
            x[b] ^= x[d].wrapping_add(x[c]).rotate_left(18);
        }
    }
    for (b, x) in b.iter_mut().zip(x) {
        *b = b.wrapping_add(x);
    }
}
fn mix(b: &mut [u32], y: &mut [u32]) {
    let mut x: [u32; 16] = b[b.len() - 16..].try_into().unwrap();
    let half = b.len() / 32;
    for (i, c) in b.chunks_exact(16).enumerate() {
        x.iter_mut().zip(c).for_each(|(x, c)| *x ^= c);
        salsa(&mut x);
        let to = (i / 2 + i % 2 * half) * 16;
        y[to..to + 16].copy_from_slice(&x);
    }
    b.copy_from_slice(y);
}
/// scrypt with N 16384, r 8, p 1 and 32 bytes, as Node uses it by default. It needs 16 MB for a moment.
pub fn scrypt(pass: &[u8], salt: &[u8], len: usize) -> Vec<u8> {
    const N: usize = 16_384;
    const W: usize = 256;
    let mut b: Vec<u32> = stretch(pass, salt, W * 4).chunks(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
    let (mut v, mut y) = (vec![0u32; N * W], vec![0u32; W]);
    for i in 0..N {
        v[i * W..][..W].copy_from_slice(&b);
        mix(&mut b, &mut y);
    }
    for _ in 0..N {
        let j = b[W - 16] as usize % N;
        b.iter_mut().zip(&v[j * W..][..W]).for_each(|(b, v)| *b ^= v);
        mix(&mut b, &mut y);
    }
    let b: Vec<u8> = b.iter().flat_map(|w| w.to_le_bytes()).collect();
    stretch(pass, &b, len)
}
/// A closed algorithm or key.
struct Alg(BCRYPT_ALG_HANDLE);
impl Alg {
    fn open(id: *const u16) -> Option<Self> {
        let mut h = std::ptr::null_mut();
        (unsafe { BCryptOpenAlgorithmProvider(&mut h, id, std::ptr::null(), 0) } == 0).then_some(Alg(h))
    }
}
impl Drop for Alg {
    fn drop(&mut self) {
        unsafe { BCryptCloseAlgorithmProvider(self.0, 0) };
    }
}
struct Key(BCRYPT_KEY_HANDLE);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe { BCryptDestroyKey(self.0) };
    }
}
/// AES-256-GCM. `tag` is written when sealing and checked when opening.
fn gcm(key: &[u8; 32], iv: &[u8; 12], about: &[u8], from: &[u8], tag: &mut [u8; 16], open: bool) -> Option<Vec<u8>> {
    let a = Alg::open(BCRYPT_AES_ALGORITHM)?;
    unsafe {
        let mode = BCRYPT_CHAIN_MODE_GCM;
        if BCryptSetProperty(a.0, BCRYPT_CHAINING_MODE, mode as *const u8, 32, 0) != 0 {
            return None;
        }
        let mut k = std::ptr::null_mut();
        if BCryptGenerateSymmetricKey(a.0, &mut k, std::ptr::null_mut(), 0, key.as_ptr(), 32, 0) != 0 {
            return None;
        }
        let k = Key(k);
        let mut info: BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO = std::mem::zeroed();
        info.cbSize = size_of_val(&info) as u32;
        info.dwInfoVersion = 1;
        info.pbNonce = iv.as_ptr() as _;
        info.cbNonce = 12;
        info.pbAuthData = about.as_ptr() as _;
        info.cbAuthData = about.len() as u32;
        info.pbTag = tag.as_mut_ptr();
        info.cbTag = 16;
        // One more byte, so the address is valid for an empty text.
        let mut out = vec![0; from.len() + 1];
        let mut n = 0;
        let info = &info as *const _ as *const core::ffi::c_void;
        let run = if open { BCryptDecrypt } else { BCryptEncrypt };
        let r = run(k.0, from.as_ptr(), from.len() as u32, info, std::ptr::null_mut(), 0, out.as_mut_ptr(), from.len() as u32, &mut n, 0);
        out.truncate(n as usize);
        (r == 0).then_some(out)
    }
}
pub fn seal(key: &[u8; 32], iv: &[u8; 12], about: &[u8], text: &[u8]) -> Option<(Vec<u8>, [u8; 16])> {
    let mut tag = [0; 16];
    gcm(key, iv, about, text, &mut tag, false).map(|b| (b, tag))
}
pub fn unseal(key: &[u8; 32], iv: &[u8; 12], about: &[u8], text: &[u8], tag: &[u8; 16]) -> Option<Vec<u8>> {
    gcm(key, iv, about, text, &mut tag.clone(), true)
}
/// Whether a signature with SHA-256 belongs to a public RSA key.
pub fn signed(n: &[u8], e: &[u8], text: &[u8], signature: &[u8]) -> bool {
    let n = &n[n.iter().take_while(|b| **b == 0).count()..];
    if n.len() < 256 || e.is_empty() || e.len() > 8 {
        return false;
    }
    let mut blob: Vec<u8> = [BCRYPT_RSAPUBLIC_MAGIC, n.len() as u32 * 8, e.len() as u32, n.len() as u32, 0, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
    blob.extend_from_slice(e);
    blob.extend_from_slice(n);
    let Some(a) = Alg::open(BCRYPT_RSA_ALGORITHM) else { return false };
    unsafe {
        let mut k = std::ptr::null_mut();
        if BCryptImportKeyPair(a.0, std::ptr::null_mut(), BCRYPT_RSAPUBLIC_BLOB, &mut k, blob.as_ptr(), blob.len() as u32, 0) != 0 {
            return false;
        }
        let k = Key(k);
        let hash = sha(text);
        let pad = BCRYPT_PKCS1_PADDING_INFO { pszAlgId: BCRYPT_SHA256_ALGORITHM };
        BCryptVerifySignature(k.0, &pad as *const _ as _, hash.as_ptr(), 32, signature.as_ptr(), signature.len() as u32, BCRYPT_PAD_PKCS1) == 0
    }
}
#[test]
fn ciphers() {
    // Made with Node: scryptSync("4826", "0123456789abcdef", 32).
    let want = std::process::Command::new("node.exe").args(["-e", "const c=require('crypto');const k=Buffer.alloc(32,7),v=Buffer.alloc(12,9);const e=c.createCipheriv('aes-256-gcm',k,v);e.setAAD(Buffer.from('about'));const b=Buffer.concat([e.update('hello'),e.final()]);const {publicKey,privateKey}=c.generateKeyPairSync('rsa',{modulusLength:2048});const j=publicKey.export({format:'jwk'});process.stdout.write([c.scryptSync('4826','0123456789abcdef',32).toString('hex'),b.toString('hex'),e.getAuthTag().toString('hex'),j.n,j.e,c.sign('RSA-SHA256',Buffer.from('text'),privateKey).toString('base64url')].join(' '))"]).output();
    let Ok(o) = want else { return };
    let t = String::from_utf8(o.stdout).unwrap();
    let w: Vec<&str> = t.split(' ').collect();
    assert_eq!(hex(&scrypt(b"4826", b"0123456789abcdef", 32)), w[0]);
    let (b, tag) = seal(&[7; 32], &[9; 12], b"about", b"hello").unwrap();
    assert_eq!((hex(&b).as_str(), hex(&tag).as_str()), (w[1], w[2]));
    assert_eq!(unseal(&[7; 32], &[9; 12], b"about", &b, &tag).unwrap(), b"hello");
    assert!(unseal(&[7; 32], &[9; 12], b"x", &b, &tag).is_none());
    let (n, e, s) = (unurl64(w[3]).unwrap(), unurl64(w[4]).unwrap(), unurl64(w[5]).unwrap());
    assert!(signed(&n, &e, b"text", &s) && !signed(&n, &e, b"texT", &s));
}
