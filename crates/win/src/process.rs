//! Running programs: which file each runs, in which sign-in session, whose it is.

use crate::wide;
use std::collections::HashMap;
use std::sync::Mutex;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};

/// Full path of a running program; None when it has ended or belongs to another user or the system
pub fn exe_of(pid: u32) -> Option<String> {
    // SAFETY: documented calls; the handle is closed
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = vec![0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut n);
        CloseHandle(h);
        (ok != 0).then(|| String::from_utf16_lossy(&buf[..n as usize]))
    }
}

/// Who a process is, for records kept for the person signed in here
#[derive(Debug, PartialEq)]
pub enum Whose {
    /// this person's program or a Windows service (session 0): its full path
    Program(String),
    /// running in another person's session: nothing about it belongs in this person's records
    SomeoneElse,
    /// not found: it has ended (or Windows gives no path, like "System")
    Unknown,
}

/// What `pid` is to the person running this program. Windows' services and programs run as administrator can't be
/// opened with this person's rights, so their path comes from the system's process list instead (tried on Windows 11:
/// svchost, services, lsass, csrss).
pub fn whose(pid: u32) -> Whose {
    match session_of(pid) {
        Some(s) if s != 0 && Some(s) != session_of(std::process::id()) => return Whose::SomeoneElse,
        None => return Whose::Unknown,
        _ => {}
    }
    exe_of(pid).or_else(|| image_of(pid)).map_or(Whose::Unknown, Whose::Program)
}

/// `whose`, with a tool (pg_core::is_tool: cmd, PowerShell, Git's bash, Python…) standing for the program it works
/// for: Claude Code reading the clipboard through PowerShell is Claude Code reading it
pub fn whose_acting(pid: u32) -> Whose {
    match whose(pid) {
        Whose::Program(e) => Whose::Program(working_for(pid, &e).unwrap_or(e)),
        w => w,
    }
}

/// When a process started (FILETIME) and the id of the process that started it; None when it has ended or can't be
/// opened
fn origin(pid: u32) -> Option<(u64, u32)> {
    use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessBasicInformation};
    use windows_sys::Win32::System::Threading::GetProcessTimes;
    /// PROCESS_BASIC_INFORMATION
    #[repr(C)]
    struct Basic {
        exit: i32,
        peb: *mut core::ffi::c_void,
        affinity: usize,
        priority: i32,
        pid: usize,
        parent: usize,
    }
    // SAFETY: documented calls; the structure is the size we say; the handle is closed
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut b: Basic = std::mem::zeroed();
        let ok = NtQueryInformationProcess(h, ProcessBasicInformation, (&raw mut b).cast(), size_of::<Basic>() as u32, std::ptr::null_mut()) == 0;
        let (mut c, mut e, mut k, mut u) = std::mem::zeroed::<(FILETIME, FILETIME, FILETIME, FILETIME)>();
        let timed = GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u) != 0;
        CloseHandle(h);
        (ok && timed).then(|| ((c.dwHighDateTime as u64) << 32 | c.dwLowDateTime as u64, b.parent as u32))
    }
}

/// The process that started `pid`, if it still runs: a process that started later only reuses the number of one that
/// has ended
pub fn starter(pid: u32) -> Option<u32> {
    let (born, parent) = origin(pid)?;
    let (parent_born, _) = origin(parent)?;
    (parent > 4 && parent_born <= born).then_some(parent)
}

/// For a tool (pg_core::is_tool), the program it works for: up the line of the processes that started it, past
/// other tools, to the first that is neither a tool nor a person's terminal (pg_core::step). None for a program that
/// isn't a tool, and for a tool you started yourself.
pub fn working_for(pid: u32, exe: &str) -> Option<String> {
    if !pg_core::is_tool(exe) {
        return None;
    }
    let mut at = pid;
    for _ in 0..8 {
        at = starter(at)?;
        let e = exe_of(at).or_else(|| image_of(at)).unwrap_or_default();
        match pg_core::step(&e) {
            pg_core::Step::Tool => {}
            pg_core::Step::Stop => return None,
            pg_core::Step::Actor => return Some(e),
        }
    }
    None
}

/// Last process list: (when, pid → session), so that a burst of events doesn't list every process each time
static SESSIONS: Mutex<Option<(std::time::Instant, HashMap<u32, u32>)>> = Mutex::new(None);

/// The session a process runs in, from the system's process list (no rights on the process needed); None when it
/// isn't running
pub fn session_of(pid: u32) -> Option<u32> {
    let mut g = SESSIONS.lock().unwrap_or_else(|p| p.into_inner());
    if let Some((at, m)) = g.as_ref()
        && at.elapsed().as_secs() < 2
        && let Some(&s) = m.get(&pid)
    {
        return Some(s);
    }
    let m = process_sessions()?;
    let s = m.get(&pid).copied();
    *g = Some((std::time::Instant::now(), m));
    s
}

pub(crate) fn process_sessions() -> Option<HashMap<u32, u32>> {
    use windows_sys::Wdk::System::SystemInformation::{NtQuerySystemInformation, SystemProcessInformation};
    use windows_sys::Win32::System::WindowsProgramming::SYSTEM_PROCESS_INFORMATION;
    let mut buf: Vec<u64> = vec![0; 1 << 17];
    for _ in 0..4 {
        let mut need = 0u32;
        // SAFETY: the buffer is as many bytes as we say, aligned for the structures written into it
        let st = unsafe { NtQuerySystemInformation(SystemProcessInformation, buf.as_mut_ptr().cast(), (buf.len() * 8) as u32, &mut need) };
        if st == STATUS_INFO_LENGTH_MISMATCH {
            buf = vec![0; need as usize / 8 + (1 << 14)];
            continue;
        }
        if st != 0 {
            return None;
        }
        let mut m = HashMap::new();
        let base = buf.as_ptr() as *const u8;
        let end = buf.len() * 8;
        let mut off = 0usize;
        while off + size_of::<SYSTEM_PROCESS_INFORMATION>() <= end {
            // SAFETY: Windows wrote a chain of these entries into the buffer; the offset stays inside it
            let p = unsafe { &*(base.add(off) as *const SYSTEM_PROCESS_INFORMATION) };
            m.insert(p.UniqueProcessId as usize as u32, p.SessionId);
            if p.NextEntryOffset == 0 {
                break;
            }
            off += p.NextEntryOffset as usize;
        }
        return Some(m);
    }
    None
}

/// Full path of a running program from the system's process list, also for programs this account can't open;
/// None when it isn't running or has no path
pub fn image_of(pid: u32) -> Option<String> {
    use windows_sys::Wdk::System::SystemInformation::NtQuerySystemInformation;
    /// SystemProcessIdInformation: not in Microsoft's documentation; the layout is the one Windows has used since
    /// Vista (and the one Process Explorer-like tools read)
    #[repr(C)]
    struct IdInfo {
        pid: HANDLE,
        name: UNICODE_STRING,
    }
    let mut buf = vec![0u16; 32767];
    let mut info = IdInfo { pid: pid as usize as HANDLE, name: UNICODE_STRING { Length: 0, MaximumLength: (buf.len() * 2) as u16, Buffer: buf.as_mut_ptr() } };
    // SAFETY: the structure is the size we say and its buffer is MaximumLength bytes long
    let st = unsafe { NtQuerySystemInformation(88, (&raw mut info).cast(), size_of::<IdInfo>() as u32, std::ptr::null_mut()) };
    if st != 0 {
        return None;
    }
    let nt = String::from_utf16_lossy(&buf[..(info.name.Length as usize / 2).min(buf.len())]);
    dos_of(&nt)
}

/// \Device\HarddiskVolume4\Windows\... → C:\Windows\...; \Device\Mup\server\share\... → \\server\share\...
pub fn dos_of(nt: &str) -> Option<String> {
    use windows_sys::Win32::Storage::FileSystem::QueryDosDeviceW;
    // device names are ASCII; the rest of the path is kept as it is
    let starts = |p: &str| nt.len() > p.len() && nt.get(..p.len()).is_some_and(|h| h.eq_ignore_ascii_case(p)) && nt.as_bytes()[p.len()] == b'\\';
    if starts(r"\Device\Mup") {
        return Some(format!(r"\{}", &nt[r"\Device\Mup".len()..]));
    }
    for d in b'A'..=b'Z' {
        let name = wide(&format!("{}:", d as char));
        let mut target = vec![0u16; 1024];
        // SAFETY: the buffer is as many characters as we say
        let n = unsafe { QueryDosDeviceW(name.as_ptr(), target.as_mut_ptr(), target.len() as u32) };
        if n == 0 {
            continue;
        }
        let t = String::from_utf16_lossy(&target[..target.iter().position(|&c| c == 0).unwrap_or(0)]);
        if !t.is_empty() && starts(&t) {
            return Some(format!("{}:{}", d as char, &nt[t.len()..]));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_works_for_whoever_started_it() {
        let me = exe_of(std::process::id()).unwrap();
        let cmd = r"C:\Windows\System32\cmd.exe";
        let mut child = std::process::Command::new(cmd).args(["/c", "ping -n 3 127.0.0.1 >nul"]).spawn().unwrap();
        let pid = child.id();
        let started = starter(pid);
        let works_for = working_for(pid, cmd);
        let _ = child.wait();
        assert_eq!(started, Some(std::process::id()));
        // this test program is neither a tool nor a terminal: cmd's doing is its doing
        assert_eq!(works_for.map(|e| e.to_lowercase()), Some(me.to_lowercase()));
        assert_eq!(working_for(std::process::id(), &me), None, "not a tool");
    }
}

#[cfg(test)]
mod here {
    use super::*;

    /// On this computer, run from a tool's shell (Claude Code's bash): cargo test -p pg-win -- --ignored whose_tests
    #[test]
    #[ignore]
    fn whose_tests_these_are() {
        // this test program was started by cargo (a tool), cargo by the shell (a tool), the shell by whoever
        let cargo = starter(std::process::id()).unwrap();
        let exe = exe_of(cargo).unwrap();
        let actor = working_for(cargo, &exe);
        println!("cargo: {}\nworks for: {:?}\nproxy ports: {:?}", crate::describe(&exe), actor.as_deref().map(crate::describe), crate::proxy_ports(None));
    }
}
