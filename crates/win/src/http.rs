//! The only place PrismGuard goes on the internet: asking GitHub for its newest version and downloading its installer
//! (crates/app/src/update.rs). Windows' own WinHTTP, HTTPS only, through the proxy Windows is set to use; nothing is
//! sent but the address and a User-Agent naming PrismGuard and its version.
use crate::wide;
use windows_sys::Win32::Networking::WinHttp::*;

/// A WinHTTP handle, closed when dropped
struct H(*mut core::ffi::c_void);

impl Drop for H {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: a handle WinHTTP gave us
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

fn last() -> String {
    // SAFETY: plain call
    format!("error {}", unsafe { windows_sys::Win32::Foundation::GetLastError() })
}

/// The bytes at an https:// address, at most `max` of them; Err says why not (no connection, HTTP status, too big).
/// `progress` is told the bytes so far and the whole size when the server says it.
pub fn get(url: &str, accept: &str, max: usize, mut progress: impl FnMut(usize, Option<usize>)) -> Result<Vec<u8>, String> {
    let rest = url.strip_prefix("https://").ok_or("not https")?;
    let (host, path) = rest.split_once('/').map(|(h, p)| (h, format!("/{p}"))).unwrap_or((rest, "/".into()));
    if host.is_empty() || host.contains(['@', ':', ' ']) {
        return Err("not a plain address".into());
    }
    let agent = wide(&format!("PrismGuard/{}", env!("CARGO_PKG_VERSION")));
    // SAFETY: documented calls; every handle is closed by H; buffers are as long as we say
    unsafe {
        let session = H(WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, std::ptr::null(), std::ptr::null(), 0));
        if session.0.is_null() {
            return Err(last());
        }
        let tls: u32 = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3;
        WinHttpSetOption(session.0, WINHTTP_OPTION_SECURE_PROTOCOLS, (&raw const tls).cast(), 4);
        // name lookup, connecting, sending, each answer: 15 seconds
        WinHttpSetTimeouts(session.0, 15_000, 15_000, 15_000, 15_000);
        let connect = H(WinHttpConnect(session.0, wide(host).as_ptr(), 443, 0));
        if connect.0.is_null() {
            return Err(last());
        }
        let req = H(WinHttpOpenRequest(connect.0, wide("GET").as_ptr(), wide(&path).as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), WINHTTP_FLAG_SECURE));
        if req.0.is_null() {
            return Err(last());
        }
        // redirects (GitHub sends downloads elsewhere) are followed, never from https to http
        let headers = wide(&format!("Accept: {accept}\r\n"));
        if WinHttpSendRequest(req.0, headers.as_ptr(), u32::MAX, std::ptr::null(), 0, 0, 0) == 0 || WinHttpReceiveResponse(req.0, std::ptr::null_mut()) == 0 {
            return Err(last());
        }
        let number = |what: u32| {
            let (mut v, mut n) = (0u32, 4u32);
            (WinHttpQueryHeaders(req.0, what | WINHTTP_QUERY_FLAG_NUMBER, std::ptr::null(), (&raw mut v).cast(), &mut n, std::ptr::null_mut()) != 0).then_some(v)
        };
        let status = number(WINHTTP_QUERY_STATUS_CODE).unwrap_or(0);
        if status != 200 {
            return Err(format!("HTTP {status}"));
        }
        let whole = number(WINHTTP_QUERY_CONTENT_LENGTH).map(|v| v as usize);
        if whole.is_some_and(|w| w > max) {
            return Err("too big".into());
        }
        let mut out = Vec::with_capacity(whole.unwrap_or(0).min(max));
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut n = 0u32;
            if WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n) == 0 {
                return Err(last());
            }
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n as usize]);
            if out.len() > max {
                return Err("too big".into());
            }
            progress(out.len(), whole);
        }
        if whole.is_some_and(|w| w != out.len()) {
            return Err("cut short".into());
        }
        Ok(out)
    }
}

/// SHA-256 of some bytes, as 64 lower-case hex digits
pub fn sha256(data: &[u8]) -> String {
    use windows_sys::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
    let mut out = [0u8; 32];
    // SAFETY: Windows' SHA-256 pseudo-handle, input and output as long as we say
    let s = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, std::ptr::null(), 0, data.as_ptr(), data.len() as u32, out.as_mut_ptr(), 32) };
    assert!(s >= 0, "BCryptHash failed: {s:#x}");
    out.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_is_right() {
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn only_https_is_asked() {
        assert!(get("http://example.com/", "*/*", 10, |_, _| {}).is_err());
        assert!(get("https://user@example.com/", "*/*", 10, |_, _| {}).is_err());
    }
}

#[cfg(test)]
mod online {
    use super::*;

    /// Goes on the internet: cargo test -p pg-win -- --ignored reaches_github
    #[test]
    #[ignore]
    fn reaches_github() {
        let b = get("https://api.github.com/repos/rust-lang/rust/releases/latest", "application/vnd.github+json", 4 << 20, |_, _| {}).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&b).unwrap();
        assert!(v["tag_name"].as_str().is_some_and(|t| !t.is_empty()));
        assert_eq!(get("https://api.github.com/repos/rust-lang/rust/releases/tags/no-such-tag-here", "application/vnd.github+json", 1 << 20, |_, _| {}).unwrap_err(), "HTTP 404");
    }
}
