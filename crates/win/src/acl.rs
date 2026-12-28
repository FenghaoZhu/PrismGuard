//! Lets PrismGuard's containers see what Windows' shell looks at in your folders, and nothing more: a folder itself
//! (that it is there, its attributes; not what is in it) and the folder's desktop.ini (how Explorer names and shows
//! it). A program in a container asks for these all the time without wanting anything of yours: Windows' shell
//! does it inside every program that opens a path through it, and programs built on Chromium or Node look at
//! every folder on the way to a file of theirs. Refused, it only fills the list of what was stopped.
//!
//! The entry goes to one capability that only PrismGuard's containers are given (CAPABILITY), not to the
//! container of one start (that changes every time) and not to all containers on the computer. It is added once
//! and stays; the uninstaller takes it off again (remove). PrismGuard never reads a desktop.ini itself: changing
//! who may read a file only touches its permissions.
use crate::wide;
use std::io;
use windows_sys::Win32::Foundation::{GetLastError, LocalFree};
use windows_sys::Win32::Security::*;
use windows_sys::Win32::Storage::FileSystem::*;

/// The capability PrismGuardRun gives every container (by this name; Windows makes its id from the name)
pub const CAPABILITY: &str = "prismGuardFolderLook";
/// Where the list of what got the entry is kept (a blob of the store)
pub const BLOB: &str = "folder-look";

/// Takes the entry off everything in `list` (what `BLOB` holds). How many it came off.
pub fn remove_all(list: &str) -> usize {
    let Some(sid) = capability_sid() else { return 0 };
    list.lines().filter(|p| !p.is_empty()).filter(|p| remove(p, &sid).unwrap_or(false)).count()
}

/// A folder itself: its attributes, not a list of what is in it
pub const LOOK: u32 = FILE_READ_ATTRIBUTES | SYNCHRONIZE;
/// A desktop.ini: read it
pub const READ: u32 = FILE_GENERIC_READ;

const INHERITED: u8 = 0x10;
const ACCESS_ALLOWED_ACE_TYPE: u32 = 0;
const ACCESS_DENIED_ACE_TYPE: u32 = 1;

/// Windows' library file of your Music folder, where it is, once a program may read Music: what it may read besides
/// the folders it was given (NetEase Cloud Music looks there for where your songs are)
pub fn libraries(allowed: &[String]) -> Vec<String> {
    let music = crate::music().to_string_lossy().to_lowercase();
    let lib = crate::roaming().join(r"Microsoft\Windows\Libraries\Music.library-ms");
    if allowed.iter().any(|a| a.trim_end_matches('\\').to_lowercase() == music) && lib.is_file() { vec![lib.to_string_lossy().into_owned()] } else { vec![] }
}

/// The id (SID) of CAPABILITY, as bytes
pub fn capability_sid() -> Option<Vec<u8>> {
    let name = wide(CAPABILITY);
    let (mut groups, mut ng, mut sids, mut ns) = (std::ptr::null_mut(), 0u32, std::ptr::null_mut(), 0u32);
    // SAFETY: documented call; every SID and both arrays are freed with LocalFree
    unsafe {
        if DeriveCapabilitySidsFromName(name.as_ptr(), &mut groups, &mut ng, &mut sids, &mut ns) == 0 {
            return None;
        }
        let mut out = None;
        for i in 0..ns as usize {
            let s = *sids.add(i);
            if i == 0 && !s.is_null() {
                out = Some(std::slice::from_raw_parts(s as *const u8, GetLengthSid(s) as usize).to_vec());
            }
            LocalFree(s);
        }
        for i in 0..ng as usize {
            LocalFree(*groups.add(i));
        }
        LocalFree(groups.cast());
        LocalFree(sids.cast());
        out
    }
}

/// The permissions of a file or folder: (security descriptor, its DACL), or None
fn dacl(path: &str) -> io::Result<(Vec<u8>, *mut ACL, u16)> {
    let p = wide(path);
    let mut need = 0u32;
    // SAFETY: documented calls with a buffer of the size Windows asks for
    unsafe {
        GetFileSecurityW(p.as_ptr(), DACL_SECURITY_INFORMATION, std::ptr::null_mut(), 0, &mut need);
        if need == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut sd = vec![0u8; need as usize];
        if GetFileSecurityW(p.as_ptr(), DACL_SECURITY_INFORMATION, sd.as_mut_ptr().cast(), need, &mut need) == 0 {
            return Err(io::Error::last_os_error());
        }
        let (mut present, mut acl, mut defaulted) = (0, std::ptr::null_mut(), 0);
        if GetSecurityDescriptorDacl(sd.as_mut_ptr().cast(), &mut present, &mut acl, &mut defaulted) == 0 {
            return Err(io::Error::last_os_error());
        }
        let (mut control, mut rev) = (0u16, 0u32);
        GetSecurityDescriptorControl(sd.as_mut_ptr().cast(), &mut control, &mut rev);
        if present == 0 || acl.is_null() {
            // no DACL at all means everyone may do everything: nothing to add
            return Err(io::Error::other("no DACL"));
        }
        Ok((sd, acl, control))
    }
}

/// The ACEs of a DACL: (header flags, header type, mask, SID bytes, whole ACE bytes)
unsafe fn aces(acl: *mut ACL) -> Vec<(u8, u8, u32, Vec<u8>, Vec<u8>)> {
    let mut v = vec![];
    // SAFETY: the ACL came from Windows; each ACE is read within its own size
    unsafe {
        for i in 0..(*acl).AceCount as u32 {
            let mut a = std::ptr::null_mut();
            if GetAce(acl, i, &mut a) == 0 {
                continue;
            }
            let h = &*(a as *const ACE_HEADER);
            let whole = std::slice::from_raw_parts(a as *const u8, h.AceSize as usize).to_vec();
            let (mask, sid) = if h.AceType as u32 == ACCESS_ALLOWED_ACE_TYPE || h.AceType as u32 == ACCESS_DENIED_ACE_TYPE {
                let ace = &*(a as *const ACCESS_ALLOWED_ACE);
                let s = (&raw const ace.SidStart) as PSID;
                (ace.Mask, std::slice::from_raw_parts(s as *const u8, GetLengthSid(s) as usize).to_vec())
            } else {
                (0, vec![])
            };
            v.push((h.AceFlags, h.AceType, mask, sid, whole));
        }
    }
    v
}

/// Writes a new DACL made of these ACEs, keeping whether the old one was protected from inheritance
fn write(path: &str, list: &[Vec<u8>], control: u16) -> io::Result<()> {
    let size = size_of::<ACL>() + list.iter().map(Vec::len).sum::<usize>();
    let size = (size + 3) & !3;
    let mut buf = vec![0u8; size];
    let acl = buf.as_mut_ptr() as *mut ACL;
    // SAFETY: documented calls on buffers sized for them
    unsafe {
        if InitializeAcl(acl, size as u32, ACL_REVISION_DS) == 0 {
            return Err(io::Error::last_os_error());
        }
        for a in list {
            if AddAce(acl, ACL_REVISION_DS, u32::MAX, a.as_ptr().cast(), a.len() as u32) == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        let mut sd: SECURITY_DESCRIPTOR = std::mem::zeroed();
        let psd = (&raw mut sd).cast();
        InitializeSecurityDescriptor(psd, 1);
        if SetSecurityDescriptorDacl(psd, 1, acl, 0) == 0 {
            return Err(io::Error::last_os_error());
        }
        // (Windows keeps "inherited entries are up to date" only when asked to again)
        let mut keep = control & (SE_DACL_PROTECTED | SE_DACL_AUTO_INHERITED);
        if keep & SE_DACL_AUTO_INHERITED != 0 {
            keep |= SE_DACL_AUTO_INHERIT_REQ;
        }
        SetSecurityDescriptorControl(psd, SE_DACL_PROTECTED | SE_DACL_AUTO_INHERITED | SE_DACL_AUTO_INHERIT_REQ, keep);
        let mut info = DACL_SECURITY_INFORMATION;
        info |= if control & SE_DACL_PROTECTED != 0 { PROTECTED_DACL_SECURITY_INFORMATION } else { UNPROTECTED_DACL_SECURITY_INFORMATION };
        // SetFileSecurityW changes this one object only: nothing inside a folder is rewritten
        if SetFileSecurityW(wide(path).as_ptr(), info, psd) == 0 {
            return Err(io::Error::from_raw_os_error(GetLastError() as i32));
        }
    }
    Ok(())
}

/// Lets `sid` do `mask` on this file or folder (this one only, nothing inside it). Ok(false) when it already may.
pub fn allow(path: &str, sid: &[u8], mask: u32) -> io::Result<bool> {
    let (_sd, acl, control) = dacl(path)?;
    // SAFETY: acl points into _sd, alive here
    let list = unsafe { aces(acl) };
    if list.iter().any(|(f, t, m, s, _)| *t as u32 == ACCESS_ALLOWED_ACE_TYPE && f & INHERITED == 0 && s == sid && m & mask == mask) {
        return Ok(false);
    }
    let mut ace = vec![0u8; size_of::<ACE_HEADER>() + 4 + sid.len()];
    ace[0] = ACCESS_ALLOWED_ACE_TYPE as u8;
    ace[1] = 0;
    let n = ace.len() as u16;
    ace[2..4].copy_from_slice(&n.to_le_bytes());
    ace[4..8].copy_from_slice(&mask.to_le_bytes());
    ace[8..].copy_from_slice(sid);
    // in Windows' order: explicit entries (denials first, as they are), then this one, then the inherited ones
    let mut out: Vec<Vec<u8>> = list.iter().filter(|a| a.0 & INHERITED == 0).map(|a| a.4.clone()).collect();
    out.push(ace);
    out.extend(list.iter().filter(|a| a.0 & INHERITED != 0).map(|a| a.4.clone()));
    write(path, &out, control)?;
    Ok(true)
}

/// Whether `sid` has an entry of its own on this file or folder (put there by allow or allow_tree)
pub fn has(path: &str, sid: &[u8]) -> bool {
    let Ok((_sd, acl, _)) = dacl(path) else { return false };
    // SAFETY: acl points into _sd, alive here
    let list = unsafe { aces(acl) };
    list.iter().any(|(f, t, _, s, _)| *t as u32 == ACCESS_ALLOWED_ACE_TYPE && f & INHERITED == 0 && s == sid)
}

/// Inherited by files and by folders inside
const TREE: u8 = 0x01 | 0x02;

/// Lets `sid` do `mask` on this folder and on everything in it, now and later: Windows copies the entry onto what is
/// inside. For a folder all users share (C:\Users\Public\Music), which only an administrator may change.
/// Ok(false) when it already may.
pub fn allow_tree(path: &str, sid: &[u8], mask: u32) -> io::Result<bool> {
    let (_sd, acl, control) = dacl(path)?;
    // SAFETY: acl points into _sd, alive here
    let list = unsafe { aces(acl) };
    if list.iter().any(|(f, t, m, s, _)| *t as u32 == ACCESS_ALLOWED_ACE_TYPE && f & INHERITED == 0 && f & TREE == TREE && s == sid && m & mask == mask) {
        return Ok(false);
    }
    let mut ace = vec![0u8; size_of::<ACE_HEADER>() + 4 + sid.len()];
    ace[0] = ACCESS_ALLOWED_ACE_TYPE as u8;
    ace[1] = TREE;
    let n = ace.len() as u16;
    ace[2..4].copy_from_slice(&n.to_le_bytes());
    ace[4..8].copy_from_slice(&mask.to_le_bytes());
    ace[8..].copy_from_slice(sid);
    let mut out: Vec<Vec<u8>> = list.iter().filter(|a| a.0 & INHERITED == 0).map(|a| a.4.clone()).collect();
    out.push(ace);
    write_tree(path, &out, control)?;
    Ok(true)
}

/// Takes off what `allow_tree` added for `sid`, here and (Windows does it) on everything inside
pub fn remove_tree(path: &str, sid: &[u8]) -> io::Result<bool> {
    let (_sd, acl, control) = dacl(path)?;
    // SAFETY: acl points into _sd, alive here
    let list = unsafe { aces(acl) };
    let ours = |a: &(u8, u8, u32, Vec<u8>, Vec<u8>)| a.1 as u32 == ACCESS_ALLOWED_ACE_TYPE && a.0 & INHERITED == 0 && a.3 == sid;
    if !list.iter().any(ours) {
        return Ok(false);
    }
    let out: Vec<Vec<u8>> = list.iter().filter(|a| a.0 & INHERITED == 0 && !ours(a)).map(|a| a.4.clone()).collect();
    write_tree(path, &out, control)?;
    Ok(true)
}

/// Writes these explicit ACEs as the folder's own and lets Windows bring what is inside up to date (inherited
/// entries are worked out again)
fn write_tree(path: &str, list: &[Vec<u8>], control: u16) -> io::Result<()> {
    use windows_sys::Win32::Security::Authorization::{SE_FILE_OBJECT, SetNamedSecurityInfoW};
    let size = size_of::<ACL>() + list.iter().map(Vec::len).sum::<usize>();
    let size = (size + 3) & !3;
    let mut buf = vec![0u8; size];
    let acl = buf.as_mut_ptr() as *mut ACL;
    // SAFETY: documented calls on buffers sized for them
    unsafe {
        if InitializeAcl(acl, size as u32, ACL_REVISION_DS) == 0 {
            return Err(io::Error::last_os_error());
        }
        for a in list {
            if AddAce(acl, ACL_REVISION_DS, u32::MAX, a.as_ptr().cast(), a.len() as u32) == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        let info = DACL_SECURITY_INFORMATION | if control & SE_DACL_PROTECTED != 0 { PROTECTED_DACL_SECURITY_INFORMATION } else { UNPROTECTED_DACL_SECURITY_INFORMATION };
        let r = SetNamedSecurityInfoW(wide(path).as_ptr() as *mut u16, SE_FILE_OBJECT, info, std::ptr::null_mut(), std::ptr::null_mut(), acl, std::ptr::null_mut());
        if r != 0 {
            return Err(io::Error::from_raw_os_error(r as i32));
        }
    }
    Ok(())
}

/// Takes off what `allow` added for `sid`. Ok(false) when there was nothing.
pub fn remove(path: &str, sid: &[u8]) -> io::Result<bool> {
    let (_sd, acl, control) = dacl(path)?;
    // SAFETY: acl points into _sd, alive here
    let list = unsafe { aces(acl) };
    let ours = |a: &(u8, u8, u32, Vec<u8>, Vec<u8>)| a.1 as u32 == ACCESS_ALLOWED_ACE_TYPE && a.0 & INHERITED == 0 && a.3 == sid;
    if !list.iter().any(ours) {
        return Ok(false);
    }
    let out: Vec<Vec<u8>> = list.iter().filter(|a| !ours(a)).map(|a| a.4.clone()).collect();
    write(path, &out, control)?;
    Ok(true)
}

/// What gets the entry: your user folder, the folders right in it, its AppData folders, the protected places
/// wherever they are, and the folders on the way to each folder a program was allowed inside your user folder;
/// with the desktop.ini each of them has; and Windows' library file of your Music folder (where it is) once a
/// program may read Music (NetEase Cloud Music looks there for your songs). (path, what may be done)
pub fn targets(places: &[String], allowed: &[String]) -> Vec<(String, u32)> {
    let profile = std::env::var("USERPROFILE").unwrap_or_default();
    if profile.is_empty() {
        return vec![];
    }
    let mut folders: Vec<String> = vec![profile.clone()];
    if let Ok(rd) = std::fs::read_dir(&profile) {
        for e in rd.flatten() {
            let Ok(md) = std::fs::symlink_metadata(e.path()) else { continue };
            // Windows' old junctions ("Application Data", "My Documents") point elsewhere and refuse everyone
            use std::os::windows::fs::MetadataExt;
            if md.is_dir() && md.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
                folders.push(e.path().to_string_lossy().into_owned());
            }
        }
    }
    for a in ["AppData\\Local", "AppData\\Roaming", "AppData\\LocalLow"] {
        folders.push(format!("{profile}\\{a}"));
    }
    folders.extend(places.iter().map(|p| p.trim_end_matches('\\').to_string()));
    // the folders on the way inside your user folder (AppData\Roaming\Tencent on the way to QQ's own)
    let low = profile.to_lowercase();
    for a in allowed {
        let mut p = std::path::Path::new(a.trim_end_matches('\\')).parent();
        while let Some(d) = p {
            let s = d.to_string_lossy().into_owned();
            if !s.to_lowercase().starts_with(&low) {
                break;
            }
            folders.push(s);
            p = d.parent();
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    folders.retain(|f| !f.is_empty() && seen.insert(f.to_lowercase()));
    let mut out: Vec<(String, u32)> = libraries(allowed).into_iter().map(|l| (l, READ)).collect();
    for f in folders {
        if !std::path::Path::new(&f).is_dir() {
            continue;
        }
        let ini = format!("{f}\\desktop.ini");
        // only whether it is there (its attributes), never what is in it
        let there = std::fs::symlink_metadata(&ini).map(|m| m.is_file()).unwrap_or(false);
        out.push((f, LOOK));
        if there {
            out.push((ini, READ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sddl(path: &str) -> String {
        use windows_sys::Win32::Security::Authorization::*;
        let (sd, _acl, _c) = dacl(path).unwrap();
        let mut s = std::ptr::null_mut();
        // SAFETY: documented call; the string is freed with LocalFree
        unsafe {
            ConvertSecurityDescriptorToStringSecurityDescriptorW(sd.as_ptr() as *mut _, SDDL_REVISION_1, DACL_SECURITY_INFORMATION, &mut s, std::ptr::null_mut());
            let n = (0..).take_while(|&i| *s.add(i) != 0).count();
            let out = String::from_utf16_lossy(std::slice::from_raw_parts(s, n));
            LocalFree(s.cast());
            out
        }
    }

    #[test]
    fn an_entry_goes_on_and_comes_off_and_leaves_the_rest_alone() {
        let dir = std::env::temp_dir().join(format!("pg-acl-{}", std::process::id()));
        let inner = dir.join("Made-up folder");
        std::fs::create_dir_all(&inner).unwrap();
        let ini = inner.join("desktop.ini");
        std::fs::write(&ini, "[made-up]").unwrap();
        let sid = capability_sid().expect("capability sid");
        assert_eq!(sid[0], 1, "a SID");
        for (p, m) in [(inner.to_string_lossy().into_owned(), LOOK), (ini.to_string_lossy().into_owned(), READ)] {
            let before = sddl(&p);
            assert!(allow(&p, &sid, m).unwrap());
            assert!(!allow(&p, &sid, m).unwrap(), "only once");
            let mid = sddl(&p);
            assert_ne!(before, mid);
            assert!(mid.contains("S-1-15-3-1024-"), "{mid}");
            assert!(remove(&p, &sid).unwrap());
            assert!(!remove(&p, &sid).unwrap());
            assert_eq!(before, sddl(&p), "back to what it was");
        }
        let t = targets(&[inner.to_string_lossy().into_owned()], &[]);
        assert!(t.iter().any(|(p, m)| p.ends_with("desktop.ini") && *m == READ && p.contains("Made-up folder")));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
