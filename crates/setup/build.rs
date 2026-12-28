//! Packs what the installer puts on the computer into it, compressed: the files in PG_PAYLOAD_DIR, which tools/release.py
//! fills (PrismGuard's programs and its README and licences). Without it the installer carries nothing and says so.
//! Also gives the exe PrismGuard's icon, its version, and a manifest: version 6 of the common controls (its dialogs) and
//! "asInvoker", so that Windows doesn't ask for an administrator because the name says "Setup".
#[path = "../app/icon_raster.rs"]
mod raster;

use std::path::PathBuf;

fn ico(sizes: &[u32]) -> Vec<u8> {
    let mut head = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut data = Vec::new();
    for &n in sizes {
        // bitmaps in icons are BGRA, from the bottom up, then a mask Windows no longer needs
        let px: Vec<u8> = raster::pixels(n).chunks(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
        let n = n as usize;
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

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo>
  <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
    <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
    <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
  </windowsSettings></application>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application></compatibility>
</assembly>
"#;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../app/icon_raster.rs");
    println!("cargo:rerun-if-changed=../app/assets/prismguard.svg");
    println!("cargo:rerun-if-env-changed=PG_PAYLOAD_DIR");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let mut code = String::from("pub static FILES: &[(&str, usize, &[u8])] = &[\n");
    if let Some(dir) = std::env::var_os("PG_PAYLOAD_DIR").filter(|d| !d.is_empty()) {
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir).expect("PG_PAYLOAD_DIR").flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
        files.sort();
        assert!(files.iter().any(|f| f.file_name().is_some_and(|n| n == "PrismGuard.exe")), "PG_PAYLOAD_DIR holds no PrismGuard.exe");
        for f in files {
            println!("cargo:rerun-if-changed={}", f.display());
            let name = f.file_name().unwrap().to_string_lossy().into_owned();
            let bytes = std::fs::read(&f).unwrap();
            std::fs::write(out.join(format!("{name}.z")), miniz_oxide::deflate::compress_to_vec(&bytes, 9)).unwrap();
            code.push_str(&format!("    ({name:?}, {}, include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{name}.z\"))),\n", bytes.len()));
        }
    }
    code.push_str("];\n");
    std::fs::write(out.join("payload.rs"), code).unwrap();
    if std::env::var("CARGO_CFG_WINDOWS").is_err() {
        return;
    }
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let numbers = version.split(['.', '-', '+']).take(3).collect::<Vec<_>>().join(",");
    std::fs::write(out.join("setup.ico"), ico(&[16, 20, 24, 32, 40, 48, 64, 128, 256])).unwrap();
    std::fs::write(out.join("setup.manifest"), MANIFEST).unwrap();
    std::fs::write(
        out.join("setup.rc"),
        format!(
            r#"1 ICON "setup.ico"
1 24 "setup.manifest"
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
      VALUE "FileDescription", "PrismGuard Setup"
      VALUE "ProductName", "PrismGuard"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
      VALUE "InternalName", "PrismGuardSetup"
      VALUE "OriginalFilename", "PrismGuardSetup.exe"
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
    embed_resource::compile(out.join("setup.rc"), embed_resource::NONE).manifest_required().unwrap();
}
