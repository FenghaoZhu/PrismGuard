//! Who a process is: its program, the name people know it by, and the user it runs as. Filled when the kernel says a
//! process started (so that short-lived ones are known), and on demand otherwise; forgotten a little after it ended.
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::*;
use windows_sys::Win32::System::Threading::*;

#[derive(Debug, Default)]
pub struct Proc {
    pub exe: String,
    /// The path, lower case
    pub low: String,
    name: std::sync::OnceLock<String>,
    pub pid: u32,
    /// "S-1-5-21-…"; empty when Windows wouldn't tell
    pub sid: String,
    /// The program's folder, lower case, ending with '\'
    pub dir: String,
    /// For a tool (pg_core::is_tool): the process that started it, while that one ran (pg_win::starter)
    pub parent: Option<u32>,
    /// For a tool: the program it works for, looked up the first time it does something worth a record
    actor: std::sync::OnceLock<Option<Arc<Proc>>>,
}

struct Cache {
    live: HashMap<u32, Arc<Proc>>,
    /// Processes that ended: removed after a while, because their last events may still be on the way
    gone: Vec<(u32, std::time::Instant)>,
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut Cache) -> T) -> T {
    let mut g = CACHE.lock().unwrap_or_else(|p| p.into_inner());
    f(g.get_or_insert_with(|| Cache { live: HashMap::new(), gone: vec![] }))
}

/// The user a process runs as
pub fn sid_of(pid: u32) -> String {
    // SAFETY: documented calls; handles closed; the buffer is sized as Windows reports
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if p.is_null() {
            return String::new();
        }
        let mut t = std::ptr::null_mut();
        let ok = OpenProcessToken(p, TOKEN_QUERY, &mut t);
        CloseHandle(p);
        if ok == 0 {
            return String::new();
        }
        let s = token_sid(t);
        CloseHandle(t);
        s
    }
}

/// The user of a token, as "S-1-5-…"
///
/// # Safety
/// `t` must be a token handle opened with TOKEN_QUERY
pub unsafe fn token_sid(t: HANDLE) -> String {
    let mut need = 0u32;
    unsafe {
        GetTokenInformation(t, TokenUser, std::ptr::null_mut(), 0, &mut need);
        let mut buf = vec![0u64; need as usize / 8 + 1];
        if GetTokenInformation(t, TokenUser, buf.as_mut_ptr().cast(), need, &mut need) == 0 {
            return String::new();
        }
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut s: windows_sys::core::PWSTR = std::ptr::null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut s) == 0 {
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

/// Whether a token is elevated (an administrator who said yes to UAC, or SYSTEM)
///
/// # Safety
/// `t` must be a token handle opened with TOKEN_QUERY
pub unsafe fn token_elevated(t: HANDLE) -> bool {
    let mut e = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut n = 0;
    unsafe { GetTokenInformation(t, TokenElevation, (&raw mut e).cast(), size_of::<TOKEN_ELEVATION>() as u32, &mut n) != 0 && e.TokenIsElevated != 0 }
}

impl Proc {
    /// The name people know it by, read from the program file the first time it is needed
    pub fn name(&self) -> &str {
        self.name.get_or_init(|| if self.exe.is_empty() { format!("#{}", self.pid) } else { pg_win::describe(&self.exe) })
    }
}

fn make(pid: u32, exe: String, sid: String) -> Proc {
    let low = exe.to_lowercase();
    let dir = low.rfind('\\').map(|i| low[..=i].to_string()).unwrap_or_default();
    // asked while the process runs (when the kernel says it started), so that a tool that ends quickly still has it
    let parent = if pg_core::is_tool(&exe) { pg_win::starter(pid) } else { None };
    Proc { exe, low, name: Default::default(), pid, sid, dir, parent, actor: Default::default() }
}

/// Whose doing a process's actions are: the program a tool works for (Claude Code's bash, an editor's git; see
/// pg_core::step), otherwise the process itself
pub fn actor(p: &Arc<Proc>) -> Arc<Proc> {
    p.actor
        .get_or_init(|| {
            let mut at = p.parent?;
            for _ in 0..8 {
                if at == p.pid {
                    return None;
                }
                let q = get(at);
                match pg_core::step(&q.exe) {
                    pg_core::Step::Tool => at = q.parent?,
                    pg_core::Step::Stop => return None,
                    pg_core::Step::Actor => return Some(q),
                }
            }
            None
        })
        .clone()
        .unwrap_or_else(|| p.clone())
}

/// Accounts Windows itself runs as: SYSTEM, LOCAL SERVICE, NETWORK SERVICE, window and font drivers
pub fn is_service_account(sid: &str) -> bool {
    matches!(sid, "S-1-5-18" | "S-1-5-19" | "S-1-5-20") || sid.starts_with("S-1-5-90-") || sid.starts_with("S-1-5-96-")
}

/// Whether what a process running as `sid` did goes into the records of user `owner`: their own programs and Windows'
/// own, never another person's (who may be signed in at the same time)
pub fn shown_to(sid: &str, owner: &str) -> bool {
    sid.is_empty() || sid == owner || is_service_account(sid)
}

/// The kernel said this process started, from this program (drive form)
pub fn started(pid: u32, exe: String) {
    let sid = sid_of(pid);
    let p = Arc::new(make(pid, exe, sid));
    with(|c| {
        c.live.insert(pid, p);
    });
}

pub fn ended(pid: u32) {
    with(|c| c.gone.push((pid, std::time::Instant::now())));
}

/// Forgets processes that ended more than 10 seconds ago
pub fn tidy() {
    with(|c| {
        let now = std::time::Instant::now();
        let (old, keep): (Vec<_>, Vec<_>) = c.gone.drain(..).partition(|(_, t)| now.duration_since(*t).as_secs() >= 10);
        c.gone = keep;
        for (pid, _) in old {
            c.live.remove(&pid);
        }
    });
}

pub fn get(pid: u32) -> Arc<Proc> {
    if let Some(p) = with(|c| c.live.get(&pid).cloned()) {
        return p;
    }
    // protected processes can't be opened even by the service: their path then comes from the process list
    let p = Arc::new(make(pid, pg_win::exe_of(pid).or_else(|| pg_win::image_of(pid)).unwrap_or_default(), sid_of(pid)));
    with(|c| {
        if c.live.len() > 20_000 {
            c.live.clear();
        }
        c.live.insert(pid, p.clone());
    });
    p
}
