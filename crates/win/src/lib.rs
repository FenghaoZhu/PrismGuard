//! Windows lookups the agent and the window share. Everything here works as a normal user.
#![cfg(windows)]

mod autostart;
mod devices;
mod folders;
mod process;
mod program;
mod reg;
mod tasks;
pub mod acl;
pub mod http;
pub mod ifeo;
pub mod live;
pub mod pick;
pub mod pipe;
pub mod safe;
pub mod single;
pub mod startup;
pub mod svc;
pub use autostart::*;
pub use devices::*;
pub use folders::*;
pub use process::*;
pub use program::*;
pub use reg::*;
pub use tasks::scheduled;


/// Set by the agent when you quit PrismGuard from the tray menu: the window closes too (a manual-reset event of this
/// sign-in session)
pub const QUIT_EVENT: &str = "Local\\PrismGuardQuit";

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub(crate) fn from_wide(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: callers pass NUL-terminated strings from Windows
    unsafe {
        let n = (0..).take_while(|&i| *p.add(i) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    }
}

/// Your Documents folder, where Windows keeps it (moved or not): read from the registry, without asking the shell
/// The language Windows shows its own menus in, as far as PrismGuard has it
pub fn ui_lang() -> pg_core::Lang {
    use windows_sys::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
    let mut buf = [0u16; 85];
    // SAFETY: a buffer of LOCALE_NAME_MAX_LENGTH characters
    let n = unsafe { LCIDToLocaleName(GetUserDefaultUILanguage() as u32, buf.as_mut_ptr(), buf.len() as i32, 0) };
    if n <= 1 {
        return pg_core::Lang::En;
    }
    pg_core::Lang::of_locale(&String::from_utf16_lossy(&buf[..n as usize - 1]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which_programs_can_wear_the_mask() {
        assert_eq!(maskable(r"C:\Windows\System32\whoami.exe"), Some(true));
        assert_eq!(maskable(r"C:\Windows\SysWOW64\whoami.exe"), Some(false), "32-bit");
        assert_eq!(maskable(r"C:\Windows\Microsoft.NET\Framework64\v4.0.30319\RegAsm.exe"), Some(false), ".NET");
        assert_eq!(maskable(r"C:\Windows\none.exe"), None);
    }
    use crate::folders::starting;
    use crate::process::process_sessions;
    use crate::program::newer;

    #[test]
    fn documents_folder() {
        // read from the registry: a full path to a folder that is here
        let d = documents();
        assert!(d.is_absolute() && d.is_dir());
        assert!(chat_data(r"C:\Program Files\Demo\demo.exe").is_empty());
    }

    #[test]
    fn what_a_program_needs_in_its_container() {
        // made-up folders: an Electron program is recognised by its files, a known one by its name alone
        let dir = std::env::temp_dir().join(format!("pg-electron-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("resources")).unwrap();
        let exe = dir.join("demo.exe").to_string_lossy().into_owned();
        assert!(!chromium(&exe));
        std::fs::write(dir.join(r"resources\app.asar"), b"made-up").unwrap();
        assert!(chromium(&exe));
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(chromium(r"C:\Demo\QQNT\QQ.exe"));
        assert_eq!(own_settings(r"C:\Demo\QQNT\QQ.exe"), vec![roaming().join("QQ").to_string_lossy().into_owned()]);
        assert!(own_settings(r"C:\Demo\demo.exe").is_empty());
        // its settings folder first; AppData\Local\CEF too where this computer has one
        assert_eq!(own_settings(r"D:\Demo\NetEase\CloudMusic\cloudmusic.exe").first(), Some(&local().join(r"NetEase\CloudMusic").to_string_lossy().into_owned()));
        // DingTalk's Roaming folder, here or not, and only the Local folders named like its own
        assert_eq!(own_settings(r"C:\Program Files (x86)\DingDing\DingtalkLauncher.exe").first(), Some(&roaming().join("DingTalk").to_string_lossy().into_owned()));
        assert_eq!(own_closed(r"D:\Demo\Weixin\Weixin.exe"), vec![roaming().join(r"Tencent\xwechat\update").to_string_lossy().into_owned()]);
        // made-up folders: a program at 1.2.9 with 1.2.10 downloaded, then with nothing newer
        let t = std::env::temp_dir().join(format!("pg-newer-{}", std::process::id()));
        for d in [r"app\1.2.9", r"app\plugins", r"dl\1.2.10", r"dl\1.2.8"] {
            std::fs::create_dir_all(t.join(d)).unwrap();
        }
        assert_eq!(newer(&t.join("app"), &t.join("dl")), Some(("1.2.9".into(), "1.2.10".into())));
        std::fs::remove_dir_all(t.join(r"dl\1.2.10")).unwrap();
        assert_eq!(newer(&t.join("app"), &t.join("dl")), None);
        assert_eq!(newer(&t.join("app"), &t.join("none")), None);
        // folders named like "Demo_*" in made-up folders: only those, and only folders
        for d in [r"base\Demo_133", r"base\demo_134", r"base\Demo", r"base\Other_1"] {
            std::fs::create_dir_all(t.join(d)).unwrap();
        }
        std::fs::write(t.join(r"base\Demo_file"), b"x").unwrap();
        let names: Vec<String> = starting(&t.join("base"), "Demo_").iter().map(|p| p.rsplit('\\').next().unwrap().to_string()).collect();
        assert_eq!(names, vec!["Demo_133".to_string(), "demo_134".to_string()]);
        assert!(starting(&t.join("base"), "").is_empty() && starting(&t.join("base"), "*").is_empty());
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn whose_process_it_is() {
        // this test itself: this person's program, the same path both ways
        let me = std::env::current_exe().unwrap().to_string_lossy().to_lowercase();
        assert_eq!(whose(std::process::id()), Whose::Program(exe_of(std::process::id()).unwrap()));
        assert_eq!(image_of(std::process::id()).map(|p| p.to_lowercase()), Some(me));
        // services.exe runs in session 0 and can't be opened by a normal user: named from the process list
        let snap = process_sessions().unwrap();
        assert!(snap.len() > 10);
        let services = snap.keys().copied().find(|&p| image_of(p).is_some_and(|i| i.to_lowercase().ends_with(r"\windows\system32\services.exe")));
        let services = services.expect("services.exe in the process list");
        assert_eq!(session_of(services), Some(0));
        assert!(matches!(whose(services), Whose::Program(p) if p.to_lowercase().ends_with(r"\system32\services.exe")));
        // a process id that isn't running (ids are multiples of 4)
        assert_eq!(whose(0xFFFF_FFFC), Whose::Unknown);
        assert_eq!(dos_of(r"\Device\Mup\server\share\a.txt").as_deref(), Some(r"\\server\share\a.txt"));
        assert_eq!(dos_of(r"\Device\NoSuchDevice\a.txt"), None);
    }

    #[test]
    fn exe_from_command_lines() {
        assert_eq!(exe_in(r#""C:\Program Files\Demo\demo.exe" --tray"#), r"C:\Program Files\Demo\demo.exe");
        assert_eq!(exe_in(r"C:\Demo\demo.EXE /min"), r"C:\Demo\demo.EXE");
        assert!(exe_in(r"%SystemRoot%\system32\demo.exe").to_lowercase().ends_with(r"\system32\demo.exe"));
        assert!(!exe_in(r"%SystemRoot%\system32\demo.exe").contains('%'));
    }

    #[test]
    fn names_of_this_test_and_windows_programs() {
        let me = std::env::current_exe().unwrap().to_string_lossy().into_owned();
        assert_eq!(exe_of(std::process::id()).map(|e| e.to_lowercase()), Some(me.to_lowercase()));
        let notepad = expand(r"%SystemRoot%\System32\notepad.exe");
        assert!(!describe(&notepad).is_empty());
        assert_eq!(describe(r"C:\nowhere\made-up.exe"), "made-up");
    }

    #[test]
    fn scheduled_tasks_are_read() {
        // prints only counts: the task names are the user's own
        let t = scheduled();
        let progs = t.iter().filter(|a| !a.exe.is_empty()).count();
        let timed = t.iter().filter(|a| !a.when.is_empty()).count();
        let off = t.iter().filter(|a| !a.enabled).count();
        println!("scheduled tasks outside \\Microsoft that start a program: {}, with a program path {progs}, with a time {timed}, disabled {off}", t.len());
        assert_eq!(timed, t.len());
        assert!(t.iter().all(|a| !a.name.to_lowercase().starts_with("\\microsoft\\")));
    }

    #[test]
    fn lists_without_failing() {
        // Only counts, so that nothing of this computer ends up in the test output
        let a = autostart(true);
        let d = devices();
        println!("start-with-Windows entries: {}, device records: {}", a.len(), d.len());
        assert_eq!(unix_of_filetime(116_444_736_000_000_000), 0);
    }
}
