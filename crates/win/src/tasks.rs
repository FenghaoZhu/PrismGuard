//! Scheduled tasks that run a program, read through the Task Scheduler's COM interface as the signed-in user.
//! Windows' own tasks (the \Microsoft folder) are left out. A plain user sees the tasks that are readable to
//! them: their own and most installers' tasks; tasks locked to administrators are not listed.

use crate::{Autostart, Source, expand, exe_in};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::Win32::System::TaskScheduler::*;
use windows::Win32::System::Variant::VARIANT;
use windows::core::{BSTR, Interface};

/// When the task runs, in a few words
fn when_in(def: &ITaskDefinition, zh: bool) -> String {
    let mut logon = false;
    let mut boot = false;
    let mut other = false;
    // SAFETY: COM calls on interfaces the service handed out
    unsafe {
        if let Ok(ts) = def.Triggers() {
            let mut n = 0;
            let _ = ts.Count(&mut n);
            for i in 1..=n {
                if let Ok(t) = ts.get_Item(i) {
                    let mut ty = TASK_TRIGGER_TYPE2(0);
                    let _ = t.Type(&mut ty);
                    match ty {
                        TASK_TRIGGER_LOGON => logon = true,
                        TASK_TRIGGER_BOOT => boot = true,
                        _ => other = true,
                    }
                }
            }
        }
    }
    let mut w = vec![];
    if logon {
        w.push(if zh { "登录时" } else { "at sign-in" });
    }
    if boot {
        w.push(if zh { "开机时" } else { "at start-up" });
    }
    if other || w.is_empty() {
        w.push(if zh { "定时或其他条件" } else { "on a schedule or other condition" });
    }
    w.join(if zh { "、" } else { ", " })
}

fn walk(folder: &ITaskFolder, out: &mut Vec<Autostart>) {
    // SAFETY: COM calls on interfaces the service handed out; BSTRs are owned by the wrappers
    unsafe {
        let path = folder.Path().map(|p| p.to_string()).unwrap_or_default();
        if path.eq_ignore_ascii_case("\\Microsoft") {
            return;
        }
        if let Ok(tasks) = folder.GetTasks(TASK_ENUM_HIDDEN.0) {
            for i in 1..=tasks.Count().unwrap_or(0) {
                let Ok(t) = tasks.get_Item(&VARIANT::from(i)) else { continue };
                let Ok(def) = t.Definition() else { continue };
                let name = t.Path().map(|p| p.to_string()).unwrap_or_default();
                let enabled = t.Enabled().map(|b| b.as_bool()).unwrap_or(true);
                let Ok(actions) = def.Actions() else { continue };
                let mut n = 0;
                let _ = actions.Count(&mut n);
                for j in 1..=n {
                    let Ok(a) = actions.get_Item(j) else { continue };
                    let mut ty = TASK_ACTION_TYPE(-1);
                    let _ = a.Type(&mut ty);
                    if ty != TASK_ACTION_EXEC {
                        continue;
                    }
                    let Ok(x) = a.cast::<IExecAction>() else { continue };
                    let (mut p, mut args) = (BSTR::new(), BSTR::new());
                    let _ = x.Path(&mut p);
                    let _ = x.Arguments(&mut args);
                    let p = p.to_string();
                    if p.is_empty() {
                        continue;
                    }
                    let command = if args.is_empty() { p.clone() } else { format!("{p} {args}") };
                    let exe = exe_in(&expand(&format!("\"{}\"", p.trim_matches('"'))));
                    let when = format!("{}\t{}", when_in(&def, true), when_in(&def, false));
                    out.push(Autostart { source: Source::Task, name: name.clone(), command, exe, enabled, when, key: String::new() });
                }
            }
        }
        if let Ok(subs) = folder.GetFolders(0) {
            for i in 1..=subs.Count().unwrap_or(0) {
                if let Ok(f) = subs.get_Item(&VARIANT::from(i)) {
                    walk(&f, out);
                }
            }
        }
    }
}

/// The scheduled tasks outside Windows' own folder that start a program; empty when the service can't be reached
pub fn scheduled() -> Vec<Autostart> {
    let mut out = vec![];
    // SAFETY: COM is set up for this thread for the duration of the call and taken down only if this call set it up
    unsafe {
        let init = CoInitializeEx(None, COINIT_MULTITHREADED);
        let ours = init.is_ok();
        if let Ok(svc) = CoCreateInstance::<_, ITaskService>(&TaskScheduler, None, CLSCTX_INPROC_SERVER) {
            let e = VARIANT::default();
            if svc.Connect(&e, &e, &e, &e).is_ok()
                && let Ok(root) = svc.GetFolder(&BSTR::from("\\"))
            {
                walk(&root, &mut out);
            }
        }
        if ours {
            CoUninitialize();
        }
    }
    out
}

/// Turns a scheduled task on or off (its path as listed, such as "\Vendor\Updater"). Err("denied") when this account
/// may not change it: a task an installer set up for all users needs an administrator.
pub fn set_enabled(path: &str, on: bool) -> Result<(), String> {
    // SAFETY: COM is set up for this thread for the duration of the call and taken down only if this call set it up
    unsafe {
        let init = CoInitializeEx(None, COINIT_MULTITHREADED);
        let ours = init.is_ok();
        let r = (|| -> windows::core::Result<()> {
            let svc = CoCreateInstance::<_, ITaskService>(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
            let e = VARIANT::default();
            svc.Connect(&e, &e, &e, &e)?;
            let (folder, name) = path.rsplit_once('\\').unwrap_or(("", path));
            let f = svc.GetFolder(&BSTR::from(if folder.is_empty() { "\\" } else { folder }))?;
            f.GetTask(&BSTR::from(name))?.SetEnabled(on.into())
        })();
        if ours {
            CoUninitialize();
        }
        r.map_err(|e| if e.code().0 as u32 == 0x8007_0005 { "denied".to_string() } else { e.message() })
    }
}
