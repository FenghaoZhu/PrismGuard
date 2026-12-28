//! The icon: white light through a glass prism, split into the spectrum (drawn by tools/icon.py from Snell's law and
//! the glass's dispersion). build.rs draws assets/prismguard.svg into the exe's icon and into the title bar's logo
//! with icon_raster.rs; the tray program's build.rs does the same for the tray. No program carries an SVG renderer
//! for it.

/// The title bar's logo: 72 by 72 pixels, RGBA
pub const LOGO: (u32, &[u8]) = (72, include_bytes!(concat!(env!("OUT_DIR"), "/logo.rgba")));
