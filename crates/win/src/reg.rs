//! Reading the registry.

use crate::wide;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows_sys::Win32::System::Registry::*;

pub fn expand(s: &str) -> String {
    let w = wide(s);
    let mut buf = vec![0u16; 2048];
    // SAFETY: the output buffer is as long as we say
    let n = unsafe { ExpandEnvironmentStringsW(w.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
    if n == 0 || n as usize > buf.len() { s.to_string() } else { String::from_utf16_lossy(&buf[..n as usize - 1]) }
}

pub struct Key(HKEY);

impl Key {
    pub fn open(root: HKEY, path: &str) -> Option<Key> {
        let mut h = std::ptr::null_mut();
        // SAFETY: documented call
        (unsafe { RegOpenKeyExW(root, wide(path).as_ptr(), 0, KEY_READ, &mut h) } == 0).then_some(Key(h))
    }

    pub fn raw(&self) -> HKEY {
        self.0
    }

    pub fn subkeys(&self) -> Vec<String> {
        let mut out = vec![];
        let mut buf = [0u16; 512];
        for i in 0.. {
            let mut n = buf.len() as u32;
            // SAFETY: the buffer is n characters long
            let r = unsafe { RegEnumKeyExW(self.0, i, buf.as_mut_ptr(), &mut n, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) };
            if r != 0 {
                break;
            }
            out.push(String::from_utf16_lossy(&buf[..n as usize]));
        }
        out
    }

    /// Names and raw data of the values
    pub fn values(&self) -> Vec<(String, u32, Vec<u8>)> {
        let mut out = vec![];
        let mut name = [0u16; 512];
        let mut data = vec![0u8; 8192];
        for i in 0.. {
            let (mut n, mut d, mut ty) = (name.len() as u32, data.len() as u32, 0u32);
            // SAFETY: both buffers are as long as we say
            let r = unsafe { RegEnumValueW(self.0, i, name.as_mut_ptr(), &mut n, std::ptr::null(), &mut ty, data.as_mut_ptr(), &mut d) };
            if r == ERROR_MORE_DATA {
                continue;
            }
            if r != 0 {
                break;
            }
            out.push((String::from_utf16_lossy(&name[..n as usize]), ty, data[..d as usize].to_vec()));
        }
        out
    }

    pub fn qword(&self, name: &str) -> Option<u64> {
        let mut v = 0u64;
        let mut n = 8u32;
        // SAFETY: an 8-byte buffer for a REG_QWORD
        let r = unsafe { RegGetValueW(self.0, std::ptr::null(), wide(name).as_ptr(), RRF_RT_REG_QWORD, std::ptr::null_mut(), &mut v as *mut u64 as _, &mut n) };
        (r == 0).then_some(v)
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: a key we opened
        unsafe { RegCloseKey(self.0) };
    }
}

/// Text of a REG_SZ or REG_EXPAND_SZ value
pub fn reg_text(ty: u32, data: &[u8]) -> Option<String> {
    if ty != REG_SZ && ty != REG_EXPAND_SZ {
        return None;
    }
    let w: Vec<u16> = data.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
    Some(String::from_utf16_lossy(&w))
}

/// The ports of the proxies on this computer a person set (pg_core::proxy_ports): Windows' proxy setting while it is
/// on, and the proxy variables of their environment and the computer's. `sid` None: the person running this.
pub fn proxy_ports(sid: Option<&str>) -> Vec<u16> {
    let (root, pre) = match sid {
        Some(s) => (HKEY_USERS, format!("{s}\\")),
        None => (HKEY_CURRENT_USER, String::new()),
    };
    let mut v: Vec<u16> = vec![];
    let mut add = |t: &str| {
        for p in pg_core::proxy_ports(t) {
            if !v.contains(&p) {
                v.push(p);
            }
        }
    };
    if let Some(k) = Key::open(root, &format!(r"{pre}Software\Microsoft\Windows\CurrentVersion\Internet Settings")) {
        let vals = k.values();
        let on = vals.iter().any(|(n, ty, d)| n.eq_ignore_ascii_case("ProxyEnable") && *ty == REG_DWORD && d.iter().any(|b| *b != 0));
        for (_, ty, d) in vals.iter().filter(|(n, _, _)| on && n.eq_ignore_ascii_case("ProxyServer")) {
            if let Some(t) = reg_text(*ty, d) {
                add(&t);
            }
        }
    }
    for (root, path) in [(root, format!("{pre}Environment")), (HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment".to_string())] {
        let Some(k) = Key::open(root, &path) else { continue };
        for (n, ty, d) in k.values() {
            if matches!(n.to_ascii_lowercase().as_str(), "http_proxy" | "https_proxy" | "all_proxy")
                && let Some(t) = reg_text(ty, &d)
            {
                add(&t);
            }
        }
    }
    v
}
