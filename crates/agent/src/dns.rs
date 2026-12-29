//! Which server names programs looked up: event 3006 of Microsoft-Windows-DNS-Client, written in the
//! process that asks, with the name as the first field.
//!
//! A real-time event session may be started by administrators and by members of "Performance Log Users";
//! a normal user who is neither gets "access denied". Then the same events are taken from the
//! DNS-Client/Operational log if somebody turned it on (that needs administrator rights once; the log can
//! then be read by any interactive user). If neither works, the window says that server names aren't
//! recorded. Lookups a program makes itself (DNS over HTTPS in a browser) never show up here.
use crate::Rec;
use pg_core::Kind;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Diagnostics::Etw::*;
use windows_sys::Win32::System::EventLog::*;
use windows_sys::core::GUID;

const DNS: GUID = GUID::from_u128(0x1C95126E_7EEA_49A9_A3FE_A378B03DDB4D);
const QUERY: u16 = 3006;

static REC: OnceLock<Arc<Rec>> = OnceLock::new();
/// The last time each (process, name) was written: the same lookup is written at most once a minute
static RECENT: Mutex<Option<HashMap<(u32, String), u64>>> = Mutex::new(None);
static NAME: OnceLock<Vec<u16>> = OnceLock::new();

fn session_name() -> &'static [u16] {
    NAME.get_or_init(|| {
        let mut s = 0u32;
        // SAFETY: out parameter
        unsafe { windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId(std::process::id(), &mut s) };
        pg_win::wide(&format!("PrismGuard DNS {s}"))
    })
}

fn props() -> Vec<u8> {
    let name = session_name();
    let size = size_of::<EVENT_TRACE_PROPERTIES>() + name.len() * 2;
    let mut buf = vec![0u8; size];
    let p = buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES;
    // SAFETY: the buffer is large enough for the struct and the name after it
    unsafe {
        (*p).Wnode.BufferSize = size as u32;
        (*p).Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        (*p).Wnode.ClientContext = 2;
        (*p).BufferSize = 16;
        (*p).MinimumBuffers = 2;
        (*p).MaximumBuffers = 8;
        (*p).LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
        (*p).FlushTimer = 1;
        (*p).LoggerNameOffset = size_of::<EVENT_TRACE_PROPERTIES>() as u32;
    }
    buf
}

pub fn stop() {
    let mut b = props();
    // SAFETY: stops our own session by name
    unsafe { ControlTraceW(Default::default(), session_name().as_ptr(), b.as_mut_ptr() as _, EVENT_TRACE_CONTROL_STOP) };
}

pub fn run(rec: Arc<Rec>) {
    let _ = REC.set(rec.clone());
    match etw() {
        Ok(()) => {}
        Err(ERROR_ACCESS_DENIED) => match event_log() {
            Ok(()) => rec.set("dns", "eventlog"),
            Err(why) => rec.set("dns", &format!("unavailable {why}")),
        },
        Err(e) => rec.set("dns", &format!("error {e}")),
    }
}

/// Runs until the session is stopped
fn etw() -> Result<(), u32> {
    let rec = REC.get().unwrap();
    let mut b = props();
    let mut h: CONTROLTRACE_HANDLE = Default::default();
    // SAFETY: documented calls with buffers made by props()
    unsafe {
        let mut e = StartTraceW(&mut h, session_name().as_ptr(), b.as_mut_ptr() as _);
        if e == ERROR_ALREADY_EXISTS {
            // left over from an agent that didn't end cleanly
            stop();
            b = props();
            e = StartTraceW(&mut h, session_name().as_ptr(), b.as_mut_ptr() as _);
        }
        if e != 0 {
            return Err(e);
        }
        // Only event 3006 is delivered, so that the session stays quiet
        let mut ids = vec![1u8, 0];
        ids.extend(1u16.to_le_bytes());
        ids.extend(QUERY.to_le_bytes());
        let filter = EVENT_FILTER_DESCRIPTOR { Ptr: ids.as_ptr() as u64, Size: ids.len() as u32, Type: EVENT_FILTER_TYPE_EVENT_ID };
        let params = ENABLE_TRACE_PARAMETERS { Version: ENABLE_TRACE_PARAMETERS_VERSION_2, EnableProperty: 0, ControlFlags: 0, SourceId: std::mem::zeroed(), EnableFilterDesc: &filter as *const _ as *mut _, FilterDescCount: 1 };
        let e = EnableTraceEx2(h, &DNS, EVENT_CONTROL_CODE_ENABLE_PROVIDER as u32, TRACE_LEVEL_INFORMATION as u8, 0, 0, 0, &params);
        if e != 0 {
            stop();
            return Err(e);
        }
        let mut name = session_name().to_vec();
        let mut l: EVENT_TRACE_LOGFILEW = std::mem::zeroed();
        l.LoggerName = name.as_mut_ptr();
        l.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
        l.Anonymous2.EventRecordCallback = Some(on_event);
        let t = OpenTraceW(&mut l);
        if t.Value == u64::MAX {
            let e = GetLastError();
            stop();
            return Err(e);
        }
        rec.set("dns", "etw");
        ProcessTrace(&t, 1, std::ptr::null(), std::ptr::null());
        CloseTrace(t);
    }
    Ok(())
}

unsafe extern "system" fn on_event(r: *mut EVENT_RECORD) {
    // SAFETY: Windows passes a valid record for the length of the call
    let r = unsafe { &*r };
    if r.EventHeader.EventDescriptor.Id != QUERY || r.UserData.is_null() {
        return;
    }
    // SAFETY: UserData is UserDataLength bytes long
    let d = unsafe { std::slice::from_raw_parts(r.UserData as *const u16, r.UserDataLength as usize / 2) };
    let name: String = String::from_utf16_lossy(&d[..d.iter().position(|&c| c == 0).unwrap_or(d.len())]);
    // ClientContext 2: the time stamp is a FILETIME
    seen(r.EventHeader.ProcessId, name, pg_win::unix_of_filetime(r.EventHeader.TimeStamp as u64));
}

fn seen(pid: u32, name: String, at: u64) {
    let name = name.trim_end_matches('.').to_lowercase();
    if name.is_empty() || pid == std::process::id() {
        return;
    }
    let now = pg_store::now();
    {
        let mut g = RECENT.lock().unwrap_or_else(|p| p.into_inner());
        let m = g.get_or_insert_with(HashMap::new);
        if m.len() > 20_000 {
            m.retain(|_, t| now - *t < 60);
        }
        match m.get(&(pid, name.clone())) {
            Some(t) if now - *t < 60 => return,
            _ => {
                m.insert((pid, name.clone()), now);
            }
        }
    }
    // a tool (git, curl) looks up for the program that started it
    let (app, exe) = match pg_win::whose_acting(pid) {
        pg_win::Whose::Program(e) => (pg_win::describe(&e), e),
        // another person's program: what it looked up isn't this person's to keep
        pg_win::Whose::SomeoneElse => return,
        pg_win::Whose::Unknown => (format!("#{pid}"), String::new()),
    };
    if let Some(rec) = REC.get() {
        rec.record(if at > 0 { at } else { now }, &app, &exe, Kind::Lookup, &name);
    }
}

// ---- the same events from the event log, when somebody turned it on ----

const CHANNEL: &str = "Microsoft-Windows-DNS-Client/Operational";

fn event_log() -> Result<(), String> {
    let ch = pg_win::wide(CHANNEL);
    // SAFETY: documented calls; the variant buffer is large enough for a boolean
    unsafe {
        let cfg = EvtOpenChannelConfig(0, ch.as_ptr(), 0);
        if cfg == 0 {
            return Err(format!("{}", std::io::Error::last_os_error()));
        }
        let mut v = [0u64; 4];
        let mut used = 0u32;
        let ok = EvtGetChannelConfigProperty(cfg, EvtChannelConfigEnabled, 0, 32, v.as_mut_ptr() as _, &mut used);
        EvtClose(cfg);
        if ok == 0 || v[0] as u32 == 0 {
            return Err("log-off".into());
        }
        let q = pg_win::wide("*[System[EventID=3006]]");
        let h = EvtSubscribe(0, std::ptr::null_mut(), ch.as_ptr(), q.as_ptr(), 0, std::ptr::null(), Some(on_log), EvtSubscribeToFutureEvents);
        if h == 0 {
            return Err(format!("{}", std::io::Error::last_os_error()));
        }
    }
    Ok(())
}

unsafe extern "system" fn on_log(action: EVT_SUBSCRIBE_NOTIFY_ACTION, _: *const core::ffi::c_void, ev: EVT_HANDLE) -> u32 {
    if action != EvtSubscribeActionDeliver {
        return 0;
    }
    let mut buf = vec![0u16; 8192];
    let (mut used, mut props) = (0u32, 0u32);
    // SAFETY: as in clip.rs
    if unsafe { EvtRender(0, ev, EvtRenderEventXml, (buf.len() * 2) as u32, buf.as_mut_ptr() as _, &mut used, &mut props) } == 0 {
        return 0;
    }
    let xml = String::from_utf16_lossy(&buf[..(used as usize / 2).min(buf.len())]);
    let pid = xml.find("ProcessID=").and_then(|i| xml[i + 11..].split(['\'', '"']).next()?.parse().ok());
    if let (Some(pid), Some(name)) = (pid, crate::clip::field(&xml, "QueryName")) {
        seen(pid, name, crate::clip::system_time(&xml).unwrap_or(0));
    }
    0
}
