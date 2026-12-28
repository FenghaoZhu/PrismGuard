//! Where AppData\Local is, for the program's own code. Windows gives a program in a container a folder of its own
//! in place of your AppData\Local, empty at first: asked where AppData\Local is, Windows answers with that one. A
//! program that keeps its settings and sign-in there (NetEase Cloud Music: AppData\Local\NetEase\CloudMusic) then
//! starts as if it had never been used, even when its folder there is allowed, because it never looks there.
//!
//! So, only when a folder of the program's own inside your AppData\Local is allowed (PrismGuardRun passes "local"),
//! the three ways a program asks for that folder answer with the real one, but only to the program's own code (a
//! file in its own folder). Windows' own parts inside the program keep the container's folder: everywhere else in
//! your AppData\Local is still closed to them. Other folders are answered by Windows as before.
use minhook::MinHook;
use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureStackBackTrace;
use windows_sys::Win32::System::LibraryLoader::*;
use windows_sys::core::GUID;

type Known = unsafe extern "system" fn(*const GUID, u32, HANDLE, *mut *mut u16) -> i32;
type Folder = unsafe extern "system" fn(HWND, i32, HANDLE, u32, *mut u16) -> i32;
type Special = unsafe extern "system" fn(HWND, *mut u16, i32, i32) -> i32;
type Alloc = unsafe extern "system" fn(usize) -> *mut c_void;

/// FOLDERID_LocalAppData
const LOCAL_ID: GUID = GUID::from_u128(0xF1B32785_6FBA_4FCF_9D55_7B8E7F157091);
/// CSIDL_LOCAL_APPDATA
const LOCAL_CSIDL: i32 = 0x1c;

/// Your real AppData\Local, no NUL
static LOCAL: OnceLock<Vec<u16>> = OnceLock::new();
/// The program's own folder, lower case, no trailing backslash
static OWN: OnceLock<Vec<u16>> = OnceLock::new();
static KNOWN: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static FOLDER: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static SPECIAL: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static HOOKED: AtomicBool = AtomicBool::new(false);

pub unsafe fn start(local: Vec<u16>) {
    let mut buf = vec![0u16; 1024];
    // SAFETY: the program's own file name, into a buffer of the given size
    let n = unsafe { GetModuleFileNameW(std::ptr::null_mut(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
    let exe: Vec<u16> = buf[..n.min(buf.len())].iter().map(|c| crate::low(*c)).collect();
    let Some(cut) = exe.iter().rposition(|c| *c == b'\\' as u16) else { return };
    let _ = OWN.set(exe[..cut].to_vec());
    let _ = LOCAL.set(local);
    // SAFETY: Windows' functions, replaced by ours with the same signature
    unsafe {
        if !hook_shell() {
            crate::late::watch();
        }
    }
}

/// Puts the replacements in once the shell library is loaded; whether nothing is left to do
pub unsafe fn hook_shell() -> bool {
    if LOCAL.get().is_none() || HOOKED.load(Ordering::SeqCst) {
        return true;
    }
    let sh = c"shell32.dll";
    let known = crate::find(sh, c"SHGetKnownFolderPath");
    if known.is_null() || HOOKED.swap(true, Ordering::SeqCst) {
        return HOOKED.load(Ordering::SeqCst);
    }
    // SAFETY: the shell's functions and ours have the same signatures
    unsafe {
        for (at, to, keep) in [
            (known, my_known as *mut c_void, &KNOWN),
            (crate::find(sh, c"SHGetFolderPathW"), my_folder as *mut c_void, &FOLDER),
            (crate::find(sh, c"SHGetSpecialFolderPathW"), my_special as *mut c_void, &SPECIAL),
        ] {
            if !at.is_null()
                && let Ok(orig) = MinHook::create_hook(at, to)
            {
                keep.store(orig, Ordering::SeqCst);
                let _ = MinHook::enable_hook(at);
            }
        }
    }
    true
}

/// Whether the caller of the replaced function is the program's own code: the first return address on the stack
/// outside this library, in a file inside the program's folder
#[inline(never)]
fn from_program() -> bool {
    let Some(own) = OWN.get() else { return false };
    let mut frames = [std::ptr::null_mut::<c_void>(); 8];
    // SAFETY: documented calls with buffers of the given sizes
    unsafe {
        let n = RtlCaptureStackBackTrace(0, frames.len() as u32, frames.as_mut_ptr(), std::ptr::null_mut()) as usize;
        let module_of = |at: *const c_void| {
            let mut m: HMODULE = std::ptr::null_mut();
            let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
            if GetModuleHandleExW(flags, at as *const u16, &mut m) == 0 { std::ptr::null_mut() } else { m }
        };
        let me = module_of(from_program as *const c_void);
        let Some(caller) = frames[..n].iter().map(|f| module_of(*f)).find(|m| *m != me) else { return false };
        if caller.is_null() {
            return false;
        }
        let mut buf = [0u16; 1024];
        let len = GetModuleFileNameW(caller, buf.as_mut_ptr(), buf.len() as u32) as usize;
        let path = &buf[..len.min(buf.len())];
        path.len() > own.len() && path[own.len()] == b'\\' as u16 && path.iter().zip(own).all(|(a, b)| crate::low(*a) == *b)
    }
}

unsafe extern "system" fn my_known(id: *const GUID, flags: u32, token: HANDLE, out: *mut *mut u16) -> i32 {
    // SAFETY: the caller's GUID and out pointer, as SHGetKnownFolderPath takes them; the answer is allocated the way
    // the caller frees it (CoTaskMemFree)
    unsafe {
        if !id.is_null() && !out.is_null() && token.is_null() {
            let g = &*id;
            let (a, b) = (g, &LOCAL_ID);
            if a.data1 == b.data1 && a.data2 == b.data2 && a.data3 == b.data3 && a.data4 == b.data4 && from_program() {
                let alloc = [c"combase.dll", c"ole32.dll"].into_iter().map(|m| crate::find(m, c"CoTaskMemAlloc")).find(|p| !p.is_null());
                if let (Some(alloc), Some(local)) = (alloc, LOCAL.get()) {
                    let alloc: Alloc = std::mem::transmute(alloc);
                    let p = alloc((local.len() + 1) * 2) as *mut u16;
                    if !p.is_null() {
                        std::ptr::copy_nonoverlapping(local.as_ptr(), p, local.len());
                        *p.add(local.len()) = 0;
                        *out = p;
                        return S_OK;
                    }
                }
            }
        }
        let orig: Known = std::mem::transmute(KNOWN.load(Ordering::SeqCst));
        orig(id, flags, token, out)
    }
}

/// Writes the real folder into a MAX_PATH buffer; whether it fit
unsafe fn fill(path: *mut u16) -> bool {
    match LOCAL.get() {
        // SAFETY: the caller's buffer holds MAX_PATH characters, as these functions require
        Some(local) if local.len() < 260 => unsafe {
            std::ptr::copy_nonoverlapping(local.as_ptr(), path, local.len());
            *path.add(local.len()) = 0;
            true
        },
        _ => false,
    }
}

unsafe extern "system" fn my_folder(w: HWND, csidl: i32, token: HANDLE, flags: u32, path: *mut u16) -> i32 {
    // SAFETY: as SHGetFolderPathW takes them
    unsafe {
        if csidl & 0xff == LOCAL_CSIDL && token.is_null() && !path.is_null() && from_program() && fill(path) {
            return S_OK;
        }
        let orig: Folder = std::mem::transmute(FOLDER.load(Ordering::SeqCst));
        orig(w, csidl, token, flags, path)
    }
}

unsafe extern "system" fn my_special(w: HWND, path: *mut u16, csidl: i32, create: i32) -> i32 {
    // SAFETY: as SHGetSpecialFolderPathW takes them
    unsafe {
        if csidl & 0xff == LOCAL_CSIDL && !path.is_null() && from_program() && fill(path) {
            return 1;
        }
        let orig: Special = std::mem::transmute(SPECIAL.load(Ordering::SeqCst));
        orig(w, path, csidl, create)
    }
}
