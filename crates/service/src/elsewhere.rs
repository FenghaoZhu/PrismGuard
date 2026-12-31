//! Files outside the protected folders, for the programs a person follows everywhere (pg_core::FOLLOWED: AI assistants
//! such as Claude, which read and write files of yours wherever you work). Only what is the person's is recorded: not
//! Windows and installed programs, not programs' own data (AppData, a program's own folder, its ".name" folder in the
//! user folder), not downloaded packages, and not what tools keep for themselves (.git, build output).
use crate::places::to_drive;
use crate::procs;
use crate::sink::{Follow, Sink};
use pg_core::Kind;
use std::collections::HashMap;
use std::sync::OnceLock;

/// Package caches in a user folder: files fetched from the internet, not the person's
const CACHES: [&str; 12] = [
    r".cargo\registry\", r".cargo\git\", r".rustup\", r".npm\", r".nuget\packages\", r".gradle\", r".m2\repository\", r".cache\", r".bun\install\", r".vscode\extensions\", r".cursor\extensions\", r".dotnet\",
];

/// Folders that tools fill for themselves inside a project (version history, packages, build output)
const MACHINE: [&str; 8] = [r"\.git\", r"\node_modules\", r"\__pycache__\", r"\.venv\", r"\target\debug\", r"\target\release\", r"\.vs\", r"\.idea\"];

/// Windows, installed programs and their shared data, lower case, ending with '\'
fn system() -> &'static [String] {
    static D: OnceLock<Vec<String>> = OnceLock::new();
    D.get_or_init(|| ["windir", "ProgramFiles", "ProgramFiles(x86)", "ProgramData"].iter().filter_map(|v| std::env::var(v).ok()).filter(|d| !d.is_empty()).map(|d| format!("{}\\", d.trim_end_matches('\\').to_lowercase())).collect())
}

/// The folder that holds the user folders ("c:\users\"), lower case
fn users() -> &'static str {
    static D: OnceLock<String> = OnceLock::new();
    D.get_or_init(|| std::env::var("PUBLIC").ok().and_then(|p| std::path::Path::new(&p).parent().map(|d| d.to_string_lossy().to_lowercase())).filter(|d| d.len() > 3).map(|d| format!("{}\\", d.trim_end_matches('\\'))).unwrap_or_else(|| r"c:\users\".into()))
}

/// Where a program keeps itself: its folder, or the one above when that is a "bin" or "Scripts" folder (a toolchain
/// reading its own libraries)
fn tree(dir: &str) -> &str {
    let d = dir.trim_end_matches('\\');
    match d.rsplit_once('\\') {
        Some((up, last)) if last == "bin" || last == "scripts" => &dir[..up.len() + 1],
        _ => dir,
    }
}

/// Whether a file (its path, lower case) is the person's, for a program that keeps itself in `trees` and is called
/// `names` (file names without ".exe")
pub fn theirs(full: &str, trees: &[&str], names: &[&str], system: &[String], users: &str) -> bool {
    let b = full.as_bytes();
    if b.len() < 4 || !b[0].is_ascii_alphabetic() || &b[1..3] != b":\\" || full.ends_with('\\') {
        return false;
    }
    if system.iter().any(|d| full.starts_with(d.as_str())) || trees.iter().any(|t| !t.is_empty() && full.starts_with(t)) {
        return false;
    }
    // a command tried as a path
    if pg_core::not_a_file(full) || MACHINE.iter().any(|m| full.contains(m)) || full.rsplit('\\').next() == Some("desktop.ini") {
        return false;
    }
    if let Some(rest) = full.strip_prefix(users) {
        let inside = rest.split_once('\\').map_or("", |(_, i)| i);
        if inside.starts_with(r"appdata\") || CACHES.iter().any(|c| inside.starts_with(c)) || names.iter().any(|n| !n.is_empty() && inside.strip_prefix('.').is_some_and(|i| i.starts_with(n))) {
            return false;
        }
    }
    true
}

fn stem(low: &str) -> &str {
    let f = low.rsplit('\\').next().unwrap_or(low);
    f.strip_suffix(".exe").unwrap_or(f)
}

/// A file event outside the protected folders: recorded when its program, or the program a tool works for, is
/// followed by the user it runs as
pub fn record(sink: &Sink, follows: &HashMap<String, Follow>, drives: &[(String, String)], pid: u32, kind: Kind, path: &[u16], at: u64) {
    let p = procs::get(pid);
    let Some(f) = follows.get(&p.sid) else { return };
    let a = procs::actor(&p);
    if !f.has(&a.low) && !f.has(&p.low) {
        return;
    }
    let shown = to_drive(path, drives);
    // a stream (file.pdf:Zone.Identifier) is the file itself
    let shown = match shown.get(2..).and_then(|r| r.find(':')) {
        Some(i) => &shown[..i + 2],
        None => &shown[..],
    };
    if !theirs(&shown.to_lowercase(), &[tree(&p.dir), tree(&a.dir)], &[stem(&p.low), stem(&a.low)], system(), users()) {
        return;
    }
    sink.hit(&p.sid, &a.exe, a.name(), kind, &pg_core::file_target(&f.name, shown), at);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_yours() {
        let sys = vec![r"c:\windows\".to_string(), r"c:\program files\".to_string(), r"c:\programdata\".to_string()];
        let claude = |full: &str| theirs(full, &[r"c:\users\example\appdata\local\demo\9.9\"], &["claude"], &sys, r"c:\users\");
        // the person's files: a project on another drive, documents, a key in the user folder
        assert!(claude(r"d:\projects\demo\src\main.rs"));
        assert!(claude(r"c:\users\example\source\notes.txt"));
        assert!(claude(r"c:\users\example\.aws\credentials"));
        assert!(claude(r"d:\photos\2026\made-up.jpg"));
        // not the person's
        for not in [
            r"c:\windows\fonts\demo.ttf",
            r"c:\program files\windowsapps\demo\app\resources.pak",
            r"c:\users\example\appdata\local\temp\x.tmp",
            r"c:\users\example\appdata\local\demo\9.9\lib.dll",
            r"c:\users\example\.claude\settings.json",
            r"c:\users\example\.claude.json",
            r"c:\users\example\.cargo\registry\src\demo\lib.rs",
            r"d:\projects\demo\.git\index",
            r"d:\projects\demo\target\debug\demo.exe",
            r"d:\projects\demo\node_modules\x\index.js",
            r"d:\projects\demo\desktop.ini",
            r"d:\projects\demo\",
            r"\device\mup\server\share\x.txt",
        ] {
            assert!(!claude(not), "{not}");
        }
        assert_eq!(tree(r"c:\users\example\.cargo\bin\"), r"c:\users\example\.cargo\");
        assert_eq!(tree(r"d:\projects\demo\.venv\scripts\"), r"d:\projects\demo\.venv\");
        assert_eq!(tree(r"c:\demo\app\"), r"c:\demo\app\");
        assert_eq!(stem(r"c:\demo\claude.exe"), "claude");
    }

    #[test]
    fn followed_by_name_or_path() {
        let f = Follow { name: "其他位置".into(), programs: vec!["claude.exe".into(), r"c:\demo\helper.exe".into()] };
        assert!(f.has(r"c:\users\example\appdata\local\demo\9.9\claude.exe") && f.has(r"c:\program files\windowsapps\demo\app\claude.exe"));
        assert!(f.has(r"c:\demo\helper.exe") && !f.has(r"d:\helper.exe") && !f.has(r"c:\demo\notclaude.exe"));
    }
}
