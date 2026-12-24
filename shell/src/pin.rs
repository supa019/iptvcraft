use std::ptr::{null, null_mut};
type Handle = *mut std::ffi::c_void;
#[link(name = "bcrypt")]
extern "system" {
    fn BCryptOpenAlgorithmProvider(
        h: *mut Handle,
        name: *const u16,
        provider: *const u16,
        flags: u32,
    ) -> i32;
    fn BCryptDeriveKeyPBKDF2(
        h: Handle,
        p: *const u8,
        n: u32,
        s: *const u8,
        m: u32,
        iterations: u64,
        out: *mut u8,
        len: u32,
        flags: u32,
    ) -> i32;
    fn BCryptCloseAlgorithmProvider(h: Handle, flags: u32) -> i32;
}
#[link(name = "crypt32")]
extern "system" {
    fn CryptStringToBinaryA(
        s: *const u8,
        n: u32,
        flags: u32,
        dst: *mut u8,
        len: *mut u32,
        skip: *mut u32,
        actual: *mut u32,
    ) -> i32;
}
fn decode<const N: usize>(s: &str) -> Option<[u8; N]> {
    let mut dst = [0; N];
    let mut len = N as u32;
    if s.len() > 64 {
        return None;
    }
    let ok = unsafe {
        CryptStringToBinaryA(
            s.as_ptr(),
            s.len() as u32,
            1,
            dst.as_mut_ptr(),
            &mut len,
            null_mut(),
            null_mut(),
        )
    };
    (ok != 0 && len == N as u32).then_some(dst)
}
fn encode(data: &[u8]) -> Option<String> {
    let mut text = [0u8; 64];
    let mut len = 64;
    // Base64 without line breaks.
    let ok = unsafe {
        windows_sys::Win32::Security::Cryptography::CryptBinaryToStringA(
            data.as_ptr(),
            data.len() as u32,
            0x40000001,
            text.as_mut_ptr(),
            &mut len,
        )
    };
    (ok != 0).then(|| String::from_utf8_lossy(&text[..len as usize]).into_owned())
}
pub fn record(pin: &str) -> Option<String> {
    let mut salt = [0u8; 16];
    let status = unsafe {
        windows_sys::Win32::Security::Cryptography::BCryptGenRandom(
            null_mut(),
            salt.as_mut_ptr(),
            16,
            2,
        )
    };
    if status != 0 {
        return None;
    }
    Some(format!(
        "v1$100000${}${}",
        encode(&salt)?,
        encode(&derive(pin, &salt)?)?
    ))
}
#[test]
fn pin_record() {
    let value = record("4826").unwrap();
    assert!(matches(&value, "4826") && !matches(&value, "4827"));
    assert_ne!(value, record("4826").unwrap());
}
pub fn matches(record: &str, pin: &str) -> bool {
    let parts: Vec<_> = record.split('$').collect();
    let ["v1", "100000", salt, hash] = parts.as_slice() else {
        return false;
    };
    let (Some(salt), Some(expected)) = (decode::<16>(salt), decode::<32>(hash)) else {
        return false;
    };
    let Some(derived) = derive(pin, &salt) else {
        return false;
    };
    derived
        .iter()
        .zip(expected)
        .fold(0, |diff, (a, b)| diff | (a ^ b))
        == 0
}
fn derive(pin: &str, salt: &[u8; 16]) -> Option<[u8; 32]> {
    let mut h = null_mut();
    let algorithm: Vec<_> = "SHA256\0".encode_utf16().collect();
    let mut derived = [0u8; 32];
    unsafe {
        if BCryptOpenAlgorithmProvider(&mut h, algorithm.as_ptr(), null(), 8) != 0 {
            return None;
        }
        let status = BCryptDeriveKeyPBKDF2(
            h,
            pin.as_ptr(),
            pin.len() as u32,
            salt.as_ptr(),
            16,
            100000,
            derived.as_mut_ptr(),
            32,
            0,
        );
        BCryptCloseAlgorithmProvider(h, 0);
        if status != 0 {
            return None;
        }
    }
    Some(derived)
}
