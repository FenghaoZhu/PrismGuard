//! What the parts of PrismGuard that run as an administrator or as SYSTEM go by: the computer's own folders as
//! Windows keeps them (not the environment: your own environment variables reach a program you start elevated, so
//! ProgramFiles set by any program of yours would move where PrismGuard puts its system copies), files written
//! only when they are what they say they are (no link to another file), and DLLs taken from System32 first.

use crate::{Key, reg_text, wide};
use std::path::PathBuf;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE;

/// The drive Windows is on (C:), from Windows itself
pub fn system_drive() -> String {
    let mut buf = [0u16; 260];
    // SAFETY: the buffer is as long as we say
    let n = unsafe { windows_sys::Win32::System::SystemInformation::GetSystemWindowsDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    let dir = String::from_utf16_lossy(&buf[..n.min(buf.len())]);
    match dir.as_bytes() {
        [d, b':', ..] if d.is_ascii_alphabetic() => dir[..2].to_string(),
        _ => "C:".into(),
    }
}

/// A value of HKLM, with %SystemDrive% put in (the only variable these values hold); None unless it is a full path on
/// a drive
fn machine_path(key: &str, name: &str) -> Option<PathBuf> {
    let k = Key::open(HKEY_LOCAL_MACHINE, key)?;
    let (_, ty, data) = k.values().into_iter().find(|(n, _, _)| n.eq_ignore_ascii_case(name))?;
    let text = reg_text(ty, &data)?;
    let low = text.to_lowercase();
    let text = match low.find("%systemdrive%") {
        Some(i) => format!("{}{}{}", &text[..i], system_drive(), &text[i + "%systemdrive%".len()..]),
        None => text,
    };
    let b = text.as_bytes();
    (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\' && !text.contains('%') && !text.contains("..")).then(|| PathBuf::from(text))
}

/// C:\Program Files
pub fn program_files() -> PathBuf {
    machine_path(r"SOFTWARE\Microsoft\Windows\CurrentVersion", "ProgramFilesDir").unwrap_or_else(|| PathBuf::from(format!(r"{}\Program Files", system_drive())))
}

/// C:\ProgramData
pub fn program_data() -> PathBuf {
    machine_path(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList", "ProgramData").unwrap_or_else(|| PathBuf::from(format!(r"{}\ProgramData", system_drive())))
}

/// C:\Users\Public
pub fn public() -> PathBuf {
    machine_path(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList", "Public").unwrap_or_else(|| PathBuf::from(format!(r"{}\Users\Public", system_drive())))
}

/// A path as Windows' final names come back: no \\?\ in front, lower case
fn plain(p: &str) -> String {
    let p = p.strip_prefix(r"\\?\UNC\").map(|r| format!(r"\\{r}")).unwrap_or_else(|| p.strip_prefix(r"\\?\").unwrap_or(p).to_string());
    p.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

/// Writes `text` into a file someone else made for it (the window, for the elevated copy's answer), only if it is a
/// plain file: not a link to another file (a hard link shares its contents, a symbolic link or a junction on the way
/// leads elsewhere), so that what an administrator writes can't be steered into a file of Windows'
pub fn write_existing(path: &std::path::Path, text: &str) -> Result<(), String> {
    let w = wide(&path.to_string_lossy());
    // SAFETY: documented calls on a handle opened here and closed at the end; buffers as long as we say
    unsafe {
        let h = CreateFileW(w.as_ptr(), FILE_GENERIC_WRITE | FILE_READ_ATTRIBUTES, 0, std::ptr::null(), OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT, std::ptr::null_mut());
        if h == INVALID_HANDLE_VALUE {
            return Err(format!("{}: error {}", path.display(), GetLastError()));
        }
        let r = (|| {
            let mut info: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
            if GetFileInformationByHandle(h, &mut info) == 0 {
                return Err("no file information".to_string());
            }
            if info.dwFileAttributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY) != 0 || info.nNumberOfLinks != 1 {
                return Err(format!("{}: not a plain file", path.display()));
            }
            let mut buf = vec![0u16; 1024];
            let n = GetFinalPathNameByHandleW(h, buf.as_mut_ptr(), buf.len() as u32, 0) as usize;
            if n == 0 || n >= buf.len() || plain(&String::from_utf16_lossy(&buf[..n])) != plain(&path.to_string_lossy()) {
                return Err(format!("{}: leads elsewhere", path.display()));
            }
            let bytes = text.as_bytes();
            let mut done = 0u32;
            if SetEndOfFile(h) == 0 || WriteFile(h, bytes.as_ptr(), bytes.len() as u32, &mut done, std::ptr::null_mut()) == 0 {
                return Err(format!("{}: error {}", path.display(), GetLastError()));
            }
            Ok(())
        })();
        CloseHandle(h);
        r
    }
}

/// DLLs this process loads by name from now on come from System32 before its own folder (where a DLL put beside
/// the program, in 下载 say, would otherwise be taken), and never from another computer or from a file marked
/// as downloaded by a sandboxed program (low integrity). The DLLs a program needs to start are taken from System32
/// by the way it is linked (/DEPENDENTLOADFLAG, tools/release.py).
pub fn harden() {
    use windows_sys::Win32::System::Threading::{ProcessImageLoadPolicy, SetProcessMitigationPolicy};
    // PROCESS_MITIGATION_IMAGE_LOAD_POLICY: NoRemoteImages | NoLowMandatoryLabelImages | PreferSystem32Images
    let flags: u32 = 0b111;
    // SAFETY: a documented call with a u32, the layout of that structure
    unsafe { SetProcessMitigationPolicy(ProcessImageLoadPolicy, (&raw const flags).cast(), size_of::<u32>()) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn machine_folders_come_from_windows() {
        let pf = program_files();
        assert!(pf.is_absolute() && pf.is_dir(), "{}", pf.display());
        // ProfileList holds %SystemDrive%\ProgramData: put in from Windows, not from the environment
        let data = program_data();
        assert!(data.is_dir() && public().is_dir());
        assert!(data.to_string_lossy().starts_with(&system_drive()), "{}", data.display());
    }

    #[test]
    fn only_plain_files_are_written() {
        let dir = std::env::temp_dir().join(format!("pg-safe-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.txt"), dir.join("b.txt"));
        std::fs::write(&a, "old").unwrap();
        write_existing(&a, "why").unwrap();
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "why");
        // a hard link to it: refused, and the file it shares is untouched
        std::fs::hard_link(&a, &b).unwrap();
        assert!(write_existing(&b, "steered").is_err());
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "why");
        assert!(write_existing(&dir.join("missing.txt"), "x").is_err(), "it is never made here");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
