//! A contained program's icon in the notification area. Explorer takes no messages from a program in a container
//! (tried: Shell_NotifyIconW fails with "access denied" there, at every window isolation level MXC has), so chat
//! programs lose their tray icon, and with it the way back to a window closed to the tray. Shell_NotifyIconW is
//! replaced here: the request goes over a pipe to PrismGuardRun outside the container, which puts the icon there for
//! the program (crates/run/src/tray.rs). Clicks on the icon go from Explorer straight to the program's own window.
//!
//! Windows' shell library is often loaded late (QQ loads it on first use): late.rs puts the replacement in then.
use minhook::MinHook;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::{Mutex, OnceLock};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;

type Notify = unsafe extern "system" fn(u32, *const c_void) -> i32;
type GetRect = unsafe extern "system" fn(*const c_void, *mut RECT) -> i32;

/// The largest NOTIFYICONDATAW there is (976 bytes on 64-bit Windows), with room to spare
pub const MAX: usize = 1024;
/// Not a Shell_NotifyIconW message: Shell_NotifyIconGetRect (where the icon is, for a program placing its menu)
pub const RECT_MSG: u32 = 0xFFFF_0001;

static PIPE: OnceLock<Vec<u16>> = OnceLock::new();
static NOTIFY: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static RECT_FN: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static HOOKED: AtomicBool = AtomicBool::new(false);
/// The open pipe (a HANDLE), 0 while there is none
static CONN: Mutex<usize> = Mutex::new(0);

/// Starts replacing Shell_NotifyIconW; `pipe` is PrismGuardRun's pipe, NUL-terminated
pub unsafe fn start(pipe: Vec<u16>) {
    let _ = PIPE.set(pipe);
    // SAFETY: Windows' functions, replaced by ours with the same signature
    unsafe {
        if !hook_shell() {
            crate::late::watch();
        }
    }
}

/// Puts the replacement in once the shell library is loaded; whether nothing is left to do
pub unsafe fn hook_shell() -> bool {
    if PIPE.get().is_none() || HOOKED.load(Ordering::SeqCst) {
        return true;
    }
    let at = crate::find(c"shell32.dll", c"Shell_NotifyIconW");
    if at.is_null() || HOOKED.swap(true, Ordering::SeqCst) {
        return HOOKED.load(Ordering::SeqCst);
    }
    // SAFETY: the shell's function and ours have the same signature
    unsafe {
        match MinHook::create_hook(at, my_notify as *mut c_void) {
            Ok(orig) => {
                NOTIFY.store(orig, Ordering::SeqCst);
                let _ = MinHook::enable_hook(at);
                let r = crate::find(c"shell32.dll", c"Shell_NotifyIconGetRect");
                if !r.is_null()
                    && let Ok(orig) = MinHook::create_hook(r, my_rect as *mut c_void)
                {
                    RECT_FN.store(orig, Ordering::SeqCst);
                    let _ = MinHook::enable_hook(r);
                }
            }
            Err(_) => HOOKED.store(false, Ordering::SeqCst),
        }
    }
    HOOKED.load(Ordering::SeqCst)
}

/// One request: the call's message and the program's NOTIFYICONDATAW (or NOTIFYICONIDENTIFIER) as it is, 64-bit both
/// sides; the answer starts with what the call returned and the error it left (and, for RECT_MSG, the rectangle)
fn ask(msg: u32, data: &[u8], back: &mut [u8]) -> bool {
    let Some(pipe) = PIPE.get() else { return false };
    let mut req = Vec::with_capacity(8 + data.len());
    req.extend_from_slice(&msg.to_le_bytes());
    req.extend_from_slice(&(data.len() as u32).to_le_bytes());
    req.extend_from_slice(data);
    let mut conn = CONN.lock().unwrap_or_else(|p| p.into_inner());
    for _ in 0..2 {
        // SAFETY: plain file calls on a pipe handle kept here
        unsafe {
            if *conn == 0 {
                let h = CreateFileW(pipe.as_ptr(), GENERIC_READ | GENERIC_WRITE, 0, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut());
                if h == INVALID_HANDLE_VALUE {
                    return false;
                }
                *conn = h as usize;
            }
            let h = *conn as HANDLE;
            let mut n = 0u32;
            let mut got = 0u32;
            if WriteFile(h, req.as_ptr(), req.len() as u32, &mut n, std::ptr::null_mut()) != 0
                && n as usize == req.len()
                && ReadFile(h, back.as_mut_ptr(), back.len() as u32, &mut got, std::ptr::null_mut()) != 0
                && got as usize == back.len()
            {
                return true;
            }
            CloseHandle(h);
            *conn = 0;
        }
    }
    false
}

fn word(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

unsafe extern "system" fn my_notify(msg: u32, data: *const c_void) -> i32 {
    // SAFETY: the program hands a NOTIFYICONDATAW whose first field is its size
    unsafe {
        if !data.is_null() {
            let size = (*(data as *const u32) as usize).clamp(4, MAX);
            let bytes = std::slice::from_raw_parts(data as *const u8, size);
            let mut back = [0u8; 8];
            if ask(msg, bytes, &mut back) {
                SetLastError(word(&back, 4));
                return word(&back, 0) as i32;
            }
        }
        // PrismGuardRun isn't there: Windows' own answer (which refuses a contained program)
        let orig: Notify = std::mem::transmute(NOTIFY.load(Ordering::SeqCst));
        orig(msg, data)
    }
}

unsafe extern "system" fn my_rect(id: *const c_void, rect: *mut RECT) -> i32 {
    // SAFETY: a NOTIFYICONIDENTIFIER whose first field is its size, and a RECT to fill
    unsafe {
        if !id.is_null() && !rect.is_null() {
            let size = (*(id as *const u32) as usize).clamp(4, 64);
            let bytes = std::slice::from_raw_parts(id as *const u8, size);
            let mut back = [0u8; 24];
            if ask(RECT_MSG, bytes, &mut back) {
                *rect = RECT { left: word(&back, 8) as i32, top: word(&back, 12) as i32, right: word(&back, 16) as i32, bottom: word(&back, 20) as i32 };
                return word(&back, 0) as i32;
            }
        }
        let orig: GetRect = std::mem::transmute(RECT_FN.load(Ordering::SeqCst));
        orig(id, rect)
    }
}
