//! Talking to PrismGuardService over \\.\pipe\PrismGuard: each message is a length (u32, little endian) and JSON.
//! The client lets the service identify it but not act as it, and only believes a pipe made by SYSTEM or the
//! administrators (another program could otherwise take the name first and answer in the service's place).
use serde::Deserialize;
use serde_json::Value;
use std::borrow::Cow;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::Authorization::*;
use windows_sys::Win32::Security::*;
use windows_sys::Win32::Storage::FileSystem::*;

pub const DEFAULT: &str = r"\\.\pipe\PrismGuard";
/// Read and write data and read the pipe's owner; nothing else
pub const CLIENT_ACCESS: u32 = 0x0012_008B;

/// The pipe's name, and whether it is the real one. PRISMGUARD_PIPE names another, for tests with a service run by hand.
pub fn name() -> (String, bool) {
    match std::env::var("PRISMGUARD_PIPE") {
        Ok(n) if n.starts_with(r"\\.\pipe\") && n.len() < 200 => (n, false),
        _ => (DEFAULT.to_string(), true),
    }
}

pub fn read_msg(h: HANDLE, max: usize) -> Option<Vec<u8>> {
    let mut len = [0u8; 4];
    read_exact(h, &mut len)?;
    let n = u32::from_le_bytes(len) as usize;
    if n > max {
        return None;
    }
    let mut b = vec![0u8; n];
    read_exact(h, &mut b)?;
    Some(b)
}

fn read_exact(h: HANDLE, mut b: &mut [u8]) -> Option<()> {
    while !b.is_empty() {
        let mut got = 0u32;
        // SAFETY: reads into the live slice
        if unsafe { ReadFile(h, b.as_mut_ptr(), b.len() as u32, &mut got, std::ptr::null_mut()) } == 0 || got == 0 {
            return None;
        }
        b = &mut b[got as usize..];
    }
    Some(())
}

pub fn write_msg(h: HANDLE, body: &[u8]) -> bool {
    let mut m = (body.len() as u32).to_le_bytes().to_vec();
    m.extend(body);
    let mut done = 0usize;
    while done < m.len() {
        let mut n = 0u32;
        // SAFETY: writes from the live buffer
        if unsafe { WriteFile(h, m[done..].as_ptr(), (m.len() - done) as u32, &mut n, std::ptr::null_mut()) } == 0 || n == 0 {
            return false;
        }
        done += n as usize;
    }
    true
}

/// "S-1-5-…" of a SID
///
/// # Safety
/// `sid` must point at a valid SID
pub unsafe fn sid_text(sid: PSID) -> String {
    let mut s: windows_sys::core::PWSTR = std::ptr::null_mut();
    unsafe {
        if ConvertSidToStringSidW(sid, &mut s) == 0 {
            return String::new();
        }
        let mut n = 0;
        while *s.add(n) != 0 {
            n += 1;
        }
        let out = String::from_utf16_lossy(std::slice::from_raw_parts(s, n));
        LocalFree(s as _);
        out
    }
}

/// Who made the other end of a pipe
fn owner(h: HANDLE) -> String {
    let mut sid: PSID = std::ptr::null_mut();
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: the descriptor Windows allocates is freed with LocalFree; the SID points into it
    unsafe {
        if GetSecurityInfo(h, SE_KERNEL_OBJECT, OWNER_SECURITY_INFORMATION, &mut sid, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), &mut sd) != 0 {
            return String::new();
        }
        let s = sid_text(sid);
        LocalFree(sd as _);
        s
    }
}

pub struct Conn(HANDLE);

// SAFETY: a pipe handle may be used from any thread; one request at a time through &mut self
unsafe impl Send for Conn {}

impl Drop for Conn {
    fn drop(&mut self) {
        // SAFETY: our own handle
        unsafe { CloseHandle(self.0) };
    }
}

#[derive(Debug, PartialEq)]
pub enum Refused {
    /// No service is running (or it is starting)
    Absent,
    /// The pipe was made by someone other than SYSTEM or the administrators
    NotTheService(String),
    Other(u32),
}

impl Conn {
    pub fn open() -> Result<Conn, Refused> {
        let (n, real) = name();
        let w = crate::wide(&n);
        // SAFETY: documented call; the handle is owned by Conn
        let h = unsafe { CreateFileW(w.as_ptr(), CLIENT_ACCESS, 0, std::ptr::null(), OPEN_EXISTING, SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION, std::ptr::null_mut()) };
        if h == INVALID_HANDLE_VALUE {
            // SAFETY: plain call
            let e = unsafe { GetLastError() };
            return Err(if e == ERROR_FILE_NOT_FOUND || e == ERROR_PIPE_BUSY { Refused::Absent } else { Refused::Other(e) });
        }
        let c = Conn(h);
        if real {
            let o = owner(h);
            if o != "S-1-5-18" && o != "S-1-5-32-544" {
                return Err(Refused::NotTheService(o));
            }
        }
        Ok(c)
    }

    pub fn ask(&mut self, req: &Value) -> Option<Value> {
        serde_json::from_slice(&self.ask_bytes(req)?).ok()
    }

    /// The reply as it came
    fn ask_bytes(&mut self, req: &Value) -> Option<Vec<u8>> {
        if !write_msg(self.0, &serde_json::to_vec(req).ok()?) {
            return None;
        }
        read_msg(self.0, 64 << 20)
    }
}

/// One request on a new connection
pub fn ask(req: &Value) -> Result<Value, Refused> {
    Conn::open()?.ask(req).ok_or(Refused::Other(0))
}

/// One record in a "read" reply; its texts stay in the reply until they are taken over
#[derive(Deserialize)]
struct Row<'a> {
    at: u64,
    #[serde(borrow)]
    app: Cow<'a, str>,
    #[serde(borrow)]
    exe: Cow<'a, str>,
    kind: u8,
    #[serde(borrow)]
    target: Cow<'a, str>,
    outcome: u8,
    first: bool,
    #[serde(default)]
    count: u32,
}

#[derive(Deserialize)]
struct Reply<'a> {
    ok: bool,
    next: Option<u64>,
    #[serde(borrow, default)]
    events: Vec<Row<'a>>,
}

/// The records in a "read" reply, and where the next read starts
fn events_of(reply: &[u8]) -> Option<(Vec<pg_core::Event>, Option<u64>)> {
    let r: Reply = serde_json::from_slice(reply).ok().filter(|r: &Reply| r.ok)?;
    let one = |r: Row| Some(pg_core::Event { at: r.at, app: r.app.into(), exe: r.exe.into(), kind: pg_core::Kind::from_code(r.kind)?, target: r.target.into(), outcome: pg_core::Outcome::from_code(r.outcome)?, first: r.first, count: r.count.max(1) });
    Some((r.events.into_iter().filter_map(one).collect(), r.next))
}

/// How much of a day's file is asked for at once
const PIECE: u64 = 512 << 10;

/// Records of one shelf and day from `from` on, a piece at a time: (records, where the next read starts, whether there
/// may be more now). A service older than 0.0.23 sends all of them.
pub fn read_piece(c: &mut Conn, shelf: pg_core::Shelf, day: i64, from: u64) -> Option<(Vec<pg_core::Event>, u64, bool)> {
    let name = if shelf == pg_core::Shelf::Dns { "dns" } else { "log" };
    let (v, next) = events_of(&c.ask_bytes(&serde_json::json!({"op": "read", "shelf": name, "day": day, "from": from, "max": PIECE}))?)?;
    let next = next.unwrap_or(from).max(from);
    // a piece ends before the first record that doesn't fit: less than all of it can still be the last one
    Some((v, next, next > from && next - from + (200 << 10) > PIECE))
}

/// All records of one shelf and day from `from` on: (records, where the next read starts)
pub fn read(c: &mut Conn, shelf: pg_core::Shelf, day: i64, mut from: u64) -> Option<(Vec<pg_core::Event>, u64)> {
    let mut all = vec![];
    loop {
        let (v, next, more) = read_piece(c, shelf, day, from)?;
        all.extend(v);
        from = next;
        if !more {
            return Some((all, from));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_from_the_service() {
        let r = serde_json::json!({"ok": true, "next": 99, "events": [
            {"at": 1766000000u64, "app": "示例网盘", "exe": r"C:\Program Files\Demo\demo.exe", "kind": 1, "target": "文档", "outcome": 1, "first": true, "count": 300},
            {"at": 1, "app": "x", "exe": "", "kind": 200, "target": "", "outcome": 1, "first": false, "count": 1}]});
        let (v, next) = events_of(&serde_json::to_vec(&r).unwrap()).unwrap();
        assert_eq!((v.len(), next), (1, Some(99)), "an unknown kind is skipped");
        assert!(events_of(br#"{"ok": false, "error": "which day?"}"#).is_none() && events_of(b"x").is_none());
        assert_eq!((v[0].kind, v[0].count, v[0].first, v[0].target.as_str()), (pg_core::Kind::Open, 300, true, "文档"));
    }
}
