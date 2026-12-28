//! Backstop for always-protected programs. Windows itself hands such a program to PrismGuardRun before it runs
//! (Image File Execution Options, pg_win::ifeo), so normally nothing is left to do here. A program can still get
//! round that: its own launcher can start it with the debug flag (Windows leaves IFEO out then), or start it by a path
//! the entry doesn't name (a hard link, a folder junction). When this service sees one of the listed programs start
//! without PrismGuard in between, it stops it and starts it again through PrismGuardRun, as the person whose program
//! it was, in their session, with the same arguments. Without a driver that is afterwards: the process event comes
//! 0.2–0.4 s after the start, so in these cases the program has run that long.
//!
//! Through PrismGuard means: an ancestor is PrismGuardRun.exe, or it runs in an AppContainer (the MXC container), so the
//! program's own child processes inside the container are left alone. The list is IFEO's, read again every few
//! seconds: adding and removing is done there, by an administrator.
use crate::sink::Sink;
use pg_core::{Kind, Outcome};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// More stops than this within a minute and the program is only stopped, no longer started again (something is wrong:
/// PrismGuardRun can't start it, or it keeps being started)
const STOPS_PER_MINUTE: usize = 3;

struct Guard {
    sink: Arc<Sink>,
    /// lower-case path (long or short) → (long path, PrismGuardRun.exe of the entry)
    exes: Mutex<HashMap<String, (String, String)>>,
    stops: Mutex<HashMap<String, Vec<Instant>>>,
}

static GUARD: OnceLock<Guard> = OnceLock::new();

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

pub fn start(sink: Arc<Sink>) {
    let _ = GUARD.set(Guard { sink, exes: Mutex::new(HashMap::new()), stops: Mutex::new(HashMap::new()) });
    refresh();
}

/// Reads IFEO's list again (every few seconds, from the service's clock)
pub fn refresh() {
    let Some(g) = GUARD.get() else { return };
    let m: HashMap<String, (String, String)> = pg_win::ifeo::entries().into_iter().map(|e| (e.path.to_lowercase(), (e.exe, e.run))).collect();
    let n = m.values().map(|(e, _)| e.to_lowercase()).collect::<std::collections::BTreeSet<_>>().len();
    crate::trace::set("always protected", format!("{n} program(s)"));
    *lock(&g.exes) = m;
}

/// The always-protected programs (long paths, lower case)
pub fn list() -> Vec<String> {
    let Some(g) = GUARD.get() else { return vec![] };
    let mut v: Vec<String> = lock(&g.exes).values().map(|(e, _)| e.to_lowercase()).collect();
    v.sort();
    v.dedup();
    v
}

/// Whether a process came through PrismGuard: `parents` are its parent, grandparent… (program paths, as far as they
/// are known), `contained` whether it runs in an AppContainer
pub fn through_prismguard(parents: &[String], contained: bool) -> bool {
    contained || parents.iter().any(|p| pg_win::ifeo::key_name(p) == "prismguardrun.exe")
}

/// The arguments of a command line: what follows the program's own name (quoted or not)
pub fn arguments(cmd: &str) -> &str {
    let c = cmd.trim_start();
    let rest = match c.strip_prefix('"') {
        Some(r) => r.find('"').map(|i| &r[i + 1..]).unwrap_or(""),
        None => c.find([' ', '\t']).map(|i| &c[i..]).unwrap_or(""),
    };
    rest.trim_start()
}

/// A process started (from the process events)
pub fn started(pid: u32, exe: &str) {
    let Some(g) = GUARD.get() else { return };
    if exe.is_empty() {
        return;
    }
    // cheap: most starts are no one's always-protected program
    let Some((long, run)) = lock(&g.exes).get(&exe.to_lowercase()).cloned() else { return };
    if through_prismguard(&os::ancestors(pid, 8), os::in_app_container(pid)) {
        return;
    }
    let p = crate::procs::get(pid);
    let cmd = os::command_line(pid).unwrap_or_default();
    let session = os::session_of(pid);
    if !os::stop(pid) {
        crate::trace::set("always protected", format!("could not stop {exe}"));
        return;
    }
    if !p.sid.is_empty() {
        g.sink.hit_as(&p.sid, &p.exe, p.name(), Kind::Protected, "", Outcome::Blocked, pg_store::now());
    }
    let again = {
        let mut stops = lock(&g.stops);
        let v = stops.entry(long.to_lowercase()).or_default();
        v.retain(|t| t.elapsed() < Duration::from_secs(60));
        v.push(Instant::now());
        v.len() <= STOPS_PER_MINUTE
    };
    // a program of the system's own session has nobody to be started for: it stays stopped
    if !again || session == 0 {
        crate::trace::set("always protected", format!("{exe} started without PrismGuard: stopped, not started again"));
        return;
    }
    let line = format!("\"{run}\" \"{long}\" {}", arguments(&cmd));
    let dir = std::path::Path::new(&long).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    if let Err(code) = os::start_as_user(session, &line, &dir) {
        crate::trace::set("always protected", format!("could not start {exe} through PrismGuard: error {code}"));
    }
}

#[cfg(windows)]
mod os {
    use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessBasicInformation};
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Security::*;
    use windows_sys::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock};
    use windows_sys::Win32::System::RemoteDesktop::WTSQueryUserToken;
    use windows_sys::Win32::System::Threading::*;

    /// ProcessCommandLineInformation (Windows 8.1 and later)
    const COMMAND_LINE: i32 = 60;

    fn open(pid: u32, access: u32) -> Option<HANDLE> {
        // SAFETY: documented call
        let h = unsafe { OpenProcess(access, 0, pid) };
        (!h.is_null()).then_some(h)
    }

    fn parent_of(pid: u32) -> Option<u32> {
        let h = open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
        // SAFETY: the structure is the size Windows expects for ProcessBasicInformation; the handle is closed
        unsafe {
            let mut b: windows_sys::Win32::System::Threading::PROCESS_BASIC_INFORMATION = std::mem::zeroed();
            let mut got = 0u32;
            let r = NtQueryInformationProcess(h, ProcessBasicInformation, (&raw mut b).cast(), size_of_val(&b) as u32, &mut got);
            CloseHandle(h);
            (r >= 0).then_some(b.InheritedFromUniqueProcessId as u32)
        }
    }

    /// The programs of the parent, grandparent…, as far as they are still running and can be named
    pub fn ancestors(pid: u32, depth: usize) -> Vec<String> {
        let mut v = vec![];
        let mut at = pid;
        for _ in 0..depth {
            let Some(p) = parent_of(at).filter(|&p| p > 4 && p != at) else { break };
            let exe = crate::procs::get(p).exe.clone();
            if exe.is_empty() {
                break;
            }
            v.push(exe);
            at = p;
        }
        v
    }

    pub fn in_app_container(pid: u32) -> bool {
        let Some(h) = open(pid, PROCESS_QUERY_LIMITED_INFORMATION) else { return false };
        // SAFETY: documented calls; handles closed
        unsafe {
            let mut t = std::ptr::null_mut();
            let ok = OpenProcessToken(h, TOKEN_QUERY, &mut t);
            CloseHandle(h);
            if ok == 0 {
                return false;
            }
            let (mut v, mut got) = (0u32, 0u32);
            let r = GetTokenInformation(t, TokenIsAppContainer, (&raw mut v).cast(), 4, &mut got);
            CloseHandle(t);
            r != 0 && v != 0
        }
    }

    pub fn command_line(pid: u32) -> Option<String> {
        let h = open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
        // SAFETY: Windows writes a UNICODE_STRING whose buffer lies inside the buffer given; the handle is closed
        unsafe {
            let mut buf = vec![0u64; 4096];
            let mut got = 0u32;
            let r = NtQueryInformationProcess(h, COMMAND_LINE, buf.as_mut_ptr().cast(), (buf.len() * 8) as u32, &mut got);
            CloseHandle(h);
            if r < 0 {
                return None;
            }
            let s = &*(buf.as_ptr() as *const windows_sys::Win32::Foundation::UNICODE_STRING);
            if s.Buffer.is_null() {
                return None;
            }
            Some(String::from_utf16_lossy(std::slice::from_raw_parts(s.Buffer, s.Length as usize / 2)))
        }
    }

    pub fn session_of(pid: u32) -> u32 {
        let mut s = u32::MAX;
        // SAFETY: documented call
        unsafe { windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId(pid, &mut s) };
        s
    }

    pub fn stop(pid: u32) -> bool {
        let Some(h) = open(pid, PROCESS_TERMINATE) else { return false };
        // SAFETY: documented calls; the handle is closed
        unsafe {
            let ok = TerminateProcess(h, 1) != 0;
            CloseHandle(h);
            ok
        }
    }

    /// Starts a command line as the person signed in to `session`, on their desktop, with their environment
    pub fn start_as_user(session: u32, line: &str, dir: &str) -> Result<(), u32> {
        // SAFETY: documented calls; the token, the environment and the process handles are released
        unsafe {
            let mut token = std::ptr::null_mut();
            if WTSQueryUserToken(session, &mut token) == 0 {
                return Err(GetLastError());
            }
            let mut env = std::ptr::null_mut();
            let have_env = CreateEnvironmentBlock(&mut env, token, 0) != 0;
            let mut desktop = pg_win::wide(r"winsta0\default");
            let mut si: STARTUPINFOW = std::mem::zeroed();
            si.cb = size_of::<STARTUPINFOW>() as u32;
            si.lpDesktop = desktop.as_mut_ptr();
            let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
            let mut cmd = pg_win::wide(line);
            let wdir = pg_win::wide(dir);
            let ok = CreateProcessAsUserW(
                token,
                std::ptr::null(),
                cmd.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                CREATE_UNICODE_ENVIRONMENT | CREATE_NEW_PROCESS_GROUP,
                if have_env { env } else { std::ptr::null() },
                if dir.is_empty() { std::ptr::null() } else { wdir.as_ptr() },
                &si,
                &mut pi,
            );
            let err = GetLastError();
            if have_env {
                DestroyEnvironmentBlock(env);
            }
            CloseHandle(token);
            if ok == 0 {
                return Err(err);
            }
            CloseHandle(pi.hThread);
            CloseHandle(pi.hProcess);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn through_prismguard_or_not() {
        let run = r"C:\Program Files\PrismGuard\PrismGuardRun.exe";
        let explorer = r"C:\Windows\explorer.exe".to_string();
        assert!(through_prismguard(&[run.to_lowercase()], false), "started by PrismGuardRun");
        assert!(through_prismguard(&[r"C:\Demo\rogue.exe".into(), run.into()], false), "a child of a protected start");
        assert!(through_prismguard(&[explorer.clone()], true), "inside the container");
        assert!(!through_prismguard(&[explorer.clone()], false), "from the Start menu");
        assert!(!through_prismguard(&[], false));
    }

    #[test]
    fn arguments_of_a_command_line() {
        assert_eq!(arguments(r#""C:\Program Files\Demo\demo.exe" --open "D:\a b.txt""#), r#"--open "D:\a b.txt""#);
        assert_eq!(arguments(r"C:\Demo\demo.exe -x"), "-x");
        assert_eq!(arguments(r#""C:\Demo\demo.exe""#), "");
        assert_eq!(arguments("demo.exe"), "");
    }
}
