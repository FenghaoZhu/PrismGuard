//! Where the window finds programs to choose from, without Windows' file dialog. That dialog (and anything else that
//! goes through the Windows shell) reads each folder's desktop.ini for its display name and icon; those files can
//! name what is installed, so PrismGuard doesn't open them. Here a folder is only listed (its entries' names and
//! attributes, which doesn't open any file in it), and a shortcut is read as the file it is: the .lnk format is
//! public ([MS-SHLLINK]), and the target's path is written in it.

use std::path::{Path, PathBuf};

/// A program as offered in the list
#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub name: String,
    pub exe: String,
}

fn u16_at(d: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(d.get(o..o + 2)?.try_into().ok()?))
}

fn u32_at(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?))
}

/// A NUL-ended UTF-16 string at `o`
fn wide_at(d: &[u8], o: usize) -> Option<String> {
    let w: Vec<u16> = d.get(o..)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
    Some(String::from_utf16_lossy(&w))
}

/// A NUL-ended string in the computer's ANSI code page at `o`
fn ansi_at(d: &[u8], o: usize) -> Option<String> {
    let b: Vec<u8> = d.get(o..)?.iter().copied().take_while(|&c| c != 0).collect();
    if b.is_ascii() {
        return Some(String::from_utf8_lossy(&b).into_owned());
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Globalization::{CP_ACP, MultiByteToWideChar};
        let mut w = vec![0u16; b.len() + 1];
        // SAFETY: both lengths are given
        let n = unsafe { MultiByteToWideChar(CP_ACP, 0, b.as_ptr(), b.len() as i32, w.as_mut_ptr(), w.len() as i32) };
        return (n > 0).then(|| String::from_utf16_lossy(&w[..n as usize]));
    }
    #[allow(unreachable_code)]
    None
}

/// What a shortcut starts: its target and its arguments
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lnk {
    pub target: String,
    pub args: String,
}

const HAS_ID_LIST: u32 = 0x1;
const HAS_LINK_INFO: u32 = 0x2;
const HAS_NAME: u32 = 0x4;
const HAS_RELATIVE_PATH: u32 = 0x8;
const HAS_WORKING_DIR: u32 = 0x10;
const HAS_ARGUMENTS: u32 = 0x20;
const HAS_ICON_LOCATION: u32 = 0x40;
const IS_UNICODE: u32 = 0x80;
const HAS_EXP_STRING: u32 = 0x200;
const CLSID: [u8; 16] = [0x01, 0x14, 0x02, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];

/// The target path written in a shortcut file's bytes ([MS-SHLLINK] 2.1–2.5): the environment-variable form if there
/// is one (expanded), else the local base path and the common path suffix of the LinkInfo; and its arguments
pub fn lnk_of(d: &[u8]) -> Option<Lnk> {
    if u32_at(d, 0)? != 0x4C || d.get(4..20)? != CLSID {
        return None;
    }
    let flags = u32_at(d, 20)?;
    let mut at = 0x4C;
    if flags & HAS_ID_LIST != 0 {
        at += 2 + u16_at(d, at)? as usize;
    }
    let mut from_info = None;
    if flags & HAS_LINK_INFO != 0 {
        let size = u32_at(d, at)? as usize;
        let header = u32_at(d, at + 4)? as usize;
        let info_flags = u32_at(d, at + 8)?;
        if info_flags & 1 != 0 {
            let base_off = u32_at(d, at + 16)? as usize;
            let suffix_off = u32_at(d, at + 24)? as usize;
            let (base, suffix) = if header >= 0x24 {
                let (bu, su) = (u32_at(d, at + 28)? as usize, u32_at(d, at + 32)? as usize);
                (wide_at(d, at + bu), if su > 0 { wide_at(d, at + su) } else { Some(String::new()) })
            } else {
                (ansi_at(d, at + base_off), ansi_at(d, at + suffix_off))
            };
            if let Some(b) = base {
                let s = suffix.unwrap_or_default();
                from_info = Some(if s.is_empty() || b.ends_with('\\') { format!("{b}{s}") } else { format!(r"{b}\{s}") });
            }
        }
        at += size;
    }
    // StringData: counted strings, UTF-16 when IsUnicode
    let mut args = String::new();
    for f in [HAS_NAME, HAS_RELATIVE_PATH, HAS_WORKING_DIR, HAS_ARGUMENTS, HAS_ICON_LOCATION] {
        if flags & f != 0 {
            let n = u16_at(d, at)? as usize;
            let bytes = if flags & IS_UNICODE != 0 { n * 2 } else { n };
            if f == HAS_ARGUMENTS {
                let s = d.get(at + 2..at + 2 + bytes)?;
                args = if flags & IS_UNICODE != 0 { String::from_utf16_lossy(&s.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()) } else { String::from_utf8_lossy(s).into_owned() };
            }
            at += 2 + bytes;
        }
    }
    // ExtraData blocks: the environment-variable form of the target (0xA0000001) wins, as Windows uses it
    while let Some(size) = u32_at(d, at).map(|s| s as usize).filter(|&s| s >= 8) {
        if u32_at(d, at + 4)? == 0xA000_0001 && size >= 0x314 {
            if let Some(t) = wide_at(d, at + 0x10C).filter(|t| !t.is_empty()) {
                return Some(Lnk { target: crate::expand(&t), args });
            }
        }
        at += size;
    }
    from_info.map(|target| Lnk { target, args })
}

pub fn lnk_target_of(d: &[u8]) -> Option<String> {
    lnk_of(d).map(|l| l.target)
}

pub fn read_lnk(file: &Path) -> Option<Lnk> {
    let d = std::fs::read(file).ok()?;
    if d.len() > 1 << 20 {
        return None;
    }
    lnk_of(&d)
}

pub fn lnk_target(file: &Path) -> Option<String> {
    read_lnk(file).map(|l| l.target)
}

/// A shortcut file's bytes, written without the Windows shell: the target as a local path (LinkInfo), and the
/// working folder, arguments, description and icon as strings ([MS-SHLLINK])
pub fn make_lnk(target: &str, args: &str, dir: &str, description: &str, icon: &str) -> Vec<u8> {
    let mut d = vec![];
    d.extend(0x4Cu32.to_le_bytes());
    d.extend(CLSID);
    let strings = [(HAS_NAME, description), (HAS_WORKING_DIR, dir), (HAS_ARGUMENTS, args), (HAS_ICON_LOCATION, icon)];
    // HasExpString: the target also in an EnvironmentVariableDataBlock, which the shell reads first when it loads one
    let flags = strings.iter().filter(|(_, s)| !s.is_empty()).fold(HAS_LINK_INFO | IS_UNICODE | HAS_EXP_STRING, |f, (b, _)| f | b);
    d.extend(flags.to_le_bytes());
    d.extend(0x80u32.to_le_bytes()); // FILE_ATTRIBUTE_NORMAL
    d.resize(0x3C, 0); // three FILETIMEs, the file size and the icon index stay 0
    d.extend(1u32.to_le_bytes()); // SW_SHOWNORMAL
    d.resize(0x4C, 0);
    // LinkInfo: a VolumeID for a fixed drive, the path in ANSI ('?' for what it can't hold) and in UTF-16
    let mut info = vec![0u8; 0x24];
    let vol_off = info.len();
    info.extend([0x11, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0x10, 0, 0, 0, 0]);
    let base_off = info.len();
    info.extend(target.chars().map(|c| if c.is_ascii() { c as u8 } else { b'?' }));
    info.push(0);
    let suffix_off = info.len();
    info.push(0);
    let bu = info.len();
    info.extend(target.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    let su = info.len();
    info.extend([0, 0]);
    let size = info.len() as u32;
    for (o, v) in [(0, size), (4, 0x24), (8, 1), (12, vol_off as u32), (16, base_off as u32), (20, 0), (24, suffix_off as u32), (28, bu as u32), (32, su as u32)] {
        info[o..o + 4].copy_from_slice(&v.to_le_bytes());
    }
    d.extend(info);
    for (_, s) in strings.iter().filter(|(_, s)| !s.is_empty()) {
        let w: Vec<u16> = s.encode_utf16().collect();
        d.extend((w.len() as u16).to_le_bytes());
        d.extend(w.iter().flat_map(|c| c.to_le_bytes()));
    }
    let mut b = vec![0u8; 0x314];
    b[0..4].copy_from_slice(&0x314u32.to_le_bytes());
    b[4..8].copy_from_slice(&0xA000_0001u32.to_le_bytes());
    for (i, c) in target.chars().take(259).enumerate() {
        b[8 + i] = if c.is_ascii() { c as u8 } else { b'?' };
    }
    for (i, c) in target.encode_utf16().take(259).enumerate() {
        b[0x10C + i * 2..][..2].copy_from_slice(&c.to_le_bytes());
    }
    d.extend(b);
    d.extend(0u32.to_le_bytes());
    d
}

const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;

/// A folder's entries: sub-folders and files, by name, without hidden and system ones (desktop.ini is both), sorted.
/// Only the folder is listed; none of the files in it is opened.
pub fn list(dir: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    use std::os::windows::fs::MetadataExt;
    let (mut dirs, mut files) = (vec![], vec![]);
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        // the attributes come with the folder listing (FindNextFile); the file isn't opened for them
        let Ok(m) = e.metadata() else { continue };
        if m.file_attributes() & HIDDEN_OR_SYSTEM != 0 {
            continue;
        }
        if m.is_dir() { dirs.push(e.path()) } else { files.push(e.path()) }
    }
    let key = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    dirs.sort_by_key(key);
    files.sort_by_key(key);
    (dirs, files)
}

fn is_exe(p: &str) -> bool {
    p.to_lowercase().ends_with(".exe")
}

/// Shortcuts not worth offering: uninstallers, help and web links
fn not_a_program(name: &str, exe: &str) -> bool {
    let (n, e) = (name.to_lowercase(), crate::ifeo::key_name(exe));
    ["uninstall", "卸载", "unins0", "readme", "help"].iter().any(|w| n.contains(w) || e.starts_with(w)) || e == "msiexec.exe"
}

/// The programs in the Start menu (yours and everyone's), by the shortcut's name; shortcuts are read as files
pub fn start_menu() -> Vec<Program> {
    let env = |v: &str| PathBuf::from(std::env::var_os(v).unwrap_or_default());
    let roots = [env("APPDATA").join(r"Microsoft\Windows\Start Menu\Programs"), env("ProgramData").join(r"Microsoft\Windows\Start Menu\Programs")];
    let mut out: Vec<Program> = vec![];
    fn walk(dir: &Path, depth: u32, out: &mut Vec<Program>) {
        let (dirs, files) = list(dir);
        for f in files {
            if !f.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
                continue;
            }
            let Some(exe) = lnk_target(&f).filter(|t| is_exe(t)) else { continue };
            let name = f.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            if not_a_program(&name, &exe) || out.iter().any(|p| p.exe.eq_ignore_ascii_case(&exe)) {
                continue;
            }
            out.push(Program { name, exe });
        }
        if depth < 3 {
            for d in dirs {
                walk(&d, depth + 1, out);
            }
        }
    }
    for r in roots {
        walk(&r, 0, &mut out);
    }
    out.retain(|p| Path::new(&p.exe).is_file() && !crate::ifeo::ours(&p.exe));
    out.sort_by_key(|p| p.name.to_lowercase());
    out
}

/// Programs running in this session that this user can name: not Windows' own, not PrismGuard's, each once
pub fn running() -> Vec<Program> {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    let me = crate::session_of(std::process::id());
    let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase();
    let mut out: Vec<Program> = vec![];
    // SAFETY: a snapshot handle, closed at the end; the entry's size is set before use
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            return out;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            let pid = e.th32ProcessID;
            if pid > 4 && crate::session_of(pid) == me
                && let Some(exe) = crate::exe_of(pid)
                && !exe.to_lowercase().starts_with(&format!("{windir}\\"))
                && !crate::ifeo::ours(&exe)
                && !out.iter().any(|p| p.exe.eq_ignore_ascii_case(&exe))
            {
                out.push(Program { name: crate::describe(&exe), exe });
            }
            ok = Process32NextW(snap, &mut e) != 0;
        }
        windows_sys::Win32::Foundation::CloseHandle(snap);
    }
    out.sort_by_key(|p| p.name.to_lowercase());
    out
}

/// Folders to start browsing from: the drives, and where programs are usually installed
pub fn places() -> Vec<PathBuf> {
    let mut v = vec![];
    for var in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(p) = std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_dir()) {
            v.push(p);
        }
    }
    let mine = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Programs");
    if mine.is_dir() {
        v.push(mine);
    }
    // SAFETY: documented call
    let drives = unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() };
    for i in 0..26 {
        if drives & (1 << i) != 0 {
            v.push(PathBuf::from(format!("{}:\\", (b'A' + i as u8) as char)));
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shortcut's bytes the way Windows writes one: header, no ID list, a LinkInfo with a local path, a relative path
    fn made_up_lnk(base: &str, unicode: bool, env_target: Option<&str>) -> Vec<u8> {
        let mut d = vec![];
        d.extend(0x4Cu32.to_le_bytes());
        d.extend([0x01, 0x14, 0x02, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
        let flags: u32 = 0x2 | 0x8 | 0x80 | if env_target.is_some() { 0x200 } else { 0 };
        d.extend(flags.to_le_bytes());
        d.resize(0x4C, 0);
        // LinkInfo
        let header: u32 = if unicode { 0x24 } else { 0x1C };
        let mut info = vec![0u8; header as usize];
        let volume = vec![0x11u8, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0x10, 0, 0, 0, 0];
        let vol_off = info.len();
        info.extend(&volume);
        let base_off = info.len();
        info.extend(base.bytes().filter(u8::is_ascii));
        info.push(0);
        let suffix_off = info.len();
        info.push(0);
        let (mut bu, mut su) = (0, 0);
        if unicode {
            bu = info.len();
            info.extend(base.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
            su = info.len();
            info.extend([0, 0]);
        }
        let size = info.len() as u32;
        info[0..4].copy_from_slice(&size.to_le_bytes());
        info[4..8].copy_from_slice(&header.to_le_bytes());
        info[8..12].copy_from_slice(&1u32.to_le_bytes());
        info[12..16].copy_from_slice(&(vol_off as u32).to_le_bytes());
        info[16..20].copy_from_slice(&(base_off as u32).to_le_bytes());
        info[24..28].copy_from_slice(&(suffix_off as u32).to_le_bytes());
        if unicode {
            info[28..32].copy_from_slice(&(bu as u32).to_le_bytes());
            info[32..36].copy_from_slice(&(su as u32).to_le_bytes());
        }
        d.extend(info);
        // relative path (StringData, UTF-16)
        let rel: Vec<u16> = r"..\Demo\demo.exe".encode_utf16().collect();
        d.extend((rel.len() as u16).to_le_bytes());
        d.extend(rel.iter().flat_map(|c| c.to_le_bytes()));
        if let Some(t) = env_target {
            let mut b = vec![0u8; 0x314];
            b[0..4].copy_from_slice(&0x314u32.to_le_bytes());
            b[4..8].copy_from_slice(&0xA000_0001u32.to_le_bytes());
            for (i, c) in t.encode_utf16().enumerate() {
                b[0x10C + i * 2..][..2].copy_from_slice(&c.to_le_bytes());
            }
            d.extend(b);
        }
        d.extend(0u32.to_le_bytes());
        d
    }

    #[test]
    fn shortcut_targets() {
        assert_eq!(lnk_target_of(&made_up_lnk(r"C:\Program Files\示例网盘\示例网盘.exe", true, None)).as_deref(), Some(r"C:\Program Files\示例网盘\示例网盘.exe"));
        assert_eq!(lnk_target_of(&made_up_lnk(r"C:\Demo\demo.exe", false, None)).as_deref(), Some(r"C:\Demo\demo.exe"), "the ANSI form");
        let windir = std::env::var("SystemRoot").unwrap();
        assert_eq!(lnk_target_of(&made_up_lnk(r"C:\Demo\demo.exe", true, Some(r"%SystemRoot%\notepad.exe"))), Some(format!(r"{windir}\notepad.exe")), "the environment form wins");
        assert_eq!(lnk_target_of(b"not a shortcut"), None);
        assert_eq!(lnk_target_of(&[]), None);
    }

    /// A shortcut Windows itself made (through the shell's own IShellLink, in a scratch folder) is read the same way
    ///
    /// Not run with the others: the shell looks paths up in its folder tree, which opens the desktop.ini of Desktop,
    /// Documents, Downloads, Pictures and Videos of whoever runs it (seen in Flare's records). Run it by hand on a
    /// test computer: cargo test -p pg-win -- --ignored
    #[test]
    #[ignore = "the shell opens your folders' desktop.ini"]
    fn a_shortcut_windows_made() {
        use windows::Win32::System::Com::*;
        use windows::Win32::UI::Shell::*;
        use windows::core::{HSTRING, Interface};
        let dir = std::env::temp_dir().join(format!("pg-lnk-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("示例.lnk");
        let target = format!(r"{}\explorer.exe", std::env::var("SystemRoot").unwrap());
        // SAFETY: COM objects we create on this thread
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            link.SetPath(&HSTRING::from(target.as_str())).unwrap();
            link.cast::<IPersistFile>().unwrap().Save(&HSTRING::from(file.as_os_str()), true).unwrap();
        }
        assert_eq!(lnk_target(&file).map(|s| s.to_lowercase()), Some(target.to_lowercase()));
        let (dirs, files) = list(&dir);
        assert!(dirs.is_empty() && files == vec![file.clone()]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A shortcut PrismGuard writes is read back by itself, and by Windows' shell the same way (checked in a scratch
    /// folder with the shell's own IShellLink, only in this test)
    ///
    /// Not run with the others: the shell looks paths up in its folder tree, which opens the desktop.ini of Desktop,
    /// Documents, Downloads, Pictures and Videos of whoever runs it (seen in Flare's records). Run it by hand on a
    /// test computer: cargo test -p pg-win -- --ignored
    #[test]
    #[ignore = "the shell opens your folders' desktop.ini"]
    fn shortcuts_written_without_the_shell() {
        use windows::Win32::System::Com::*;
        use windows::Win32::UI::Shell::*;
        use windows::core::{HSTRING, Interface};
        let target = r"C:\Program Files\示例网盘\示例网盘.exe";
        let d = make_lnk(r"C:\Users\example\PrismGuard\PrismGuardRun.exe", &format!("\"{target}\""), r"C:\Program Files\示例网盘", "在 PrismGuard 的保护下启动", target);
        assert_eq!(lnk_of(&d), Some(Lnk { target: r"C:\Users\example\PrismGuard\PrismGuardRun.exe".into(), args: format!("\"{target}\"") }));
        let dir = std::env::temp_dir().join(format!("pg-lnk-write-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("示例.lnk");
        let explorer = format!(r"{}\explorer.exe", std::env::var("SystemRoot").unwrap());
        std::fs::write(&file, make_lnk(&explorer, "/e,C:\\", "C:\\", "", "")).unwrap();
        // SAFETY: COM objects we create on this thread
        let (path, args) = unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            link.cast::<IPersistFile>().unwrap().Load(&HSTRING::from(file.as_os_str()), STGM_READ).unwrap();
            let mut p = [0u16; 1024];
            // SLGP_RAWPATH: the stored target; the shell makes its item list only when the shortcut is used (opening one
            // that this function writes was tried by hand: Windows starts the target with the arguments)
            link.GetPath(&mut p, std::ptr::null_mut(), 4).unwrap();
            let mut a = [0u16; 1024];
            link.GetArguments(&mut a).unwrap();
            let s = |b: &[u16]| String::from_utf16_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())]);
            (s(&p), s(&a))
        };
        assert_eq!(path.to_lowercase(), explorer.to_lowercase());
        assert_eq!(args, "/e,C:\\");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn hidden_and_system_entries_are_left_out() {
        use std::os::windows::ffi::OsStrExt;
        let dir = std::env::temp_dir().join(format!("pg-list-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("子文件夹")).unwrap();
        std::fs::write(dir.join("b.exe"), b"").unwrap();
        std::fs::write(dir.join("desktop.ini"), b"").unwrap();
        let w: Vec<u16> = dir.join("desktop.ini").as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: a NUL-terminated path; hidden + system, as Windows marks desktop.ini
        unsafe { windows_sys::Win32::Storage::FileSystem::SetFileAttributesW(w.as_ptr(), 0x2 | 0x4) };
        let (dirs, files) = list(&dir);
        assert_eq!(dirs, vec![dir.join("子文件夹")]);
        assert_eq!(files, vec![dir.join("b.exe")]);
        unsafe { windows_sys::Win32::Storage::FileSystem::SetFileAttributesW(w.as_ptr(), 0x80) };
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn not_programs() {
        assert!(not_a_program("卸载 示例网盘", r"C:\Demo\uninst.exe"));
        assert!(not_a_program("示例", r"C:\Demo\unins000.exe"));
        assert!(!not_a_program("示例网盘", r"C:\Demo\示例网盘.exe"));
    }
}
