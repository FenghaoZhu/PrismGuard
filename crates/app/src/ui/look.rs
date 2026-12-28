//! How the window looks: colours, the icons (drawn here as SVG and coloured by the text colour), the logo (the same
//! prism as the program's icon), programs' own icons, and the small activity curves.
use gpui::*;
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Theme {
    /// The tint over the window's acrylic (see glass.rs); `solid` where there is no acrylic (pictures, old Windows)
    pub bg: Hsla,
    pub solid: Hsla,
    pub hover: Hsla,
    /// Borders of cards
    pub line: Hsla,
    /// Lines between rows
    pub rule: Hsla,
    /// The light along the top edge of a card
    pub shine: Hsla,
    /// Dialogs: nearly opaque, since nothing in the window can blur the page under them
    pub sheet: Hsla,
    pub text: Hsla,
    pub dim: Hsla,
    pub faint: Hsla,
    pub accent: Hsla,
    /// A card's fill, top and bottom (a little lighter than the page)
    pub card: (Hsla, Hsla),
}

/// The accent colours to choose from (Settings → 外观), as seen on the dark window; on the light one a deeper step
pub const ACCENTS: [u32; 6] = [0x5CC8F5, 0xA78BFA, 0x34D399, 0xF5A524, 0xF472B6, 0xF87171];

/// A colour of ours. While a tool is switched off, what belongs to it is drawn in grey (mute)
pub fn c(v: u32) -> Hsla {
    let h: Hsla = rgb(v).into();
    if muted() { gray(h) } else { h }
}

/// Colours for things told apart by colour (programs in a flow), in a fixed order: the validated categorical
/// palette's dark steps. The first is the one shown most.
pub const SERIES: [u32; 8] = [0x338CED, 0xE76624, 0x00A888, 0xD28E05, 0xE24D8B, 0x0AAC23, 0x9887EF, 0xEB6263];

/// The colour of the `i`-th thing; past eight they repeat
pub fn series(i: usize) -> Hsla {
    c(SERIES[i % SERIES.len()])
}

/// The ends that stand for "the rest", and the side that is not told apart by colour
pub const NEUTRAL: u32 = 0xA4A4B2;

/// A lighter step of a colour, for what moves along it
pub fn lighter(h: Hsla) -> Hsla {
    hsla(h.h, h.s, (h.l + 0.22).min(0.88), 1.)
}

/// The colour without its hue
pub fn gray(h: Hsla) -> Hsla {
    hsla(0., 0., h.l * 0.92, h.a)
}

thread_local! {
    static MUTE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static LIGHT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// From now on, colours of ours are grey (`on`) or coloured again; what it was before. Set while the parts of a
/// switched-off tool are made, and put back right after.
pub fn mute(on: bool) -> bool {
    MUTE.with(|m| m.replace(on))
}

pub fn muted() -> bool {
    MUTE.with(|m| m.get())
}

/// The colour that stands out against the page at this opacity: white on the dark window, black on the light one
pub fn w(a: f32) -> Hsla {
    if LIGHT.with(|l| l.get()) { hsla(0., 0., 0., a * 0.9) } else { hsla(0., 0., 1., a) }
}

/// The window's colours for a look (pg_core::Look): dark or light, how much of the backdrop shows through, the accent.
/// Sets what `w` gives from now on.
pub fn theme(look: &pg_core::Look) -> Theme {
    LIGHT.with(|l| l.set(look.light));
    // how much of the page's own colour lies over the backdrop: the more see-through, the less
    let tint = [0.86, 0.62, 0.40][look.clear.min(2) as usize];
    let accent: Hsla = rgb(ACCENTS[look.accent as usize % ACCENTS.len()]).into();
    let white = |a: f32| hsla(0., 0., 1., a);
    if look.light {
        Theme {
            bg: c(0xF3F4F8).opacity(tint),
            solid: c(0xF3F4F8),
            hover: w(0.06),
            line: w(0.10),
            rule: w(0.06),
            shine: white(0.9),
            sheet: c(0xFBFBFD).opacity(0.98),
            text: c(0x1B1C22),
            dim: c(0x585A66),
            faint: c(0x888A96),
            accent: hsla(accent.h, (accent.s * 0.9).min(1.), (accent.l - 0.16).max(0.3), 1.),
            card: (white(0.78), white(0.6)),
        }
    } else {
        Theme {
            bg: c(0x0C0D14).opacity(tint),
            solid: c(0x15161E),
            hover: w(0.075),
            line: w(0.085),
            rule: w(0.05),
            shine: w(0.22),
            sheet: c(0x191A23).opacity(0.97),
            text: c(0xF4F4F6),
            dim: c(0xA3A3AD),
            faint: c(0x74747E),
            accent,
            card: (w(0.065), w(0.03)),
        }
    }
}

/// The three tools' colours
pub const FLARE: u32 = 0xF5B942;
pub const NET: u32 = 0xF2707C;
pub const MASK: u32 = 0xA78BFA;
pub const GOOD: u32 = 0x4ADE80;

/// Line icons on a 24-unit grid, drawn with strokes; GPUI colours them with the text colour
const ICONS: &[(&str, &str)] = &[
    ("overview", r#"<rect x="3.5" y="3.5" width="7" height="7" rx="2"/><rect x="13.5" y="3.5" width="7" height="7" rx="2"/><rect x="3.5" y="13.5" width="7" height="7" rx="2"/><rect x="13.5" y="13.5" width="7" height="7" rx="2"/>"#),
    ("flare", r#"<path d="M11 3.5 12.9 9.6 19 11.5 12.9 13.4 11 19.5 9.1 13.4 3 11.5 9.1 9.6Z"/><path d="M18.5 2.5v4M16.5 4.5h4"/><path d="M19 17.5v3M17.5 19h3"/>"#),
    ("net", r#"<path d="M12 3 19.5 6v5.6c0 4.4-3.1 8-7.5 9.4-4.4-1.4-7.5-5-7.5-9.4V6Z"/><path d="M8 8.5l8 8M16 8.5l-8 8M12 4v16.5M4.8 12.5h14.4" stroke-width="1.2" opacity=".75"/>"#),
    ("mask", r#"<path d="M2.8 8.6c0-1 .8-1.6 1.8-1.4 2.4.6 4.9 1.4 7.4 1.4s5-.8 7.4-1.4c1-.2 1.8.4 1.8 1.4 0 4.6-2.6 8.2-5.7 8.2-1.8 0-2.6-1.6-3.5-1.6s-1.7 1.6-3.5 1.6c-3.1 0-5.7-3.6-5.7-8.2Z"/><path d="M6.6 11.4c.9-.9 2.5-.9 3.4.2M14 11.6c.9-1.1 2.5-1.1 3.4-.2"/>"#),
    ("rules", r#"<path d="M3.5 6.5 5 8l3-3M3.5 12.5 5 14l3-3M3.5 18.5 5 20l3-3"/><path d="M11.5 6.5h9M11.5 12.5h9M11.5 18.5h9"/>"#),
    ("settings", r#"<path d="M3.5 7h10M18.5 7h2M3.5 17h4M12.5 17h8"/><circle cx="16" cy="7" r="2.5"/><circle cx="10" cy="17" r="2.5"/>"#),
    ("plus", r#"<path d="M12 5v14M5 12h14"/>"#),
    ("play", r#"<path d="M8.5 5.5v13l10-6.5Z"/>"#),
    ("pause", r#"<path d="M9 6.5v11M15 6.5v11" stroke-width="2.6"/>"#),
    ("chevron", r#"<path d="m9.5 6 6 6-6 6"/>"#),
    ("back", r#"<path d="m14.5 6-6 6 6 6"/>"#),
    ("folder", r#"<path d="M3.5 7.5a2 2 0 0 1 2-2h4l2 2h7a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2Z"/>"#),
    ("program", r#"<rect x="3.5" y="4.5" width="17" height="15" rx="2.5"/><path d="M3.5 8.5h17"/>"#),
    ("min", r#"<path d="M6.5 12h11" stroke-width="1.1"/>"#),
    ("max", r#"<rect x="6.5" y="6.5" width="11" height="11" rx="1.5" stroke-width="1.1"/>"#),
    ("close", r#"<path d="m7 7 10 10M17 7 7 17" stroke-width="1.1"/>"#),
    ("down", r#"<path d="m6 9.5 6 6 6-6"/>"#),
    ("search", r#"<circle cx="10.8" cy="10.8" r="6.3"/><path d="m15.6 15.6 4.4 4.4"/>"#),
    ("shield", r#"<path d="M12 3 19.5 6v5.6c0 4.4-3.1 8-7.5 9.4-4.4-1.4-7.5-5-7.5-9.4V6Z"/><path d="m8.8 12 2.3 2.3 4.3-4.4"/>"#),
    ("power", r#"<path d="M12 3.5v7.5"/><path d="M7.1 6.4a7.2 7.2 0 1 0 9.8 0"/>"#),
    ("dot", r#"<circle cx="12" cy="12" r="4" fill="black" stroke="none"/>"#),
    // a whole round dot, for the flowing and pulsing marks of Flare's charts
    ("ball", r#"<circle cx="12" cy="12" r="12" fill="black" stroke="none"/>"#),
    ("clipboard", r#"<rect x="5.5" y="4.5" width="13" height="16" rx="2.5"/><path d="M9 4.5h6v3H9Z"/><path d="M9 12h6M9 15.5h4"/>"#),
    ("bolt", r#"<path d="M13 3 5.5 13.5H12l-1 7.5 7.5-10.5H12Z"/>"#),
    ("mic", r#"<rect x="9" y="3.5" width="6" height="11" rx="3"/><path d="M5.5 11.5a6.5 6.5 0 0 0 13 0M12 18v2.5M9 20.5h6"/>"#),
    ("camera", r#"<rect x="3" y="7" width="12.5" height="10" rx="2.5"/><path d="m15.5 10.5 5-3v9l-5-3"/>"#),
    ("task", r#"<rect x="3.5" y="5" width="17" height="15" rx="2.5"/><path d="M3.5 9.5h17M8 3v4M16 3v4M8.5 14.5l2 2 4-4"/>"#),
    ("gear", r#"<circle cx="12" cy="12" r="3"/><path d="M12 3.5v2.5M12 18v2.5M3.5 12H6M18 12h2.5M6 6l1.8 1.8M16.2 16.2 18 18M6 18l1.8-1.8M16.2 7.8 18 6"/>"#),
    ("globe", r#"<circle cx="12" cy="12" r="8.5"/><path d="M3.5 12h17M12 3.5c2.4 2.6 3.5 5.5 3.5 8.5s-1.1 5.9-3.5 8.5c-2.4-2.6-3.5-5.5-3.5-8.5s1.1-5.9 3.5-8.5Z"/>"#),
    ("lock", r#"<rect x="5" y="10.5" width="14" height="10" rx="2.5"/><path d="M8 10.5V8a4 4 0 0 1 8 0v2.5"/>"#),
    ("file", r#"<path d="M6.5 3.5h7l4 4v13h-11Z"/><path d="M13.5 3.5v4h4"/>"#),
    ("info", r#"<circle cx="12" cy="12" r="8.5"/><path d="M12 11v5.5M12 7.6v.1"/>"#),
    // a new version coming down
    ("update", r#"<path d="M12 3.5v11M7.5 10.5l4.5 4.5 4.5-4.5"/><path d="M4.5 16.5v3.5h15v-3.5"/>"#),
    ("lang", r#"<path d="M4 5.5h9M8.5 3.5v2M6 5.5c.5 3 2.5 5.5 5.5 7M11 5.5c-.8 3.6-3.4 6.6-6.5 8"/><path d="m12 20.5 3.8-9 3.8 9M13.3 17.5h5"/>"#),
];

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let name = path.strip_prefix("icons/").and_then(|p| p.strip_suffix(".svg")).unwrap_or("");
        Ok(ICONS.iter().find(|(n, _)| *n == name).map(|(_, body)| {
            Cow::Owned(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">{body}</svg>"#).into_bytes())
        }))
    }

    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(ICONS.iter().map(|(n, _)| SharedString::from(format!("icons/{n}.svg"))).collect())
    }
}

/// One of the icons above, `size` pixels, in `color`
pub fn icon(name: &str, size: f32, color: Hsla) -> Svg {
    svg().path(SharedString::from(format!("icons/{name}.svg"))).size(px(size)).flex_none().text_color(color)
}

fn png(w: u32, h: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let mut out = vec![];
    {
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().ok()?.write_image_data(rgba).ok()?;
    }
    Some(out)
}

/// The prism, as in the program's icon
pub fn logo() -> Arc<Image> {
    static LOGO: std::sync::OnceLock<Arc<Image>> = std::sync::OnceLock::new();
    let (n, px) = crate::ui::icon::LOGO;
    LOGO.get_or_init(|| Arc::new(Image::from_bytes(ImageFormat::Png, png(n, n, px).unwrap_or_default()))).clone()
}

/// Programs' own icons (48 pixels), read once per program
#[derive(Default)]
pub struct ProgramIcons(std::cell::RefCell<HashMap<String, Option<Arc<Image>>>>);

impl ProgramIcons {
    pub fn get(&self, exe: &str) -> Option<Arc<Image>> {
        if exe.is_empty() {
            return None;
        }
        let k = exe.to_lowercase();
        if let Some(v) = self.0.borrow().get(&k) {
            return v.clone();
        }
        let v = read_icon(exe).and_then(|(w, h, px)| png(w, h, &px)).map(|b| Arc::new(Image::from_bytes(ImageFormat::Png, b)));
        self.0.borrow_mut().insert(k, v.clone());
        v
    }
}

/// The program's first icon as RGBA
fn read_icon(exe: &str) -> Option<(u32, u32, Vec<u8>)> {
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    if !std::path::Path::new(exe).is_file() {
        return None;
    }
    // SAFETY: documented calls; the icon, its bitmaps and the DC are released
    unsafe {
        let mut h: HICON = std::ptr::null_mut();
        let mut id = 0u32;
        let path: Vec<u16> = exe.encode_utf16().chain(std::iter::once(0)).collect();
        let mut buf = [0u16; 260];
        buf[..path.len().min(260)].copy_from_slice(&path[..path.len().min(260)]);
        if PrivateExtractIconsW(buf.as_ptr(), 0, 48, 48, &mut h, &mut id, 1, 0) == 0 || h.is_null() {
            return None;
        }
        let mut ii: ICONINFO = std::mem::zeroed();
        let got = GetIconInfo(h, &mut ii) != 0;
        let mut out = None;
        if got && !ii.hbmColor.is_null() {
            let mut bm: BITMAP = std::mem::zeroed();
            GetObjectW(ii.hbmColor, size_of::<BITMAP>() as i32, (&raw mut bm).cast());
            let (w, hh) = (bm.bmWidth, bm.bmHeight);
            if w > 0 && hh > 0 && w <= 256 && hh <= 256 {
                let dc = CreateCompatibleDC(std::ptr::null_mut());
                let mut info: BITMAPINFO = std::mem::zeroed();
                info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
                info.bmiHeader.biWidth = w;
                info.bmiHeader.biHeight = -hh;
                info.bmiHeader.biPlanes = 1;
                info.bmiHeader.biBitCount = 32;
                let mut px = vec![0u8; (w * hh * 4) as usize];
                if GetDIBits(dc, ii.hbmColor, 0, hh as u32, px.as_mut_ptr().cast(), &mut info, DIB_RGB_COLORS) != 0 {
                    // old icons have no alpha: the mask says what is transparent
                    if px.chunks(4).all(|p| p[3] == 0) {
                        let mut m = vec![0u8; (w * hh * 4) as usize];
                        GetDIBits(dc, ii.hbmMask, 0, hh as u32, m.as_mut_ptr().cast(), &mut info, DIB_RGB_COLORS);
                        for (p, q) in px.chunks_mut(4).zip(m.chunks(4)) {
                            p[3] = if q[0] == 0 { 255 } else { 0 };
                        }
                    }
                    for p in px.chunks_mut(4) {
                        p.swap(0, 2);
                    }
                    out = Some((w as u32, hh as u32, px));
                }
                DeleteDC(dc);
            }
        }
        if got {
            DeleteObject(ii.hbmColor);
            DeleteObject(ii.hbmMask);
        }
        DestroyIcon(h);
        out
    }
}

/// A smooth curve of `values` (oldest first) filling its box, with the area under it lightly tinted
pub fn curve(values: Vec<f32>, color: Hsla) -> Canvas<()> {
    canvas(
        |_, _, _| (),
        move |b: Bounds<Pixels>, _, window: &mut Window, _| {
            let n = values.len();
            if n < 2 {
                return;
            }
            let max = values.iter().copied().fold(0f32, f32::max);
            let top = 0.15;
            let at = |i: usize| {
                let v = if max > 0. { values[i] / max } else { 0. };
                point(b.origin.x + b.size.width * (i as f32 / (n - 1) as f32), b.origin.y + b.size.height * (1. - top - (1. - top - 0.04) * v))
            };
            let pts: Vec<Point<Pixels>> = (0..n).map(at).collect();
            let trace = |p: &mut PathBuilder| {
                p.move_to(pts[0]);
                for i in 1..n {
                    let mid = point((pts[i - 1].x + pts[i].x) / 2., (pts[i - 1].y + pts[i].y) / 2.);
                    p.curve_to(mid, pts[i - 1]);
                }
                p.line_to(pts[n - 1]);
            };
            let mut fill = PathBuilder::fill();
            trace(&mut fill);
            fill.line_to(point(b.origin.x + b.size.width, b.origin.y + b.size.height));
            fill.line_to(point(b.origin.x, b.origin.y + b.size.height));
            fill.close();
            if let Ok(p) = fill.build() {
                window.paint_path(p, color.opacity(0.10));
            }
            let mut line = PathBuilder::stroke(px(1.6));
            trace(&mut line);
            if let Ok(p) = line.build() {
                window.paint_path(p, color);
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::{Assets, ICONS, png, read_icon};
    use gpui::AssetSource;

    #[test]
    fn a_programs_own_icon() {
        let (w, h, px) = read_icon(r"C:\Windows\explorer.exe").expect("explorer.exe has an icon");
        assert!(w >= 32 && h >= 32 && px.len() == (w * h * 4) as usize);
        assert!(px.chunks(4).any(|p| p[3] == 255) && px.chunks(4).any(|p| p[3] == 0), "drawn, with a transparent edge");
        assert!(read_icon(r"C:\no such folder\none.exe").is_none());
        assert!(png(w, h, &px).is_some_and(|b| b.starts_with(b"\x89PNG")));
    }

    #[test]
    fn icons_are_there() {
        for (n, _) in ICONS {
            let svg = Assets.load(&format!("icons/{n}.svg")).unwrap().unwrap();
            assert!(svg.starts_with(b"<svg"));
        }
        assert!(Assets.load("icons/none.svg").unwrap().is_none());
    }
}
