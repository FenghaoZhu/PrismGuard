//! Program files: the names people know them by, their maker, waiting updates, whether one is built on Chromium.

use crate::{expand, from_wide, own_closed, wide};
use std::collections::HashMap;
use std::sync::Mutex;
use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};

static NAMES: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

/// The name people know a program by: the description in its version information, else the file name without ".exe"
pub fn describe(exe: &str) -> String {
    let key = exe.to_lowercase();
    if let Some(n) = NAMES.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert_with(HashMap::new).get(&key) {
        return n.clone();
    }
    let stem = exe.rsplit(['\\', '/']).next().unwrap_or(exe);
    let stem = stem.strip_suffix(".exe").or_else(|| stem.strip_suffix(".EXE")).unwrap_or(stem).to_string();
    let name = version_text(exe, "FileDescription").filter(|d| !d.trim().is_empty() && d.len() < 80).map(|d| d.trim().to_string()).unwrap_or(stem);
    let mut g = NAMES.lock().unwrap_or_else(|p| p.into_inner());
    let m = g.get_or_insert_with(HashMap::new);
    if m.len() > 4096 {
        m.clear();
    }
    m.insert(key, name.clone());
    name
}

/// One string from a file's version information, in the file's own language
pub fn version_text(file: &str, field: &str) -> Option<String> {
    let f = wide(file);
    // SAFETY: buffers sized as Windows reports; pointers from VerQueryValueW point into `data`
    unsafe {
        let size = GetFileVersionInfoSizeW(f.as_ptr(), std::ptr::null_mut());
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(f.as_ptr(), 0, size, data.as_mut_ptr() as _) == 0 {
            return None;
        }
        let mut p: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut n = 0u32;
        let mut langs = vec![];
        if VerQueryValueW(data.as_ptr() as _, wide(r"\VarFileInfo\Translation").as_ptr(), &mut p, &mut n) != 0 && n >= 4 {
            let t = std::slice::from_raw_parts(p as *const u16, (n / 2) as usize);
            for c in t.chunks(2) {
                langs.push(format!("{:04x}{:04x}", c[0], c[1]));
            }
        }
        langs.extend(["040904b0".into(), "080404b0".into(), "040904e4".into()]);
        for l in langs {
            let q = wide(&format!(r"\StringFileInfo\{l}\{field}"));
            if VerQueryValueW(data.as_ptr() as _, q.as_ptr(), &mut p, &mut n) != 0 && n > 1 {
                return Some(from_wide(p as *const u16));
            }
        }
        None
    }
}

/// The program a command line starts: the quoted part, else up to ".exe", with %VARIABLES% filled in
pub fn exe_in(command: &str) -> String {
    let c = command.trim();
    let raw = if let Some(rest) = c.strip_prefix('"') {
        rest.split('"').next().unwrap_or(rest).to_string()
    } else {
        let low = c.to_lowercase();
        match low.find(".exe") {
            Some(i) => c[..i + 4].to_string(),
            None => c.split(' ').next().unwrap_or(c).to_string(),
        }
    };
    expand(&raw)
}

// ---- registry ----

/// The maker named in a program file's version information ("Tencent", "NetEase (Hangzhou) Network Co., Ltd.")
pub fn company(exe: &str) -> String {
    version_text(exe, "CompanyName").unwrap_or_default()
}

/// A newer version the program downloaded for itself into a folder it is kept out of (pg_core::own_closed), which
/// it can't install while protected: (the version installed, the one waiting). Only Weixin keeps one there, a
/// folder per version in "download"; the version installed is the newest folder named like one beside it. Only
/// folder names are read.
pub fn waiting_update(exe: &str) -> Option<(String, String)> {
    let closed = own_closed(exe).into_iter().next()?;
    newer(std::path::Path::new(exe).parent()?, &std::path::Path::new(&closed).join("download"))
}

pub(crate) fn newer(installed: &std::path::Path, downloads: &std::path::Path) -> Option<(String, String)> {
    let version = |n: &str| n.split('.').map(|p| p.parse::<u32>().ok()).collect::<Option<Vec<u32>>>().filter(|v| v.len() >= 2);
    let newest = |dir: &std::path::Path| std::fs::read_dir(dir).ok()?.flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| version(n).is_some()).max_by_key(|n| version(n));
    let (have, got) = (newest(installed)?, newest(downloads)?);
    (version(&got) > version(&have)).then_some((have, got))
}

/// Whether the program is built on Chromium: one this list knows, or an Electron program, recognised by the files
/// Electron puts next to it (only whether they are there: nothing is opened)
pub fn chromium(exe: &str) -> bool {
    let Some(dir) = std::path::Path::new(exe).parent() else { return false };
    pg_core::known_chromium(exe) || dir.join(r"resources\app.asar").is_file() || dir.join(r"resources\app\package.json").is_file()
}
/// Whether PrismGuardMask.dll can be put into this program: a 64-bit one that isn't .NET (pg-inject). None: the file
/// can't be read.
pub fn maskable(exe: &str) -> Option<bool> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(exe).ok()?;
    let mut b = [0u8; 0x40];
    f.read_exact(&mut b).ok()?;
    let head = u32::from_le_bytes(b[0x3c..0x40].try_into().unwrap()) as u64;
    f.seek(SeekFrom::Start(head)).ok()?;
    // "PE", the kind of processor, and the table of the parts of a 64-bit program, whose 15th is .NET's
    let mut h = [0u8; 24 + 112 + 15 * 8];
    f.read_exact(&mut h).ok()?;
    let word = |at: usize| u16::from_le_bytes([h[at], h[at + 1]]);
    Some(&b[..2] == b"MZ" && &h[..4] == b"PE\0\0" && word(4) == 0x8664 && word(24) == 0x20b && h[24 + 112 + 14 * 8..][..4] == [0; 4])
}

