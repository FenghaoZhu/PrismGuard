//! `--screenshot file.png`: draws a number of frames behind all other windows, saves a picture, ends. Taken from AirScope.
use std::path::{Path, PathBuf};

use gpui::{App, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Storage::Xps::PrintWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

fn handle(w: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(w).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
        _ => None,
    }
}

pub fn lower(w: &Window) {
    if let Some(h) = handle(w) {
        unsafe { SetWindowPos(h, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    }
}

pub fn after(w: &mut Window, frames: u32, path: PathBuf) {
    step(w, frames, path, std::time::Instant::now());
}

fn step(w: &mut Window, left: u32, path: PathBuf, since: std::time::Instant) {
    w.on_next_frame(move |w: &mut Window, cx: &mut App| {
        // At least a second, so that everything has been laid out (PRISMGUARD_SHOT_MS: longer, to catch what moves at
        // another moment)
        let wait = std::env::var("PRISMGUARD_SHOT_MS").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(1000).max(1000);
        if left > 0 || (since.elapsed().as_millis() as u64) < wait {
            w.refresh();
            return step(w, left.saturating_sub(1), path, since);
        }
        let ok = handle(w).is_some_and(|h| save(h, &path).is_ok());
        if !ok {
            eprintln!("The picture couldn't be saved.");
        }
        cx.quit();
    });
    w.refresh();
}

fn save(h: HWND, path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        GetClientRect(h, &mut r);
        let (wd, hg) = (r.right - r.left, r.bottom - r.top);
        if wd <= 0 || hg <= 0 {
            return Err("empty window".into());
        }
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, wd, hg);
        let old = SelectObject(dc, bmp);
        // 1: only the client area, 2: include content drawn by the graphics card.
        let done = PrintWindow(h, dc, 1 | 2);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = wd;
        info.bmiHeader.biHeight = -hg;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut px = vec![0u8; (wd * hg * 4) as usize];
        SelectObject(dc, old);
        let lines = GetDIBits(dc, bmp, 0, hg as u32, px.as_mut_ptr().cast(), &mut info, DIB_RGB_COLORS);
        DeleteObject(bmp);
        DeleteDC(dc);
        ReleaseDC(std::ptr::null_mut(), screen);
        if done == 0 || lines == 0 {
            return Err("no picture".into());
        }
        let rgb: Vec<u8> = px.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
        if let Some(d) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(d)?;
        }
        let mut e = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path)?), wd as u32, hg as u32);
        e.set_color(png::ColorType::Rgb);
        e.set_depth(png::BitDepth::Eight);
        e.write_header()?.write_image_data(&rgb)?;
    }
    Ok(())
}
