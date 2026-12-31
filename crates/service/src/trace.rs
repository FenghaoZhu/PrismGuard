//! One real-time event session with the providers the service needs (administrator rights or SYSTEM for the kernel ones):
//!   Kernel-File      12 create, 30 new file, 26 delete, 27 rename: the path is the last field
//!   Kernel-Process   1 start (the program, so that short-lived processes still have a name), 2 stop
//!   Kernel-Network   12 / 28 TCP connection attempted, IPv4 / IPv6: process, remote address and port
//!   DNS-Client       3008 query finished: the name and the addresses it gave, to name the remote address
//!   Win32k           keyword AuditApiCalls: 1002 SetWindowsHookEx (type 13 = low-level keyboard hook),
//!                    1001 RegisterRawInputDevices (keyboard with RIDEV_INPUTSINK / RIDEV_EXINPUTSINK = also in the background)
//! Events are filtered by id where Windows allows it, and again here. Nothing of a file event is kept unless the file
//! lies in a watched place; nothing of other events unless the process runs as a user who asked PrismGuard to watch.
use crate::places::{Watch, device_path, to_drive, utf16_at};
use crate::sink::Sink;
use crate::procs;
use pg_core::Kind;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::net::IpAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Diagnostics::Etw::*;
use windows_sys::core::GUID;

const FILE: GUID = GUID::from_u128(0xEDD08927_9CC4_4E65_B970_C2560FB5C289);
const PROC: GUID = GUID::from_u128(0x22FB2CD6_0E7B_422B_A0C7_2FAD1FD0E716);
const NET: GUID = GUID::from_u128(0x7DD42A49_5329_4832_8DFD_43D979153A88);
const DNS: GUID = GUID::from_u128(0x1C95126E_7EEA_49A9_A3FE_A378B03DDB4D);
const W32K: GUID = GUID::from_u128(0x8C416C79_D49B_4F01_A467_E56D3AA8234C);

/// FlushTimer counts milliseconds (not in the SDK headers; measured)
const MS_FLUSH: u32 = 0x10;
const NAME: &str = "PrismGuard Service";

static SINK: OnceLock<Arc<Sink>> = OnceLock::new();
static STATUS: Mutex<BTreeMap<&'static str, String>> = Mutex::new(BTreeMap::new());
pub static EVENTS: AtomicU64 = AtomicU64::new(0);
pub static LOST: AtomicU64 = AtomicU64::new(0);
/// Keyboard watching seen in any program of any user (counted for the status, recorded only for those who asked)
pub static KEYBOARD_SEEN: AtomicU64 = AtomicU64::new(0);
/// Recording stopped by an administrator: events are still read (so the session doesn't fall behind) but not kept
pub static PAUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static DNS_NAMES: Mutex<Option<HashMap<IpAddr, String>>> = Mutex::new(None);

pub fn set(what: &'static str, v: impl Into<String>) {
    STATUS.lock().unwrap_or_else(|p| p.into_inner()).insert(what, v.into());
}

pub fn status() -> BTreeMap<&'static str, String> {
    STATUS.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

fn props(ms: bool) -> Vec<u64> {
    let name = pg_win::wide(NAME);
    let mut buf = vec![0u64; (size_of::<EVENT_TRACE_PROPERTIES>() + name.len() * 2) / 8 + 2];
    let p: *mut EVENT_TRACE_PROPERTIES = buf.as_mut_ptr().cast();
    // SAFETY: the buffer holds the struct and the name after it
    unsafe {
        (*p).Wnode.BufferSize = (buf.len() * 8) as u32;
        (*p).Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        (*p).Wnode.ClientContext = 2; // time stamps as FILETIME
        (*p).BufferSize = 64;
        (*p).MinimumBuffers = 8;
        (*p).MaximumBuffers = 64;
        (*p).LogFileMode = EVENT_TRACE_REAL_TIME_MODE | if ms { MS_FLUSH } else { 0 };
        (*p).FlushTimer = if ms { 200 } else { 1 };
        (*p).LoggerNameOffset = size_of::<EVENT_TRACE_PROPERTIES>() as u32;
    }
    buf
}

pub fn stop() {
    let mut b = props(false);
    let name = pg_win::wide(NAME);
    // SAFETY: stops our own session by name
    unsafe { ControlTraceW(Default::default(), name.as_ptr(), b.as_mut_ptr().cast(), EVENT_TRACE_CONTROL_STOP) };
}

/// Events and buffers the session lost so far
pub fn query_lost() -> Option<u64> {
    let mut b = props(false);
    let name = pg_win::wide(NAME);
    let p: *mut EVENT_TRACE_PROPERTIES = b.as_mut_ptr().cast();
    // SAFETY: queries our own session by name into a buffer of the right size
    unsafe {
        if ControlTraceW(Default::default(), name.as_ptr(), p, EVENT_TRACE_CONTROL_QUERY) != 0 {
            return None;
        }
        Some((*p).EventsLost as u64 + (*p).RealTimeBuffersLost as u64)
    }
}

fn enable(h: CONTROLTRACE_HANDLE, id: &GUID, level: u8, keywords: u64, ids: &[u16]) -> u32 {
    let mut f = vec![1u8, 0];
    f.extend((ids.len() as u16).to_le_bytes());
    for i in ids {
        f.extend(i.to_le_bytes());
    }
    let filter = EVENT_FILTER_DESCRIPTOR { Ptr: f.as_ptr() as u64, Size: f.len() as u32, Type: EVENT_FILTER_TYPE_EVENT_ID };
    // SAFETY: documented call; the filter outlives it
    unsafe {
        let params = ENABLE_TRACE_PARAMETERS { Version: ENABLE_TRACE_PARAMETERS_VERSION_2, EnableProperty: 0, ControlFlags: 0, SourceId: std::mem::zeroed(), EnableFilterDesc: &filter as *const _ as *mut _, FilterDescCount: 1 };
        let e = EnableTraceEx2(h, id, EVENT_CONTROL_CODE_ENABLE_PROVIDER, level, keywords, 0, 0, &params);
        if e == 0 || e == ERROR_ACCESS_DENIED {
            return e;
        }
        // a Windows that can't filter by event id: take all events of these keywords and filter here
        EnableTraceEx2(h, id, EVENT_CONTROL_CODE_ENABLE_PROVIDER, level, keywords, 0, 0, std::ptr::null())
    }
}

fn says(e: u32) -> String {
    match e {
        0 => "ok".into(),
        ERROR_ACCESS_DENIED => "denied (needs administrator rights)".into(),
        e => format!("error {e}"),
    }
}

/// Runs the session until `stop` is called. Err when it couldn't be started at all.
pub fn run(sink: Arc<Sink>) -> Result<(), u32> {
    let _ = SINK.set(sink);
    let name = pg_win::wide(NAME);
    let mut h: CONTROLTRACE_HANDLE = Default::default();
    // SAFETY: documented calls with buffers made by props()
    unsafe {
        let mut b = props(true);
        let mut e = StartTraceW(&mut h, name.as_ptr(), b.as_mut_ptr().cast());
        if e == ERROR_ALREADY_EXISTS {
            stop();
            b = props(true);
            e = StartTraceW(&mut h, name.as_ptr(), b.as_mut_ptr().cast());
        }
        if e == ERROR_INVALID_PARAMETER {
            // the millisecond flush timer is not documented; without it events come about a second later
            b = props(false);
            e = StartTraceW(&mut h, name.as_ptr(), b.as_mut_ptr().cast());
            set("flush", "1 s");
        } else {
            set("flush", "200 ms");
        }
        if e != 0 {
            set("session", says(e));
            return Err(e);
        }
        set("session", "ok");
        set("files", says(enable(h, &FILE, 4, 0x80 | 0x400 | 0x800 | 0x1000, &[12, 26, 27, 30])));
        set("processes", says(enable(h, &PROC, 4, 0x10, &[1, 2])));
        set("network", says(enable(h, &NET, 4, 0x30, &[12, 28])));
        set("dns", says(enable(h, &DNS, 4, 0, &[3008])));
        set("keyboard", says(enable(h, &W32K, 4, 0x400, &[1001, 1002])));
        let mut n = name.clone();
        let mut l: EVENT_TRACE_LOGFILEW = std::mem::zeroed();
        l.LoggerName = n.as_mut_ptr();
        l.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
        l.Anonymous2.EventRecordCallback = Some(on_event);
        let t = OpenTraceW(&mut l);
        if t.Value == u64::MAX {
            let e = GetLastError();
            stop();
            set("session", says(e));
            return Err(e);
        }
        ProcessTrace(&t, 1, std::ptr::null(), std::ptr::null());
        CloseTrace(t);
    }
    set("session", "stopped");
    Ok(())
}

struct Local {
    generation: u64,
    places: Arc<crate::places::Places>,
    follows: Arc<std::collections::HashMap<String, crate::sink::Follow>>,
    path: Vec<u16>,
    drives: Vec<(String, String)>,
    me: u32,
}

thread_local! {
    static LOCAL: RefCell<Option<Local>> = const { RefCell::new(None) };
}

unsafe extern "system" fn on_event(r: *mut EVENT_RECORD) {
    EVENTS.fetch_add(1, Ordering::Relaxed);
    // SAFETY: Windows passes a valid record for the length of the call
    let r = unsafe { &*r };
    let Some(sink) = SINK.get() else { return };
    if PAUSED.load(Ordering::Relaxed) {
        return;
    }
    let data: &[u8] = if r.UserData.is_null() { &[] } else { unsafe { std::slice::from_raw_parts(r.UserData as *const u8, r.UserDataLength as usize) } };
    let id = r.EventHeader.EventDescriptor.Id;
    let p = guid(&r.EventHeader.ProviderId);
    let at = pg_win::unix_of_filetime(r.EventHeader.TimeStamp as u64);
    if p == guid(&FILE) {
        file(sink, id, r.EventHeader.ProcessId, data, at);
    } else if p == guid(&PROC) {
        process(id, data);
    } else if p == guid(&NET) {
        network(sink, id, data, at);
    } else if p == guid(&DNS) {
        if id == 3008 {
            answer(data);
        }
    } else if p == guid(&W32K) {
        keyboard(sink, r, id, at);
    }
}

fn guid(g: &GUID) -> u128 {
    ((g.data1 as u128) << 96) | ((g.data2 as u128) << 80) | ((g.data3 as u128) << 64) | u64::from_be_bytes(g.data4) as u128
}

fn u32_at(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?))
}

fn file(sink: &Sink, id: u16, pid: u32, data: &[u8], at: u64) {
    let kind = match id {
        12 => Kind::Open,
        30 | 27 => Kind::Write,
        26 => Kind::Delete,
        _ => return,
    };
    if pid <= 4 || opens_folder(id, data) {
        return;
    }
    LOCAL.with(|cell| {
        let mut g = cell.borrow_mut();
        let gen_now = sink.generation.load(Ordering::Acquire);
        if g.as_ref().is_none_or(|l| l.generation != gen_now) {
            *g = Some(Local { generation: gen_now, places: sink.compiled.read().unwrap().clone(), follows: sink.follows.read().unwrap().clone(), path: Vec::with_capacity(260), drives: crate::sink::drives(), me: std::process::id() });
        }
        let l = g.as_mut().unwrap();
        if (l.places.is_empty() && l.follows.is_empty()) || pid == l.me {
            return;
        }
        let places = l.places.clone();
        let Some(path) = device_path(data, &mut l.path) else { return };
        let mut hits: Vec<(&Watch, usize)> = Vec::new();
        places.find(path, &mut hits);
        if hits.is_empty() {
            // outside the protected folders: only the programs followed everywhere (Claude)
            if !l.follows.is_empty() {
                crate::elsewhere::record(sink, &l.follows, &l.drives, pid, kind, path, at);
            }
            return;
        }
        let p = procs::get(pid);
        // a tool's doing is the doing of the program it works for (Claude Code reading a file through bash)
        let a = procs::actor(&p);
        // a program working in its own folder (a portable program in 「下载」) is not news
        let full = to_drive(path, &l.drives).to_lowercase();
        if [&p.dir, &a.dir].iter().any(|d| !d.is_empty() && full.starts_with(d.as_str())) {
            return;
        }
        for (w, n) in hits {
            if !procs::shown_to(&p.sid, &w.owner) || own_profile(&a.exe, &w.path) {
                continue;
            }
            // the file by its path inside the place, as the program wrote it; a stream (file.pdf:Zone.Identifier) is
            // the file itself
            let inside = String::from_utf16_lossy(&path[n + 1..]);
            let inside = inside.split(':').next().unwrap_or("");
            // nothing, or a command tried as a path
            if inside.is_empty() || pg_core::not_a_file(inside) {
                continue;
            }
            sink.hit(&w.owner, &a.exe, a.name(), kind, &pg_core::file_target(&w.name, inside), at);
        }
    });
}

/// A folder opened as a folder (FILE_DIRECTORY_FILE): listing it, watching it, not a file. In the Create and
/// CreateNewFile events (as Windows 11 describes them) version 1 has two pointers and a thread id before the options
/// and the name at byte 32; version 0 has three pointers, the options at 24 and the name at 36. The name has to be
/// where the version puts it; other layouts are left alone.
fn opens_folder(id: u16, d: &[u8]) -> bool {
    const DEVICE: [u8; 16] = [b'\\', 0, b'D', 0, b'e', 0, b'v', 0, b'i', 0, b'c', 0, b'e', 0, b'\\', 0];
    matches!(id, 12 | 30) && [(20, 32), (24, 36)].iter().any(|&(o, n)| d.get(n..n + 16) == Some(&DEVICE[..]) && u32_at(d, o).is_some_and(|x| x & 1 != 0))
}

/// A browser reading and writing its own profile is how it works, not news: (end of the place, end of the browser's
/// path), both lower case
const OWN_PROFILES: [(&str, &str); 3] = [
    (r"\google\chrome\user data", r"\google\chrome\application\chrome.exe"),
    (r"\microsoft\edge\user data", r"\microsoft\edge\application\msedge.exe"),
    (r"\mozilla\firefox\profiles", r"\mozilla firefox\firefox.exe"),
];

fn own_profile(exe: &str, place: &str) -> bool {
    let (e, p) = (exe.to_lowercase(), place.to_lowercase());
    let p = p.trim_end_matches('\\');
    OWN_PROFILES.iter().any(|(pl, ex)| p.ends_with(pl) && e.ends_with(ex))
}

fn process(id: u16, data: &[u8]) {
    let Some(pid) = u32_at(data, 0) else { return };
    match id {
        1 => {
            let mut buf = vec![];
            let exe = device_path(data, &mut buf).map(|p| to_drive(p, &crate::sink::drives())).unwrap_or_default();
            crate::wall::started(&exe);
            procs::started(pid, exe.clone());
            crate::guard::started(pid, &exe);
        }
        2 => procs::ended(pid),
        _ => {}
    }
}

/// Remote address and port of a TCP connection attempt: (process, address, port)
pub fn connection(id: u16, d: &[u8]) -> Option<(u32, IpAddr, u16)> {
    let pid = u32_at(d, 0)?;
    match id {
        12 => {
            let a: [u8; 4] = d.get(8..12)?.try_into().ok()?;
            Some((pid, IpAddr::from(a), u16::from_be_bytes(d.get(16..18)?.try_into().ok()?)))
        }
        28 => {
            let a: [u8; 16] = d.get(8..24)?.try_into().ok()?;
            let ip = std::net::Ipv6Addr::from(a);
            Some((pid, ip.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(IpAddr::V6(ip)), u16::from_be_bytes(d.get(40..42)?.try_into().ok()?)))
        }
        _ => None,
    }
}

fn network(sink: &Sink, id: u16, data: &[u8], at: u64) {
    let Some((pid, ip, port)) = connection(id, data) else { return };
    // this computer talking to itself is not going online, except to a proxy someone set: everything a program sends
    // through one goes out from there (where to can't be seen)
    if (ip.is_loopback() && !proxies::any(sink, port)) || ip.is_unspecified() || pid <= 4 || pid == std::process::id() {
        return;
    }
    let p = procs::get(pid);
    if p.sid.is_empty() || !sink.registered(&p.sid) {
        return;
    }
    let target = if ip.is_loopback() {
        if !proxies::of(sink, &p.sid).contains(&port) {
            return;
        }
        pg_core::PROXY.to_string()
    } else {
        name_of(ip)
    };
    let a = procs::actor(&p);
    sink.hit(&p.sid, &a.exe, a.name(), Kind::Connect, &target, at);
}

/// The proxies on this computer of the people whose records are kept (pg_win::proxy_ports), read again every half
/// minute
mod proxies {
    use crate::sink::Sink;
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    static PORTS: Mutex<Option<(Instant, HashMap<String, Vec<u16>>)>> = Mutex::new(None);

    fn with<T>(sink: &Sink, f: impl FnOnce(&mut HashMap<String, Vec<u16>>) -> T) -> T {
        let mut g = PORTS.lock().unwrap_or_else(|e| e.into_inner());
        if g.as_ref().is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(30)) {
            let m = sink.registered_users().into_iter().map(|sid| (pg_win::proxy_ports(Some(&sid)), sid)).map(|(ports, sid)| (sid, ports)).collect();
            *g = Some((Instant::now(), m));
        }
        f(&mut g.as_mut().expect("just made").1)
    }

    /// The proxy ports of a person (S-1-5-…)
    pub fn of(sink: &Sink, sid: &str) -> Vec<u16> {
        with(sink, |m| m.entry(sid.to_string()).or_insert_with(|| pg_win::proxy_ports(Some(sid))).clone())
    }

    /// Whether one of them set a proxy on this port: most connections inside this computer are turned away here,
    /// before the process is looked up
    pub fn any(sink: &Sink, port: u16) -> bool {
        with(sink, |m| m.values().any(|v| v.contains(&port)))
    }
}

/// The server name this computer looked up for an address lately, or the address itself
pub fn name_of(ip: IpAddr) -> String {
    DNS_NAMES.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&ip).cloned()).unwrap_or_else(|| ip.to_string())
}

/// The name and the addresses of a finished DNS query (event 3008): QueryName, QueryType u32, QueryOptions u64,
/// QueryStatus u32, QueryResults ("type: 5 a.example;::ffff:192.0.2.1;")
pub fn dns_answer(d: &[u8]) -> Option<(String, Vec<IpAddr>)> {
    let (name, o) = utf16_at(d, 0)?;
    let (results, _) = utf16_at(d, o + 16)?;
    let ips = results
        .split(';')
        .filter_map(|t| {
            let t = t.trim();
            let t = t.strip_prefix("::ffff:").unwrap_or(t);
            t.parse::<IpAddr>().ok()
        })
        .collect();
    let name = name.trim_end_matches('.').to_lowercase();
    if name.is_empty() { None } else { Some((name, ips)) }
}

fn answer(data: &[u8]) {
    if let Some((name, ips)) = dns_answer(data) {
        let mut g = DNS_NAMES.lock().unwrap_or_else(|e| e.into_inner());
        let m = g.get_or_insert_with(HashMap::new);
        if m.len() > 50_000 {
            m.clear();
        }
        for ip in ips {
            m.insert(ip, name.clone());
        }
    }
}

/// A whole-number field of an event by its manifest name
fn field(r: &EVENT_RECORD, name: &str) -> Option<i64> {
    let n = pg_win::wide(name);
    let d = PROPERTY_DATA_DESCRIPTOR { PropertyName: n.as_ptr() as u64, ArrayIndex: u32::MAX, Reserved: 0 };
    let mut size = 0u32;
    // SAFETY: documented calls on the record Windows passed; the buffer is 8 bytes and size is checked
    unsafe {
        if TdhGetPropertySize(r, 0, std::ptr::null(), 1, &d, &mut size) != 0 || size == 0 || size > 8 {
            return None;
        }
        let mut b = [0u8; 8];
        if TdhGetProperty(r, 0, std::ptr::null(), 1, &d, size, b.as_mut_ptr()) != 0 {
            return None;
        }
        Some(match size {
            1 => b[0] as i64,
            2 => u16::from_le_bytes([b[0], b[1]]) as i64,
            4 => u32::from_le_bytes(b[..4].try_into().ok()?) as i64,
            _ => i64::from_le_bytes(b),
        })
    }
}

/// Whether a Win32k audit event means watching the whole keyboard
pub fn watches_keyboard(id: u16, f: impl Fn(&str) -> Option<i64>) -> bool {
    const WH_KEYBOARD_LL: i64 = 13;
    const RIDEV_REMOVE: i64 = 0x1;
    const RIDEV_INPUTSINK: i64 = 0x100;
    const RIDEV_EXINPUTSINK: i64 = 0x1000;
    match id {
        1002 => f("FilterType") == Some(WH_KEYBOARD_LL) && f("ReturnValue").unwrap_or(1) != 0,
        1001 => {
            let flags = f("Flags").unwrap_or(0);
            f("UsagePage") == Some(1) && f("Usage") == Some(6) && flags & RIDEV_REMOVE == 0 && flags & (RIDEV_INPUTSINK | RIDEV_EXINPUTSINK) != 0 && f("ReturnValue").unwrap_or(1) != 0
        }
        _ => false,
    }
}

fn keyboard(sink: &Sink, r: &EVENT_RECORD, id: u16, at: u64) {
    let pid = r.EventHeader.ProcessId;
    if pid <= 4 || !watches_keyboard(id, |n| field(r, n)) {
        return;
    }
    KEYBOARD_SEEN.fetch_add(1, Ordering::Relaxed);
    let p = procs::get(pid);
    if p.sid.is_empty() || !sink.registered(&p.sid) {
        return;
    }
    let a = procs::actor(&p);
    sink.hit(&p.sid, &a.exe, a.name(), Kind::Keyboard, "", at);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connections() {
        let mut v4 = vec![0u8; 40];
        v4[..4].copy_from_slice(&1234u32.to_le_bytes());
        v4[8..12].copy_from_slice(&[192, 0, 2, 7]);
        v4[16..18].copy_from_slice(&443u16.to_be_bytes());
        assert_eq!(connection(12, &v4), Some((1234, "192.0.2.7".parse().unwrap(), 443)));
        let mut v6 = vec![0u8; 60];
        v6[..4].copy_from_slice(&9u32.to_le_bytes());
        v6[8..24].copy_from_slice(&"2001:db8::1".parse::<std::net::Ipv6Addr>().unwrap().octets());
        v6[40..42].copy_from_slice(&80u16.to_be_bytes());
        assert_eq!(connection(28, &v6), Some((9, "2001:db8::1".parse().unwrap(), 80)));
        assert_eq!(connection(28, &v6[..30]), None);
    }

    #[test]
    fn folders_and_own_profiles() {
        // Create: Irp, FileObject, thread, options at 20, attributes, share access, name from 32
        let mut d = vec![0u8; 32];
        d.extend(r"\Device\HarddiskVolume3\Users\example\Downloads".encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        d[20..24].copy_from_slice(&0x0100_0021u32.to_le_bytes());
        assert!(opens_folder(12, &d));
        assert!(!opens_folder(26, &d), "other events are left alone");
        d[20..24].copy_from_slice(&0x0100_0060u32.to_le_bytes());
        assert!(!opens_folder(12, &d), "a file");
        // version 0: three pointers, then the options
        let mut e = vec![0u8; 4];
        e.extend_from_slice(&d);
        e[20..28].copy_from_slice(&[1, 0, 0, 0, 0x21, 0, 0, 1]);
        assert!(opens_folder(12, &e));
        e[24..28].copy_from_slice(&0x0100_0060u32.to_le_bytes());
        assert!(!opens_folder(12, &e), "a file, whatever lies at 20");
        // another layout: the name isn't where the options are known
        let mut f = vec![0u8; 8];
        f.extend_from_slice(&d);
        f[20..28].copy_from_slice(&[1, 0, 0, 0, 1, 0, 0, 0]);
        assert!(!opens_folder(12, &f));
        let edge = r"C:\Users\example\AppData\Local\Microsoft\Edge\User Data";
        assert!(own_profile(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe", edge));
        assert!(!own_profile(r"C:\Program Files\Demo\reader.exe", edge), "another program in Edge's profile is news");
        assert!(!own_profile(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe", r"C:\Users\example\Downloads"));
    }

    #[test]
    fn dns_answers() {
        let mut d: Vec<u8> = "files.example.com".encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        d.extend([0u8; 16]);
        d.extend("type: 5 cdn.example.net;::ffff:192.0.2.10;2001:db8::2;".encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        let (name, ips) = dns_answer(&d).unwrap();
        assert_eq!(name, "files.example.com");
        assert_eq!(ips, vec!["192.0.2.10".parse::<IpAddr>().unwrap(), "2001:db8::2".parse().unwrap()]);
    }

    #[test]
    fn keyboard_watching() {
        let f = |m: &'static [(&'static str, i64)]| move |n: &str| m.iter().find(|(k, _)| *k == n).map(|(_, v)| *v);
        assert!(watches_keyboard(1002, f(&[("FilterType", 13), ("ReturnValue", 0x1234)])));
        assert!(!watches_keyboard(1002, f(&[("FilterType", 4), ("ReturnValue", 0x1234)])), "window procedure hooks are everywhere");
        assert!(!watches_keyboard(1002, f(&[("FilterType", 14), ("ReturnValue", 0x1234)])), "mouse");
        assert!(watches_keyboard(1001, f(&[("UsagePage", 1), ("Usage", 6), ("Flags", 0x100), ("ReturnValue", 1)])));
        assert!(!watches_keyboard(1001, f(&[("UsagePage", 1), ("Usage", 6), ("Flags", 0), ("ReturnValue", 1)])), "only while in front");
        assert!(!watches_keyboard(1001, f(&[("UsagePage", 1), ("Usage", 6), ("Flags", 0x101), ("ReturnValue", 1)])), "removing");
        assert!(!watches_keyboard(1001, f(&[("UsagePage", 1), ("Usage", 2), ("Flags", 0x100), ("ReturnValue", 1)])), "mouse");
    }
}
