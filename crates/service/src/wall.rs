//! Cutting a program off the network for the whole computer: Windows Filtering Platform filters that block every
//! connection the program makes or accepts, for all its copies and every user. Windows keeps them across restarts
//! (persistent filters), so they hold even while the service isn't running; `--uninstall` removes them. Who asked to
//! cut which program is kept in that person's encrypted records (the "net" blob); the filters only name the program
//! file and "PrismGuard".
//!
//! Cutting a program off is anyone's call; letting it back on, for good or for one run, needs an elevated client
//! (checked in pipe.rs). A blocked attempt to connect is written to the records like a connection, as "blocked",
//! when Windows tells (its own record of dropped connections, which is on unless someone turned it off).
use crate::procs;
use crate::sink::Sink;
use pg_core::{Kind, Outcome};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::NetworkManagement::WindowsFilteringPlatform::*;
use windows_sys::core::GUID;

const PROVIDER: GUID = GUID::from_u128(0xbe5dcff4_c485_4511_abcb_0a15a41b1083);
const SUBLAYER: GUID = GUID::from_u128(0x9a3a371c_ad48_42e2_b18d_0dabdf80721b);
/// Outgoing connections (and first UDP sends), then incoming ones, IPv4 and IPv6
const LAYERS: [GUID; 4] = [FWPM_LAYER_ALE_AUTH_CONNECT_V4, FWPM_LAYER_ALE_AUTH_CONNECT_V6, FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V4, FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V6];
pub const MAX_RULES: usize = 256;
const ALREADY: u32 = 0x8032_0009;
const NOT_FOUND: [u32; 3] = [0x8032_0003, 0x8032_0005, 0x8032_0007];
/// A program let on "for this run" that hasn't started within this long is cut off again
const ONCE_WAIT: Duration = Duration::from_secs(120);

fn ok(e: u32) -> Result<(), u32> {
    if e == 0 { Ok(()) } else { Err(e) }
}

struct Engine(HANDLE);
// SAFETY: a WFP engine handle may be used from any thread; calls are made under the Mutex that holds it
unsafe impl Send for Engine {}

impl Drop for Engine {
    fn drop(&mut self) {
        // SAFETY: our own handle
        unsafe { FwpmEngineClose0(self.0) };
    }
}

fn open() -> Result<Engine, u32> {
    let mut h = null_mut();
    let session = FWPM_SESSION0::default();
    // SAFETY: documented call; 10 is RPC_C_AUTHN_WINNT
    ok(unsafe { FwpmEngineOpen0(null(), 10, null(), &session, &mut h) })?;
    Ok(Engine(h))
}

/// Runs `f` inside one WFP transaction: all of it happens or none
fn transaction<T>(e: &Engine, f: impl FnOnce() -> Result<T, u32>) -> Result<T, u32> {
    // SAFETY: documented calls on our engine
    unsafe {
        ok(FwpmTransactionBegin0(e.0, 0))?;
        match f() {
            Ok(v) => ok(FwpmTransactionCommit0(e.0)).map(|_| v),
            Err(x) => {
                FwpmTransactionAbort0(e.0);
                Err(x)
            }
        }
    }
}

/// The filter key for one program in one layer, always the same, so that it can be removed without a list
fn key(exe: &str, layer: usize) -> GUID {
    let mut h: u128 = 0x6c62272e_07bb0142_62b82175_6295c58d;
    for b in b"prismguard-net\0".iter().copied().chain(exe.to_lowercase().bytes()).chain([0, layer as u8]) {
        h ^= b as u128;
        h = h.wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013B);
    }
    // version 8 (made by its own rule), RFC 9562 variant
    h = (h & !(0xF000u128 << 64)) | (0x8000u128 << 64);
    h = (h & !(0xC0u128 << 56)) | (0x80u128 << 56);
    GUID::from_u128(h)
}

fn same(a: &GUID, b: &GUID) -> bool {
    a.data1 == b.data1 && a.data2 == b.data2 && a.data3 == b.data3 && a.data4 == b.data4
}

fn base(e: &Engine) -> Result<(), u32> {
    let mut name = pg_win::wide("PrismGuard");
    let mut desc = pg_win::wide("Programs you cut off the network in PrismGuard");
    // SAFETY: the structures point at live strings and our GUIDs for the duration of the calls
    unsafe {
        let mut p = FWPM_PROVIDER0::default();
        p.providerKey = PROVIDER;
        p.displayData = FWPM_DISPLAY_DATA0 { name: name.as_mut_ptr(), description: desc.as_mut_ptr() };
        p.flags = FWPM_PROVIDER_FLAG_PERSISTENT;
        let r = FwpmProviderAdd0(e.0, &p, null_mut());
        if r != 0 && r != ALREADY {
            return Err(r);
        }
        let mut s = FWPM_SUBLAYER0::default();
        s.subLayerKey = SUBLAYER;
        s.displayData = FWPM_DISPLAY_DATA0 { name: name.as_mut_ptr(), description: desc.as_mut_ptr() };
        s.flags = FWPM_SUBLAYER_FLAG_PERSISTENT;
        s.providerKey = &PROVIDER as *const GUID as *mut GUID;
        s.weight = 0x8000;
        let r = FwpmSubLayerAdd0(e.0, &s, null_mut());
        if r != 0 && r != ALREADY {
            return Err(r);
        }
    }
    Ok(())
}

/// The program's app id, as WFP's filters and network events carry it. Fails when the file is gone.
fn app_id(exe: &str) -> Result<Vec<u8>, u32> {
    let mut blob: *mut FWP_BYTE_BLOB = null_mut();
    // SAFETY: documented call; freed below
    ok(unsafe { FwpmGetAppIdFromFileName0(pg_win::wide(exe).as_ptr(), &mut blob) })?;
    // SAFETY: allocated by FwpmGetAppIdFromFileName0 and not freed yet
    let app = unsafe { std::slice::from_raw_parts((*blob).data, (*blob).size as usize).to_vec() };
    // SAFETY: as above
    unsafe { FwpmFreeMemory0((&raw mut blob).cast()) };
    Ok(app)
}

/// Blocks the program in all four layers
fn add(e: &Engine, exe: &str, app: &[u8]) -> Result<(), u32> {
    let mut app = app.to_vec();
    let mut blob = FWP_BYTE_BLOB { size: app.len() as u32, data: app.as_mut_ptr() };
    let mut name = pg_win::wide("PrismGuard: no network for this program");
    transaction(e, || {
        for (i, layer) in LAYERS.iter().enumerate() {
            // SAFETY: the structures point at live data for the duration of the call
            unsafe {
                let mut cond = FWPM_FILTER_CONDITION0::default();
                cond.fieldKey = FWPM_CONDITION_ALE_APP_ID;
                cond.matchType = FWP_MATCH_EQUAL;
                cond.conditionValue.r#type = FWP_BYTE_BLOB_TYPE;
                cond.conditionValue.Anonymous.byteBlob = &mut blob;
                let mut f = FWPM_FILTER0::default();
                f.filterKey = key(exe, i);
                f.displayData.name = name.as_mut_ptr();
                f.flags = FWPM_FILTER_FLAG_PERSISTENT;
                f.providerKey = &PROVIDER as *const GUID as *mut GUID;
                f.layerKey = *layer;
                f.subLayerKey = SUBLAYER;
                f.weight.r#type = FWP_UINT8;
                f.weight.Anonymous.uint8 = 15;
                f.numFilterConditions = 1;
                f.filterCondition = &mut cond;
                f.action.r#type = FWP_ACTION_BLOCK;
                match FwpmFilterAdd0(e.0, &f, null_mut(), null_mut()) {
                    0 | ALREADY => {}
                    x => return Err(x),
                }
            }
        }
        Ok(())
    })
}

fn remove(e: &Engine, exe: &str) -> Result<(), u32> {
    transaction(e, || {
        for i in 0..LAYERS.len() {
            // SAFETY: documented call
            let r = unsafe { FwpmFilterDeleteByKey0(e.0, &key(exe, i)) };
            if r != 0 && !NOT_FOUND.contains(&r) {
                return Err(r);
            }
        }
        Ok(())
    })
}

/// The keys of all filters PrismGuard added
fn ours(e: &Engine) -> Vec<GUID> {
    let mut out = vec![];
    // SAFETY: documented calls; every array Windows returns is freed
    unsafe {
        let mut eh = null_mut();
        if FwpmFilterCreateEnumHandle0(e.0, null(), &mut eh) != 0 {
            return out;
        }
        loop {
            let (mut list, mut n): (*mut *mut FWPM_FILTER0, u32) = (null_mut(), 0);
            if FwpmFilterEnum0(e.0, eh, 512, &mut list, &mut n) != 0 || n == 0 {
                break;
            }
            for i in 0..n as usize {
                let f = &**list.add(i);
                if !f.providerKey.is_null() && same(&*f.providerKey, &PROVIDER) {
                    out.push(f.filterKey);
                }
            }
            FwpmFreeMemory0((&raw mut list).cast());
            if n < 512 {
                break;
            }
        }
        FwpmFilterDestroyEnumHandle0(e.0, eh);
    }
    out
}

/// Removes every filter, the sublayer and the provider PrismGuard added (uninstall). Returns how many filters.
pub fn remove_everything() -> Result<usize, u32> {
    let e = open()?;
    let keys = ours(&e);
    transaction(&e, || {
        // SAFETY: documented calls with our keys
        unsafe {
            for k in &keys {
                let r = FwpmFilterDeleteByKey0(e.0, k);
                if r != 0 && !NOT_FOUND.contains(&r) {
                    return Err(r);
                }
            }
            for r in [FwpmSubLayerDeleteByKey0(e.0, &SUBLAYER), FwpmProviderDeleteByKey0(e.0, &PROVIDER)] {
                if r != 0 && !NOT_FOUND.contains(&r) {
                    return Err(r);
                }
            }
        }
        Ok(keys.len())
    })
}

/// How many of PrismGuard's filters Windows holds (tests)
pub fn count() -> Result<usize, u32> {
    Ok(ours(&open()?).len())
}

struct Once {
    since: Instant,
    seen: bool,
}

struct Wall {
    sink: Arc<Sink>,
    engine: Mutex<Option<Engine>>,
    /// Who asked to cut off which programs (lower-case paths)
    rules: Mutex<HashMap<String, Vec<String>>>,
    /// Programs let on until their last copy ends
    once: Mutex<HashMap<String, Once>>,
    /// Programs whose filters are in place
    applied: Mutex<HashSet<String>>,
    /// Filter id → program, outgoing
    /// App id (as WFP writes it into network events) → program, for the programs cut off right now
    apps: Mutex<HashMap<Vec<u8>, String>>,
    names: Mutex<HashMap<String, String>>,
    /// Programs that couldn't be blocked (file gone) with the error
    failed: Mutex<HashMap<String, u32>>,
    events: Mutex<usize>,
}

static WALL: OnceLock<Wall> = OnceLock::new();
/// The Net switch turned off by an administrator: no program is cut off and no always-protected program is stopped,
/// the lists are kept. Kept across restarts in the file "net-off" of the service's folder.
pub static NET_OFF: AtomicBool = AtomicBool::new(false);

pub fn net_off() -> bool {
    NET_OFF.load(Ordering::Relaxed)
}

/// Turns the Net switch (off only for an administrator: the pipe checks); applies it at once
pub fn set_net_off(off: bool) -> bool {
    let Some(w) = WALL.get() else { return false };
    let f = w.sink.root().join("net-off");
    let kept = if off { std::fs::write(&f, b"1").is_ok() } else { !f.exists() || std::fs::remove_file(&f).is_ok() };
    NET_OFF.store(off, Ordering::Relaxed);
    apply(w);
    kept
}
static COLLECTING: AtomicBool = AtomicBool::new(false);
/// Net events handed to the callback, and what became of them (tests: tells "Windows sends nothing" from "it sends
/// events PrismGuard doesn't recognise")
static RECEIVED: AtomicUsize = AtomicUsize::new(0);
static DROPS: AtomicUsize = AtomicUsize::new(0);
static KINDS: Mutex<BTreeMap<&'static str, usize>> = Mutex::new(BTreeMap::new());

fn kind(what: &'static str) {
    *lock(&KINDS).entry(what).or_default() += 1;
}

pub fn kinds() -> Vec<(&'static str, usize)> {
    lock(&KINDS).iter().map(|(&w, &n)| (w, n)).collect()
}

/// The file name in an app id (a device path in UTF-16), lower case
fn file_of_app(app: &[u8]) -> String {
    let w: Vec<u16> = app.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
    let s = String::from_utf16_lossy(&w).to_lowercase();
    s.rsplit('\\').next().unwrap_or("").to_string()
}

pub fn net_events() -> (usize, usize) {
    (RECEIVED.load(Ordering::Relaxed), DROPS.load(Ordering::Relaxed))
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn parse(b: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(b).lines().map(|l| l.trim().to_lowercase()).filter(|l| !l.is_empty()).collect()
}

/// Loads everyone's list and puts the filters in place. Without administrator rights only the lists are kept.
pub fn start(sink: Arc<Sink>) {
    NET_OFF.store(sink.root().join("net-off").exists(), Ordering::Relaxed);
    let mut rules = HashMap::new();
    for sid in sink.users() {
        if let Some(st) = sink.store(&sid) {
            let l = parse(&st.load_blob("net").unwrap_or_default());
            if !l.is_empty() {
                rules.insert(sid, l);
            }
        }
    }
    let engine = match open().and_then(|e| base(&e).map(|_| e)) {
        Ok(e) => Some(e),
        Err(x) => {
            crate::trace::set("network blocks", if x == ERROR_ACCESS_DENIED { "needs administrator rights".to_string() } else { format!("error {x:#x}") });
            None
        }
    };
    let w = Wall {
        sink,
        engine: Mutex::new(engine),
        rules: Mutex::new(rules),
        once: Mutex::new(HashMap::new()),
        applied: Mutex::new(HashSet::new()),
        apps: Mutex::new(HashMap::new()),
        names: Mutex::new(HashMap::new()),
        failed: Mutex::new(HashMap::new()),
        events: Mutex::new(0),
    };
    if WALL.set(w).is_err() {
        return;
    }
    let w = WALL.get().unwrap();
    if lock(&w.engine).is_none() {
        return;
    }
    reconcile(w);
    subscribe(w);
}

/// Programs that should be cut off now: everyone's lists, without those let on for this run
fn wanted(w: &Wall) -> HashSet<String> {
    if net_off() {
        return HashSet::new();
    }
    let once = lock(&w.once);
    lock(&w.rules).values().flatten().filter(|e| !once.contains_key(*e)).cloned().collect()
}

/// At start: filters for every program on a list, and none left over from programs no longer on one
fn reconcile(w: &Wall) {
    let want = wanted(w);
    let keys: Vec<GUID> = {
        let g = lock(&w.engine);
        let Some(e) = g.as_ref() else { return };
        ours(e)
    };
    let mine: Vec<GUID> = want.iter().flat_map(|x| (0..LAYERS.len()).map(move |i| key(x, i))).collect();
    let stale = keys.iter().filter(|k| !mine.iter().any(|m| same(m, k))).count();
    if stale > 0 {
        let g = lock(&w.engine);
        if let Some(e) = g.as_ref() {
            let _ = transaction(e, || {
                for k in keys.iter().filter(|k| !mine.iter().any(|m| same(m, k))) {
                    // SAFETY: documented call with one of our keys
                    unsafe { FwpmFilterDeleteByKey0(e.0, k) };
                }
                Ok(())
            });
        }
    }
    apply(w);
}

/// Adds and removes filters until they match what is wanted
fn apply(w: &Wall) {
    let want = wanted(w);
    let g = lock(&w.engine);
    let Some(e) = g.as_ref() else { return };
    let mut applied = lock(&w.applied);
    let mut failed = lock(&w.failed);
    for x in want.iter().filter(|x| !applied.contains(*x)).cloned().collect::<Vec<_>>() {
        let app = match app_id(&x) {
            Ok(a) => a,
            Err(code) => {
                failed.insert(x, code);
                continue;
            }
        };
        // in the map before the filters exist, so the first refused attempt is recognised too
        lock(&w.apps).insert(app.clone(), x.clone());
        match add(e, &x, &app) {
            Ok(()) => {
                failed.remove(&x);
                applied.insert(x);
            }
            Err(code) => {
                lock(&w.apps).remove(&app);
                failed.insert(x, code);
            }
        }
    }
    for x in applied.iter().filter(|x| !want.contains(*x)).cloned().collect::<Vec<_>>() {
        if remove(e, &x).is_ok() {
            lock(&w.apps).retain(|_, p| *p != x);
            applied.remove(&x);
        }
    }
    failed.retain(|x, _| want.contains(x));
    let collecting = COLLECTING.load(Ordering::Relaxed);
    crate::trace::set(
        "network blocks",
        match (failed.len(), collecting) {
            (0, true) => "ok".to_string(),
            (0, false) => "ok (Windows doesn't keep blocked attempts, so they aren't recorded)".to_string(),
            (n, _) => format!("{n} program(s) couldn't be cut off (file not found?)"),
        },
    );
}

fn save(w: &Wall, sid: &str, list: &[String]) -> bool {
    let Some(st) = w.sink.store(sid) else { return false };
    st.save_blob("net", list.join("\n").as_bytes()).is_ok()
}

/// What `sid` sees: their own programs, or everyone's for an elevated client (with whose they are), and how many
/// other programs others cut off
pub fn list(sid: &str, all: bool) -> (Vec<(String, String, bool, Option<u32>)>, usize) {
    let Some(w) = WALL.get() else { return (vec![], 0) };
    // without the filter engine nothing is cut off: each shows as not done (access denied). Asked first, on its own:
    // the engine's lock is never waited for while holding another
    let none = lock(&w.engine).is_none();
    let once = lock(&w.once);
    let failed = lock(&w.failed);
    let mut out = vec![];
    let mut others = HashSet::new();
    for (who, l) in lock(&w.rules).iter() {
        for x in l {
            if all || who == sid {
                let f = if none && !once.contains_key(x) { Some(5) } else { failed.get(x).copied() };
                out.push((who.clone(), x.clone(), once.contains_key(x), f));
            } else {
                others.insert(x.clone());
            }
        }
    }
    out.sort();
    let mine: HashSet<&String> = out.iter().map(|o| &o.1).collect();
    let others = others.iter().filter(|x| !mine.contains(x)).count();
    (out, others)
}

pub fn block(sid: &str, exe: &str) -> Result<(), String> {
    let Some(w) = WALL.get() else { return Err("not started".into()) };
    let exe = exe.to_lowercase();
    let mut list = lock(&w.rules).get(sid).cloned().unwrap_or_default();
    if !list.contains(&exe) {
        if list.len() >= MAX_RULES {
            return Err("too many programs".into());
        }
        list.push(exe.clone());
        if !save(w, sid, &list) {
            return Err("could not keep the list".into());
        }
        lock(&w.rules).insert(sid.to_string(), list);
    }
    // cutting off ends a "for this run"
    lock(&w.once).remove(&exe);
    apply(w);
    match lock(&w.failed).get(&exe) {
        Some(code) => Err(format!("kept on the list, but Windows refused: error {code:#x}")),
        None if lock(&w.engine).is_none() => Err("kept on the list; the service has no administrator rights to cut it off".into()),
        None => Ok(()),
    }
}

/// Takes these programs off everyone's list (an elevated client decided). Returns how many entries went.
pub fn unblock(exes: &[String]) -> usize {
    let Some(w) = WALL.get() else { return 0 };
    let gone: Vec<String> = exes.iter().map(|e| e.to_lowercase()).collect();
    let mut n = 0;
    let rules: Vec<(String, Vec<String>)> = lock(&w.rules).iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    for (sid, l) in rules {
        let keep: Vec<String> = l.iter().filter(|x| !gone.contains(x) && !gone.iter().any(|g| g == "*")).cloned().collect();
        if keep.len() != l.len() && save(w, &sid, &keep) {
            n += l.len() - keep.len();
            lock(&w.rules).insert(sid, keep);
        }
    }
    lock(&w.once).retain(|x, _| !gone.contains(x));
    apply(w);
    n
}

/// Lets a program on until its last copy ends (an elevated client decided)
pub fn allow_once(exe: &str) -> Result<(), String> {
    let Some(w) = WALL.get() else { return Err("not started".into()) };
    let exe = exe.to_lowercase();
    if !lock(&w.rules).values().any(|l| l.contains(&exe)) {
        return Err("that program isn't cut off".into());
    }
    let seen = running(&exe);
    lock(&w.once).insert(exe, Once { since: Instant::now(), seen });
    apply(w);
    Ok(())
}

/// Whether a copy of the program runs now
fn running(exe: &str) -> bool {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    let file = exe.rsplit('\\').next().unwrap_or(exe).to_string();
    // SAFETY: documented calls; the snapshot is closed
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut pe: PROCESSENTRY32W = std::mem::zeroed();
        pe.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut found = false;
        let mut more = Process32FirstW(snap, &mut pe) != 0;
        while more && !found {
            let n = String::from_utf16_lossy(&pe.szExeFile[..pe.szExeFile.iter().position(|&c| c == 0).unwrap_or(0)]).to_lowercase();
            if n == file && pg_win::exe_of(pe.th32ProcessID).is_some_and(|p| p.to_lowercase() == exe) {
                found = true;
            }
            more = Process32NextW(snap, &mut pe) != 0;
        }
        CloseHandle(snap);
        found
    }
}

/// Every second or two: a program let on for one run is cut off again once its last copy ended
pub fn tick() {
    let Some(w) = WALL.get() else { return };
    let names: Vec<String> = lock(&w.once).keys().cloned().collect();
    if names.is_empty() {
        return;
    }
    let mut changed = false;
    for x in names {
        let now = running(&x);
        let mut g = lock(&w.once);
        let Some(o) = g.get_mut(&x) else { continue };
        if now {
            o.seen = true;
        } else if o.seen || o.since.elapsed() > ONCE_WAIT {
            g.remove(&x);
            changed = true;
        }
    }
    if changed {
        apply(w);
    }
}

/// A program started (from the process events): a run that was let on counts as begun even if it ends before the
/// next look at what runs
pub fn started(exe: &str) {
    let Some(w) = WALL.get() else { return };
    let mut g = lock(&w.once);
    if g.is_empty() {
        return;
    }
    if let Some(o) = g.get_mut(&exe.to_lowercase()) {
        o.seen = true;
    }
}

pub fn blocked_attempts() -> usize {
    WALL.get().map(|w| *lock(&w.events)).unwrap_or(0)
}

// ---- blocked attempts ----

fn sid_text(p: *mut core::ffi::c_void) -> String {
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    let mut s = null_mut();
    // SAFETY: a SID from Windows; the string is freed with LocalFree
    unsafe {
        if p.is_null() || ConvertSidToStringSidW(p, &mut s) == 0 {
            return String::new();
        }
        let n = (0..).take_while(|&i| *s.add(i) != 0).count();
        let t = String::from_utf16_lossy(std::slice::from_raw_parts(s, n));
        LocalFree(s as _);
        t
    }
}

unsafe extern "system" fn on_event(_: *mut core::ffi::c_void, ev: *const FWPM_NET_EVENT3) {
    let Some(w) = WALL.get() else { return };
    RECEIVED.fetch_add(1, Ordering::Relaxed);
    if ev.is_null() || crate::trace::PAUSED.load(Ordering::Relaxed) {
        return;
    }
    // SAFETY: Windows hands a valid event for the duration of the call
    let (exe, user, ip, at) = unsafe {
        let ev = &*ev;
        let h = &ev.header;
        // Only the start of the header is read, never the event type or what follows it. On a recent Windows 11
        // build the drops of PrismGuard's filters come as a type the SDK doesn't know (netsh: "PUBLIC_CLASSIFY_DROP"),
        // and where FWPM_NET_EVENT3 has its type field there was a different value in every event (0, 1407, numbers
        // that look like addresses): that event's layout isn't FWPM_NET_EVENT3 past the header's start. Reading the
        // union on the strength of such a "type" could follow a stray pointer. The header's start (time, flags,
        // addresses, ports, app id, user) is the same in every header version and read right (tests: app ids match).
        // A program cut off has every connection refused, and Windows sends allowed connections only when asked to
        // (a keyword), so an event with its app id is a refused attempt, outgoing or incoming; a program let on again
        // is taken out of the map first.
        if h.flags & FWPM_NET_EVENT_FLAG_APP_ID_SET == 0 || h.appId.data.is_null() || h.appId.size == 0 {
            kind("no app id");
            return;
        }
        let app = std::slice::from_raw_parts(h.appId.data, h.appId.size as usize);
        let found = lock(&w.apps).get(app).cloned();
        let Some(exe) = found else {
            // the same file name as a program cut off, but other bytes: the app id would come in another form
            let name = file_of_app(app);
            let like = !name.is_empty() && lock(&w.apps).values().any(|p| p.to_lowercase().ends_with(&format!("\\{name}")));
            kind(if like { "app id unlike, file name of a program cut off" } else { "another program" });
            return;
        };
        kind("app id of a program cut off");
        DROPS.fetch_add(1, Ordering::Relaxed);
        let user = if h.flags & FWPM_NET_EVENT_FLAG_USER_ID_SET != 0 { sid_text(h.userId.cast()) } else { String::new() };
        let ip = if h.flags & FWPM_NET_EVENT_FLAG_REMOTE_ADDR_SET == 0 {
            None
        } else if h.ipVersion == FWP_IP_VERSION_V4 {
            Some(IpAddr::V4(Ipv4Addr::from(h.Anonymous2.remoteAddrV4)))
        } else if h.ipVersion == FWP_IP_VERSION_V6 {
            Some(IpAddr::V6(Ipv6Addr::from(h.Anonymous2.remoteAddrV6.byteArray16)))
        } else {
            None
        };
        let ft = (h.timeStamp.dwHighDateTime as u64) << 32 | h.timeStamp.dwLowDateTime as u64;
        (exe, user, ip, pg_win::unix_of_filetime(ft))
    };
    *lock(&w.events) += 1;
    let target = ip.map(crate::trace::name_of).unwrap_or_default();
    let app = lock(&w.names).entry(exe.clone()).or_insert_with(|| pg_win::describe(&exe)).clone();
    // whose records: the person whose program it was, if PrismGuard keeps records for them; for Windows' own
    // accounts (a service), whoever cut it off; never another person's records
    let owners: Vec<String> = if !user.is_empty() && !procs::is_service_account(&user) {
        if w.sink.registered(&user) || lock(&w.rules).contains_key(&user) { vec![user] } else { vec![] }
    } else {
        lock(&w.rules).iter().filter(|(_, l)| l.contains(&exe)).map(|(s, _)| s.clone()).collect()
    };
    for o in owners {
        w.sink.hit_as(&o, &exe, &app, Kind::Connect, &target, Outcome::Blocked, at);
    }
}

fn subscribe(w: &Wall) {
    let g = lock(&w.engine);
    let Some(e) = g.as_ref() else { return };
    // SAFETY: documented calls; the subscription lives as long as the engine handle (the process)
    unsafe {
        let mut v: *mut FWP_VALUE0 = null_mut();
        if FwpmEngineGetOption0(e.0, FWPM_ENGINE_COLLECT_NET_EVENTS, &mut v) == 0 && !v.is_null() {
            COLLECTING.store((*v).Anonymous.uint32 != 0, Ordering::Relaxed);
            FwpmFreeMemory0((&raw mut v).cast());
        }
        let mut t = FWPM_NET_EVENT_ENUM_TEMPLATE0::default();
        t.endTime = FILETIME { dwLowDateTime: u32::MAX, dwHighDateTime: i32::MAX as u32 };
        let sub = FWPM_NET_EVENT_SUBSCRIPTION0 { enumTemplate: &mut t, flags: 0, sessionKey: GUID::from_u128(0) };
        let mut h = null_mut();
        if FwpmNetEventSubscribe2(e.0, &sub, Some(on_event), null(), &mut h) != 0 {
            COLLECTING.store(false, Ordering::Relaxed);
        }
    }
    drop(g);
    apply(w);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_stay_the_same() {
        let a = key(r"C:\Program Files\Demo\demo.exe", 0);
        assert!(same(&a, &key(r"c:\program files\demo\demo.exe", 0)), "the case of the path doesn't matter");
        assert!(!same(&a, &key(r"c:\program files\demo\demo.exe", 1)));
        assert!(!same(&a, &key(r"c:\program files\demo\other.exe", 0)));
        assert_eq!(a.data3 >> 12, 8);
        assert_eq!(a.data4[0] >> 6, 2);
        assert_eq!(parse(b"C:\\A\\b.exe\n\n  c:\\x.exe \n"), vec![r"c:\a\b.exe".to_string(), r"c:\x.exe".to_string()]);
    }
}

#[cfg(test)]
mod app_id_tests {
    #[test]
    fn file_name_of_an_app_id() {
        let mut b: Vec<u8> = r"\device\harddiskvolume3\program files\demo\NetCut.exe".encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
        b.extend([0, 0]);
        assert_eq!(super::file_of_app(&b), "netcut.exe");
        assert_eq!(super::file_of_app(&[]), "");
    }
}
