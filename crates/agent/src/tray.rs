//! The tray icon: a click opens the window, the menu also ends the agent. Notifications go out as
//! balloons, which Windows 11 shows as ordinary notifications.
use crate::Rec;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// The icon drawn at build time (build.rs) from crates/app/assets/prismguard.svg
mod icon {
    include!(concat!(env!("OUT_DIR"), "/tray_icon.rs"));

    /// RGBA for an `n`-pixel icon: the nearest drawn size, scaled by nearest neighbour if it isn't exact
    pub fn pixels(n: usize) -> Vec<u8> {
        let (mut at, mut s) = (0, SIZES[SIZES.len() - 1]);
        for &k in &SIZES {
            if k >= n {
                s = k;
                break;
            }
            at += k * k * 4;
        }
        if s < n {
            at -= s * s * 4;
        }
        let src = &RGBA[at..at + s * s * 4];
        if s == n {
            return src.to_vec();
        }
        (0..n * n).flat_map(|i| {
            let (x, y) = (i % n * s / n, i / n * s / n);
            let p = &src[(y * s + x) * 4..][..4];
            [p[0], p[1], p[2], p[3]]
        }).collect()
    }
}

pub const CLASS: &str = "PrismGuardAgentTray";
const TRAY: u32 = WM_APP;
const NOTE: u32 = WM_APP + 1;
const USE: u32 = WM_APP + 2;
const REFRESH: u32 = WM_APP + 3;

static WND: AtomicPtr<core::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());
static IN_USE: AtomicBool = AtomicBool::new(false);
static REC: std::sync::OnceLock<Arc<Rec>> = std::sync::OnceLock::new();
static TASKBAR: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The language of the settings, for the texts that follow
fn sync_lang() {
    if let Some(r) = REC.get() {
        pg_core::i18n::set(r.store.settings().lang);
    }
}

pub fn message(text: &str) {
    // SAFETY: two NUL-terminated strings
    unsafe { MessageBoxW(std::ptr::null_mut(), pg_win::wide(text).as_ptr(), pg_win::wide("PrismGuard").as_ptr(), MB_OK | MB_ICONWARNING) };
}

/// From any thread: shows a notification
pub fn notify(title: &str, body: &str) {
    let w = WND.load(Ordering::SeqCst);
    if w.is_null() {
        return;
    }
    let b = Box::new((title.to_string(), body.to_string()));
    // SAFETY: the box is taken back in the window procedure
    unsafe {
        if PostMessageW(w, NOTE, 0, Box::into_raw(b) as LPARAM) == 0 {
            // the message never arrives; nothing to free safely but the box we just leaked is small
        }
    }
}

/// From any thread: a camera or microphone is in use (red dot on the icon) or no longer, as Windows' record
/// (watch.rs) or what is seen live (live.rs) says
pub fn refresh_dot() {
    in_use(crate::watch::IN_USE.load(Ordering::SeqCst) || crate::live::IN_USE.load(Ordering::SeqCst));
}

fn in_use(on: bool) {
    if IN_USE.swap(on, Ordering::SeqCst) != on {
        let w = WND.load(Ordering::SeqCst);
        if !w.is_null() {
            unsafe { PostMessageW(w, USE, on as WPARAM, 0) };
        }
    }
}

/// The prism, with a red dot at the lower right while a device is in use
fn make_icon(dot: bool) -> HICON {
    // SAFETY: bitmaps of the stated size; the icon copies them, so they are deleted afterwards
    unsafe {
        let n = GetSystemMetrics(SM_CXSMICON).max(16) as usize;
        let mut px = icon::pixels(n);
        if dot {
            let (c, r) = (n as f32 * 0.74, n as f32 * 0.26);
            for y in 0..n {
                for x in 0..n {
                    let d = ((x as f32 + 0.5 - c).powi(2) + (y as f32 + 0.5 - c).powi(2)).sqrt();
                    if d <= r {
                        px[(y * n + x) * 4..][..4].copy_from_slice(&[240, 64, 72, 255]);
                    }
                }
            }
        }
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = n as i32;
        bi.bmiHeader.biHeight = -(n as i32);
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let color = CreateDIBSection(std::ptr::null_mut(), &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        let out = std::slice::from_raw_parts_mut(bits as *mut u8, n * n * 4);
        for (o, p) in out.chunks_mut(4).zip(px.chunks(4)) {
            o.copy_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
        let mask_bits = vec![0u8; n.div_ceil(16) * 2 * n];
        let mask = CreateBitmap(n as i32, n as i32, 1, 1, mask_bits.as_ptr() as _);
        let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let h = CreateIconIndirect(&info);
        DeleteObject(color);
        DeleteObject(mask);
        h
    }
}

fn data(w: HWND) -> NOTIFYICONDATAW {
    // SAFETY: a plain struct for which zeroes are valid
    let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    d.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    d.hWnd = w;
    d.uID = 1;
    d
}

fn copy(dst: &mut [u16], s: &str) {
    let w: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
    dst[..w.len()].copy_from_slice(&w);
    dst[w.len()] = 0;
}

fn paused() -> bool {
    REC.get().is_some_and(|r| r.paused.load(Ordering::Relaxed))
}

/// The tip over the icon: what PrismGuard is doing
fn tip() -> String {
    sync_lang();
    match (IN_USE.load(Ordering::SeqCst), paused()) {
        (true, _) => pg_core::tr("PrismGuard：摄像头或麦克风正在使用", "PrismGuard: camera or microphone in use"),
        (false, true) => pg_core::tr("PrismGuard：照明弹已关，不记录", "PrismGuard: Flare off, not recording"),
        (false, false) => pg_core::tr("PrismGuard：正在记录", "PrismGuard: recording"),
    }
}

/// From any thread: the tip is written again (Flare switched on or off)
pub fn refresh() {
    let w = WND.load(Ordering::SeqCst);
    if !w.is_null() {
        // SAFETY: a message to our own window
        unsafe { PostMessageW(w, REFRESH, 0, 0) };
    }
}

/// Flare's switch, from the menu: the same setting the window's switch changes
fn set_flare(on: bool) {
    if let Some(r) = REC.get() {
        let mut s = r.store.settings();
        s.flare = on;
        let _ = r.store.save_settings(&s);
        r.paused.store(!on, Ordering::Relaxed);
    }
}

fn add(w: HWND) {
    let mut d = data(w);
    d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    d.uCallbackMessage = TRAY;
    d.hIcon = make_icon(IN_USE.load(Ordering::SeqCst));
    copy(&mut d.szTip, &tip());
    // SAFETY: a filled-in struct
    unsafe { Shell_NotifyIconW(NIM_ADD, &d) };
}

/// Starts the window as a plain program: not through the Windows shell (ShellExecute), which first looks the path
/// up in its folder tree and so opens the desktop.ini of Desktop, Documents, Downloads, Pictures and Videos (tried)
fn open_window() {
    let Ok(me) = std::env::current_exe() else { return };
    let win = me.with_file_name("PrismGuard.exe");
    let _ = std::process::Command::new(&win).current_dir(me.parent().unwrap_or(std::path::Path::new("."))).spawn();
}

unsafe extern "system" fn proc_(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: all calls below are on our own window and structs
    unsafe {
        match m {
            TRAY => {
                match lp as u32 {
                    WM_LBUTTONUP => open_window(),
                    WM_RBUTTONUP => {
                        let menu = CreatePopupMenu();
                        sync_lang();
                        let off = paused();
                        AppendMenuW(menu, MF_STRING, 1, pg_win::wide(&pg_core::tr("打开 PrismGuard", "Open PrismGuard")).as_ptr());
                        let flare = if off { pg_core::tr("打开照明弹（开始记录）", "Turn Flare on (start recording)") } else { pg_core::tr("关闭照明弹（暂停记录）", "Turn Flare off (pause recording)") };
                        AppendMenuW(menu, MF_STRING, 3, pg_win::wide(&flare).as_ptr());
                        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                        AppendMenuW(menu, MF_STRING, 2, pg_win::wide(&pg_core::tr("退出 PrismGuard", "Quit PrismGuard")).as_ptr());
                        let mut p = POINT { x: 0, y: 0 };
                        GetCursorPos(&mut p);
                        SetForegroundWindow(w);
                        let c = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, w, std::ptr::null());
                        DestroyMenu(menu);
                        match c {
                            1 => open_window(),
                            2 => {
                                // the window waits on this event and closes too
                                let q = windows_sys::Win32::System::Threading::CreateEventW(std::ptr::null(), 1, 0, pg_win::wide(pg_win::QUIT_EVENT).as_ptr());
                                windows_sys::Win32::System::Threading::SetEvent(q);
                                DestroyWindow(w);
                            }
                            3 => {
                                set_flare(off);
                                PostMessageW(w, REFRESH, 0, 0);
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
                0
            }
            NOTE => {
                let b = Box::from_raw(lp as *mut (String, String));
                let mut d = data(w);
                d.uFlags = NIF_INFO;
                copy(&mut d.szInfoTitle, &b.0);
                copy(&mut d.szInfo, &b.1);
                d.dwInfoFlags = NIIF_INFO;
                Shell_NotifyIconW(NIM_MODIFY, &d);
                0
            }
            USE | REFRESH => {
                let mut d = data(w);
                d.uFlags = NIF_ICON | NIF_TIP;
                d.hIcon = make_icon(IN_USE.load(Ordering::SeqCst));
                copy(&mut d.szTip, &tip());
                Shell_NotifyIconW(NIM_MODIFY, &d);
                0
            }
            WM_CLOSE => {
                DestroyWindow(w);
                0
            }
            WM_DESTROY => {
                let d = data(w);
                Shell_NotifyIconW(NIM_DELETE, &d);
                WND.store(std::ptr::null_mut(), Ordering::SeqCst);
                PostQuitMessage(0);
                0
            }
            _ if m != 0 && m == TASKBAR.load(Ordering::SeqCst) => {
                // Explorer restarted: the icon has to be added again
                add(w);
                0
            }
            _ => DefWindowProcW(w, m, wp, lp),
        }
    }
}

/// Runs the message loop until the agent is told to end
pub fn run(rec: Arc<Rec>) {
    let _ = REC.set(rec);
    // SAFETY: standard window class registration and message loop
    unsafe {
        let inst = GetModuleHandleW(std::ptr::null());
        let class = pg_win::wide(CLASS);
        let wc = WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: inst, lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&wc);
        TASKBAR.store(RegisterWindowMessageW(pg_win::wide("TaskbarCreated").as_ptr()), Ordering::SeqCst);
        let w = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), WS_OVERLAPPED, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), inst, std::ptr::null());
        if w.is_null() {
            return;
        }
        WND.store(w, Ordering::SeqCst);
        add(w);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
