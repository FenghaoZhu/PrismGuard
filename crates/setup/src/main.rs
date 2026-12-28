//! PrismGuardSetup: installs PrismGuard for you alone, without an administrator, into %LOCALAPPDATA%\Programs\PrismGuard,
//! with a Start menu entry (the one PrismGuard's settings switch on and off), a desktop shortcut while the box stays
//! ticked, and an entry in Windows' installed apps. Copied there as PrismGuardUninstall.exe, it uninstalls: first what
//! PrismGuard put into Windows (always-protected programs, the Flare service, Program Files\PrismGuard), through
//! `PrismGuard.exe --apply remove-all` and UAC, as Settings → "Remove all of it" does; then its own files and entries.
//! Your settings and records (%LOCALAPPDATA%\PrismGuard) stay unless you tick the box.
//!   PrismGuardSetup [--quiet]        --quiet: no questions, a desktop shortcut, PrismGuard isn't opened after
//!   PrismGuardSetup --update         from PrismGuard's update button: no questions, PrismGuard opened after
//!   PrismGuardUninstall [--quiet]    (or PrismGuardSetup --uninstall); --quiet keeps your settings and records
//! A PrismGuard that is running (the tray program and the window, from wherever) is closed first. A file of it that
//! something still holds (PrismGuardRun while it keeps a program in its container) is renamed aside and replaced; the
//! renamed one goes the next time the installer or the uninstaller runs.
//! PRISMGUARD_SETUP_TEST=<folder> (tests): everything goes into that folder and a registry key of its own, and nothing of
//! yours is touched: no running PrismGuard is closed, and the start-up entry, the records and what PrismGuard put into
//! Windows stay as they are.
#![windows_subsystem = "windows"]
#![cfg(windows)]

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

mod payload {
    // FILES: (name, size, the file compressed); written by build.rs
    include!(concat!(env!("OUT_DIR"), "/payload.rs"));
}

const VERSION: &str = env!("CARGO_PKG_VERSION");
const UNINSTALLER: &str = "PrismGuardUninstall.exe";
const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\PrismGuard";
const TEST_KEY: &str = r"Software\PrismGuardSetupTest";
const RUN_VALUE: &str = "PrismGuardAgent";
/// Every file an installed PrismGuard has had, for the uninstaller (whatever this build carries)
const KNOWN: [&str; 8] = ["PrismGuard.exe", "PrismGuardAgent.exe", "PrismGuardRun.exe", "PrismGuardService.exe", "PrismGuardMask.dll", "README.txt", "LICENSE.txt", "THIRD-PARTY-LICENSES.txt"];
const NO_WINDOW: u32 = 0x0800_0000;
const DETACHED: u32 = 0x0000_0008 | 0x0000_0200;
// the dialogs' own buttons
const GO: i32 = 100;
const RETRY: i32 = 101;
const CANCEL: i32 = 2;

fn wide(s: &str) -> Vec<u16> {
    pg_win::wide(s)
}

/// Words in your Windows display language (main sets it: the installer has no settings to read)
struct Say;

impl Say {
    fn new() -> Say {
        Say
    }
    fn tr(&self, z: &str, e: &str) -> String {
        pg_core::tr(z, e)
    }
}

/// Where everything goes
struct Places {
    dir: PathBuf,
    /// the Start menu entry and the desktop shortcut
    menu: PathBuf,
    desktop: PathBuf,
    key: &'static str,
    records: PathBuf,
    test: bool,
}

fn known_folder(id: &windows_sys::core::GUID) -> Option<PathBuf> {
    let mut p: windows_sys::core::PWSTR = null_mut();
    // SAFETY: the returned string is read up to its NUL and freed with CoTaskMemFree
    unsafe {
        let ok = SHGetKnownFolderPath(id, 0, null_mut(), &mut p) >= 0 && !p.is_null();
        let s = ok.then(|| {
            let n = (0..).take_while(|&i| *p.add(i) != 0).count();
            String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
        });
        if !p.is_null() {
            windows_sys::Win32::System::Com::CoTaskMemFree(p as _);
        }
        s.map(PathBuf::from)
    }
}

fn env_path(name: &str) -> PathBuf {
    std::env::var_os(name).map(PathBuf::from).unwrap_or_default()
}

impl Places {
    fn here() -> Places {
        if let Some(t) = std::env::var_os("PRISMGUARD_SETUP_TEST").filter(|t| !t.is_empty()) {
            let t = PathBuf::from(t);
            return Places { dir: t.join("app"), menu: t.join("menu").join("PrismGuard.lnk"), desktop: t.join("desktop").join("PrismGuard.lnk"), key: TEST_KEY, records: t.join("records"), test: true };
        }
        let programs = known_folder(&FOLDERID_UserProgramFiles).unwrap_or_else(|| env_path("LOCALAPPDATA").join("Programs"));
        let desktop = known_folder(&FOLDERID_Desktop).unwrap_or_else(|| env_path("USERPROFILE").join("Desktop"));
        Places {
            dir: programs.join("PrismGuard"),
            // the same file PrismGuard's own "Start menu entry" switch writes
            menu: env_path("APPDATA").join(r"Microsoft\Windows\Start Menu\Programs\PrismGuard.lnk"),
            desktop: desktop.join("PrismGuard.lnk"),
            key: KEY,
            records: pg_store::data_dir(),
            test: false,
        }
    }
}

/// Whether `path` lies in `dir`
fn inside(path: &str, dir: &Path) -> bool {
    path.to_lowercase().starts_with(&format!("{}\\", dir.to_string_lossy().trim_end_matches('\\').to_lowercase()))
}

// ---- dialogs ----

enum Icon {
    App,
    Warning,
    Error,
}

struct Dialog {
    main: String,
    content: String,
    /// own buttons, the first one the default; the dialog's Cancel button when `cancel`
    buttons: Vec<(i32, String)>,
    cancel: bool,
    /// a box to tick, and whether it starts ticked
    check: Option<(String, bool)>,
    icon: Icon,
}

/// Shows a dialog; the button clicked and whether the box was ticked
fn show(title: &str, d: &Dialog) -> (i32, bool) {
    let (title, main, content) = (wide(title), wide(&d.main), wide(&d.content));
    let texts: Vec<Vec<u16>> = d.buttons.iter().map(|(_, s)| wide(s)).collect();
    let buttons: Vec<TASKDIALOG_BUTTON> = d.buttons.iter().zip(&texts).map(|((id, _), t)| TASKDIALOG_BUTTON { nButtonID: *id, pszButtonText: t.as_ptr() }).collect();
    let check = d.check.as_ref().map(|(s, _)| wide(s));
    let mut c = TASKDIALOGCONFIG { cbSize: size_of::<TASKDIALOGCONFIG>() as u32, ..Default::default() };
    // SAFETY: this program's own module and its icon resource 1
    c.hInstance = unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(null()) };
    c.dwFlags = TDF_ALLOW_DIALOG_CANCELLATION;
    if d.check.as_ref().is_some_and(|(_, on)| *on) {
        c.dwFlags |= TDF_VERIFICATION_FLAG_CHECKED;
    }
    if d.cancel {
        c.dwCommonButtons = TDCBF_CANCEL_BUTTON;
    }
    c.pszWindowTitle = title.as_ptr();
    // one width for all of them (dialog units), wide enough for the folder paths on their own lines
    c.cxWidth = 290;
    match d.icon {
        Icon::App => {
            c.dwFlags |= TDF_USE_HICON_MAIN;
            // SAFETY: loads the exe's own icon
            c.Anonymous1.hMainIcon = unsafe { LoadIconW(c.hInstance, 1 as _) };
        }
        Icon::Warning => c.Anonymous1.pszMainIcon = TD_WARNING_ICON,
        Icon::Error => c.Anonymous1.pszMainIcon = TD_ERROR_ICON,
    }
    c.pszMainInstruction = main.as_ptr();
    c.pszContent = content.as_ptr();
    c.cButtons = buttons.len() as u32;
    c.pButtons = buttons.as_ptr();
    c.nDefaultButton = d.buttons.first().map_or(0, |b| b.0);
    if let Some(v) = &check {
        c.pszVerificationText = v.as_ptr();
    }
    let (mut clicked, mut ticked) = (0i32, 0);
    // SAFETY: every string and the button array outlive the call
    let hr = unsafe { TaskDialogIndirect(&c, &mut clicked, null_mut(), &mut ticked) };
    if hr < 0 {
        // the plain message box, should the task dialog be missing
        let text = wide(&format!("{}\n\n{}", d.main, d.content));
        let kind = if d.cancel { MB_OKCANCEL } else { MB_OK };
        // SAFETY: NUL-terminated strings
        let r = unsafe { MessageBoxW(null_mut(), text.as_ptr(), title.as_ptr(), kind) };
        return (if r == IDOK { d.buttons.first().map_or(IDOK, |b| b.0) } else { CANCEL }, d.check.as_ref().is_some_and(|(_, on)| *on));
    }
    (clicked, ticked != 0)
}

// ---- a PrismGuard that is running ----

/// PrismGuard's windows and tray programs running in this Windows session, from wherever they were started
fn running_parts() -> Vec<u32> {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    let mut found = vec![];
    // SAFETY: a process snapshot, walked and closed
    unsafe {
        let mut mine = 0u32;
        ProcessIdToSessionId(GetCurrentProcessId(), &mut mine);
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return found;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap, &mut e) != 0;
        while more {
            let n = String::from_utf16_lossy(&e.szExeFile[..e.szExeFile.iter().position(|&c| c == 0).unwrap_or(0)]);
            let mut session = u32::MAX;
            if (n.eq_ignore_ascii_case("PrismGuard.exe") || n.eq_ignore_ascii_case("PrismGuardAgent.exe")) && ProcessIdToSessionId(e.th32ProcessID, &mut session) != 0 && session == mine {
                found.push(e.th32ProcessID);
            }
            more = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    found
}

/// Closes PrismGuard as its tray menu's "Quit PrismGuard" does; true once nothing of it runs any more
fn quit_running() -> bool {
    if running_parts().is_empty() {
        return true;
    }
    // SAFETY: the named event PrismGuard's window and tray program wait on, and the tray program's window
    unsafe {
        let q = CreateEventW(null(), 1, 0, wide(pg_win::QUIT_EVENT).as_ptr());
        if !q.is_null() {
            SetEvent(q);
        }
        let w = FindWindowW(wide("PrismGuardAgentTray").as_ptr(), null());
        if !w.is_null() {
            PostMessageW(w, WM_CLOSE, 0, 0);
        }
        let t = Instant::now();
        while !running_parts().is_empty() && t.elapsed() < Duration::from_secs(15) {
            std::thread::sleep(Duration::from_millis(200));
        }
        // a PrismGuard opened afterwards must not find the event still set
        if !q.is_null() {
            ResetEvent(q);
            CloseHandle(q);
        }
    }
    running_parts().is_empty()
}

// ---- files, shortcuts, registry ----

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Writes a file; one that a running program holds is renamed aside first (Windows allows that for a running exe)
fn put(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    let p = dir.join(name);
    match std::fs::write(&p, bytes) {
        Ok(()) => Ok(()),
        Err(_) if p.exists() => {
            std::fs::rename(&p, dir.join(format!("{name}.old-{}", now())))?;
            std::fs::write(&p, bytes)
        }
        Err(e) => Err(e),
    }
}

/// Removes the files renamed aside before, where nothing holds them any more
fn clean_old(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().contains(".old-") {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

fn copy_files(p: &Places, me: &Path, say: &Say) -> Result<u64, String> {
    std::fs::create_dir_all(&p.dir).map_err(|e| format!("{}: {e}", p.dir.display()))?;
    clean_old(&p.dir);
    let mut total = 0u64;
    for (name, size, packed) in payload::FILES {
        let bytes = miniz_oxide::inflate::decompress_to_vec_with_limit(packed, *size).map_err(|_| say.tr(&format!("{name}：安装程序中的此文件已损坏"), &format!("{name}: this file in the installer is damaged")))?;
        if bytes.len() != *size {
            return Err(say.tr(&format!("{name}：安装程序中的此文件已损坏"), &format!("{name}: this file in the installer is damaged")));
        }
        put(&p.dir, name, &bytes).map_err(|e| format!("{}: {e}", p.dir.join(name).display()))?;
        total += bytes.len() as u64;
    }
    let me_bytes = std::fs::read(me).map_err(|e| format!("{}: {e}", me.display()))?;
    put(&p.dir, UNINSTALLER, &me_bytes).map_err(|e| format!("{}: {e}", p.dir.join(UNINSTALLER).display()))?;
    Ok(total + me_bytes.len() as u64)
}

/// A shortcut that opens PrismGuard, written as a file (not through the Windows shell, which reads folders' desktop.ini)
fn link(file: &Path, dir: &Path) -> std::io::Result<()> {
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d)?;
    }
    let exe = dir.join("PrismGuard.exe");
    std::fs::write(file, pg_win::pick::make_lnk(&exe.to_string_lossy(), "", &dir.to_string_lossy(), "PrismGuard", ""))
}

fn ours(file: &Path, dir: &Path) -> bool {
    pg_win::pick::lnk_target(file).is_some_and(|t| inside(&t, dir))
}

enum Val {
    S(String),
    D(u32),
}

fn reg_set(key: &str, values: &[(&str, Val)]) -> bool {
    let mut h: HKEY = null_mut();
    // SAFETY: documented calls with NUL-terminated strings; the key is closed
    unsafe {
        if RegCreateKeyExW(HKEY_CURRENT_USER, wide(key).as_ptr(), 0, null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, null(), &mut h, null_mut()) != 0 {
            return false;
        }
        let mut ok = true;
        for (name, v) in values {
            let n = wide(name);
            ok &= match v {
                Val::S(s) => {
                    let w = wide(s);
                    RegSetValueExW(h, n.as_ptr(), 0, REG_SZ, w.as_ptr() as _, (w.len() * 2) as u32) == 0
                }
                Val::D(d) => RegSetValueExW(h, n.as_ptr(), 0, REG_DWORD, d as *const u32 as _, 4) == 0,
            };
        }
        RegCloseKey(h);
        ok
    }
}

fn reg_get(key: &str, name: &str) -> Option<String> {
    let mut buf = vec![0u16; 2048];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: the buffer's size is passed in bytes
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr() as _, &mut size) };
    (r == 0).then(|| String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)]))
}

fn reg_delete_value(key: &str, name: &str) {
    // SAFETY: NUL-terminated strings
    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr()) };
}

fn reg_delete_key(key: &str) {
    // SAFETY: a NUL-terminated string; the key has no subkeys
    unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, wide(key).as_ptr()) };
}

// ---- what PrismGuard put into Windows ----

#[derive(Default)]
struct System {
    always: usize,
    service: bool,
    folder: bool,
}

impl System {
    fn read() -> System {
        System {
            always: pg_win::ifeo::entries().len(),
            service: pg_win::svc::info("PrismGuardService").state != pg_win::svc::Svc::Absent,
            folder: env_path("ProgramFiles").join("PrismGuard").exists(),
        }
    }
    fn any(&self) -> bool {
        self.always > 0 || self.service || self.folder
    }
    /// One line each, so that no language's list separator is needed
    fn words(&self, say: &Say) -> String {
        let mut v = vec![];
        let n = self.always;
        if n == 1 {
            v.push(say.tr("1 个始终受保护的程序", "1 always-protected program"));
        } else if n > 1 {
            v.push(say.tr(&format!("{n} 个始终受保护的程序"), &format!("{n} always-protected programs")));
        }
        if self.service {
            v.push(say.tr("照明弹服务", "The Flare service"));
        }
        if self.folder {
            v.push(r"Program Files\PrismGuard".to_string());
        }
        v.iter().map(|w| format!("• {w}")).collect::<Vec<_>>().join("\n")
    }
}

/// Runs a program as administrator (UAC asks) and waits for it; its exit code
fn elevated(exe: &Path, args: &str) -> Result<u32, u32> {
    let (file, params, verb) = (wide(&exe.to_string_lossy()), wide(args), wide("runas"));
    // SAFETY: documented calls; the strings outlive them and the process handle is closed
    unsafe {
        let mut i: SHELLEXECUTEINFOW = std::mem::zeroed();
        i.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        i.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
        i.lpVerb = verb.as_ptr();
        i.lpFile = file.as_ptr();
        i.lpParameters = params.as_ptr();
        i.nShow = SW_HIDE;
        if ShellExecuteExW(&mut i) == 0 || i.hProcess.is_null() {
            return Err(GetLastError());
        }
        WaitForSingleObject(i.hProcess, INFINITE);
        let mut code = 1u32;
        GetExitCodeProcess(i.hProcess, &mut code);
        CloseHandle(i.hProcess);
        Ok(code)
    }
}

// ---- installing ----

/// `update`: started by PrismGuard's own update button (crates/app/src/update.rs): no questions (you said yes by
/// clicking), the running PrismGuard closed, and the new one opened at the end; what goes wrong is still shown
fn install(quiet: bool, update: bool, me: &Path) -> i32 {
    let say = Say::new();
    let p = Places::here();
    let title = say.tr("安装 PrismGuard", "PrismGuard Setup");
    if payload::FILES.is_empty() {
        if !quiet {
            show(&title, &Dialog { main: say.tr("安装程序里没有 PrismGuard 的文件", "This installer contains no PrismGuard files"), content: say.tr("这是开发版本。请从 PrismGuard 的 Releases 页面下载正式安装程序。", "This is a development build. Download the installer from PrismGuard's Releases page."), buttons: vec![(GO, say.tr("关闭", "Close"))], cancel: false, check: None, icon: Icon::Error });
        }
        return 1;
    }
    let old = reg_get(p.key, "DisplayVersion");
    let mut desktop = old.is_none() || ours(&p.desktop, &p.dir);
    if !quiet && !update {
        let main = match &old {
            Some(v) if v == VERSION => say.tr(&format!("重新安装 PrismGuard {VERSION}"), &format!("Reinstall PrismGuard {VERSION}")),
            Some(v) => say.tr(&format!("把 PrismGuard 从 {v} 更新到 {VERSION}"), &format!("Update PrismGuard from {v} to {VERSION}")),
            None => say.tr(&format!("安装 PrismGuard {VERSION}"), &format!("Install PrismGuard {VERSION}")),
        };
        let dir = p.dir.display();
        let content = say.tr(
            &format!("安装到：\n{dir}\n\n只为你安装，不需要管理员。卸载：Windows 设置 → 应用 → 已安装的应用。\n\n已有的设置和记录会保留。"),
            &format!("Installs to:\n{dir}\n\nFor you only; no administrator needed. To uninstall: Windows Settings → Apps → Installed apps.\n\nExisting settings and records are kept."),
        );
        let (b, on) = show(&title, &Dialog { main, content, buttons: vec![(GO, say.tr("安装", "Install"))], cancel: true, check: Some((say.tr("创建桌面快捷方式", "Create a desktop shortcut"), desktop)), icon: Icon::App });
        if b != GO {
            return 2;
        }
        desktop = on;
    }
    if !p.test {
        while !running_parts().is_empty() {
            if !quiet && !update {
                let (b, _) = show(&title, &Dialog {
                    main: say.tr("PrismGuard 正在运行", "PrismGuard is running"),
                    content: say.tr("安装前要先关闭它（托盘图标和窗口）。设置、记录和正在受保护运行的程序不受影响。", "It has to be closed before installing (tray icon and window). Settings, records and programs running protected are not affected."),
                    buttons: vec![(GO, say.tr("关闭并继续", "Close and continue"))],
                    cancel: true,
                    check: None,
                    icon: Icon::Warning,
                });
                if b != GO {
                    return 2;
                }
            }
            if quit_running() {
                break;
            }
            if quiet {
                return 1;
            }
            let (b, _) = show(&title, &Dialog {
                main: say.tr("无法关闭 PrismGuard", "PrismGuard couldn't be closed"),
                content: say.tr("右键单击任务栏右下角托盘里的 PrismGuard 图标，点“退出 PrismGuard”，然后点“重试”。", "Right-click the PrismGuard icon in the tray at the bottom right of the taskbar, click \"Quit PrismGuard\", then click Retry."),
                buttons: vec![(RETRY, say.tr("重试", "Retry"))],
                cancel: true,
                check: None,
                icon: Icon::Warning,
            });
            if b != RETRY {
                return 2;
            }
        }
    }
    let size = match copy_files(&p, me, &say) {
        Ok(n) => n,
        Err(e) => {
            if !quiet {
                show(&title, &Dialog { main: say.tr("安装失败", "Installation failed"), content: say.tr(&format!("{e}\n\n设置和记录未改动。"), &format!("{e}\n\nSettings and records were not changed.")), buttons: vec![(GO, say.tr("关闭", "Close"))], cancel: false, check: None, icon: Icon::Error });
            }
            return 1;
        }
    };
    let _ = link(&p.menu, &p.dir);
    if desktop {
        let _ = link(&p.desktop, &p.dir);
    } else if ours(&p.desktop, &p.dir) {
        let _ = std::fs::remove_file(&p.desktop);
    }
    // PrismGuard set to start with Windows (from another copy, too): from now on this one
    if !p.test && reg_get(pg_win::RUN, RUN_VALUE).is_some() {
        reg_set(pg_win::RUN, &[(RUN_VALUE, Val::S(format!("\"{}\"", p.dir.join("PrismGuardAgent.exe").display())))]);
    }
    let dir = p.dir.to_string_lossy().into_owned();
    let uninstaller = p.dir.join(UNINSTALLER).to_string_lossy().into_owned();
    reg_set(
        p.key,
        &[
            ("DisplayName", Val::S("PrismGuard".into())),
            ("DisplayVersion", Val::S(VERSION.into())),
            ("Publisher", Val::S("Fenghao Zhu".into())),
            ("DisplayIcon", Val::S(format!("{dir}\\PrismGuard.exe,0"))),
            ("InstallLocation", Val::S(dir.clone())),
            ("UninstallString", Val::S(format!("\"{uninstaller}\""))),
            ("QuietUninstallString", Val::S(format!("\"{uninstaller}\" --quiet"))),
            ("EstimatedSize", Val::D((size / 1024) as u32)),
            ("NoModify", Val::D(1)),
            ("NoRepair", Val::D(1)),
        ],
    );
    if update && !p.test {
        let _ = std::process::Command::new(p.dir.join("PrismGuard.exe")).current_dir(&p.dir).creation_flags(DETACHED).spawn();
    }
    if !quiet && !update {
        let content = if desktop {
            say.tr("开始菜单和桌面上都有 PrismGuard。打开后它在任务栏右下角的托盘里运行。", "PrismGuard is in the Start menu and on the desktop. Once opened, it runs in the tray at the bottom right of the taskbar.")
        } else {
            say.tr("开始菜单里有 PrismGuard。打开后它在任务栏右下角的托盘里运行。", "PrismGuard is in the Start menu. Once opened, it runs in the tray at the bottom right of the taskbar.")
        };
        let (_, open) = show(&title, &Dialog {
            main: say.tr("PrismGuard 已安装", "PrismGuard is installed"),
            content,
            buttons: vec![(GO, say.tr("完成", "Done"))],
            cancel: false,
            check: Some((say.tr("现在打开 PrismGuard", "Open PrismGuard now"), true)),
            icon: Icon::App,
        });
        if open && !p.test {
            let _ = std::process::Command::new(p.dir.join("PrismGuard.exe")).current_dir(&p.dir).creation_flags(DETACHED).spawn();
        }
    }
    0
}

// ---- uninstalling ----

fn uninstall(quiet: bool, me: &Path, from_folder: bool) -> i32 {
    let say = Say::new();
    let mut p = Places::here();
    if from_folder && let Some(d) = me.parent() {
        p.dir = d.to_path_buf();
    }
    let title = say.tr("卸载 PrismGuard", "Uninstall PrismGuard");
    let system = if p.test { System::default() } else { System::read() };
    let mut wipe = false;
    if !quiet {
        let (dir, records) = (p.dir.display(), p.records.display());
        let mut content = say.tr(
            &format!("将删除这个文件夹里的 PrismGuard，及开始菜单和桌面上的快捷方式：\n{dir}\n\n正在运行的 PrismGuard 会先关闭。设置和记录在这个文件夹，默认保留，重新安装后继续使用：\n{records}"),
            &format!("Removes PrismGuard from this folder, and its Start menu and desktop shortcuts:\n{dir}\n\nA running PrismGuard is closed first. Settings and records are in this folder; they are kept by default, and a new install uses them again:\n{records}"),
        );
        if system.any() {
            let list = system.words(&say);
            content.push_str("\n\n");
            content.push_str(&say.tr(
                &format!("PrismGuard 放进 Windows 的这些也会撤掉（需要你确认）：
{list}"),
                &format!("What PrismGuard put into Windows goes too (you'll be asked to confirm):
{list}"),
            ));
        }
        let (b, on) = show(&title, &Dialog {
            main: say.tr("卸载 PrismGuard？", "Uninstall PrismGuard?"),
            content,
            buttons: vec![(GO, say.tr("卸载", "Uninstall"))],
            cancel: true,
            check: Some((say.tr("同时删除设置和记录（无法恢复）", "Also delete settings and records (can't be undone)"), false)),
            icon: Icon::Warning,
        });
        if b != GO {
            return 2;
        }
        wipe = on;
    }
    if !p.test && !quit_running() {
        if !quiet {
            show(&title, &Dialog { main: say.tr("无法关闭 PrismGuard", "PrismGuard couldn't be closed"), content: say.tr("未删除任何内容。在托盘菜单里点“退出 PrismGuard”，再重新卸载。", "Nothing was removed. Click \"Quit PrismGuard\" in its tray menu, then uninstall again."), buttons: vec![(GO, say.tr("关闭", "Close"))], cancel: false, check: None, icon: Icon::Warning });
        }
        return 1;
    }
    // what let PrismGuard's containers see your folders themselves and their desktop.ini (pg_win::acl): as you,
    // since the folders are yours
    if !p.test {
        if let Some(list) = pg_store::Store::open().ok().and_then(|s| s.load_blob(pg_win::acl::BLOB)) {
            pg_win::acl::remove_all(&String::from_utf8_lossy(&list));
        }
    }
    if system.any() {
        let exe = p.dir.join("PrismGuard.exe");
        let done = exe.is_file() && elevated(&exe, "--apply remove-all") == Ok(0);
        if !done {
            if quiet {
                return 1;
            }
            let (b, _) = show(&title, &Dialog {
                main: say.tr("PrismGuard 放进 Windows 的部分没有撤掉", "What PrismGuard put into Windows wasn't removed"),
                content: say.tr(
                    "UAC 未获同意，或撤除失败。\n\n可以取消，以后再试。如果仍然卸载：始终受保护的程序仍经由 Program Files\\PrismGuard 里的启动器启动，照明弹服务也保留；以后要撤掉，打开绿色版 PrismGuard，在“设置”里点“全部移除”。",
                    "UAC wasn't confirmed, or the removal failed.\n\nCancel to try again later. If you uninstall anyway, always-protected programs still start through the starter in Program Files\\PrismGuard and the Flare service stays; to remove them later, open the portable PrismGuard and click \"Remove all of it\" in Settings.",
                ),
                buttons: vec![(GO, say.tr("仍然卸载", "Uninstall anyway"))],
                cancel: true,
                check: None,
                icon: Icon::Warning,
            });
            if b != GO {
                return 2;
            }
        }
    }
    for l in [&p.menu, &p.desktop] {
        if ours(l, &p.dir) {
            let _ = std::fs::remove_file(l);
        }
    }
    if !p.test && reg_get(pg_win::RUN, RUN_VALUE).is_some_and(|v| inside(v.trim_matches('"'), &p.dir)) {
        reg_delete_value(pg_win::RUN, RUN_VALUE);
    }
    reg_delete_key(p.key);
    // its files, all but this uninstaller, which goes once it has ended
    for name in KNOWN.iter().copied().chain(payload::FILES.iter().map(|f| f.0)) {
        let _ = std::fs::remove_file(p.dir.join(name));
    }
    clean_old(&p.dir);
    if wipe {
        let _ = std::fs::remove_dir_all(&p.records);
    }
    if !quiet {
        let content = if wipe {
            say.tr("设置和记录也已删除。", "Settings and records were deleted too.")
        } else {
            let records = p.records.display();
            say.tr(&format!("设置和记录保留在这个文件夹，重新安装后继续使用；不需要可直接删除：\n{records}"), &format!("Settings and records stay in this folder for a new install; delete it if you don't need them:\n{records}"))
        };
        show(&title, &Dialog { main: say.tr("PrismGuard 已卸载", "PrismGuard was uninstalled"), content, buttons: vec![(GO, say.tr("完成", "Done"))], cancel: false, check: None, icon: Icon::App });
    }
    if from_folder {
        remove_later(me, &p.dir);
    }
    0
}

/// Deletes this uninstaller once it has ended, then its folder if that is empty (rmdir without /s takes nothing else)
fn remove_later(me: &Path, dir: &Path) {
    let cmd = env_path("SystemRoot").join(r"System32\cmd.exe");
    let line = format!("/d /c ping -n 3 127.0.0.1 >nul & del /f /q \"{}\" & rmdir \"{}\"", me.display(), dir.display());
    let away = std::env::temp_dir();
    let _ = std::process::Command::new(cmd).raw_arg(line).current_dir(away).creation_flags(NO_WINDOW).spawn();
}

fn main() {
    // DLLs by name from System32 first, never one put beside this program (pg_win::safe::harden)
    pg_win::safe::harden();
    pg_core::i18n::set(pg_win::ui_lang());
    let args: Vec<String> = std::env::args().skip(1).collect();
    let quiet = args.iter().any(|a| a == "--quiet");
    let me = std::env::current_exe().unwrap_or_default();
    let from_folder = me.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(UNINSTALLER));
    let code = if from_folder || args.iter().any(|a| a == "--uninstall") { uninstall(quiet, &me, from_folder) } else { install(quiet, args.iter().any(|a| a == "--update"), &me) };
    std::process::exit(code);
}
