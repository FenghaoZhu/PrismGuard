//! What the window asks Windows to do: start and stop the agent, start a program under protection, make a
//! protected shortcut, start the agent with Windows, find the usual folders.
use std::os::windows::process::CommandExt;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;
use windows::core::GUID;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::OpenMutexW;
/// SYNCHRONIZE access right (winnt.h)
const SYNCHRONIZE: u32 = 0x0010_0000;
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_CLOSE};

const DETACHED: u32 = 0x0000_0008 | 0x0000_0200;

fn beside(name: &str) -> PathBuf {
    std::env::current_exe().map(|p| p.with_file_name(name)).unwrap_or_else(|_| PathBuf::from(name))
}

pub fn agent_exe() -> PathBuf {
    beside("PrismGuardAgent.exe")
}

pub fn run_exe() -> PathBuf {
    beside("PrismGuardRun.exe")
}

pub fn agent_running() -> bool {
    // SAFETY: opens and closes a named mutex
    unsafe {
        let h = OpenMutexW(SYNCHRONIZE, 0, pg_win::wide("Local\\PrismGuardAgent").as_ptr());
        if h.is_null() {
            return false;
        }
        windows_sys::Win32::Foundation::CloseHandle(h);
        true
    }
}

pub fn start_agent() -> std::io::Result<()> {
    std::process::Command::new(agent_exe()).creation_flags(DETACHED).spawn().map(|_| ())
}

pub fn stop_agent() {
    // SAFETY: finds the agent's own window class and asks it to close
    unsafe {
        let w = FindWindowW(pg_win::wide("PrismGuardAgentTray").as_ptr(), std::ptr::null());
        if !w.is_null() {
            PostMessageW(w, WM_CLOSE, 0, 0);
        }
    }
}

/// Starts a program through PrismGuardRun, which applies your settings for it
pub fn run_protected(exe: &str) -> std::io::Result<()> {
    std::process::Command::new(run_exe()).arg(exe).creation_flags(DETACHED).spawn().map(|_| ())
}

/// A shortcut in `dir` that starts `exe` through PrismGuardRun, with the program's own icon; returns its path. Written
/// as a file (pg_win::pick::make_lnk), not through the Windows shell, which would read the folders' desktop.ini.
/// Named in the language now in use (`_zh` is no longer read).
pub fn make_shortcut(exe: &str, name: &str, dir: &Path, _zh: bool) -> std::io::Result<PathBuf> {
    // the whole name, translation included, without the characters Windows forbids in file names
    let shown = pg_core::tr(&format!("{name}（PrismGuard 保护）"), &format!("{name} (PrismGuard protected)"));
    let clean: String = shown.chars().map(|c| if r#"\/:*?"<>|"#.contains(c) || c.is_control() { '_' } else { c }).collect();
    let file = dir.join(format!("{clean}.lnk"));
    let work = Path::new(exe).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    let what = pg_core::tr("在 PrismGuard 保护下启动", "Starts under PrismGuard protection");
    std::fs::write(&file, pg_win::pick::make_lnk(&run_exe().to_string_lossy(), &format!("\"{exe}\""), &work, &what, exe))?;
    Ok(file)
}

/// What a shortcut starts and with which arguments (to check one we made)
pub fn read_shortcut(file: &Path) -> Option<(String, String)> {
    pg_win::pick::read_lnk(file).map(|l| (l.target, l.args))
}

pub fn known_folder(id: &GUID) -> Option<PathBuf> {
    // SAFETY: the returned string is freed with CoTaskMemFree
    unsafe {
        let p = SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

pub fn desktop() -> PathBuf {
    known_folder(&FOLDERID_Desktop).unwrap_or_else(|| PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("Desktop"))
}

/// The folders most people would want closed to protected programs, with their names in the language now in use
/// (`_zh` is no longer read), if they exist here
pub fn usual_places(_zh: bool) -> Vec<(String, PathBuf)> {
    let env = |v: &str| PathBuf::from(std::env::var_os(v).unwrap_or_default());
    let mut v: Vec<(&str, &str, Option<PathBuf>)> = vec![
        ("文档", "Documents", known_folder(&FOLDERID_Documents)),
        ("桌面", "Desktop", known_folder(&FOLDERID_Desktop)),
        ("图片", "Pictures", known_folder(&FOLDERID_Pictures)),
        ("下载", "Downloads", known_folder(&FOLDERID_Downloads)),
        ("视频", "Videos", known_folder(&FOLDERID_Videos)),
    ];
    v.push((".ssh 密钥", ".ssh keys", Some(env("USERPROFILE").join(".ssh"))));
    v.push(("Chrome 资料", "Chrome profile", Some(env("LOCALAPPDATA").join(r"Google\Chrome\User Data"))));
    v.push(("Edge 资料", "Edge profile", Some(env("LOCALAPPDATA").join(r"Microsoft\Edge\User Data"))));
    v.push(("Firefox 资料", "Firefox profile", Some(env("APPDATA").join(r"Mozilla\Firefox\Profiles"))));
    v.into_iter().filter_map(|(z, e, p)| p.filter(|p| p.is_dir()).map(|p| (pg_core::tr(z, e), p))).collect()
}

const RUN_VALUE: &str = "PrismGuardAgent";

pub fn agent_starts_with_windows() -> bool {
    pg_win::Key::open(HKEY_CURRENT_USER, pg_win::RUN).is_some_and(|k| k.values().iter().any(|(n, _, _)| n == RUN_VALUE))
}

/// Adds or removes the agent from your start-with-Windows programs (HKCU Run, only for you)
pub fn set_agent_starts_with_windows(on: bool) -> bool {
    let key = pg_win::wide(pg_win::RUN);
    let name = pg_win::wide(RUN_VALUE);
    // SAFETY: documented calls with NUL-terminated strings
    unsafe {
        if on {
            let v = pg_win::wide(&format!("\"{}\"", agent_exe().display()));
            RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, v.as_ptr() as _, (v.len() * 2) as u32) == 0
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) == 0
        }
    }
}

pub fn open_folder(p: &Path) {
    let _ = std::process::Command::new("explorer.exe").arg(p).spawn();
}

/// Anti-cheat software that may ban a game started in a container: only whether its usual files sit beside the game
pub fn anti_cheat_near(exe: &str) -> Option<&'static str> {
    let dir = Path::new(exe).parent()?;
    let names: Vec<String> = std::fs::read_dir(dir).ok()?.flatten().map(|f| f.file_name().to_string_lossy().to_lowercase()).collect();
    [("easyanticheat", "Easy Anti-Cheat"), ("battleye", "BattlEye"), ("vgc", "Riot Vanguard"), ("xigncode", "XIGNCODE3"), ("nprotect", "nProtect GameGuard")]
        .into_iter()
        .find(|(k, _)| names.iter().any(|n| n.starts_with(k)))
        .map(|(_, v)| v)
}

/// Starts watching the records folder for writes; 0 when it can't be watched. The handle lives as long as the window.
pub fn watch(dir: &Path) -> usize {
    use windows_sys::Win32::Storage::FileSystem::{FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE, FindFirstChangeNotificationW};
    let w: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: valid NUL-terminated path; the result is checked
    let h = unsafe { FindFirstChangeNotificationW(w.as_ptr(), 0, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE) };
    if h.is_null() || h == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE { 0 } else { h as usize }
}

/// Waits until the agent writes something in the records folder, the service sent something, or `ms` passes
pub fn wait_change(h: usize, ms: u32) {
    use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
    use windows_sys::Win32::Storage::FileSystem::FindNextChangeNotification;
    use windows_sys::Win32::System::Threading::WaitForMultipleObjects;
    let svc = crate::service::wake_handle();
    let hs: Vec<windows_sys::Win32::Foundation::HANDLE> = [h, svc].into_iter().filter(|&x| x != 0).map(|x| x as _).collect();
    if hs.is_empty() {
        std::thread::sleep(std::time::Duration::from_millis(ms as u64));
        return;
    }
    // SAFETY: a change-notification handle from `watch` and the service's event, never closed while the window runs
    unsafe {
        let r = WaitForMultipleObjects(hs.len() as u32, hs.as_ptr(), 0, ms);
        if h != 0 && r == WAIT_OBJECT_0 {
            FindNextChangeNotification(h as _);
        }
    }
}

// ---- PrismGuard's lifetime: the tray program is the running part ----

/// Waits until you quit PrismGuard from the tray menu (or the Settings page)
pub fn wait_quit() {
    use windows_sys::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
    // SAFETY: the named event the agent sets; the handle is kept until this program ends
    unsafe {
        let q = CreateEventW(std::ptr::null(), 1, 0, pg_win::wide(pg_win::QUIT_EVENT).as_ptr());
        if !q.is_null() {
            WaitForSingleObject(q, INFINITE);
        }
    }
}

/// Quits PrismGuard: the tray program and the window
pub fn quit_all() {
    use windows_sys::Win32::System::Threading::{CreateEventW, SetEvent};
    // SAFETY: the named event the window and the agent share
    unsafe {
        let q = CreateEventW(std::ptr::null(), 1, 0, pg_win::wide(pg_win::QUIT_EVENT).as_ptr());
        SetEvent(q);
    }
    stop_agent();
}

/// Another PrismGuard window of this program: brought to the front; true when there was one
pub fn activate_existing() -> bool {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe extern "system" fn each(w: HWND, found: LPARAM) -> windows_sys::core::BOOL {
        // SAFETY: Windows calls this with live windows; `found` points at the HWND below
        unsafe {
            let mut title = [0u16; 32];
            let n = GetWindowTextW(w, title.as_mut_ptr(), title.len() as i32) as usize;
            if String::from_utf16_lossy(&title[..n]) != "PrismGuard" {
                return 1;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(w, &mut pid);
            if pid == std::process::id() || !pg_win::exe_of(pid).is_some_and(|e| pg_win::ifeo::key_name(&e) == "prismguard.exe") {
                return 1;
            }
            *(found as *mut HWND) = w;
            0
        }
    }
    let mut found: HWND = std::ptr::null_mut();
    // SAFETY: the callback only reads window titles and writes `found`
    unsafe {
        EnumWindows(Some(each), (&raw mut found) as LPARAM);
        if found.is_null() {
            return false;
        }
        if IsIconic(found) != 0 {
            ShowWindow(found, SW_RESTORE);
        }
        SetForegroundWindow(found);
    }
    true
}

// ---- the system part: what needs an administrator once ----

/// Whether this copy was put here by PrismGuardSetup, which leaves its uninstaller beside it (rather than unpacked from the zip)
pub fn installed() -> bool {
    std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("PrismGuardUninstall.exe").is_file())).unwrap_or(false)
}

/// Where the parts that run for the whole computer live: a folder only administrators can change (Program Files), so
/// nothing running as you can swap them. Windows starts PrismGuardRun from here for always-protected programs (also
/// when an administrator's program starts one), and the service runs from here as SYSTEM.
pub fn system_dir() -> PathBuf {
    // from Windows, not the environment: what the elevated copy puts here is what Windows and the service run
    pg_win::safe::program_files().join("PrismGuard")
}

pub fn installed_run() -> PathBuf {
    system_dir().join("PrismGuardRun.exe")
}

pub const SERVICE_FILES: [&str; 3] = ["PrismGuardService.exe", "PrismGuardRun.exe", "PrismGuardMask.dll"];
pub const RUN_FILES: [&str; 2] = ["PrismGuardRun.exe", "PrismGuardMask.dll"];

/// Whether the copy in the system folder differs from the one beside this window (or is missing)
pub fn outdated(name: &str) -> bool {
    match (std::fs::read(beside(name)), std::fs::read(system_dir().join(name))) {
        (Ok(a), Ok(b)) => a != b,
        (Ok(_), Err(_)) => true,
        // nothing beside this window to install
        (Err(_), _) => false,
    }
}

/// Copies these files from beside this window into the system folder (administrator). A file in use (a protected
/// program running through PrismGuardRun, the service) is renamed first and deleted at the next restart.
pub fn stage(names: &[&str]) -> Result<(), String> {
    use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW};
    let dir = system_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for n in names {
        let (from, to) = (beside(n), dir.join(n));
        if !from.is_file() {
            return Err(format!("{n} is missing beside PrismGuard.exe"));
        }
        if std::fs::read(&from).ok() == std::fs::read(&to).ok() {
            continue;
        }
        if std::fs::copy(&from, &to).is_err() {
            let old = dir.join(format!("{n}.{}.old", pg_store::now()));
            std::fs::rename(&to, &old).map_err(|e| format!("{}: {e}", to.display()))?;
            // SAFETY: a NUL-terminated path; NULL as the target deletes it at the next restart
            unsafe { MoveFileExW(pg_win::wide(&old.to_string_lossy()).as_ptr(), std::ptr::null(), MOVEFILE_DELAY_UNTIL_REBOOT) };
            std::fs::copy(&from, &to).map_err(|e| format!("{}: {e}", to.display()))?;
        }
    }
    Ok(())
}

/// Removes the system folder's files that nothing needs any more (administrator): all of them when no program is
/// always protected any more, else only the service's
pub fn unstage() {
    let keep_run = !pg_win::ifeo::entries().is_empty();
    let dir = system_dir();
    for n in SERVICE_FILES {
        if keep_run && RUN_FILES.contains(&n) {
            continue;
        }
        let p = dir.join(n);
        if p.exists() && std::fs::remove_file(&p).is_err() {
            let old = dir.join(format!("{n}.{}.old", pg_store::now()));
            if std::fs::rename(&p, &old).is_ok() {
                use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW};
                // SAFETY: a NUL-terminated path; deleted at the next restart
                unsafe { MoveFileExW(pg_win::wide(&old.to_string_lossy()).as_ptr(), std::ptr::null(), MOVEFILE_DELAY_UNTIL_REBOOT) };
            }
        }
    }
    let _ = std::fs::remove_dir(&dir);
}

// ---- a Start menu entry for PrismGuard itself ----

fn start_menu_link() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(r"Microsoft\Windows\Start Menu\Programs\PrismGuard.lnk")
}

/// Whether your Start menu has an entry that opens this copy of PrismGuard
pub fn in_start_menu() -> bool {
    let me = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    pg_win::pick::lnk_target(&start_menu_link()).is_some_and(|t| t.eq_ignore_ascii_case(&me))
}

/// Puts an entry for this copy of PrismGuard in your Start menu, or takes it away (written as a file, without the shell)
pub fn set_in_start_menu(on: bool) -> std::io::Result<()> {
    let file = start_menu_link();
    if !on {
        let _ = std::fs::remove_file(&file);
        return Ok(());
    }
    let me = std::env::current_exe()?;
    let dir = me.parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    std::fs::write(&file, pg_win::pick::make_lnk(&me.to_string_lossy(), "", &dir, "PrismGuard", ""))
}
