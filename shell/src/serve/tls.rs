//! HTTPS with the encryption of Windows. The certificate and its key come from PEM files of the user.
use super::http::Wire;
use std::{
    io::{self, Read, Write},
    net::TcpStream,
    path::Path,
    ptr::{null, null_mut},
    sync::Arc,
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Authentication::Identity::*, Credentials::SecHandle, Cryptography::*},
};
type R<T> = Result<T, &'static str>;
const BAD: &str = "Invalid TLS certificate or private key";
fn wide(t: &str) -> Vec<u16> {
    t.encode_utf16().chain([0]).collect()
}
/// The parts of a PEM file with their names.
fn parts(text: &str) -> Vec<(String, Vec<u8>)> {
    let mut l = vec![];
    let mut rest = text;
    while let Some((_, r)) = rest.split_once("-----BEGIN ") {
        let Some((name, r)) = r.split_once("-----") else { break };
        let Some((body, r)) = r.split_once(&format!("-----END {name}-----")) else { break };
        // Lines with a colon describe the part and do not belong to it.
        let b: String = body.lines().filter(|l| !l.contains(':')).flat_map(|l| l.trim().chars()).collect();
        if let Some(b) = crate::backend::decode(&b) {
            l.push((name.to_string(), b));
        }
        rest = r;
    }
    l
}
fn der(tag: u8, body: &[u8]) -> Vec<u8> {
    let n = body.len();
    let mut o = vec![tag];
    match n {
        0..=127 => o.push(n as u8),
        128..=255 => o.extend([0x81, n as u8]),
        256..=65535 => o.extend([0x82, (n >> 8) as u8, n as u8]),
        _ => o.extend([0x83, (n >> 16) as u8, (n >> 8) as u8, n as u8]),
    }
    o.extend_from_slice(body);
    o
}
/// The key in the one form that Windows reads.
fn key_of(name: &str, b: &[u8]) -> Option<Vec<u8>> {
    let wrap = |kind: Vec<u8>| der(0x30, &[&[2, 1, 0][..], &der(0x30, &kind), &der(4, b)].concat());
    match name {
        "PRIVATE KEY" => Some(b.to_vec()),
        "RSA PRIVATE KEY" => Some(wrap(vec![6, 9, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 1, 1, 5, 0])),
        "EC PRIVATE KEY" => {
            // The curve stands in the key as [0] { OID }.
            let i = b.windows(3).position(|w| w[0] == 0xa0 && w[2] == 6 && matches!(w[1], 7 | 10))?;
            let curve = b.get(i + 2..i + 2 + b[i + 1] as usize)?;
            Some(wrap([&[6, 7, 0x2a, 0x86, 0x48, 0xce, 0x3d, 2, 1][..], curve].concat()))
        }
        _ => None,
    }
}
struct Cert(*const CERT_CONTEXT);
impl Cert {
    fn new(b: &[u8]) -> R<Self> {
        let c = unsafe { CertCreateCertificateContext(X509_ASN_ENCODING, b.as_ptr(), b.len() as u32) };
        if c.is_null() { Err(BAD) } else { Ok(Cert(c)) }
    }
    fn signed_by(&self, up: &Cert) -> bool {
        let mut flags = CERT_STORE_SIGNATURE_FLAG;
        unsafe {
            let (a, b) = (&*(*self.0).pCertInfo, &*(*up.0).pCertInfo);
            CertCompareCertificateName(X509_ASN_ENCODING, &a.Issuer, &b.Subject) != 0 && CertVerifySubjectCertificateContext(self.0, up.0, &mut flags) != 0 && flags == 0
        }
    }
}
impl Drop for Cert {
    fn drop(&mut self) {
        unsafe { CertFreeCertificateContext(self.0) };
    }
}
/// The certificate and key of the server.
pub struct Identity {
    cred: SecHandle,
    key: NCRYPT_KEY_HANDLE,
    /// Certificates between ours and the root, which Windows must know to send them. Gone with the server.
    between: Vec<usize>,
    _cert: Cert,
}
unsafe impl Send for Identity {}
unsafe impl Sync for Identity {}
impl Drop for Identity {
    fn drop(&mut self) {
        unsafe {
            FreeCredentialsHandle(&self.cred);
            for c in &self.between {
                CertDeleteCertificateFromStore(*c as *const CERT_CONTEXT);
            }
            if self.key != 0 {
                NCryptDeleteKey(self.key, NCRYPT_SILENT_FLAG);
            }
        }
    }
}
/// win-acme writes the certificate and its chain into two files.
fn chain(path: &Path, own: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    let name = path.to_string_lossy().to_string();
    let Some(base) = name.len().checked_sub(8).filter(|n| name.is_char_boundary(*n) && name[*n..].eq_ignore_ascii_case("-crt.pem")).map(|n| &name[..n]) else { return own };
    if own.len() != 1 {
        return own;
    }
    let l: Vec<Vec<u8>> = std::fs::read_to_string(format!("{base}-chain.pem")).map(|t| parts(&t)).unwrap_or_default().into_iter().filter(|p| p.0 == "CERTIFICATE").map(|p| p.1).collect();
    let good = l.len() > 1 && l[0] == own[0] && l.windows(2).all(|w| matches!((Cert::new(&w[0]), Cert::new(&w[1])), (Ok(a), Ok(b)) if w[0] != w[1] && a.signed_by(&b)));
    if good { l } else { own }
}
impl Identity {
    /// `label` names the place where Windows holds the key while the server runs.
    pub fn read(cert: &Path, key: &Path, label: &str) -> R<Arc<Self>> {
        let text = |p: &Path| std::fs::read_to_string(p).map_err(|_| BAD);
        let own: Vec<Vec<u8>> = parts(&text(cert)?).into_iter().filter(|p| p.0 == "CERTIFICATE").map(|p| p.1).collect();
        let all = chain(cert, own);
        let first = Cert::new(all.first().ok_or(BAD)?)?;
        let mut secret = parts(&text(key)?).iter().find_map(|p| key_of(&p.0, &p.1)).ok_or(BAD)?;
        let good = |r: i32| if r == 0 { Ok(()) } else { Err(BAD) };
        let mut id = Identity { cred: SecHandle { dwLower: 0, dwUpper: 0 }, key: 0, between: vec![], _cert: first };
        unsafe {
            let mut place = 0;
            good(NCryptOpenStorageProvider(&mut place, MS_KEY_STORAGE_PROVIDER, 0))?;
            let mut name = wide(label);
            let buffer = BCryptBuffer { cbBuffer: name.len() as u32 * 2, BufferType: NCRYPTBUFFER_PKCS_KEY_NAME, pvBuffer: name.as_mut_ptr().cast() };
            let list = BCryptBufferDesc { ulVersion: 0, cBuffers: 1, pBuffers: &buffer as *const _ as *mut _ };
            let r = NCryptImportKey(place, 0, NCRYPT_PKCS8_PRIVATE_KEY_BLOB, &list, &mut id.key, secret.as_ptr(), secret.len() as u32, NCRYPT_SILENT_FLAG | NCRYPT_OVERWRITE_KEY_FLAG);
            secret.fill(0);
            NCryptFreeObject(place);
            good(r)?;
            let mut provider = wide("Microsoft Software Key Storage Provider");
            let info = CRYPT_KEY_PROV_INFO { pwszContainerName: name.as_mut_ptr(), pwszProvName: provider.as_mut_ptr(), dwProvType: 0, dwFlags: NCRYPT_SILENT_FLAG, cProvParam: 0, rgProvParam: null_mut(), dwKeySpec: 0 };
            if CertSetCertificateContextProperty(id._cert.0, CERT_KEY_PROV_INFO_PROP_ID, 0, (&info as *const CRYPT_KEY_PROV_INFO).cast()) == 0 {
                return Err(BAD);
            }
            // The key must belong to the certificate.
            let (mut k, mut spec, mut free) = (0, 0, 0);
            if CryptAcquireCertificatePrivateKey(id._cert.0, CRYPT_ACQUIRE_COMPARE_KEY_FLAG | CRYPT_ACQUIRE_ONLY_NCRYPT_KEY_FLAG | CRYPT_ACQUIRE_SILENT_FLAG, null(), &mut k, &mut spec, &mut free) == 0 {
                return Err(BAD);
            }
            if free != 0 {
                NCryptFreeObject(k);
            }
            if all.len() > 1 {
                let store = CertOpenStore(CERT_STORE_PROV_SYSTEM_W, 0, 0, CERT_SYSTEM_STORE_CURRENT_USER, wide("CA").as_ptr().cast());
                for c in all[1..].iter().filter_map(|c| Cert::new(c).ok()).filter(|c| !store.is_null() && !c.signed_by(c)) {
                    let mut kept = null_mut();
                    if CertAddCertificateContextToStore(store, c.0, CERT_STORE_ADD_NEW, &mut kept) != 0 {
                        id.between.push(kept as usize);
                    }
                }
                if !store.is_null() {
                    CertCloseStore(store, 0);
                }
            }
            // Nothing older than TLS 1.2.
            let mut old = TLS_PARAMETERS { grbitDisabledProtocols: 0x3fc, ..std::mem::zeroed() };
            let mut certs = [id._cert.0 as *mut CERT_CONTEXT];
            let ask = SCH_CREDENTIALS { dwVersion: SCH_CREDENTIALS_VERSION, cCreds: 1, paCred: certs.as_mut_ptr(), dwFlags: SCH_USE_STRONG_CRYPTO | SCH_CRED_NO_SYSTEM_MAPPER, cTlsParameters: 1, pTlsParameters: &mut old, ..std::mem::zeroed() };
            good(AcquireCredentialsHandleW(null(), UNISP_NAME_W, SECPKG_CRED_INBOUND, null(), (&ask as *const SCH_CREDENTIALS).cast(), None, null(), &mut id.cred, null_mut()))?;
        }
        Ok(Arc::new(id))
    }
    pub fn wrap(self: &Arc<Self>, tcp: TcpStream) -> Option<Box<dyn Wire>> {
        let mut t = Tls { id: self.clone(), tcp, ctx: None, sizes: unsafe { std::mem::zeroed() }, raw: vec![], plain: vec![], at: 0 };
        t.greet().ok()?;
        let r = unsafe { QueryContextAttributesW(t.ctx.as_ref()?, SECPKG_ATTR_STREAM_SIZES, (&mut t.sizes as *mut SecPkgContext_StreamSizes).cast()) };
        (r == 0).then(|| Box::new(t) as Box<dyn Wire>)
    }
}
struct Tls {
    id: Arc<Identity>,
    tcp: TcpStream,
    ctx: Option<SecHandle>,
    sizes: SecPkgContext_StreamSizes,
    /// Received and still encrypted.
    raw: Vec<u8>,
    plain: Vec<u8>,
    at: usize,
}
impl Drop for Tls {
    fn drop(&mut self) {
        if let Some(c) = &self.ctx {
            unsafe { DeleteSecurityContext(c) };
        }
    }
}
fn part(kind: u32, b: &mut [u8]) -> SecBuffer {
    SecBuffer { cbBuffer: b.len() as u32, BufferType: kind, pvBuffer: b.as_mut_ptr().cast() }
}
const EMPTY: SecBuffer = SecBuffer { cbBuffer: 0, BufferType: SECBUFFER_EMPTY, pvBuffer: null_mut() };
fn lost() -> io::Error {
    io::ErrorKind::ConnectionAborted.into()
}
impl Tls {
    fn more(&mut self) -> io::Result<usize> {
        let at = self.raw.len();
        self.raw.resize(at + (17 << 10), 0);
        let r = self.tcp.read(&mut self.raw[at..]);
        self.raw.truncate(at + *r.as_ref().unwrap_or(&0));
        r
    }
    /// The start of the connection, and later changes of its keys.
    fn greet(&mut self) -> io::Result<()> {
        loop {
            if self.raw.is_empty() && self.more()? == 0 {
                return Err(lost());
            }
            let mut have = self.raw.clone();
            let mut input = [part(SECBUFFER_TOKEN, &mut have), EMPTY];
            let list = SecBufferDesc { ulVersion: SECBUFFER_VERSION, cBuffers: 2, pBuffers: input.as_mut_ptr() };
            let mut output = [SecBuffer { BufferType: SECBUFFER_TOKEN, ..EMPTY }, SecBuffer { BufferType: SECBUFFER_ALERT, ..EMPTY }];
            let mut to = SecBufferDesc { ulVersion: SECBUFFER_VERSION, cBuffers: 2, pBuffers: output.as_mut_ptr() };
            let (mut new, mut flags) = (SecHandle { dwLower: 0, dwUpper: 0 }, 0);
            let want = ASC_REQ_SEQUENCE_DETECT | ASC_REQ_REPLAY_DETECT | ASC_REQ_CONFIDENTIALITY | ASC_REQ_EXTENDED_ERROR | ASC_REQ_ALLOCATE_MEMORY | ASC_REQ_STREAM;
            let old = self.ctx.as_ref().map_or(null(), |c| c as *const SecHandle);
            let r = unsafe { AcceptSecurityContext(&self.id.cred, old, &list, want, 0, &mut new, &mut to, &mut flags, null_mut()) };
            if self.ctx.is_none() && (r == SEC_E_OK || r == SEC_I_CONTINUE_NEEDED) {
                self.ctx = Some(new);
            }
            let mut sent = Ok(());
            for b in output {
                if !b.pvBuffer.is_null() {
                    if b.cbBuffer > 0 && sent.is_ok() {
                        sent = self.tcp.write_all(unsafe { std::slice::from_raw_parts(b.pvBuffer.cast(), b.cbBuffer as usize) });
                    }
                    unsafe { FreeContextBuffer(b.pvBuffer) };
                }
            }
            sent?;
            match r {
                SEC_E_INCOMPLETE_MESSAGE => {
                    if self.raw.len() > 256 << 10 || self.more()? == 0 {
                        return Err(lost());
                    }
                    continue;
                }
                SEC_E_OK | SEC_I_CONTINUE_NEEDED => {
                    let left = if input[1].BufferType == SECBUFFER_EXTRA { input[1].cbBuffer as usize } else { 0 };
                    self.raw.drain(..self.raw.len().saturating_sub(left));
                    if r == SEC_E_OK {
                        return Ok(());
                    }
                }
                _ => return Err(lost()),
            }
        }
    }
}
impl Read for Tls {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        while self.at == self.plain.len() {
            self.plain.clear();
            self.at = 0;
            if self.raw.is_empty() && self.more()? == 0 {
                return Ok(0);
            }
            let mut b = [part(SECBUFFER_DATA, &mut self.raw), EMPTY, EMPTY, EMPTY];
            let list = SecBufferDesc { ulVersion: SECBUFFER_VERSION, cBuffers: 4, pBuffers: b.as_mut_ptr() };
            let r = unsafe { DecryptMessage(self.ctx.as_ref().ok_or_else(lost)?, &list, 0, null_mut()) };
            match r {
                SEC_E_INCOMPLETE_MESSAGE => {
                    if self.raw.len() > 256 << 10 || self.more()? == 0 {
                        return Err(lost());
                    }
                }
                SEC_E_OK | SEC_I_RENEGOTIATE => {
                    for p in b.iter().filter(|p| p.BufferType == SECBUFFER_DATA && p.cbBuffer > 0) {
                        self.plain.extend_from_slice(unsafe { std::slice::from_raw_parts(p.pvBuffer.cast(), p.cbBuffer as usize) });
                    }
                    let left = b.iter().find(|p| p.BufferType == SECBUFFER_EXTRA).map_or(0, |p| p.cbBuffer as usize);
                    self.raw.drain(..self.raw.len().saturating_sub(left));
                    if r == SEC_I_RENEGOTIATE {
                        self.greet()?;
                    }
                }
                SEC_I_CONTEXT_EXPIRED => return Ok(0),
                _ => return Err(lost()),
            }
        }
        let n = to.len().min(self.plain.len() - self.at);
        to[..n].copy_from_slice(&self.plain[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}
impl Write for Tls {
    fn write(&mut self, from: &[u8]) -> io::Result<usize> {
        let (h, t) = (self.sizes.cbHeader as usize, self.sizes.cbTrailer as usize);
        let n = from.len().min(self.sizes.cbMaximumMessage as usize);
        if n == 0 {
            return Ok(0);
        }
        let mut all = vec![0; h + n + t];
        all[h..h + n].copy_from_slice(&from[..n]);
        let (a, rest) = all.split_at_mut(h);
        let (b, c) = rest.split_at_mut(n);
        let mut l = [part(SECBUFFER_STREAM_HEADER, a), part(SECBUFFER_DATA, b), part(SECBUFFER_STREAM_TRAILER, c), EMPTY];
        let list = SecBufferDesc { ulVersion: SECBUFFER_VERSION, cBuffers: 4, pBuffers: l.as_mut_ptr() };
        if unsafe { EncryptMessage(self.ctx.as_ref().ok_or_else(lost)?, 0, &list, 0) } != 0 {
            return Err(lost());
        }
        let size = l[..3].iter().map(|b| b.cbBuffer as usize).sum::<usize>();
        self.tcp.write_all(&all[..size.min(all.len())])?;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.tcp.flush()
    }
}
impl Wire for Tls {
    fn tcp(&self) -> &TcpStream {
        &self.tcp
    }
    fn secure(&self) -> bool {
        true
    }
}
