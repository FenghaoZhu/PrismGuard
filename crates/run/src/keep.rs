//! What Windows and the graphics driver work out for a program once and keep in its AppData\Local: which certificates are
//! still valid (asked of their makers over the network), compiled shaders, pictures of icons. A container gets a new,
//! empty AppData\Local at every start, so all of it would be worked out again every time: a program that checks its own
//! signature as it starts waited 3 seconds for that, instead of 0.1 (measured 2026-12-31).
//!
//! `PrismGuardRun --inner`, which is in the container with the program, puts it back before the program starts and puts it
//! by after the program has ended, in a folder of PrismGuard's for this program alone. Only the few folders below: what
//! the program itself leaves in the container's AppData\Local still goes with the container.
use std::fs;
use std::path::{Path, PathBuf};

/// Folders, whole
const FOLDERS: [&str; 8] = [CERTIFICATES, "D3DSCache", r"NVIDIA\DXCache", r"NVIDIA\GLCache", r"AMD\DxCache", r"AMD\DxcCache", r"AMD\VkCache", r"Intel\ShaderCache"];
const CERTIFICATES: &str = r"Microsoft\CryptnetUrlCache";
/// Files in a folder: how their names begin and end
const FILES: [(&str, &str, &str); 2] = [("", "", ".dxcache"), (r"Microsoft\Windows\Explorer", "iconcache_", ".db")];
/// Larger files stay behind, and so does what is past this much in all: putting it back has to be quick
const MOST_OF_ONE: u64 = 64 << 20;
const MOST: u64 = 192 << 20;

/// The container's own AppData\Local; None when this isn't one (then nothing is put anywhere)
pub fn local_here() -> Option<PathBuf> {
    use windows_sys::Win32::UI::Shell::{FOLDERID_LocalAppData, SHGetKnownFolderPath};
    let mut p = std::ptr::null_mut();
    // SAFETY: documented call; the text is read up to its end and freed with CoTaskMemFree
    let s = unsafe {
        if SHGetKnownFolderPath(&FOLDERID_LocalAppData, 0, std::ptr::null_mut(), &mut p) != 0 || p.is_null() {
            return None;
        }
        let n = (0..).take_while(|&i| *p.add(i) != 0).count();
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
        windows_sys::Win32::System::Com::CoTaskMemFree(p as _);
        s
    };
    containers(&s).then(|| PathBuf::from(s))
}

/// …\Packages\<container>\AC
fn containers(path: &str) -> bool {
    let low = path.trim_end_matches('\\').to_lowercase();
    low.ends_with(r"\ac") && low.contains(r"\packages\")
}

/// The files to keep below `root`, by their path there; links are left alone
fn list(root: &Path, certificates_only: bool) -> Vec<(PathBuf, fs::Metadata)> {
    fn walk(root: &Path, dir: &Path, deep: u8, out: &mut Vec<(PathBuf, fs::Metadata)>) {
        for f in fs::read_dir(root.join(dir)).into_iter().flatten().flatten() {
            let (Ok(m), rel) = (f.metadata(), dir.join(f.file_name())) else { continue };
            if m.is_file() {
                out.push((rel, m));
            } else if m.is_dir() && deep > 0 {
                walk(root, &rel, deep - 1, out);
            }
        }
    }
    let mut out = vec![];
    for d in FOLDERS.iter().filter(|d| !certificates_only || **d == CERTIFICATES) {
        // the folder itself may not be a link out of here either
        if fs::symlink_metadata(root.join(d)).is_ok_and(|m| m.is_dir()) {
            walk(root, Path::new(d), 3, &mut out);
        }
    }
    if !certificates_only {
        for (d, begin, end) in FILES {
            let mut here = vec![];
            walk(root, Path::new(d), 0, &mut here);
            out.extend(here.into_iter().filter(|(p, _)| p.file_name().is_some_and(|n| {
                let n = n.to_string_lossy().to_lowercase();
                n.starts_with(begin) && n.ends_with(end)
            })));
        }
    }
    let mut left = MOST;
    out.retain(|(_, m)| {
        let fits = m.len() <= MOST_OF_ONE && m.len() <= left;
        if fits {
            left -= m.len();
        }
        fits
    });
    out
}

/// Makes the kept files of `to` the same as those of `from`; how many were copied. With `tidy` (into PrismGuard's folder),
/// what is no longer in `from` goes from `to` too.
fn mirror(from: &Path, to: &Path, into_container: bool, certificates_only: bool, tidy: bool) -> usize {
    let new = list(from, certificates_only);
    let mut n = 0;
    for (rel, m) in &new {
        let at = to.join(rel);
        if fs::metadata(&at).is_ok_and(|o| o.len() == m.len() && o.modified().ok() == m.modified().ok()) {
            continue;
        }
        if !at.parent().is_some_and(|d| fs::create_dir_all(d).is_ok()) {
            continue;
        }
        // Into PrismGuard's folder whole or not at all: under another name first. In a container's own folder nothing
        // can be renamed (Windows denies it), and there the program hasn't started yet
        let part = at.with_file_name(format!("{}.part", at.file_name().unwrap_or_default().to_string_lossy()));
        let done = if into_container { fs::copy(from.join(rel), &at).is_ok() } else { fs::copy(from.join(rel), &part).is_ok() && fs::rename(&part, &at).is_ok() };
        if done {
            n += 1;
        } else if !into_container {
            let _ = fs::remove_file(&part);
        }
    }
    if tidy {
        for (rel, _) in list(to, certificates_only) {
            if !new.iter().any(|x| x.0 == rel) {
                let _ = fs::remove_file(to.join(rel));
            }
        }
    }
    n
}

/// Before the program starts
pub fn put_back(kept: &Path, local: &Path) -> usize {
    mirror(kept, local, true, false, false)
}

/// After it has ended; `running`: while it runs still, only what is written once and then left alone
pub fn put_by(local: &Path, kept: &Path, running: bool) -> usize {
    mirror(local, kept, false, running, !running)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_windows_worked_out() {
        let d = std::env::temp_dir().join(format!("pg-keep-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let (first, kept, second) = (d.join("first"), d.join("kept"), d.join("second"));
        let put = |root: &Path, p: &str, t: &str| {
            let f = root.join(p);
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(f, t).unwrap();
        };
        for (p, t) in [(r"Microsoft\CryptnetUrlCache\Content\A1", "answer"), (r"Microsoft\CryptnetUrlCache\MetaData\A1", "when"), ("6F75.dxcache", "shaders"), (r"Microsoft\Windows\Explorer\iconcache_32.db", "icons"), (r"Microsoft\Windows\Explorer\thumbcache_32.db", "your pictures"), (r"Temp\x.tmp", "x"), (r"Demo\settings.json", "its own")] {
            put(&first, p, t);
        }
        // while it runs: only the certificates
        assert_eq!(put_by(&first, &kept, true), 2);
        assert_eq!(put_by(&first, &kept, false), 2, "then the rest; what is there already isn't copied again");
        assert_eq!(put_back(&kept, &second), 4);
        assert_eq!(fs::read_to_string(second.join(r"Microsoft\CryptnetUrlCache\Content\A1")).unwrap(), "answer");
        assert!(second.join("6F75.dxcache").is_file() && !second.join("Demo").exists() && !second.join("Temp").exists() && !second.join(r"Microsoft\Windows\Explorer\thumbcache_32.db").exists());
        // what Windows threw away goes here too
        fs::remove_file(second.join("6F75.dxcache")).unwrap();
        put(&second, r"Microsoft\CryptnetUrlCache\Content\A1", "newer answer");
        assert_eq!(put_by(&second, &kept, false), 1);
        assert!(!kept.join("6F75.dxcache").exists());
        assert_eq!(fs::read_to_string(kept.join(r"Microsoft\CryptnetUrlCache\Content\A1")).unwrap(), "newer answer");
        fs::remove_dir_all(&d).unwrap();
        assert!(containers(r"C:\Users\example\AppData\Local\Packages\sandbox.{1}\AC") && !containers(r"C:\Users\example\AppData\Local"));
    }
}
