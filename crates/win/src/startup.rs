//! Switching programs that start by themselves on and off. For the Run keys and the Startup folders this is what Task
//! Manager's "Startup apps" does: a value of the entry's name under Explorer\StartupApproved (in HKCU for your own
//! entries, in HKLM for everyone's), whose first byte is 02 for on and 03 for off, followed by when it was switched
//! off; Windows skips an entry that is off and leaves the entry itself alone, so turning it back on restores it as it
//! was. Scheduled tasks are enabled or disabled in the Task Scheduler; services are set to start automatically or
//! only when asked for ("manual"), which is reversible the same way.
use crate::{APPROVED, Autostart, Source, from_wide, wide};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Services::*;

/// Task Manager's value: on = 02 and zeros, off = 03 and the time it was switched off (a FILETIME)
pub fn approved_value(on: bool, filetime: u64) -> [u8; 12] {
    let mut v = [0u8; 12];
    v[0] = if on { 2 } else { 3 };
    if !on {
        v[4..].copy_from_slice(&filetime.to_le_bytes());
    }
    v
}

fn filetime_now() -> u64 {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    s.as_secs() * 10_000_000 + s.subsec_nanos() as u64 / 100 + 116_444_736_000_000_000
}

/// Writes the on/off value of `name` in `base\sub` (tests use a scratch key for `base`)
pub fn set_approved_in(root: HKEY, base: &str, sub: &str, name: &str, on: bool) -> Result<(), String> {
    let mut h = std::ptr::null_mut();
    // SAFETY: documented calls; the key is closed again
    unsafe {
        let r = RegCreateKeyExW(root, wide(&format!(r"{base}\{sub}")).as_ptr(), 0, std::ptr::null(), 0, KEY_SET_VALUE, std::ptr::null(), &mut h, std::ptr::null_mut());
        if r != 0 {
            return Err(if r == 5 { "denied".into() } else { format!("RegCreateKeyEx {r}") });
        }
        let v = approved_value(on, filetime_now());
        let r = RegSetValueExW(h, wide(name).as_ptr(), 0, REG_BINARY, v.as_ptr(), v.len() as u32);
        RegCloseKey(h);
        if r == 0 { Ok(()) } else { Err(if r == 5 { "denied".into() } else { format!("RegSetValueEx {r}") }) }
    }
}

/// Where an entry's switch is: HKCU or HKLM, and the StartupApproved key; None for services and tasks
pub fn approved_place(a: &Autostart) -> Option<(HKEY, &str)> {
    match a.source {
        Source::RunUser | Source::StartupUser => Some((HKEY_CURRENT_USER, a.key.as_str())),
        Source::RunMachine | Source::StartupAll => Some((HKEY_LOCAL_MACHINE, a.key.as_str())),
        Source::Service | Source::Task => None,
    }
}

/// Whether switching it needs an administrator for certain. A task may or may not: try it first.
pub fn needs_admin(a: &Autostart) -> bool {
    matches!(a.source, Source::RunMachine | Source::StartupAll | Source::Service)
}

/// Switches a Run-key or Startup-folder entry
pub fn set_approved(a: &Autostart, on: bool) -> Result<(), String> {
    let (root, sub) = approved_place(a).ok_or("not a Run key or Startup folder entry")?;
    set_approved_in(root, APPROVED, sub, &a.name, on)
}

/// Switches a scheduled task (see tasks::set_enabled)
pub fn set_task(path: &str, on: bool) -> Result<(), String> {
    crate::tasks::set_enabled(path, on)
}

/// A service's start type: SERVICE_AUTO_START (2), SERVICE_DEMAND_START (3), …; None when it can't be read
pub fn service_start_type(name: &str) -> Option<u32> {
    // SAFETY: documented calls; buffer sized as Windows reports; handles closed
    unsafe {
        let scm = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return None;
        }
        let h = OpenServiceW(scm, wide(name).as_ptr(), SERVICE_QUERY_CONFIG);
        let mut out = None;
        if !h.is_null() {
            let mut need = 0u32;
            QueryServiceConfigW(h, std::ptr::null_mut(), 0, &mut need);
            let mut cfg = vec![0u8; need as usize + 64];
            if QueryServiceConfigW(h, cfg.as_mut_ptr() as _, cfg.len() as u32, &mut need) != 0 {
                out = Some((*(cfg.as_ptr() as *const QUERY_SERVICE_CONFIGW)).dwStartType);
            }
            CloseServiceHandle(h);
        }
        CloseServiceHandle(scm);
        out
    }
}

/// The entry of a service that was switched to manual (it no longer appears among the services that start by
/// themselves, so the window asks for it by name to offer switching it back)
pub fn service_entry(name: &str) -> Option<Autostart> {
    // SAFETY: documented calls; buffer sized as Windows reports; handles closed
    unsafe {
        let scm = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return None;
        }
        let h = OpenServiceW(scm, wide(name).as_ptr(), SERVICE_QUERY_CONFIG);
        let mut out = None;
        if !h.is_null() {
            let mut need = 0u32;
            QueryServiceConfigW(h, std::ptr::null_mut(), 0, &mut need);
            let mut cfg = vec![0u8; need as usize + 64];
            if QueryServiceConfigW(h, cfg.as_mut_ptr() as _, cfg.len() as u32, &mut need) != 0 {
                let c = &*(cfg.as_ptr() as *const QUERY_SERVICE_CONFIGW);
                let cmd = from_wide(c.lpBinaryPathName);
                out = Some(Autostart { source: Source::Service, name: from_wide(c.lpDisplayName), exe: crate::exe_in(&cmd), command: cmd, enabled: c.dwStartType == SERVICE_AUTO_START, when: String::new(), key: name.to_string() });
            }
            CloseServiceHandle(h);
        }
        CloseServiceHandle(scm);
        out
    }
}

/// Sets a service to start automatically or only when asked for (administrators only)
pub fn set_service_auto(name: &str, auto: bool) -> Result<(), String> {
    // SAFETY: documented calls; handles closed
    unsafe {
        let scm = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return Err("the service manager can't be opened".into());
        }
        let h = OpenServiceW(scm, wide(name).as_ptr(), SERVICE_CHANGE_CONFIG);
        let r = if h.is_null() {
            Err(if windows_sys::Win32::Foundation::GetLastError() == 5 { "denied".to_string() } else { format!("no service {name}") })
        } else {
            let t = if auto { SERVICE_AUTO_START } else { SERVICE_DEMAND_START };
            let ok = ChangeServiceConfigW(h, SERVICE_NO_CHANGE, t, SERVICE_NO_CHANGE, std::ptr::null(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null()) != 0;
            let e = windows_sys::Win32::Foundation::GetLastError();
            CloseServiceHandle(h);
            if ok { Ok(()) } else { Err(format!("ChangeServiceConfig {e}")) }
        };
        CloseServiceHandle(scm);
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Key;

    #[test]
    fn values_as_task_manager_writes_them() {
        assert_eq!(approved_value(true, 123), [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let off = approved_value(false, 0x0102_0304_0506_0708);
        assert_eq!(off[0], 3);
        assert_eq!(&off[4..], &0x0102_0304_0506_0708u64.to_le_bytes());
        // what the scan reads back: an odd first byte is off
        assert_eq!(off[0] & 1, 1);
    }

    /// Only in a scratch key of the current user: never the real StartupApproved
    #[test]
    fn switch_in_a_scratch_key() {
        let base = format!(r"Software\PrismGuard-test-startup-{}", std::process::id());
        set_approved_in(HKEY_CURRENT_USER, &base, "Run", "Example Updater", false).unwrap();
        let k = Key::open(HKEY_CURRENT_USER, &format!(r"{base}\Run")).unwrap();
        let v = k.values();
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].0, "Example Updater");
        assert_eq!(v[0].1, REG_BINARY);
        assert_eq!(v[0].2[0], 3);
        assert!(u64::from_le_bytes(v[0].2[4..12].try_into().unwrap()) > 116_444_736_000_000_000);
        drop(k);
        set_approved_in(HKEY_CURRENT_USER, &base, "Run", "Example Updater", true).unwrap();
        let k = Key::open(HKEY_CURRENT_USER, &format!(r"{base}\Run")).unwrap();
        assert_eq!(k.values()[0].2, vec![2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        drop(k);
        // SAFETY: deletes only the scratch key made above
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(&base).as_ptr()) };
        assert!(Key::open(HKEY_CURRENT_USER, &base).is_none());
    }

    #[test]
    fn where_switches_are() {
        let a = |source, key: &str| Autostart { source, name: "x".into(), command: String::new(), exe: String::new(), enabled: true, when: String::new(), key: key.into() };
        assert_eq!(approved_place(&a(Source::RunUser, "Run")), Some((HKEY_CURRENT_USER, "Run")));
        assert_eq!(approved_place(&a(Source::RunMachine, "Run32")), Some((HKEY_LOCAL_MACHINE, "Run32")));
        assert_eq!(approved_place(&a(Source::StartupAll, "StartupFolder")), Some((HKEY_LOCAL_MACHINE, "StartupFolder")));
        assert_eq!(approved_place(&a(Source::Task, "")), None);
        assert!(!needs_admin(&a(Source::RunUser, "Run")) && needs_admin(&a(Source::Service, "svc")));
    }
}
