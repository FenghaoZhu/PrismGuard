//! Gives the exe its icon and what Windows shows under "Details". GPUI uses resource 1 for the window and the taskbar as well.
#[path = "icon_raster.rs"]
mod raster;

fn ico(sizes: &[u32]) -> Vec<u8> {
    let mut head = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut data = Vec::new();
    for &n in sizes {
        // bitmaps in icons are BGRA
        let px: Vec<u8> = raster::pixels(n).chunks(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
        let n = n as usize;
        // a bitmap from the bottom up, then a mask Windows no longer needs
        let mask = n.div_ceil(32) * 4 * n;
        head.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        head.extend(((40 + px.len() + mask) as u32).to_le_bytes());
        head.extend(((6 + 16 * sizes.len() + data.len()) as u32).to_le_bytes());
        for v in [40, n as u32, n as u32 * 2, 1 | 32 << 16, 0, (px.len() + mask) as u32, 0, 0, 0, 0] {
            data.extend(v.to_le_bytes());
        }
        for row in px.chunks(n * 4).rev() {
            data.extend(row);
        }
        data.extend(vec![0; mask]);
    }
    head.extend(data);
    head
}

/// The title bar's logo is 24 pixels; drawn larger for sharp downscaling on any display scale
pub const LOGO: u32 = 72;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=icon_raster.rs");
    println!("cargo:rerun-if-changed=assets/prismguard.svg");
    let dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    if std::env::var("CARGO_CFG_WINDOWS").is_err() {
        return;
    }
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let numbers = version.split(['.', '-', '+']).take(3).collect::<Vec<_>>().join(",");
    std::fs::write(dir.join("app.ico"), ico(&[16, 20, 24, 32, 40, 48, 64, 128, 256])).unwrap();
    // the logo in the title bar: drawn here from the same picture and by the same code as the exe's and the tray's icons
    std::fs::write(dir.join("logo.rgba"), raster::pixels(LOGO)).unwrap();
    std::fs::write(
        dir.join("app.rc"),
        format!(
            r#"1 ICON "app.ico"
1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
FILEOS 0x40004L
FILETYPE 1L
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "PrismGuard"
      VALUE "ProductName", "PrismGuard"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
      VALUE "InternalName", "PrismGuard"
      VALUE "OriginalFilename", "PrismGuard.exe"
      VALUE "CompanyName", "Fenghao Zhu"
      VALUE "LegalCopyright", "Copyright 2026 Fenghao Zhu. PolyForm Noncommercial 1.0.0"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
        ),
    )
    .unwrap();
    #[cfg(windows)]
    embed_resource::compile(dir.join("app.rc"), embed_resource::NONE).manifest_required().unwrap();
}
