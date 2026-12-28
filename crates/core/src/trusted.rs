//! Open-source programs that report nothing about you: Flare leaves them alone.

use crate::file_name;

/// An open-source program that sends nothing about you to anyone: Flare doesn't watch it (its records are not
/// kept or shown). Known by a folder in its path (lower case, between backslashes) or by its file's name.
pub struct Trusted {
    pub id: &'static str,
    pub name: &'static str,
    /// Parts of the path any of which marks it ("\\program files\\git\\")
    pub paths: &'static [&'static str],
    /// File names any of which marks it, wherever it is
    pub files: &'static [&'static str],
}

/// The open-source programs PrismGuard trusts unless you say otherwise: their code is public, and neither their
/// makers nor their code send usage or other data anywhere (checked from their documentation and settings; a
/// program that only checks for its own updates counts). Programs with telemetry are left out, open source or not
/// (Firefox, Visual Studio Code, Zed), and so are programs that talk to their maker's service with your account.
/// An interpreter (Python, Node.js, Perl) is trusted itself: a script it runs is not checked.
pub const TRUSTED: &[Trusted] = &[
    Trusted { id: "prismguard", name: "PrismGuard", paths: &[], files: &["prismguard.exe", "prismguardagent.exe", "prismguardrun.exe", "prismguardservice.exe", "prismguarduninstall.exe"] },
    Trusted { id: "git", name: "Git", paths: &[r"\program files\git\", r"\programs\git\"], files: &[] },
    Trusted { id: "python", name: "Python", paths: &[r"\programs\python\", r"\uv\python\"], files: &["python.exe", "pythonw.exe", "py.exe", "pyw.exe"] },
    Trusted { id: "uv", name: "uv", paths: &[], files: &["uv.exe", "uvx.exe", "uvw.exe"] },
    Trusted { id: "rust", name: "Rust (cargo, rustc)", paths: &[r"\.cargo\bin\", r"\.rustup\"], files: &[] },
    Trusted { id: "node", name: "Node.js", paths: &[r"\program files\nodejs\"], files: &[] },
    Trusted { id: "cmake", name: "CMake", paths: &[r"\program files\cmake\"], files: &[] },
    Trusted { id: "perl", name: "Strawberry Perl", paths: &[r"\strawberry\perl\", r"\strawberry\c\"], files: &[] },
    Trusted { id: "miktex", name: "MiKTeX", paths: &[r"\miktex\"], files: &[] },
    Trusted { id: "blender", name: "Blender", paths: &[r"\blender foundation\"], files: &[] },
    Trusted { id: "handbrake", name: "HandBrake", paths: &[r"\program files\handbrake\"], files: &[] },
    Trusted { id: "qbittorrent", name: "qBittorrent", paths: &[r"\program files\qbittorrent\"], files: &[] },
    Trusted { id: "ollama", name: "Ollama", paths: &[r"\programs\ollama\"], files: &[] },
    Trusted { id: "nextcloud", name: "Nextcloud", paths: &[r"\program files\nextcloud\"], files: &[] },
    Trusted { id: "sunshine", name: "Sunshine", paths: &[r"\program files\sunshine\"], files: &[] },
    Trusted { id: "moonlight", name: "Moonlight", paths: &[r"\program files\moonlight game streaming\", r"\program files\moonlight v+\"], files: &[] },
    Trusted { id: "7zip", name: "7-Zip", paths: &[r"\program files\7-zip\"], files: &[] },
    Trusted { id: "notepadpp", name: "Notepad++", paths: &[r"\program files\notepad++\"], files: &[] },
    Trusted { id: "vlc", name: "VLC", paths: &[r"\program files\videolan\vlc\"], files: &[] },
    Trusted { id: "keepassxc", name: "KeePassXC", paths: &[r"\program files\keepassxc\"], files: &[] },
    Trusted { id: "obs", name: "OBS Studio", paths: &[r"\program files\obs-studio\"], files: &[] },
    Trusted { id: "gimp", name: "GIMP", paths: &[r"\program files\gimp 2\", r"\program files\gimp 3\"], files: &[] },
    Trusted { id: "inkscape", name: "Inkscape", paths: &[r"\program files\inkscape\"], files: &[] },
    Trusted { id: "libreoffice", name: "LibreOffice", paths: &[r"\program files\libreoffice\"], files: &[] },
    Trusted { id: "wireguard", name: "WireGuard", paths: &[r"\program files\wireguard\"], files: &[] },
    Trusted { id: "winmerge", name: "WinMerge", paths: &[r"\program files\winmerge\"], files: &[] },
];

/// The trusted program (TRUSTED) a program file is, if any
pub fn trusted_builtin(exe: &str) -> Option<&'static Trusted> {
    if exe.is_empty() {
        return None;
    }
    let low = exe.replace('/', "\\").to_lowercase();
    let file = file_name(&low);
    TRUSTED.iter().find(|t| t.paths.iter().any(|p| low.contains(p)) || t.files.contains(&file))
}

#[cfg(test)]
mod tests {
    use crate::*;

    /// Made-up folders: what a container refused a chat program that may use its own folder in 文档
    #[test]
    fn trusted_programs() {
        let mut s = Settings::default();
        for exe in [r"C:\Program Files\Git\usr\bin\ssh.exe", r"C:\Users\Demo\.cargo\bin\cargo.exe", r"D:\Work\proj\.venv\Scripts\python.exe", r"D:\PrismGuard\PrismGuard.exe"] {
            assert!(s.is_trusted(exe), "{exe}");
        }
        for exe in [r"C:\Program Files\Tencent\QQNT\QQ.exe", r"C:\Program Files\Mozilla Firefox\firefox.exe", ""] {
            assert!(!s.is_trusted(exe), "{exe}");
        }
        s.trust_off.push("git".into());
        s.trusted.push(r"c:\tools\mine.exe".into());
        assert!(!s.is_trusted(r"C:\Program Files\Git\cmd\git.exe"));
        assert!(s.is_trusted(r"C:\Tools\Mine.exe"));
        let back = Settings::from_text(&s.to_text());
        assert_eq!((back.trusted, back.trust_off), (s.trusted.clone(), s.trust_off.clone()));
    }
}
