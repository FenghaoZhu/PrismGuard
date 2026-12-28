//! One copy of a protected program. Each protected start makes a new MXC container, and Windows gives every
//! container its own identity (MXC's request has no field to name one, so one can't be reused): a program's own
//! "am I running already?" check looks only inside its own container and never finds the first copy, so a second
//! protected start used to run a whole second copy (seen with a chat program: two containers, twice the memory).
//! A plain start (no file to open) now brings the running copy's window forward instead.

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TokenIsAppContainer};
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::Threading::{OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// A process of a running copy
#[derive(Clone, Debug, PartialEq)]
pub struct Proc {
    pub pid: u32,
    pub parent: u32,
    pub contained: bool,
}

/// Whether a process runs in a container (an AppContainer token); false when it can't be asked
pub fn in_container(pid: u32) -> bool {
    // SAFETY: documented calls; the handles are closed
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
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

/// The processes of `exe` running in this sign-in session
pub fn processes(exe: &str) -> Vec<Proc> {
    let me = crate::session_of(std::process::id());
    let mut out = vec![];
    // SAFETY: a snapshot handle, closed at the end; the entry's size is set before use
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            let pid = e.th32ProcessID;
            if pid > 4 && pid != std::process::id() && crate::session_of(pid) == me && crate::exe_of(pid).is_some_and(|p| p.eq_ignore_ascii_case(exe)) {
                out.push(Proc { pid, parent: e.th32ParentProcessID, contained: in_container(pid) });
            }
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    out
}

/// The first process of each running copy (its parent is another program; a copy's helpers are started by it)
pub fn copies(procs: &[Proc]) -> Vec<Proc> {
    procs.iter().filter(|p| !procs.iter().any(|q| q.pid == p.parent)).cloned().collect()
}

/// What `bring_forward` did
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shown {
    /// its window was on the screen (or minimized) and is now in front
    Front,
    /// its main window was hidden (closed to the notification area) and is shown again
    Unhidden,
    /// no window of it was found
    NoWindow,
}

struct Find {
    pids: Vec<u32>,
    /// window, shown, size
    found: Vec<(HWND, bool, i64)>,
}

unsafe extern "system" fn each(w: HWND, l: LPARAM) -> windows_sys::core::BOOL {
    // SAFETY: Windows calls this with live windows; `l` points at the Find below
    unsafe {
        let f = &mut *(l as *mut Find);
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, &mut pid);
        if !f.pids.contains(&pid) || !GetWindow(w, GW_OWNER).is_null() {
            return 1;
        }
        let ex = GetWindowLongW(w, GWL_EXSTYLE) as u32;
        let style = GetWindowLongW(w, GWL_STYLE) as u32;
        if ex & WS_EX_TOOLWINDOW != 0 || GetWindowTextLengthW(w) == 0 {
            return 1;
        }
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(w, &mut r);
        let (wd, hg) = ((r.right - r.left) as i64, (r.bottom - r.top) as i64);
        let shown = IsWindowVisible(w) != 0;
        // a hidden window counts only when it looks like a program's main window: big enough, and it can be
        // minimized or resized (helper windows can't)
        let main_like = style & (WS_MINIMIZEBOX | WS_THICKFRAME) != 0 && wd >= 300 && hg >= 200;
        if shown && (IsIconic(w) != 0 || (wd >= 100 && hg >= 60)) || !shown && main_like {
            f.found.push((w, shown, wd * hg));
        }
        1
    }
}

/// Brings a window of the copy made of `procs` forward: a window on the screen first, else its hidden main window
pub fn bring_forward(procs: &[Proc]) -> Shown {
    let mut f = Find { pids: procs.iter().map(|p| p.pid).collect(), found: vec![] };
    // SAFETY: the callback only reads windows and writes `f`
    unsafe {
        EnumWindows(Some(each), (&raw mut f) as LPARAM);
    }
    // shown windows before hidden ones, bigger before smaller
    f.found.sort_by_key(|(_, shown, area)| (!*shown, std::cmp::Reverse(*area)));
    let Some(&(w, shown, _)) = f.found.first() else { return Shown::NoWindow };
    // SAFETY: a window handle Windows gave above; showing a window of a lower integrity level is allowed
    unsafe {
        if !shown {
            ShowWindow(w, SW_SHOW);
        }
        if IsIconic(w) != 0 {
            ShowWindow(w, SW_RESTORE);
        }
        SetForegroundWindow(w);
    }
    if shown { Shown::Front } else { Shown::Unhidden }
}

/// A program running in a container: every contained process from its folder (its helpers too, like a crash reporter
/// next to it), the first ones of the program itself, and their memory
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Running {
    pub pids: Vec<u32>,
    pub main: Vec<Proc>,
    /// bytes of memory only these processes use (what Windows calls private), added up
    pub memory: u64,
}

fn private_memory(pid: u32) -> u64 {
    use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
    // SAFETY: documented calls; the handle is closed
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return 0;
        }
        let mut m: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        m.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let ok = GetProcessMemoryInfo(h, (&raw mut m).cast(), m.cb);
        CloseHandle(h);
        if ok != 0 { m.PrivateUsage as u64 } else { 0 }
    }
}

/// Which of these programs run in a container now, by their path in lower case: one look at the processes
pub fn running(exes: &[String]) -> std::collections::HashMap<String, Running> {
    let mut out: std::collections::HashMap<String, Running> = Default::default();
    if exes.is_empty() {
        return out;
    }
    let wanted: Vec<(String, String)> = exes.iter().map(|e| {
        let e = e.to_lowercase();
        let dir = e.rfind('\\').map(|i| e[..=i].to_string()).unwrap_or_default();
        (e, dir)
    }).collect();
    let me = crate::session_of(std::process::id());
    // SAFETY: a snapshot handle, closed at the end; the entry's size is set before use
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            let pid = e.th32ProcessID;
            if pid > 4 && crate::session_of(pid) == me && in_container(pid)
                && let Some(file) = crate::exe_of(pid).map(|f| f.to_lowercase())
            {
                for (exe, dir) in &wanted {
                    if !dir.is_empty() && file.starts_with(dir.as_str()) {
                        let r = out.entry(exe.clone()).or_default();
                        r.pids.push(pid);
                        r.memory += private_memory(pid);
                        if file == *exe {
                            r.main.push(Proc { pid, parent: e.th32ParentProcessID, contained: true });
                        }
                    }
                }
            }
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    out
}

/// Ends these processes at once, as Task Manager's "End task" does; only those still in a container (a number Windows
/// has given to another process since is left alone). How many were ended.
pub fn end(pids: &[u32]) -> usize {
    use windows_sys::Win32::System::Threading::{PROCESS_TERMINATE, TerminateProcess};
    let mut n = 0;
    for &pid in pids {
        if !in_container(pid) {
            continue;
        }
        // SAFETY: documented calls; the handle is closed
        unsafe {
            let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
            if !h.is_null() {
                if TerminateProcess(h, 1) != 0 {
                    n += 1;
                }
                CloseHandle(h);
            }
        }
    }
    n
}

/// Before a plain protected start of `exe`: what is running of it already
#[derive(Debug, PartialEq)]
pub enum Already {
    /// nothing: start it
    No,
    /// a protected copy, brought forward as said
    Protected(Shown),
    /// a copy without protection (started before it was protected, or by something else)
    Unprotected,
}

pub fn already(exe: &str) -> Already {
    let mut procs = processes(exe);
    // a launcher ends once it has started the real program: the real program is the running copy
    if let Some(real) = pg_core::real_program(exe) {
        procs.extend(processes(&real));
    }
    let first = copies(&procs);
    if first.iter().any(|c| c.contained) {
        // the best window of the protected processes (two protected copies may be running from before this check)
        let protected: Vec<Proc> = procs.iter().filter(|p| p.contained).cloned().collect();
        return Already::Protected(bring_forward(&protected));
    }
    if first.is_empty() { Already::No } else { Already::Unprotected }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_process_of_each_copy() {
        let p = |pid, parent, contained| Proc { pid, parent, contained };
        // copy 1: 10 started by a launcher (5), with helpers 11 and 12 (12 started by 11); copy 2: 20, with 21
        let procs = vec![p(10, 5, true), p(11, 10, true), p(12, 11, true), p(20, 6, true), p(21, 20, true)];
        assert_eq!(copies(&procs).iter().map(|c| c.pid).collect::<Vec<_>>(), vec![10, 20]);
        assert!(copies(&[]).is_empty());
    }
}
