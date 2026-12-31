//! Windows' shell library is often loaded late (QQ loads it on first use), so replacements in it (tray.rs,
//! folders.rs) are put in as soon as it is there: after every library load until then.
use minhook::MinHook;
use std::ffi::c_void;
use std::sync::Once;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

type LoadDll = unsafe extern "system" fn(*const u16, *const u32, *const c_void, *mut *mut c_void) -> i32;

static LOAD: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static ON: Once = Once::new();
static DONE: AtomicBool = AtomicBool::new(false);

/// Watches library loads (once), until every replacement waiting for a library is in
pub unsafe fn watch() {
    ON.call_once(|| {
        let at = crate::find(c"ntdll.dll", c"LdrLoadDll");
        // SAFETY: Windows' loader function, replaced by ours with the same signature
        unsafe {
            if !at.is_null()
                && let Ok(orig) = MinHook::create_hook(at, my_load as *mut c_void)
            {
                LOAD.store(orig, Ordering::SeqCst);
                let _ = MinHook::enable_hook(at);
            }
        }
    });
}

unsafe extern "system" fn my_load(path: *const u16, flags: *const u32, name: *const c_void, handle: *mut *mut c_void) -> i32 {
    // SAFETY: the original, called as it was asked for; then the replacements, each put in once
    unsafe {
        let orig: LoadDll = std::mem::transmute(LOAD.load(Ordering::SeqCst));
        let r = orig(path, flags, name, handle);
        if !DONE.load(Ordering::Relaxed) {
            let tray = crate::tray::hook_shell();
            let folders = crate::folders::hook_shell();
            // and user32.dll, for a program that loads it late (ids.rs)
            let user = crate::ids::hook_user();
            if tray && folders && user {
                DONE.store(true, Ordering::SeqCst);
            }
        }
        r
    }
}
