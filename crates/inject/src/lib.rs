//! Loading PrismGuard's mask library into a program before any of the program's own code runs, the way Microsoft's
//! Detours does it: the program is created halted, a copy of its import table with the library in front is written
//! into it, and when it is let go Windows' loader loads the library like any other the program needs. Nothing runs in
//! the program on PrismGuard's behalf (no remote thread, no queued call).
//!
//! 64-bit programs only, and not .NET programs (their start is different).
#![cfg(windows)]
use std::ffi::c_void;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Diagnostics::Debug::{ReadProcessMemory, WriteProcessMemory};
use windows_sys::Win32::System::Memory::*;

/// The export of the mask library that the added import names
pub const EXPORT: &[u8] = b"PrismGuardMask";

#[derive(Debug, PartialEq)]
pub enum Refused {
    /// A 32-bit program (or not a program for this kind of processor)
    NotX64,
    /// A .NET program
    DotNet,
    /// Its memory couldn't be read or written, with the Windows error
    Memory(&'static str, u32),
    /// No room for the new table within reach of the program
    NoRoom,
    /// The library's path can't be written in the system code page
    Path,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Refused::NotX64 => write!(f, "not a 64-bit program"),
            Refused::DotNet => write!(f, "a .NET program"),
            Refused::Memory(what, e) => write!(f, "{what}: error {e}"),
            Refused::NoRoom => write!(f, "no room for the import table"),
            Refused::Path => write!(f, "the library's path can't be written in the system code page"),
        }
    }
}

fn read<const N: usize>(p: HANDLE, at: usize) -> Result<[u8; N], Refused> {
    let mut b = [0u8; N];
    let mut n = 0;
    // SAFETY: reads into our own buffer of the given size
    if unsafe { ReadProcessMemory(p, at as *const c_void, b.as_mut_ptr().cast(), N, &mut n) } == 0 || n != N {
        // SAFETY: plain call
        return Err(Refused::Memory("read", unsafe { GetLastError() }));
    }
    Ok(b)
}

fn read_vec(p: HANDLE, at: usize, len: usize) -> Result<Vec<u8>, Refused> {
    let mut b = vec![0u8; len];
    let mut n = 0;
    // SAFETY: reads into our own buffer of the given size
    if unsafe { ReadProcessMemory(p, at as *const c_void, b.as_mut_ptr().cast(), len, &mut n) } == 0 || n != len {
        // SAFETY: plain call
        return Err(Refused::Memory("read", unsafe { GetLastError() }));
    }
    Ok(b)
}

fn write(p: HANDLE, at: usize, b: &[u8]) -> Result<(), Refused> {
    let mut n = 0;
    // SAFETY: writes our own buffer into the other process
    if unsafe { WriteProcessMemory(p, at as *const c_void, b.as_ptr().cast(), b.len(), &mut n) } == 0 || n != b.len() {
        // SAFETY: plain call
        return Err(Refused::Memory("write", unsafe { GetLastError() }));
    }
    Ok(())
}

fn u16_at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

/// Whether the process runs as a 64-bit x64 program (not under WOW64)
pub fn is_x64(p: HANDLE) -> bool {
    use windows_sys::Win32::System::SystemInformation::IMAGE_FILE_MACHINE_UNKNOWN;
    let (mut process, mut native) = (0u16, 0u16);
    // SAFETY: documented call
    unsafe { windows_sys::Win32::System::Threading::IsWow64Process2(p, &mut process, &mut native) != 0 && process == IMAGE_FILE_MACHINE_UNKNOWN && native == 0x8664 }
}

/// Where the program's image starts, from its process environment block
fn image_base(p: HANDLE) -> Result<usize, Refused> {
    use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessBasicInformation};
    // PROCESS_BASIC_INFORMATION: exit status, PEB address, affinity, priority, id, parent id
    let mut pbi = [0usize; 6];
    let mut n = 0u32;
    // SAFETY: the buffer is the size of PROCESS_BASIC_INFORMATION on 64-bit Windows
    let s = unsafe { NtQueryInformationProcess(p, ProcessBasicInformation, pbi.as_mut_ptr().cast(), size_of_val(&pbi) as u32, &mut n) };
    if s < 0 {
        return Err(Refused::Memory("process information", s as u32));
    }
    // PEB.ImageBaseAddress
    Ok(usize::from_le_bytes(read::<8>(p, pbi[1] + 0x10)?))
}

/// Reserves memory for the new table above the image, within the 4 GB that 32-bit offsets from it can reach
fn room(p: HANDLE, base: usize, image_size: usize, len: usize) -> Result<usize, Refused> {
    let mut at = (base + image_size + 0xFFFF) & !0xFFFF;
    while at + len < base + 0x7FFF_0000 {
        // SAFETY: asks for memory at one address in the other process; fails if it is taken
        let r = unsafe { VirtualAllocEx(p, at as *const c_void, len, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) };
        if !r.is_null() {
            return Ok(r as usize);
        }
        at += 0x10000;
    }
    Err(Refused::NoRoom)
}

/// The library's path in the system code page, as an import table names it
pub fn ansi_path(path: &[u16]) -> Result<Vec<u8>, Refused> {
    use windows_sys::Win32::Globalization::{CP_ACP, WC_NO_BEST_FIT_CHARS, WideCharToMultiByte};
    let w: Vec<u16> = path.iter().copied().take_while(|&c| c != 0).collect();
    let mut out = vec![0u8; w.len() * 4 + 1];
    let mut lossy = 0;
    // SAFETY: buffers of the given lengths
    let n = unsafe { WideCharToMultiByte(CP_ACP, WC_NO_BEST_FIT_CHARS, w.as_ptr(), w.len() as i32, out.as_mut_ptr(), out.len() as i32, std::ptr::null(), &mut lossy) };
    if n <= 0 || lossy != 0 {
        return Err(Refused::Path);
    }
    out.truncate(n as usize);
    Ok(out)
}

/// Puts the library (by its full path, in the system code page) in front of the import table of a process that was
/// created halted and hasn't run yet. Windows loads it before the program's own code when the process is let go.
pub fn add_import(p: HANDLE, dll: &[u8]) -> Result<(), Refused> {
    if !is_x64(p) {
        return Err(Refused::NotX64);
    }
    let base = image_base(p)?;
    let dos = read::<64>(p, base)?;
    if u16_at(&dos, 0) != 0x5A4D {
        return Err(Refused::NotX64);
    }
    let nt = base + u32_at(&dos, 0x3C) as usize;
    let h = read::<264>(p, nt)?;
    // "PE\0\0", x64, PE32+
    if u32_at(&h, 0) != 0x4550 || u16_at(&h, 4) != 0x8664 || u16_at(&h, 24) != 0x20B {
        return Err(Refused::NotX64);
    }
    let opt = 24;
    let dirs = u32_at(&h, opt + 108) as usize;
    let dir = |i: usize| if i < dirs { (u32_at(&h, opt + 112 + i * 8), u32_at(&h, opt + 116 + i * 8)) } else { (0, 0) };
    if dir(14).0 != 0 {
        return Err(Refused::DotNet);
    }
    let image_size = u32_at(&h, opt + 56) as usize;
    // the descriptors there now (20 bytes each, ending with an empty one)
    let (imp, imp_size) = dir(1);
    let mut old = vec![];
    if imp != 0 {
        let raw = read_vec(p, base + imp as usize, (imp_size as usize).max(20).min(20 * 4096))?;
        for d in raw.chunks_exact(20) {
            if d.iter().all(|&b| b == 0) {
                break;
            }
            old.extend_from_slice(d);
        }
    }
    let n = old.len() / 20 + 2;
    // the new block: descriptors, the names-table and the address-table of the library (one entry and an end each),
    // the hint and name of its export, its path
    let descs = 0usize;
    let int = (n * 20 + 7) & !7;
    let iat = int + 16;
    let hint = iat + 16;
    let name = (hint + 2 + EXPORT.len() + 1 + 1) & !1;
    let len = name + dll.len() + 1;
    let at = room(p, base, image_size, len)?;
    let rva = |o: usize| (at + o - base) as u32;
    let mut b = vec![0u8; len];
    let mut ours = [0u8; 20];
    ours[0..4].copy_from_slice(&rva(int).to_le_bytes());
    ours[12..16].copy_from_slice(&rva(name).to_le_bytes());
    ours[16..20].copy_from_slice(&rva(iat).to_le_bytes());
    b[descs..descs + 20].copy_from_slice(&ours);
    b[descs + 20..descs + 20 + old.len()].copy_from_slice(&old);
    let by_name = (rva(hint) as u64).to_le_bytes();
    b[int..int + 8].copy_from_slice(&by_name);
    b[iat..iat + 8].copy_from_slice(&by_name);
    b[hint + 2..hint + 2 + EXPORT.len()].copy_from_slice(EXPORT);
    b[name..name + dll.len()].copy_from_slice(dll);
    write(p, at, &b)?;
    // point the image's import directory at the new table; the bound imports no longer match it
    let mut dd = [0u8; 8];
    dd[0..4].copy_from_slice(&rva(descs).to_le_bytes());
    dd[4..8].copy_from_slice(&((n * 20) as u32).to_le_bytes());
    let hdr = nt + opt + 112;
    let mut was = 0u32;
    // SAFETY: changes the protection of the program's own header page, restored below
    if unsafe { VirtualProtectEx(p, hdr as *const c_void, 8 * 16, PAGE_READWRITE, &mut was) } == 0 {
        // SAFETY: plain call
        return Err(Refused::Memory("protect", unsafe { GetLastError() }));
    }
    let r = write(p, hdr + 8, &dd).and_then(|_| if dirs > 11 { write(p, hdr + 11 * 8, &[0u8; 8]) } else { Ok(()) });
    let mut x = 0u32;
    // SAFETY: as above
    unsafe { VirtualProtectEx(p, hdr as *const c_void, 8 * 16, was, &mut x) };
    r
}

/// Starts a program halted, with the library loaded first, and lets it go. `env` is a Unicode environment block or
/// null for this process's own. Returns the process information (handles to close).
///
/// # Safety
/// `cmd` must be a writable NUL-terminated command line; `env` null or a valid Unicode environment block.
pub unsafe fn spawn(app: *const u16, cmd: *mut u16, env: *const c_void, dir: *const u16, dll: &[u8]) -> Result<windows_sys::Win32::System::Threading::PROCESS_INFORMATION, String> {
    use windows_sys::Win32::System::Threading::*;
    // SAFETY: as the caller promised; the process is ended again if the library can't be put in
    unsafe {
        let mut si: STARTUPINFOW = std::mem::zeroed();
        si.cb = size_of::<STARTUPINFOW>() as u32;
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
        if CreateProcessW(app, cmd, std::ptr::null(), std::ptr::null(), 0, CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT, env, dir, &si, &mut pi) == 0 {
            return Err(format!("could not start: error {}", GetLastError()));
        }
        if let Err(e) = add_import(pi.hProcess, dll) {
            TerminateProcess(pi.hProcess, 1);
            CloseHandle(pi.hThread);
            CloseHandle(pi.hProcess);
            return Err(e.to_string());
        }
        ResumeThread(pi.hThread);
        Ok(pi)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_in_the_code_page() {
        let w: Vec<u16> = r"C:\Program Files\PrismGuard\PrismGuardMask.dll".encode_utf16().chain([0]).collect();
        assert_eq!(ansi_path(&w).unwrap(), br"C:\Program Files\PrismGuard\PrismGuardMask.dll".to_vec());
    }

    #[test]
    fn refuses_a_process_it_cant_read() {
        // a made-up handle: nothing to read
        let r = add_import(std::ptr::null_mut(), b"x.dll");
        assert!(r.is_err());
    }
}
