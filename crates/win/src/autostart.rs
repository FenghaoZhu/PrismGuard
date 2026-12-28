//! Programs that start with Windows: the registry's Run keys, the startup folders, services.

use crate::{Key, exe_in, expand, from_wide, reg_text};
use std::collections::HashMap;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Services::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    RunUser,
    RunMachine,
    StartupUser,
    StartupAll,
    Service,
    Task,
}

impl Source {
    /// In the language now in use (pg_core::i18n)
    pub fn label(self) -> String {
        match self {
            Source::RunUser => pg_core::tr("登录时启动（只对你）", "At sign-in (you)"),
            Source::RunMachine => pg_core::tr("登录时启动（所有用户）", "At sign-in (all users)"),
            Source::StartupUser => pg_core::tr("登录时启动（只对你）", "At sign-in (you)"),
            Source::StartupAll => pg_core::tr("登录时启动（所有用户）", "At sign-in (all users)"),
            Source::Service => pg_core::tr("系统服务", "System service"),
            Source::Task => pg_core::tr("计划任务", "Scheduled task"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Autostart {
    pub source: Source,
    /// The value name, file name or service name
    pub name: String,
    pub command: String,
    pub exe: String,
    /// False when it was switched off in Task Manager's Startup apps (the entry stays, Windows skips it),
    /// or for a task, when the task is disabled
    pub enabled: bool,
    /// For a scheduled task: when it runs (in Chinese and English, separated by a tab)
    pub when: String,
    /// Where its on/off switch is: for the Run keys and Startup folders the StartupApproved key ("Run", "Run32",
    /// "StartupFolder"), for a service its service name, for a task nothing (its name is its path)
    pub key: String,
}

impl Autostart {
    /// What identifies an entry between two scans
    pub fn id(&self) -> String {
        format!("{:?}\t{}\t{}", self.source, self.name, self.command)
    }
}

pub const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

pub const RUN32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";

pub const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

/// Task Manager keeps its on/off switch in StartupApproved: an odd first byte means switched off
fn approved(root: HKEY, sub: &str) -> HashMap<String, bool> {
    Key::open(root, &format!(r"{APPROVED}\{sub}")).map(|k| k.values().into_iter().filter(|(_, _, d)| !d.is_empty()).map(|(n, _, d)| (n.to_lowercase(), d[0] & 1 == 0)).collect()).unwrap_or_default()
}

pub fn startup_folders() -> [(Source, std::path::PathBuf); 2] {
    let p = |v: &str| std::path::PathBuf::from(std::env::var_os(v).unwrap_or_default());
    [
        (Source::StartupUser, p("APPDATA").join(r"Microsoft\Windows\Start Menu\Programs\Startup")),
        (Source::StartupAll, p("ProgramData").join(r"Microsoft\Windows\Start Menu\Programs\StartUp")),
    ]
}

/// Run keys and startup folders; with `services`, also services from outside Windows that start by themselves.
/// Scheduled tasks are not listed yet.
pub fn autostart(services: bool) -> Vec<Autostart> {
    let mut v = vec![];
    for (root, path, src, approved_sub) in [
        (HKEY_CURRENT_USER, RUN, Source::RunUser, "Run"),
        (HKEY_LOCAL_MACHINE, RUN, Source::RunMachine, "Run"),
        (HKEY_LOCAL_MACHINE, RUN32, Source::RunMachine, "Run32"),
    ] {
        let on = approved(root, approved_sub);
        if let Some(k) = Key::open(root, path) {
            for (name, ty, data) in k.values() {
                if let Some(cmd) = reg_text(ty, &data) {
                    let enabled = on.get(&name.to_lowercase()).copied().unwrap_or(true);
                    v.push(Autostart { source: src, exe: exe_in(&cmd), name, command: cmd, enabled, when: String::new(), key: approved_sub.into() });
                }
            }
        }
    }
    for (src, dir) in startup_folders() {
        let root = if src == Source::StartupUser { HKEY_CURRENT_USER } else { HKEY_LOCAL_MACHINE };
        let on = approved(root, "StartupFolder");
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for f in rd.flatten() {
                let name = f.file_name().to_string_lossy().into_owned();
                if name.eq_ignore_ascii_case("desktop.ini") {
                    continue;
                }
                let path = f.path().to_string_lossy().into_owned();
                let enabled = on.get(&name.to_lowercase()).copied().unwrap_or(true);
                v.push(Autostart { source: src, name, command: path.clone(), exe: path, enabled, when: String::new(), key: "StartupFolder".into() });
            }
        }
    }
    // services and tasks are slower to read and have no change notification: only when asked
    if services {
        v.extend(auto_services());
        v.extend(crate::tasks::scheduled());
    }
    v
}

/// Services that start with Windows and whose program is not in the Windows folder
fn auto_services() -> Vec<Autostart> {
    let mut out = vec![];
    // SAFETY: documented calls; buffers sized as Windows reports; handles closed
    unsafe {
        let scm = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_ENUMERATE_SERVICE);
        if scm.is_null() {
            return out;
        }
        let (mut need, mut count, mut resume) = (0u32, 0u32, 0u32);
        EnumServicesStatusExW(scm, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_STATE_ALL, std::ptr::null_mut(), 0, &mut need, &mut count, &mut resume, std::ptr::null());
        let mut buf = vec![0u8; need as usize + 4096];
        resume = 0;
        if EnumServicesStatusExW(scm, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_STATE_ALL, buf.as_mut_ptr(), buf.len() as u32, &mut need, &mut count, &mut resume, std::ptr::null()) != 0 {
            let list = std::slice::from_raw_parts(buf.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW, count as usize);
            for s in list {
                let h = OpenServiceW(scm, s.lpServiceName, SERVICE_QUERY_CONFIG);
                if h.is_null() {
                    continue;
                }
                let mut need = 0u32;
                QueryServiceConfigW(h, std::ptr::null_mut(), 0, &mut need);
                let mut cfg = vec![0u8; need as usize + 64];
                if QueryServiceConfigW(h, cfg.as_mut_ptr() as _, cfg.len() as u32, &mut need) != 0 {
                    let c = &*(cfg.as_ptr() as *const QUERY_SERVICE_CONFIGW);
                    let cmd = from_wide(c.lpBinaryPathName);
                    let exe = exe_in(&cmd);
                    if c.dwStartType == SERVICE_AUTO_START && !exe.to_lowercase().starts_with(&expand("%SystemRoot%\\").to_lowercase()) {
                        out.push(Autostart { source: Source::Service, name: from_wide(s.lpDisplayName), command: cmd, exe, enabled: true, when: String::new(), key: from_wide(s.lpServiceName) });
                    }
                }
                CloseServiceHandle(h);
            }
        }
        CloseServiceHandle(scm);
    }
    out
}

// ---- camera, microphone, location ----
