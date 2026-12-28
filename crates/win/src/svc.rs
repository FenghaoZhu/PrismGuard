//! A Windows service's state, asked of the service manager. Reading works as a normal user; starting, stopping and
//! changing need an administrator.
use crate::wide;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Services::*;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Svc {
    #[default]
    Absent,
    Stopped,
    /// Starting or stopping
    Pending,
    Running,
    /// Installed, but Windows didn't let this account read its state
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub state: Svc,
    /// The program the service runs (from its command line)
    pub exe: String,
    /// Starts with Windows
    pub auto: bool,
}

struct H(SC_HANDLE);

impl Drop for H {
    fn drop(&mut self) {
        // SAFETY: a handle we opened
        unsafe { CloseServiceHandle(self.0) };
    }
}

fn open(name: &str, access: u32) -> Result<(H, H), u32> {
    // SAFETY: documented calls; both handles are closed when dropped
    unsafe {
        let scm = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return Err(GetLastError());
        }
        let scm = H(scm);
        let s = OpenServiceW(scm.0, wide(name).as_ptr(), access);
        if s.is_null() {
            return Err(GetLastError());
        }
        Ok((scm, H(s)))
    }
}

fn state_of(s: &H) -> Svc {
    // SAFETY: a plain struct filled by Windows
    unsafe {
        let mut st: SERVICE_STATUS = std::mem::zeroed();
        if QueryServiceStatus(s.0, &mut st) == 0 {
            return Svc::Unknown;
        }
        match st.dwCurrentState {
            SERVICE_RUNNING => Svc::Running,
            SERVICE_STOPPED => Svc::Stopped,
            _ => Svc::Pending,
        }
    }
}

/// What the service manager says about a service. Only "it doesn't exist" counts as not installed: any other refusal
/// means it is there, so PrismGuard never offers to install what is already installed.
pub fn info(name: &str) -> Info {
    let state = match open(name, SERVICE_QUERY_STATUS) {
        Ok((_scm, s)) => state_of(&s),
        Err(ERROR_SERVICE_DOES_NOT_EXIST) => return Info::default(),
        Err(_) => Svc::Unknown,
    };
    // its command line and start type, if this account may read them
    let Ok((_scm, s)) = open(name, SERVICE_QUERY_CONFIG) else { return Info { state, ..Info::default() } };
    // SAFETY: the buffer is as large as Windows said
    let (exe, auto) = unsafe {
        let mut need = 0u32;
        QueryServiceConfigW(s.0, std::ptr::null_mut(), 0, &mut need);
        let mut buf = vec![0u64; (need as usize).div_ceil(8) + 1];
        let c = buf.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW;
        if need > 0 && QueryServiceConfigW(s.0, c, (buf.len() * 8) as u32, &mut need) != 0 {
            let line = crate::from_wide((*c).lpBinaryPathName);
            (crate::exe_in(&line), (*c).dwStartType == SERVICE_AUTO_START)
        } else {
            (String::new(), false)
        }
    };
    Info { state, exe, auto }
}

/// Stops a service and waits until it has stopped (administrator); Ok also when it isn't installed or not running
pub fn stop(name: &str, wait: Duration) -> Result<(), String> {
    let (_scm, s) = match open(name, SERVICE_STOP | SERVICE_QUERY_STATUS) {
        Ok(x) => x,
        Err(ERROR_SERVICE_DOES_NOT_EXIST) => return Ok(()),
        Err(e) => return Err(format!("open {name}: error {e}")),
    };
    // SAFETY: documented calls
    unsafe {
        let mut st: SERVICE_STATUS = std::mem::zeroed();
        ControlService(s.0, SERVICE_CONTROL_STOP, &mut st);
    }
    let t = Instant::now();
    while state_of(&s) != Svc::Stopped {
        if t.elapsed() > wait {
            return Err(format!("{name} did not stop within {} s", wait.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}

/// Starts a service and waits until it runs (administrator)
pub fn start(name: &str, wait: Duration) -> Result<(), String> {
    let (_scm, s) = open(name, SERVICE_START | SERVICE_QUERY_STATUS).map_err(|e| format!("open {name}: error {e}"))?;
    // SAFETY: documented call
    if unsafe { StartServiceW(s.0, 0, std::ptr::null()) } == 0 {
        let e = unsafe { GetLastError() };
        if e != ERROR_SERVICE_ALREADY_RUNNING {
            return Err(format!("start {name}: error {e}"));
        }
    }
    let t = Instant::now();
    loop {
        match state_of(&s) {
            Svc::Running => return Ok(()),
            Svc::Stopped => return Err(format!("{name} stopped right after starting")),
            _ if t.elapsed() > wait => return Err(format!("{name} did not start within {} s", wait.as_secs())),
            _ => std::thread::sleep(Duration::from_millis(200)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Svc, info};

    #[test]
    fn installed_or_not() {
        // a name no service has: not installed
        assert_eq!(info("PrismGuard-test-no-such-service").state, Svc::Absent);
        // Windows' event log always runs, and a normal account may read it
        let e = info("EventLog");
        assert_eq!(e.state, Svc::Running);
        assert!(e.exe.to_lowercase().ends_with("svchost.exe"), "{}", e.exe);
        assert!(e.auto);
    }
}
