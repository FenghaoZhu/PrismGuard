//! Following PrismGuardService through its pipe. A thread asks for this person's records and then waits for news, and
//! wakes the window when something came in, so that a line shows within a second of a file being opened. The window
//! itself never waits on the pipe.
use pg_core::{Event, Place, Shelf};
use pg_win::pipe::{Conn, Refused};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Debug, Default, PartialEq)]
pub enum State {
    #[default]
    Unknown,
    /// Not installed, stopped, or starting
    Absent,
    /// Someone other than SYSTEM or the administrators made the pipe: ignored
    NotTheService(String),
    Running,
}

/// A program cut off the network for the whole computer
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Block {
    pub path: String,
    /// You asked for it (an elevated window sees everyone's)
    pub mine: bool,
    /// Let on until its last copy ends
    pub once: bool,
    /// Windows refused to put the filter in place (the file is gone, for example)
    pub error: Option<u64>,
}

pub struct Shared {
    pub state: State,
    /// The last status reply, without the counters that change all the time
    pub status: Value,
    /// Events read so far by the service, and lost
    pub events: u64,
    pub lost: u64,
    /// What the service watches for this person
    pub places: Vec<Place>,
    /// Paths the service would not watch (the person can't open them, or not a plain folder path)
    pub refused: Vec<String>,
    /// New records since the window last took them
    pub news: Vec<Event>,
    /// Places the window wants watched (the protected folders); sent when they change
    pub wanted: Vec<Place>,
    pub wanted_changed: bool,
    /// Programs the window wants followed everywhere, and the name of the files outside the protected folders; sent
    /// when they change
    pub follow: (Vec<String>, String),
    pub follow_changed: bool,
    /// Programs cut off the network, yours; and how many others cut off
    pub blocks: Vec<Block>,
    pub other_blocks: u64,
}

pub static SHARED: Mutex<Shared> = Mutex::new(Shared { state: State::Unknown, status: Value::Null, events: 0, lost: 0, places: vec![], refused: vec![], news: vec![], wanted: vec![], wanted_changed: false, follow: (vec![], String::new()), follow_changed: false, blocks: vec![], other_blocks: 0 });

/// The service's name in Windows' service manager
pub const SERVICE: &str = "PrismGuardService";
static WAKE: OnceLock<usize> = OnceLock::new();

/// An event the window's loop also waits on; set when there is something new to show
pub fn wake_handle() -> usize {
    *WAKE.get_or_init(|| {
        use windows_sys::Win32::System::Threading::CreateEventW;
        // SAFETY: an unnamed auto-reset event, kept for the life of the process
        unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) as usize }
    })
}

pub(crate) fn wake() {
    use windows_sys::Win32::System::Threading::SetEvent;
    // SAFETY: the event from wake_handle
    unsafe { SetEvent(wake_handle() as _) };
}

fn with<T>(f: impl FnOnce(&mut Shared) -> T) -> T {
    f(&mut SHARED.lock().unwrap_or_else(|p| p.into_inner()))
}

pub fn want(places: &[Place]) {
    with(|s| {
        if s.wanted != places {
            s.wanted = places.to_vec();
            s.wanted_changed = true;
        }
    });
}

pub fn want_follow(programs: Vec<String>, name: String) {
    with(|s| {
        if s.follow != (programs.clone(), name.clone()) {
            s.follow = (programs, name);
            s.follow_changed = true;
        }
    });
}

/// Starts following, once; records of the last `days` days
pub fn start(days: i64) {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        wake_handle();
        std::thread::spawn(move || follow(days));
    });
}

fn set_state(st: State) {
    let changed = with(|s| std::mem::replace(&mut s.state, st.clone()) != st);
    if changed {
        wake();
    }
}

fn follow(days: i64) {
    let mut offsets: HashMap<(Shelf, i64), u64> = HashMap::new();
    loop {
        let mut c = match Conn::open() {
            Ok(c) => c,
            Err(Refused::NotTheService(owner)) => {
                set_state(State::NotTheService(owner));
                std::thread::sleep(std::time::Duration::from_secs(10));
                continue;
            }
            Err(_) => {
                set_state(State::Absent);
                std::thread::sleep(std::time::Duration::from_secs(3));
                continue;
            }
        };
        set_state(State::Running);
        let mut first = true;
        while let Some(st) = c.ask(&json!({"op": "status"})) {
            let Some(today) = st["today"].as_i64() else { break };
            // the places the window wants, the first time and whenever they change
            let wanted = with(|s| (first || s.wanted_changed).then(|| {
                s.wanted_changed = false;
                s.wanted.clone()
            }));
            let mut refused = None;
            if let Some(w) = wanted.filter(|w| !w.is_empty()) {
                let list: Vec<Value> = w.iter().map(|p| json!({"name": p.name, "path": p.path})).collect();
                if let Some(r) = c.ask(&json!({"op": "watch", "places": list})) {
                    refused = Some(r["refused"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default());
                }
            }
            // the programs followed everywhere (a service older than 0.0.21 doesn't know them: nothing happens)
            if let Some((programs, name)) = with(|s| (first || s.follow_changed).then(|| {
                s.follow_changed = false;
                s.follow.clone()
            })) && !name.is_empty()
            {
                c.ask(&json!({"op": "follow", "programs": programs, "name": name}));
            }
            let places: Vec<Place> = c.ask(&json!({"op": "places"})).and_then(|r| r["places"].as_array().cloned()).unwrap_or_default().iter().filter_map(|p| Some(Place::new(p["name"].as_str()?, p["path"].as_str()?))).collect();
            let (blocks, other_blocks) = blocks_of(&c.ask(&json!({"op": "blocks"})).unwrap_or_default());
            let mut got = vec![];
            for day in (today - days + 1)..=today {
                for shelf in [Shelf::Log, Shelf::Dns] {
                    // only today's files grow; earlier days are read once
                    if !first && day != today && offsets.contains_key(&(shelf, day)) {
                        continue;
                    }
                    // a piece at a time, so that a busy week never is in memory twice
                    let mut from = offsets.get(&(shelf, day)).copied().unwrap_or(0);
                    let mut whole = vec![];
                    while let Some((v, next, more)) = pg_win::pipe::read_piece(&mut c, shelf, day, from) {
                        whole.extend(crate::data::taken(v, day < today));
                        from = next;
                        offsets.insert((shelf, day), next);
                        if !more {
                            break;
                        }
                    }
                    // what repeats across two pieces
                    got.extend(if day < today { crate::data::taken(whole, true) } else { whole });
                }
            }
            let mut quiet = st.clone();
            for k in ["events", "news", "lost"] {
                quiet[k] = Value::Null;
            }
            let (events, lost) = (st["events"].as_u64().unwrap_or(0), st["lost"].as_u64().unwrap_or(0));
            let changed = with(|s| {
                let changed = !got.is_empty() || s.status != quiet || s.places != places || s.lost != lost || refused.as_ref().is_some_and(|r| *r != s.refused) || s.blocks != blocks || s.other_blocks != other_blocks;
                s.blocks = blocks;
                s.other_blocks = other_blocks;
                s.status = quiet;
                s.events = events;
                s.lost = lost;
                s.places = places;
                if let Some(r) = refused {
                    s.refused = r;
                }
                s.news.extend(got);
                changed
            });
            if changed {
                wake();
            }
            first = false;
            let seen = st["news"].as_u64().unwrap_or(0);
            if c.ask(&json!({"op": "wait", "seen": seen, "ms": 5000})).is_none() {
                break;
            }
        }
        // the service stopped
        set_state(State::Absent);
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

/// Runs this program again elevated (UAC asks) with `--apply` and these words, and waits for it. Err says why it
/// wasn't done: UAC not confirmed, or what the elevated copy wrote back.
pub fn apply_why(words: &[String]) -> Result<(), String> {
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
    use windows_sys::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // the elevated copy may run as another account (an administrator's): it writes what went wrong into this file,
    // made here first under a name nobody can guess (create_new: never one that is already there, a link included);
    // it writes only into a plain file (pg_win::safe::write_existing)
    let hex: String = pg_store::random(12).iter().map(|b| format!("{b:02x}")).collect();
    let out = std::env::temp_dir().join(format!("PrismGuard-apply-{hex}.txt"));
    std::fs::OpenOptions::new().write(true).create_new(true).open(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let quote = |s: &str| format!("\"{}\"", s.replace('"', ""));
    let params = ["--apply".to_string(), "--out".into(), quote(&out.to_string_lossy())].into_iter().chain(words.iter().map(|w| quote(w))).collect::<Vec<_>>().join(" ");
    let (verb, file, p) = (pg_win::wide("runas"), pg_win::wide(&exe.to_string_lossy()), pg_win::wide(&params));
    // SAFETY: the strings live through the call; the process handle is closed
    let code = unsafe {
        let mut i: SHELLEXECUTEINFOW = std::mem::zeroed();
        i.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        i.fMask = SEE_MASK_NOCLOSEPROCESS;
        i.lpVerb = verb.as_ptr();
        i.lpFile = file.as_ptr();
        i.lpParameters = p.as_ptr();
        i.nShow = 0;
        // the person pressed No: ERROR_CANCELLED
        if ShellExecuteExW(&mut i) == 0 || i.hProcess.is_null() {
            return Err("UAC".into());
        }
        WaitForSingleObject(i.hProcess, INFINITE);
        let mut code = 1u32;
        GetExitCodeProcess(i.hProcess, &mut code);
        windows_sys::Win32::Foundation::CloseHandle(i.hProcess);
        code
    };
    let why = std::fs::read_to_string(&out).unwrap_or_default();
    let _ = std::fs::remove_file(&out);
    if code == 0 { Ok(()) } else { Err(if why.trim().is_empty() { pg_core::tr(&format!("退出代码 {code}"), &format!("exit code {code}")) } else { why.trim().to_string() }) }
}

/// The same, as done or not
pub fn apply(words: &[String]) -> std::io::Result<bool> {
    Ok(apply_why(words).is_ok())
}

/// Cuts a program off the network for the whole computer: anyone may ask, no UAC. Err is shown in the window: the
/// service's own error words as it wrote them
pub fn block(path: &str) -> Result<(), String> {
    match pg_win::pipe::ask(&json!({"op": "block", "path": path})) {
        Ok(r) if r["ok"] == true => Ok(()),
        Ok(r) => Err(r["error"].as_str().map(String::from).unwrap_or_else(|| pg_core::tr("服务拒绝了", "the service refused"))),
        Err(Refused::Absent) => Err(pg_core::tr("服务没有运行", "the service isn't running")),
        Err(Refused::NotTheService(o)) => Err(pg_core::tr(&format!("不是 PrismGuard 的服务（{o}）"), &format!("Not PrismGuard's service ({o})"))),
        Err(Refused::Other(code)) => Err(pg_core::tr(&format!("连不上服务（错误 {code}）"), &format!("couldn't reach the service (error {code})"))),
    }
}

/// Net back on in the service (anyone may: it only makes things stricter)
pub fn net_on() -> bool {
    pg_win::pipe::ask(&json!({"op": "net_on"})).is_ok_and(|r| r["ok"] == true)
}

fn blocks_of(r: &Value) -> (Vec<Block>, u64) {
    let v = r["blocks"].as_array().into_iter().flatten().filter(|b| b["mine"] == true).map(|b| Block { path: b["path"].as_str().unwrap_or("").to_string(), mine: true, once: b["once"] == true, error: b["error"].as_u64() }).collect();
    (v, r["others"].as_u64().unwrap_or(0))
}

/// Reads the list of programs cut off again now (after a change), and wakes the window
pub fn refresh_blocks() {
    if let Ok(r) = pg_win::pipe::ask(&json!({"op": "blocks"})) {
        let (b, o) = blocks_of(&r);
        with(|s| {
            s.blocks = b;
            s.other_blocks = o;
        });
        wake();
    }
}

/// unwatch --user <SID> <path>...
fn unwatch_request(words: &[String]) -> Value {
    let (mut user, mut paths) = (String::new(), vec![]);
    let mut it = words.iter().skip(1);
    while let Some(w) = it.next() {
        if w == "--user" {
            user = it.next().cloned().unwrap_or_default();
        } else {
            paths.push(w.clone());
        }
    }
    json!({"op": "unwatch", "user": user, "paths": paths})
}

/// `PrismGuard.exe --apply [--out <file>] ...`, started elevated by `apply`: does what only an administrator may and
/// exits 0 when it did it; otherwise writes why into the file.
///   protect <program.exe>     Windows hands it to PrismGuardRun from now on (Image File Execution Options); copies
///                             PrismGuardRun and the mask library into Program Files first
///   unprotect <program.exe>   no longer
///   install-service           copies the service into Program Files, adds it (or points it there) and starts it
///   start-service             starts it
///   update-run                copies a newer PrismGuardRun and mask library into Program Files
///   remove-service            stops and removes the service and its network blocks
///   remove-all                every always-protected program let go, the service removed, Program Files cleaned
///   forget --user <SID>       the service's records of this user deleted (its settings and key stay)
///   the rest goes to the service (unwatch, pause, unblock, allow-once, net-off)
pub fn run_apply(words: &[String]) -> i32 {
    let (out, words) = match words.first().map(String::as_str) {
        Some("--out") if words.len() >= 2 => (Some(std::path::PathBuf::from(&words[1])), &words[2..]),
        _ => (None, words),
    };
    match local(words) {
        Some(Ok(())) => 0,
        Some(Err(why)) => {
            if let Some(f) = out {
                let _ = pg_win::safe::write_existing(&f, &why);
            }
            1
        }
        None => to_service(words),
    }
}

/// What the elevated copy does itself; None for what goes to the service
fn local(words: &[String]) -> Option<Result<(), String>> {
    use crate::sys;
    let arg = words.get(1).cloned().unwrap_or_default();
    let r = match words.first().map(String::as_str)? {
        "protect" => sys::stage(&sys::RUN_FILES).and_then(|_| pg_win::ifeo::add(&arg, &sys::installed_run().to_string_lossy())),
        "unprotect" => pg_win::ifeo::remove(&arg).map(|_| ()),
        "install-service" => install_service(),
        "start-service" => pg_win::svc::start(SERVICE, std::time::Duration::from_secs(20)),
        "stop-service" => pg_win::svc::stop(SERVICE, std::time::Duration::from_secs(20)),
        "update-run" => sys::stage(&sys::RUN_FILES),
        "remove-service" => remove_service(),
        // start-up switches only an administrator may make (your own entries are switched by the window itself: this
        // copy may run as another account, whose HKCU is not yours)
        "startup-machine" => match (words.get(1).map(String::as_str), words.get(2), words.get(3).map(String::as_str)) {
            (Some(sub @ ("Run" | "Run32" | "StartupFolder")), Some(name), Some(on @ ("on" | "off"))) => pg_win::startup::set_approved_in(windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE, pg_win::APPROVED, sub, name, on == "on"),
            _ => Err("startup-machine Run|Run32|StartupFolder <name> on|off".into()),
        },
        "task" => match (words.get(1), words.get(2).map(String::as_str)) {
            (Some(path), Some(on @ ("on" | "off"))) => pg_win::startup::set_task(path, on == "on"),
            _ => Err("task <path> on|off".into()),
        },
        "service-start" => match (words.get(1), words.get(2).map(String::as_str)) {
            (Some(name), Some(how @ ("auto" | "manual"))) => pg_win::startup::set_service_auto(name, how == "auto"),
            _ => Err("service-start <name> auto|manual".into()),
        },
        "forget" => forget(words),
        "share-read" => share_read(&words[1..]),
        "remove-all" => {
            unshare_all();
            let mut r = Ok(());
            for e in pg_win::ifeo::entries() {
                if let Err(x) = pg_win::ifeo::remove(&e.exe) {
                    r = Err(x);
                }
            }
            r.and_then(|_| remove_service())
        }
        _ => return None,
    };
    Some(r)
}

/// Where the folders all users share that `share-read` opened are listed, for taking it back (`remove-all`)
fn shared_list() -> std::path::PathBuf {
    pg_win::safe::program_data().join("PrismGuard").join("shared-read.txt")
}

/// Whether a folder is one `share-read` may open: inside C:\Users\Public, no way out of it
fn shareable(f: &str) -> bool {
    let public = pg_win::safe::public().to_string_lossy().to_lowercase();
    let low = f.trim_end_matches('\\').to_lowercase();
    low.starts_with(&format!("{public}\\")) && !low.contains("..") && !low.contains('/')
}

/// Lets PrismGuard's containers read these folders all users share (C:\Users\Public\Music) and what is in them:
/// only an administrator may change them. Nothing outside C:\Users\Public is taken.
fn share_read(folders: &[String]) -> Result<(), String> {
    let sid = pg_win::acl::capability_sid().ok_or("no capability id")?;
    let list = shared_list();
    let mut done: Vec<String> = std::fs::read_to_string(&list).map(|t| t.lines().map(String::from).collect()).unwrap_or_default();
    for f in folders {
        if !shareable(f) {
            return Err(format!("not a shared folder: {f}"));
        }
        // read, list and go through: FILE_GENERIC_READ and FILE_TRAVERSE
        pg_win::acl::allow_tree(f, &sid, pg_win::acl::READ | 0x20).map_err(|e| format!("{f}: {e}"))?;
        if !done.iter().any(|d| d.eq_ignore_ascii_case(f)) {
            done.push(f.clone());
        }
    }
    if let Some(dir) = list.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(&list, done.join("\n")).map_err(|e| e.to_string())
}

/// Takes back what `share_read` opened
fn unshare_all() {
    let list = shared_list();
    let Ok(t) = std::fs::read_to_string(&list) else { return };
    if let Some(sid) = pg_win::acl::capability_sid() {
        for f in t.lines().filter(|l| shareable(l)) {
            let _ = pg_win::acl::remove_tree(f, &sid);
        }
    }
    let _ = std::fs::remove_file(&list);
}

/// Deletes the service's records of one user: the files of records in its folder (data\\users\\<SID>), not its key
fn forget(words: &[String]) -> Result<(), String> {
    let sid = match words.get(1).map(String::as_str) {
        Some("--user") => words.get(2).cloned().unwrap_or_default(),
        _ => return Err("forget --user <SID>".into()),
    };
    if !(sid.starts_with("S-1-") && sid.len() < 200 && sid[4..].chars().all(|c| c.is_ascii_digit() || c == '-')) {
        return Err(format!("not a user: {sid}"));
    }
    let dir = pg_win::safe::program_data().join("PrismGuard").join("users").join(&sid);
    let Ok(rd) = std::fs::read_dir(&dir) else { return Ok(()) };
    let mut left = vec![];
    for f in rd.flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        if name.ends_with(".pgl") && std::fs::remove_file(f.path()).is_err() {
            left.push(name);
        }
    }
    if left.is_empty() { Ok(()) } else { Err(format!("not deleted: {}", left.join(", "))) }
}

fn install_service() -> Result<(), String> {
    use crate::sys;
    use std::time::Duration;
    pg_win::svc::stop(SERVICE, Duration::from_secs(20))?;
    sys::stage(&sys::SERVICE_FILES)?;
    let exe = sys::system_dir().join("PrismGuardService.exe");
    let o = std::process::Command::new(&exe).arg("--install").output().map_err(|e| format!("{}: {e}", exe.display()))?;
    if !o.status.success() {
        return Err(String::from_utf8_lossy(&o.stderr).trim().to_string());
    }
    pg_win::svc::start(SERVICE, Duration::from_secs(20))
}

fn remove_service() -> Result<(), String> {
    let exe = crate::sys::system_dir().join("PrismGuardService.exe");
    if pg_win::svc::info(SERVICE).state != pg_win::svc::Svc::Absent {
        let o = std::process::Command::new(&exe).arg("--uninstall").output().map_err(|e| format!("{}: {e}", exe.display()))?;
        if !o.status.success() {
            return Err(String::from_utf8_lossy(&o.stderr).trim().to_string());
        }
    }
    crate::sys::unstage();
    Ok(())
}

fn to_service(words: &[String]) -> i32 {
    let rest: Vec<&String> = words.iter().skip(1).collect();
    let req = match words.first().map(String::as_str) {
        Some("unwatch") => unwatch_request(words),
        Some("pause") => json!({"op": "pause"}),
        // network: let programs back on for good, or one for this run; "*" means all
        Some("unblock") => json!({"op": "unblock", "paths": rest}),
        Some("allow-once") if rest.len() == 1 => json!({"op": "allow_once", "path": rest[0]}),
        // Net switched off: the network cut-offs set aside
        Some("net-off") => json!({"op": "net_off"}),
        _ => return 2,
    };
    match pg_win::pipe::ask(&req) {
        Ok(r) if r["ok"] == true => 0,
        _ => 1,
    }
}
