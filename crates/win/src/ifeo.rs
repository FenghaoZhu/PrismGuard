//! "Always start under protection" through Image File Execution Options (IFEO), the way Windows itself lets a
//! debugger or a task-manager replacement take a program's place: when anything asks Windows to start a program that
//! has a `Debugger` value there, Windows starts the debugger instead, with the program's command line after it. The
//! program itself never runs. PrismGuard puts PrismGuardRun there, so the program only ever starts inside its
//! container (or with its mask).
//!
//! Each entry is narrowed to one file: the key named after the file name gets `UseFilter` = 1, and a subkey
//! "PrismGuard <hash>" holds `FilterFullPath` (that file's path) and the `Debugger`; other programs of the same name
//! are left alone. Windows' short 8.3 path of the file gets an entry of its own, so the short name doesn't get round
//! it. The keys are in HKEY_LOCAL_MACHINE: adding and removing needs an administrator (a UAC prompt), reading doesn't.
//!
//! What it doesn't cover (no driver): a program started by its own launcher with the debug flag (Windows leaves IFEO
//! out then; that is how PrismGuardRun itself starts it), a copy of the program under another path or name, and a
//! hard link or folder junction that reaches it by another path. The service, when installed, stops those afterwards.

/// Where Windows looks, under HKEY_LOCAL_MACHINE
pub const IFEO: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options";
const PREFIX: &str = "PrismGuard ";
/// What follows PrismGuardRun in the Debugger value; the program's path comes after it
pub const FLAG: &str = "--ifeo";

/// One program Windows hands to PrismGuardRun
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// FilterFullPath: the path as written there
    pub path: String,
    /// The program PrismGuardRun is told to start (the long path; the same as `path` but for short-path entries)
    pub exe: String,
    /// PrismGuardRun.exe the Debugger value starts
    pub run: String,
}

/// FNV-1a of the lower-case path: the subkey's name for one program
pub fn sub_name(path: &str) -> String {
    let mut h: u32 = 0x811c_9dc5;
    for b in path.to_lowercase().bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    format!("{PREFIX}{h:08x}")
}

/// The Debugger value: PrismGuardRun with the program to start (Windows appends the command line it was asked for)
pub fn debugger(run: &str, exe: &str) -> String {
    format!("\"{run}\" {FLAG} \"{exe}\"")
}

/// The other way round: PrismGuardRun and the program, from a Debugger value PrismGuard wrote
pub fn parse_debugger(v: &str) -> Option<(String, String)> {
    let v = v.trim().strip_prefix('"')?;
    let (run, rest) = v.split_once('"')?;
    let rest = rest.trim_start().strip_prefix(FLAG)?.trim_start().strip_prefix('"')?;
    let (exe, _) = rest.split_once('"')?;
    Some((run.to_string(), exe.to_string()))
}

/// The file name a path's IFEO key is named after
pub fn key_name(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or(path).to_lowercase()
}

/// PrismGuard's own programs: taking PrismGuardRun's place would stop every protected start
pub fn ours(exe: &str) -> bool {
    key_name(exe).starts_with("prismguard")
}

/// Splits off the first `n` arguments of a Windows command line, read the way the C runtime reads them, and returns
/// them with the rest of the line exactly as it was (spaces after the last one taken off)
pub fn split_head(line: &str, n: usize) -> (Vec<String>, &str) {
    let mut out = vec![];
    let b = line.as_bytes();
    let mut i = 0;
    for k in 0..n {
        while i < b.len() && (b[i] == b' ' || b[i] == b'\t') {
            i += 1;
        }
        if i >= b.len() {
            break;
        }
        let mut arg = String::new();
        if k == 0 {
            // the program's own name: quotes only group, backslashes are plain
            if b[i] == b'"' {
                let end = line[i + 1..].find('"').map(|e| i + 1 + e).unwrap_or(b.len());
                arg.push_str(&line[i + 1..end]);
                i = (end + 1).min(b.len());
            } else {
                let end = line[i..].find([' ', '\t']).map(|e| i + e).unwrap_or(b.len());
                arg.push_str(&line[i..end]);
                i = end;
            }
        } else {
            let mut quoted = false;
            let mut slashes = 0usize;
            while i < b.len() {
                let c = b[i];
                if c == b'\\' {
                    slashes += 1;
                    i += 1;
                    continue;
                }
                if c == b'"' {
                    arg.extend(std::iter::repeat_n('\\', slashes / 2));
                    if slashes % 2 == 1 {
                        arg.push('"');
                    } else if quoted && b.get(i + 1) == Some(&b'"') {
                        arg.push('"');
                        i += 1;
                    } else {
                        quoted = !quoted;
                    }
                    slashes = 0;
                    i += 1;
                    continue;
                }
                arg.extend(std::iter::repeat_n('\\', slashes));
                slashes = 0;
                if !quoted && (c == b' ' || c == b'\t') {
                    break;
                }
                let ch = line[i..].chars().next().unwrap_or(' ');
                arg.push(ch);
                i += ch.len_utf8();
            }
            arg.extend(std::iter::repeat_n('\\', slashes));
        }
        out.push(arg);
    }
    while i < b.len() && (b[i] == b' ' || b[i] == b'\t') {
        i += 1;
    }
    (out, &line[i..])
}

/// The command line Windows handed the debugger, after "PrismGuardRun --ifeo <program>": the program as the starter
/// wrote it and then its arguments. Returns the arguments exactly as written. The program may be written with or
/// without quotes, even with spaces in it, or by its name alone.
pub fn arguments_after_image<'a>(orig: &'a str, exe: &str) -> &'a str {
    let o = orig.trim_start();
    let lower = o.to_lowercase();
    let e = exe.to_lowercase();
    // unquoted full path with spaces in it ("C:\Program Files\x\a.exe arg")
    if lower.starts_with(&e) && o[e.len()..].chars().next().is_none_or(|c| c == ' ' || c == '\t') {
        return o[e.len()..].trim_start();
    }
    split_head(o, 1).1
}

#[cfg(windows)]
mod reg {
    use super::*;
    use crate::{Key, wide};
    use windows_sys::Win32::System::Registry::*;

    fn text(k: &Key, name: &str) -> Option<String> {
        k.values().into_iter().find(|(n, _, _)| n.eq_ignore_ascii_case(name)).and_then(|(_, t, d)| crate::reg_text(t, &d))
    }

    fn dword(k: &Key, name: &str) -> Option<u32> {
        k.values().into_iter().find(|(n, _, _)| n.eq_ignore_ascii_case(name)).and_then(|(_, t, d)| (t == REG_DWORD && d.len() >= 4).then(|| u32::from_le_bytes([d[0], d[1], d[2], d[3]])))
    }

    /// PrismGuard's entries under `base` (IFEO, or a test key)
    pub fn entries_in(root: HKEY, base: &str) -> Vec<Entry> {
        let Some(top) = Key::open(root, base) else { return vec![] };
        let mut v = vec![];
        for name in top.subkeys() {
            let Some(k) = Key::open(root, &format!(r"{base}\{name}")) else { continue };
            if dword(&k, "UseFilter").unwrap_or(0) == 0 {
                continue;
            }
            for sub in k.subkeys().into_iter().filter(|s| s.starts_with(PREFIX)) {
                let Some(s) = Key::open(root, &format!(r"{base}\{name}\{sub}")) else { continue };
                let (Some(path), Some((run, exe))) = (text(&s, "FilterFullPath"), text(&s, "Debugger").and_then(|d| parse_debugger(&d))) else { continue };
                v.push(Entry { path, exe, run });
            }
        }
        v
    }

    pub fn entries() -> Vec<Entry> {
        entries_in(HKEY_LOCAL_MACHINE, IFEO)
    }

    /// Whether Windows hands `exe` to PrismGuardRun (only its own entry is read)
    pub fn guarded_in(root: HKEY, base: &str, exe: &str) -> bool {
        let key = format!(r"{base}\{}", key_name(exe));
        Key::open(root, &key).is_some_and(|k| dword(&k, "UseFilter").unwrap_or(0) != 0) && Key::open(root, &format!(r"{key}\{}", sub_name(exe))).is_some_and(|s| text(&s, "FilterFullPath").is_some_and(|p| p.eq_ignore_ascii_case(exe)))
    }

    pub fn guarded(exe: &str) -> bool {
        guarded_in(HKEY_LOCAL_MACHINE, IFEO, exe)
    }

    fn create(root: HKEY, path: &str) -> Result<HKEY, String> {
        let mut h = std::ptr::null_mut();
        // SAFETY: documented call; the handle is closed by the caller
        let r = unsafe { RegCreateKeyExW(root, wide(path).as_ptr(), 0, std::ptr::null(), 0, KEY_READ | KEY_WRITE, std::ptr::null(), &mut h, std::ptr::null_mut()) };
        if r != 0 { Err(format!("registry: error {r} ({path})")) } else { Ok(h) }
    }

    fn set_text(h: HKEY, name: &str, v: &str) -> Result<(), String> {
        let w = wide(v);
        // SAFETY: a NUL-terminated string of the stated size
        let r = unsafe { RegSetValueExW(h, wide(name).as_ptr(), 0, REG_SZ, w.as_ptr() as _, (w.len() * 2) as u32) };
        if r != 0 { Err(format!("registry: error {r} ({name})")) } else { Ok(()) }
    }

    fn set_dword(h: HKEY, name: &str, v: u32) -> Result<(), String> {
        // SAFETY: four bytes
        let r = unsafe { RegSetValueExW(h, wide(name).as_ptr(), 0, REG_DWORD, (&raw const v).cast(), 4) };
        if r != 0 { Err(format!("registry: error {r} ({name})")) } else { Ok(()) }
    }

    fn close(h: HKEY) {
        // SAFETY: a key we opened
        unsafe { RegCloseKey(h) };
    }

    /// Windows' short 8.3 path of a file, when it has one that differs
    pub fn short_path(path: &str) -> Option<String> {
        use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;
        let w = wide(path);
        let mut buf = vec![0u16; 1024];
        // SAFETY: the buffer's length is given
        let n = unsafe { GetShortPathNameW(w.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
        let s = (n > 0 && n < buf.len()).then(|| String::from_utf16_lossy(&buf[..n]))?;
        (!s.eq_ignore_ascii_case(path)).then_some(s)
    }

    fn add_one(root: HKEY, base: &str, path: &str, exe: &str, run: &str) -> Result<(), String> {
        let key = format!(r"{base}\{}", key_name(path));
        if let Some(k) = Key::open(root, &key) {
            // a subkey without FilterFullPath matches every path once UseFilter is on: it would take the place of ours
            // and change how Windows treats every program of this name, so it is left as it is
            if dword(&k, "UseFilter").unwrap_or(0) == 0 {
                for s in k.subkeys() {
                    if Key::open(root, &format!(r"{key}\{s}")).is_some_and(|sk| text(&sk, "FilterFullPath").is_none()) {
                        return Err(format!("{key}\\{s} already exists without FilterFullPath; not changed"));
                    }
                }
            }
        }
        let h = create(root, &key)?;
        let r = set_dword(h, "UseFilter", 1);
        close(h);
        r?;
        let s = create(root, &format!(r"{key}\{}", sub_name(path)))?;
        let r = set_text(s, "FilterFullPath", path).and_then(|_| set_text(s, "Debugger", &debugger(run, exe)));
        close(s);
        r
    }

    /// Hands `exe` to `run` from now on (administrator): its long path and, if it has one, its short path
    pub fn add_in(root: HKEY, base: &str, exe: &str, run: &str) -> Result<(), String> {
        if ours(exe) {
            return Err("PrismGuard's own programs can't be handed to PrismGuardRun".into());
        }
        if !run.to_lowercase().ends_with("\\prismguardrun.exe") {
            return Err("not PrismGuardRun.exe".into());
        }
        add_one(root, base, exe, exe, run)?;
        if let Some(short) = short_path(exe) {
            add_one(root, base, &short, exe, run)?;
        }
        Ok(())
    }

    pub fn add(exe: &str, run: &str) -> Result<(), String> {
        add_in(HKEY_LOCAL_MACHINE, IFEO, exe, run)
    }

    /// Deletes a key with everything under it
    fn delete_tree(root: HKEY, path: &str) -> bool {
        // SAFETY: documented call
        unsafe { RegDeleteTreeW(root, wide(path).as_ptr()) == 0 }
    }

    fn delete_value(root: HKEY, key: &str, name: &str) {
        // SAFETY: documented call
        unsafe { RegDeleteKeyValueW(root, wide(key).as_ptr(), wide(name).as_ptr()) };
    }

    /// Takes away every entry that starts `exe` (administrator), and what PrismGuard added around them when nothing
    /// else is left there; how many entries were taken away
    pub fn remove_in(root: HKEY, base: &str, exe: &str) -> Result<usize, String> {
        let mut n = 0;
        let mut names: Vec<String> = vec![key_name(exe)];
        for e in entries_in(root, base) {
            if e.exe.eq_ignore_ascii_case(exe) && !names.contains(&key_name(&e.path)) {
                names.push(key_name(&e.path));
            }
        }
        for name in names {
            let key = format!(r"{base}\{name}");
            let Some(k) = Key::open(root, &key) else { continue };
            for sub in k.subkeys().into_iter().filter(|s| s.starts_with(PREFIX)) {
                let p = format!(r"{key}\{sub}");
                let starts_it = Key::open(root, &p).and_then(|s| text(&s, "Debugger")).and_then(|d| parse_debugger(&d)).is_some_and(|(_, e)| e.eq_ignore_ascii_case(exe));
                if starts_it {
                    if !delete_tree(root, &p) {
                        return Err(format!("{p} could not be deleted"));
                    }
                    n += 1;
                }
            }
            drop(k);
            // UseFilter only stays while someone's filtered entries are there; the key only while it holds anything
            let Some(k) = Key::open(root, &key) else { continue };
            if k.subkeys().is_empty() {
                let only_filter = k.values().iter().all(|(v, _, _)| v.eq_ignore_ascii_case("UseFilter"));
                drop(k);
                if only_filter {
                    delete_tree(root, &key);
                } else {
                    delete_value(root, &key, "UseFilter");
                }
            }
        }
        Ok(n)
    }

    pub fn remove(exe: &str) -> Result<usize, String> {
        remove_in(HKEY_LOCAL_MACHINE, IFEO, exe)
    }
}

#[cfg(windows)]
pub use reg::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debugger_values_both_ways() {
        let run = r"C:\Program Files\PrismGuard\PrismGuardRun.exe";
        let exe = r"D:\Demo Apps\示例网盘\示例网盘.exe";
        let d = debugger(run, exe);
        assert_eq!(d, r#""C:\Program Files\PrismGuard\PrismGuardRun.exe" --ifeo "D:\Demo Apps\示例网盘\示例网盘.exe""#);
        assert_eq!(parse_debugger(&d), Some((run.to_string(), exe.to_string())));
        assert_eq!(parse_debugger(r#""C:\Other\argus-launcher.exe" --task-manager"#), None, "someone else's");
        assert_eq!(key_name(exe), "示例网盘.exe");
        assert_eq!(sub_name(exe), sub_name(&exe.to_uppercase()), "the case doesn't matter");
        assert!(sub_name(exe).starts_with("PrismGuard "));
        assert!(ours(run) && !ours(exe));
    }

    #[test]
    fn heads_of_command_lines() {
        let (h, rest) = split_head(r#""C:\Program Files\PrismGuard\PrismGuardRun.exe" --ifeo "D:\Demo\rogue.exe" "D:\Demo\rogue.exe" --open "a b.txt""#, 3);
        assert_eq!(h, vec![r"C:\Program Files\PrismGuard\PrismGuardRun.exe", "--ifeo", r"D:\Demo\rogue.exe"]);
        assert_eq!(rest, r#""D:\Demo\rogue.exe" --open "a b.txt""#);
        let (h, rest) = split_head(r#"run.exe --inner "C:\a\b.exe"   x  "y z""#, 3);
        assert_eq!(h, vec!["run.exe", "--inner", r"C:\a\b.exe"]);
        assert_eq!(rest, r#"x  "y z""#, "the rest exactly as written");
        let (h, rest) = split_head(r#"p a\\"b c" d\"e"#, 3);
        assert_eq!(h, vec!["p", r#"a\b c"#, r#"d"e"#]);
        assert_eq!(rest, "");
        assert_eq!(split_head("only", 3), (vec!["only".to_string()], ""));
    }

    #[test]
    fn arguments_however_the_program_was_written() {
        let exe = r"C:\Program Files\Demo\rogue.exe";
        assert_eq!(arguments_after_image(r#""C:\Program Files\Demo\rogue.exe" --x "a b""#, exe), r#"--x "a b""#);
        assert_eq!(arguments_after_image(r"C:\Program Files\Demo\rogue.exe --x", exe), "--x", "unquoted, with a space in it");
        assert_eq!(arguments_after_image(r"c:\program files\demo\ROGUE.EXE", exe), "");
        assert_eq!(arguments_after_image("rogue.exe /silent", exe), "/silent", "by its name alone");
        assert_eq!(arguments_after_image(r#"rogue "D:\x y.txt""#, exe), r#""D:\x y.txt""#);
        assert_eq!(arguments_after_image("", exe), "");
    }

    /// The registry part, in a scratch key of this user's (HKEY_CURRENT_USER) instead of HKEY_LOCAL_MACHINE
    #[cfg(windows)]
    #[test]
    fn entries_in_a_scratch_key() {
        use windows_sys::Win32::System::Registry::HKEY_CURRENT_USER;
        let base = format!(r"Software\PrismGuard-test-ifeo-{}", std::process::id());
        let run = r"C:\Program Files\PrismGuard\PrismGuardRun.exe";
        let exe = r"D:\Demo\rogue.exe";
        let same_name = r"D:\Other\rogue.exe";
        // someone else's entry for the same file name, and a key of another program
        let other = format!(r"{base}\rogue.exe\Elsewhere");
        let h = reg_create(&other);
        reg_close(h);
        let h = reg_create(&format!(r"{base}\notepad.exe"));
        reg_close(h);
        assert!(add_in(HKEY_CURRENT_USER, &base, exe, run).is_err(), "a subkey without FilterFullPath is left alone");
        crate::Key::open(HKEY_CURRENT_USER, &base).unwrap();
        // SAFETY: the scratch key made above
        unsafe { windows_sys::Win32::System::Registry::RegDeleteTreeW(HKEY_CURRENT_USER, crate::wide(&format!(r"{base}\rogue.exe")).as_ptr()) };
        add_in(HKEY_CURRENT_USER, &base, exe, run).unwrap();
        add_in(HKEY_CURRENT_USER, &base, same_name, run).unwrap();
        assert!(add_in(HKEY_CURRENT_USER, &base, run, run).is_err(), "not PrismGuardRun itself");
        let mut e = entries_in(HKEY_CURRENT_USER, &base);
        e.sort_by(|a, b| a.path.cmp(&b.path));
        assert_eq!(e, vec![Entry { path: exe.into(), exe: exe.into(), run: run.into() }, Entry { path: same_name.into(), exe: same_name.into(), run: run.into() }]);
        assert!(guarded_in(HKEY_CURRENT_USER, &base, &exe.to_uppercase()));
        assert!(!guarded_in(HKEY_CURRENT_USER, &base, r"D:\Third\rogue.exe"));
        assert_eq!(remove_in(HKEY_CURRENT_USER, &base, exe), Ok(1));
        assert!(crate::Key::open(HKEY_CURRENT_USER, &format!(r"{base}\rogue.exe")).is_some(), "the other path's entry stays");
        assert_eq!(remove_in(HKEY_CURRENT_USER, &base, same_name), Ok(1));
        assert!(crate::Key::open(HKEY_CURRENT_USER, &format!(r"{base}\rogue.exe")).is_none(), "nothing left: the key goes");
        assert!(crate::Key::open(HKEY_CURRENT_USER, &format!(r"{base}\notepad.exe")).is_some(), "other programs' keys stay");
        assert_eq!(remove_in(HKEY_CURRENT_USER, &base, exe), Ok(0));
        // SAFETY: the scratch key made above
        unsafe { windows_sys::Win32::System::Registry::RegDeleteTreeW(HKEY_CURRENT_USER, crate::wide(&base).as_ptr()) };
    }

    #[cfg(windows)]
    fn reg_create(path: &str) -> windows_sys::Win32::System::Registry::HKEY {
        use windows_sys::Win32::System::Registry::*;
        let mut h = std::ptr::null_mut();
        // SAFETY: documented call
        unsafe { RegCreateKeyExW(HKEY_CURRENT_USER, crate::wide(path).as_ptr(), 0, std::ptr::null(), 0, KEY_ALL_ACCESS, std::ptr::null(), &mut h, std::ptr::null_mut()) };
        h
    }

    #[cfg(windows)]
    fn reg_close(h: windows_sys::Win32::System::Registry::HKEY) {
        // SAFETY: a key made by reg_create
        unsafe { windows_sys::Win32::System::Registry::RegCloseKey(h) };
    }
}
