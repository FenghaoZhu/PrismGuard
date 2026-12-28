//! The window's glass. Windows 11 draws its acrylic material behind the whole window: the desktop compositor (DWM)
//! blurs and tints what lies behind the window on the graphics card, live, also while the window is dragged. GPUI then
//! draws the page over it with transparency (its swap chain has an alpha channel), so the page is never blurred by us
//! and costs nothing extra to draw.
//!
//! Limits, from Windows itself: the material is only drawn while the window is active and "Transparency effects" is
//! on in Windows' settings (and not in battery saver); otherwise Windows fills the window with a plain dark colour,
//! which the page's own tint is made to look right over. Neither DWM nor GPUI 0.3 can blur part of the window's own
//! content (for example the page under a dialog), so dialogs are drawn nearly opaque instead. The frame is not
//! extended into the window (DwmExtendFrameIntoClientArea): Windows would then draw its own caption buttons under
//! PrismGuard's.
use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::*;

fn handle(w: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(w).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
        _ => None,
    }
}

fn set(h: HWND, what: DWMWINDOWATTRIBUTE, v: i32) -> bool {
    // SAFETY: a documented attribute with a 4-byte value
    unsafe { DwmSetWindowAttribute(h, what as u32, (&raw const v).cast(), 4) == 0 }
}

/// The look's backdrop behind the window (acrylic, mica or none), light or dark title-bar colours, round corners.
/// Whether a backdrop shows: false for a plain colour, and when Windows didn't take the material (before Windows 11
/// 22H2); the page then draws its own solid background.
pub fn apply(w: &Window, look: &pg_core::Look) -> bool {
    let Some(h) = handle(w) else { return false };
    set(h, DWMWA_USE_IMMERSIVE_DARK_MODE, if look.light { 0 } else { 1 });
    set(h, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND);
    let kind = match look.backdrop {
        pg_core::Backdrop::Acrylic => DWMSBT_TRANSIENTWINDOW,
        pg_core::Backdrop::Mica => DWMSBT_MAINWINDOW,
        pg_core::Backdrop::Solid => DWMSBT_NONE,
    };
    set(h, DWMWA_SYSTEMBACKDROP_TYPE, kind) && look.backdrop != pg_core::Backdrop::Solid
}
