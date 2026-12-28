//! A protected program that wasn't allowed the microphone starts using it. Its container has no microphone
//! permission, so Windows gives it silence; you are asked here whether it may. A container's permissions are fixed
//! when it is made, so allowing takes effect from the program's next protected start, and you are offered to restart
//! it at once. The camera isn't asked about: in a container it doesn't open even when allowed (tried).
use crate::Rec;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// program path -> when it was asked about; "no" holds this long before it is asked again
static ASKED: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);
const AGAIN: u64 = 30 * 60;

/// For a process seen starting to use the microphone: whether it is a protected program without the microphone
/// (then it gets silence, and you are asked, on another thread)
pub fn microphone(rec: &Arc<Rec>, pid: u32, exe: &str, at: u64) -> bool {
    if exe.is_empty() || !pg_win::single::in_container(pid) {
        return false;
    }
    // only programs PrismGuard protects (other programs in containers, such as Store apps, have their own permissions)
    let s = rec.store.settings();
    if s.app(exe).is_none_or(|r| r.devices) {
        return false;
    }
    let key = exe.to_lowercase();
    {
        let mut asked = ASKED.lock().unwrap_or_else(|p| p.into_inner());
        let asked = asked.get_or_insert_with(HashMap::new);
        if asked.get(&key).is_some_and(|&t| at.saturating_sub(t) < AGAIN) {
            return true;
        }
        asked.insert(key, at);
    }
    let (rec, exe) = (rec.clone(), exe.to_string());
    std::thread::spawn(move || ask(&rec, &exe));
    true
}

fn yes(text: &str) -> bool {
    // SAFETY: two NUL-terminated strings
    unsafe { MessageBoxW(std::ptr::null_mut(), pg_win::wide(text).as_ptr(), pg_win::wide("PrismGuard").as_ptr(), MB_YESNO | MB_ICONQUESTION | MB_SETFOREGROUND | MB_TOPMOST) == IDYES }
}

fn ask(rec: &Rec, exe: &str) {
    let s = rec.store.settings();
    pg_core::i18n::set(s.lang);
    let name = s.app(exe).map(|r| r.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| pg_win::describe(exe));
    let q = pg_core::tr(
        &format!("{name}（受保护运行）想用麦克风，但没有权限，现在只收到静音：通话中对方听不到你。\n\n允许它用麦克风吗？"),
        &format!("{name} (running protected) wants the microphone but isn't allowed it, so it gets only silence: in a call, nobody hears you.\n\nAllow it to use the microphone?"),
    );
    if !yes(&q) {
        return;
    }
    // the same as the switch on its page in PrismGuard
    let mut s = rec.store.settings();
    s.app_mut(exe, &name).devices = true;
    let _ = rec.store.save_settings(&s);
    let q = pg_core::tr(
        &format!("已允许。{name} 重新启动后才能用麦克风。\n\n现在重新启动它吗？未保存的内容会丢失。选“否”则在它下次受保护启动时生效。"),
        &format!("Allowed. {name} gets the microphone once it starts again.\n\nRestart it now? Unsaved work is lost. If you choose No, the change applies at its next protected start."),
    );
    if yes(&q) {
        restart(exe);
    }
}

fn restart(exe: &str) {
    use std::os::windows::process::CommandExt;
    let key = exe.to_lowercase();
    let list = [exe.to_string()];
    if let Some(r) = pg_win::single::running(&list).get(&key) {
        pg_win::single::end(&r.pids);
    }
    // until its processes are gone, at most 10 seconds (a second copy would be refused as already running)
    for _ in 0..33 {
        if !pg_win::single::running(&list).contains_key(&key) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    let Some(run) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("PrismGuardRun.exe"))) else { return };
    let _ = std::process::Command::new(run).arg(exe).creation_flags(0x0000_0008 | 0x0000_0200).spawn();
}
