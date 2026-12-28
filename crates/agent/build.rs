//! Draws the icon (crates/app/assets/prismguard.svg) at the sizes the tray may need, so the tray program carries
//! only pixels.
#[path = "../app/icon_raster.rs"]
mod raster;

const SIZES: [u32; 8] = [16, 20, 24, 28, 32, 40, 48, 64];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../app/icon_raster.rs");
    println!("cargo:rerun-if-changed=../app/assets/prismguard.svg");
    let dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let rgba: Vec<u8> = SIZES.iter().flat_map(|&n| raster::pixels(n)).collect();
    std::fs::write(dir.join("tray.rgba"), rgba).unwrap();
    std::fs::write(dir.join("tray_icon.rs"), format!("pub const SIZES: [usize; {}] = {:?};\npub static RGBA: &[u8] = include_bytes!(\"tray.rgba\");\n", SIZES.len(), SIZES)).unwrap();
}
