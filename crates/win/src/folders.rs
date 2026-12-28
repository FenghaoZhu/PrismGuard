//! Your folders and the folders programs keep their own things in, as this computer has them.

use crate::{Key, company, expand, reg_text, wide};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Registry::*;

pub fn documents() -> std::path::PathBuf {
    let moved = Key::open(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders")
        .and_then(|k| k.values().into_iter().find(|(n, _, _)| n.eq_ignore_ascii_case("Personal")))
        .and_then(|(_, ty, d)| reg_text(ty, &d))
        .map(|s| expand(&s))
        .filter(|s| s.as_bytes().get(1) == Some(&b':') || s.starts_with(r"\\"));
    std::path::PathBuf::from(moved.unwrap_or_else(|| format!(r"{}\Documents", std::env::var("USERPROFILE").unwrap_or_default())))
}

/// Your 下载 (Downloads) folder, where you may have moved it (read from the registry, not through the shell)
pub fn downloads() -> std::path::PathBuf {
    let moved = Key::open(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders")
        .and_then(|k| k.values().into_iter().find(|(n, _, _)| n.eq_ignore_ascii_case("{374DE290-123F-4565-9164-39C4925E467B}")))
        .and_then(|(_, ty, d)| reg_text(ty, &d))
        .map(|s| expand(&s))
        .filter(|s| s.as_bytes().get(1) == Some(&b':') || s.starts_with(r"\\"));
    std::path::PathBuf::from(moved.unwrap_or_else(|| format!(r"{}\Downloads", std::env::var("USERPROFILE").unwrap_or_default())))
}

/// Your AppData\\Roaming folder, as this program was told (the environment), or where Windows puts it
pub fn roaming() -> std::path::PathBuf {
    std::env::var_os("APPDATA").map(std::path::PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| std::path::PathBuf::from(format!(r"{}\AppData\Roaming", std::env::var("USERPROFILE").unwrap_or_default())))
}

/// Your AppData\Local folder, as this program was told (the environment), or where Windows puts it
pub fn local() -> std::path::PathBuf {
    std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| std::path::PathBuf::from(format!(r"{}\AppData\Local", std::env::var("USERPROFILE").unwrap_or_default())))
}

/// Your AppData\\LocalLow folder
pub fn local_low() -> std::path::PathBuf {
    std::path::PathBuf::from(format!(r"{}\AppData\LocalLow", std::env::var("USERPROFILE").unwrap_or_default()))
}

/// Your Music folder, where you may have moved it (read from the registry, not through the shell)
pub fn music() -> std::path::PathBuf {
    let moved = Key::open(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders")
        .and_then(|k| k.values().into_iter().find(|(n, _, _)| n.eq_ignore_ascii_case("My Music")))
        .and_then(|(_, ty, d)| reg_text(ty, &d))
        .map(|s| expand(&s))
        .filter(|s| s.as_bytes().get(1) == Some(&b':') || s.starts_with(r"\\"));
    std::path::PathBuf::from(moved.unwrap_or_else(|| format!(r"{}\Music", std::env::var("USERPROFILE").unwrap_or_default())))
}

/// pg_core::own_elsewhere as folders that are there: (folder, may write)
pub fn own_elsewhere(exe: &str) -> Vec<(String, bool)> {
    pg_core::own_elsewhere(exe)
        .iter()
        .map(|(f, w)| (if *f == "Music" { music().to_string_lossy().into_owned() } else { f.to_string() }, *w))
        .filter(|(f, _)| std::path::Path::new(f).is_dir())
        .collect()
}

/// pg_core::DRIVER_CACHES that are there and whose permissions you may change (the container is given them by
/// changing who may use them)
pub fn driver_caches() -> Vec<String> {
    paths_of(pg_core::DRIVER_CACHES).into_iter().filter(|f| std::path::Path::new(f).is_dir() && changeable(f)).collect()
}

/// pg_core::SHARED_READ as paths, there or not (a refusal of one is no news either way)
pub fn shared_read_all() -> Vec<String> {
    paths_of(pg_core::SHARED_READ)
}

/// pg_core::SHARED_READ that are there and whose permissions you may change: readable in every container
pub fn shared_read() -> Vec<String> {
    shared_read_all().into_iter().filter(|f| std::path::Path::new(f).is_dir() && changeable(f)).collect()
}

fn paths_of(list: &[(Option<pg_core::AppData>, &str)]) -> Vec<String> {
    let data = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into());
    list.iter()
        .map(|(at, n)| match at {
            Some(a) => appdata(&[(*a, n)]).remove(0),
            None => n.replace("%ProgramData%", &data),
        })
        .collect()
}

/// Your user folder, ProgramData and the folder all users share, as this computer has them
pub fn roots() -> pg_core::Roots {
    let env = |k: &str, or: &str| std::env::var(k).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| or.to_string());
    pg_core::Roots { profile: env("USERPROFILE", ""), program_data: env("ProgramData", r"C:\ProgramData"), public: env("PUBLIC", r"C:\Users\Public") }
}

/// The names a program's own folders go by (pg_core::own_names), from its path and its maker
pub fn own_names_of(exe: &str) -> Vec<String> {
    pg_core::own_names(exe, &company(exe), &roots().profile)
}

/// Whether a folder PrismGuard found to be a program's own (pg_core::Refusal::Own) can be allowed to it: it is
/// there, you may change who uses it, and no protected place is in it or around it
pub fn learnable(dir: &str, places: &[pg_core::Place]) -> bool {
    let low = |s: &str| s.trim_end_matches('\\').to_lowercase();
    let inside = |a: &str, b: &str| {
        let (a, b) = (low(a), low(b));
        a == b || a.strip_prefix(&b).is_some_and(|r| r.starts_with('\\'))
    };
    // also what was learned before another program's secrets were kept out (pg_core::holds_secrets)
    std::path::Path::new(dir).is_dir() && !pg_core::holds_secrets(dir, &roots()) && changeable(dir) && !places.iter().any(|p| inside(&p.path, dir) || inside(dir, &p.path))
}

/// Whether you may change who may use a file or folder (open it for changing its permissions): a container is
/// given a folder that way, so one you may not change can't be given (Windows' folders in ProgramData)
pub fn changeable(path: &str) -> bool {
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
    const WRITE_DAC: u32 = 0x0004_0000;
    let w = wide(path);
    // SAFETY: a documented call with a valid, NUL-ended path; the handle is closed at once
    unsafe {
        let h = CreateFileW(w.as_ptr(), WRITE_DAC, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, std::ptr::null(), OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, std::ptr::null_mut());
        if h == INVALID_HANDLE_VALUE {
            return false;
        }
        CloseHandle(h);
        true
    }
}

fn appdata(list: &[(pg_core::AppData, &str)]) -> Vec<String> {
    let (r, l, ll) = (roaming(), local(), local_low());
    let mut v = vec![];
    for (at, n) in list {
        let base = match at {
            pg_core::AppData::Local => &l,
            pg_core::AppData::LocalLow => &ll,
            pg_core::AppData::Roaming => &r,
        };
        match n.strip_suffix('*') {
            Some(start) => v.extend(starting(base, start)),
            None => v.push(base.join(n).to_string_lossy().into_owned()),
        }
    }
    v
}

/// The folders in `dir` whose names start with `start`. Windows is given the pattern and answers with only those
/// names, so the names of the other folders there are never read.
pub(crate) fn starting(dir: &std::path::Path, start: &str) -> Vec<String> {
    use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FindClose, FindExInfoBasic, FindExSearchLimitToDirectories, FindFirstFileExW, FindNextFileW, WIN32_FIND_DATAW};
    if start.is_empty() || start.contains(['*', '?', '\\', '/']) {
        return vec![];
    }
    let pattern = wide(&dir.join(format!("{start}*")).to_string_lossy());
    let mut out = vec![];
    // SAFETY: a NUL-terminated pattern and a find structure of our own; the handle is closed
    unsafe {
        let mut d: WIN32_FIND_DATAW = std::mem::zeroed();
        let h = FindFirstFileExW(pattern.as_ptr(), FindExInfoBasic, (&mut d as *mut WIN32_FIND_DATAW).cast(), FindExSearchLimitToDirectories, std::ptr::null(), 0);
        if h == INVALID_HANDLE_VALUE {
            return out;
        }
        loop {
            let n = d.cFileName.iter().position(|&c| c == 0).unwrap_or(d.cFileName.len());
            let name = String::from_utf16_lossy(&d.cFileName[..n]);
            if d.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0 && name.to_lowercase().starts_with(&start.to_lowercase()) {
                out.push(dir.join(&name).to_string_lossy().into_owned());
            }
            if FindNextFileW(h, &mut d) == 0 {
                break;
            }
        }
        FindClose(h);
    }
    out.sort();
    out
}

/// The program's own settings folders (pg_core::own_settings), here or not yet
pub fn own_settings(exe: &str) -> Vec<String> {
    appdata(pg_core::own_settings(exe))
}

/// Folders inside them that stay closed to it (pg_core::own_closed)
pub fn own_closed(exe: &str) -> Vec<String> {
    appdata(pg_core::own_closed(exe))
}

/// The folders this chat program keeps its chat history in that are here (pg_core::chat_folders)
pub fn chat_data(exe: &str) -> Vec<String> {
    let names = pg_core::chat_folders(exe);
    if names.is_empty() {
        return vec![];
    }
    let docs = documents();
    names.iter().map(|n| docs.join(n)).filter(|p| p.is_dir()).map(|p| p.to_string_lossy().into_owned()).collect()
}

/// What a chat program may use from the start: its chat history (chat_data) and your 下载 folder, where the files
/// you send and receive usually are; nothing for other programs
pub fn chat_defaults(exe: &str) -> Vec<String> {
    if !pg_core::chat_program(exe) {
        return vec![];
    }
    let mut v = chat_data(exe);
    let d = downloads();
    if d.is_dir() {
        v.push(d.to_string_lossy().into_owned());
    }
    v
}

// ---- programs that start with Windows ----
