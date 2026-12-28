//! The records folder (%ProgramData%\PrismGuard): made and kept the service's own. Anyone signed in may make folders
//! in ProgramData, so someone could make this one before the service is added, or put a junction there; the service,
//! running as SYSTEM, would then write its records and set its permissions where they chose. So the folder is only used
//! when it and everything in it belong to SYSTEM or the administrators and nothing in it is a link; otherwise it is
//! moved aside and made anew, with the service's permissions from the first moment.
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::Authorization::*;
use windows_sys::Win32::Security::*;
use windows_sys::Win32::Storage::FileSystem::*;

/// SYSTEM and the administrators: everything, also in what is made inside; nobody else anything. Owned by SYSTEM.
const SDDL: &str = "O:SYD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)";

/// Whose a file or folder is: SYSTEM or the administrators, on the handle opened without following links
fn owned_by_admins(path: &Path) -> bool {
    let Ok(f) = std::fs::OpenOptions::new().access_mode(READ_CONTROL).custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).open(path) else { return false };
    let mut owner: PSID = std::ptr::null_mut();
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: a handle opened here; the descriptor Windows returns is freed with LocalFree, owner points into it
    unsafe {
        if GetSecurityInfo(f.as_raw_handle() as HANDLE, SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION, &mut owner, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), &mut sd) != 0 {
            return false;
        }
        let ok = !owner.is_null() && (IsWellKnownSid(owner, WinLocalSystemSid) != 0 || IsWellKnownSid(owner, WinBuiltinAdministratorsSid) != 0);
        LocalFree(sd as _);
        ok
    }
}

/// How many names a file has (a hard link is a second name for a file elsewhere)
fn names_of(path: &Path) -> u32 {
    let Ok(f) = std::fs::OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path) else { return 0 };
    // SAFETY: a handle opened here, a zeroed structure Windows fills
    unsafe {
        let mut info: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
        if GetFileInformationByHandle(f.as_raw_handle() as HANDLE, &mut info) == 0 { 0 } else { info.nNumberOfLinks }
    }
}

/// Whether a folder and everything in it are the service's: no link of any kind, all made by SYSTEM or the
/// administrators
pub fn trusted(dir: &Path) -> bool {
    let Ok(m) = std::fs::symlink_metadata(dir) else { return false };
    if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 || !owned_by_admins(dir) {
        return false;
    }
    if !m.is_dir() {
        return names_of(dir) == 1;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return false };
    rd.into_iter().all(|e| e.is_ok_and(|e| trusted(&e.path())))
}

/// Makes the folder with the service's permissions from the start (nobody else ever had a moment to put anything in)
fn make(dir: &Path) -> bool {
    if let Some(parent) = dir.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: a descriptor made by Windows from the text, freed with LocalFree; the path is NUL-ended
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(pg_win::wide(SDDL).as_ptr(), SDDL_REVISION_1, &mut sd, std::ptr::null_mut()) == 0 {
            return false;
        }
        let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd, bInheritHandle: 0 };
        let ok = CreateDirectoryW(pg_win::wide(&dir.to_string_lossy()).as_ptr(), &sa) != 0;
        LocalFree(sd as _);
        ok
    }
}

/// Only SYSTEM and the administrators may open the folder, and what is in it (the records are also encrypted with a
/// key only the account that wrote them can unwrap); the owner SYSTEM
fn lock(dir: &Path) -> bool {
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: documented calls; the descriptor is freed with LocalFree; the owner and the DACL point into it
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(pg_win::wide(SDDL).as_ptr(), SDDL_REVISION_1, &mut sd, std::ptr::null_mut()) == 0 {
            return false;
        }
        let (mut present, mut defaulted) = (0, 0);
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let mut owner: PSID = std::ptr::null_mut();
        let ok = GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted) != 0
            && GetSecurityDescriptorOwner(sd, &mut owner, &mut defaulted) != 0
            && SetNamedSecurityInfoW(pg_win::wide(&dir.to_string_lossy()).as_ptr(), SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION, owner, std::ptr::null_mut(), dacl, std::ptr::null()) == 0;
        LocalFree(sd as _);
        ok
    }
}

/// The folder the service may keep records in, and what was done to get it; None: none it could trust
pub fn prepare(dir: &Path) -> (Option<PathBuf>, &'static str) {
    let exists = std::fs::symlink_metadata(dir).is_ok();
    if !exists {
        return if make(dir) { (Some(dir.into()), "made, SYSTEM and administrators only") } else { (None, "could not be made") };
    }
    // checked, locked, and checked again: something put in before the lock by someone who could still is caught
    if trusted(dir) && lock(dir) && trusted(dir) {
        return (Some(dir.into()), "SYSTEM and administrators only");
    }
    let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let aside = dir.with_file_name(format!("{name}.untrusted-{}", pg_store::now()));
    if std::fs::rename(dir, &aside).is_ok() && make(dir) {
        return (Some(dir.into()), "someone else's folder was there: moved aside, made anew");
    }
    // it can't be moved (something in it is held open): a new one beside it, under a name nobody can guess
    let hex: String = pg_store::random(8).iter().map(|b| format!("{b:02x}")).collect();
    let other = dir.with_file_name(format!("{name}-{hex}"));
    if make(&other) {
        return (Some(other), "someone else's folder is there and could not be moved: records kept beside it");
    }
    (None, "someone else's folder is there and could not be moved: no records kept")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_of_yours_is_not_trusted() {
        // made by this test, as you: not SYSTEM's or the administrators' (unless the test runs elevated, when it is)
        let dir = std::env::temp_dir().join(format!("pgfolder{}", std::process::id()));
        std::fs::create_dir_all(dir.join("users")).unwrap();
        std::fs::write(dir.join("users").join("a.pgl"), "x").unwrap();
        let elevated = owned_by_admins(&dir);
        assert_eq!(trusted(&dir), elevated);
        // a hard link inside is never trusted, whoever made it
        std::fs::hard_link(dir.join("users").join("a.pgl"), dir.join("b.pgl")).unwrap();
        assert!(!trusted(&dir));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
