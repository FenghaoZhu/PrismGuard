//! PrismGuardRun: starts a program you chose to protect inside a Microsoft MXC process container.
//!   PrismGuardRun <program.exe> [arguments...]
//!
//! What the program gets: the folders you allowed for it, read and write; its own
//! folder if that is inside your user folder (otherwise Windows' and Program Files are readable anyway);
//! network if you left it on; the clipboard to write to, and to read only if you allowed it. Everything else in
//! your user folder and on other drives is closed to it. Your protected folders are closed even when they lie
//! inside an allowed folder; one you allowed for this program itself (chat programs: 下载) is open to it.
//!
//! With the mask it also gets stand-in user folders (its %USERPROFILE%, %APPDATA% and %LOCALAPPDATA% point
//! into PrismGuard's records folder), and with "replace inside the program" PrismGuardMask.dll in front of its imports
//! (pg-inject), for made-up device ids and stand-ins even for full paths; with "only its own windows" it is put in a job
//! that can't use other programs' windows. Those two need this program in between: inside the container it runs as
//!   PrismGuardRun --inner <program.exe> [arguments...]
//! The same library shows the program a made-up computer (pg_core::fakepc, crates/mask/src/ids.rs): every program in a
//! container, unless you chose the real one for it, and without a container those with "replace inside".
//!
//! An always-protected program (pg_win::ifeo) is handed over by Windows itself, in place of the program, as
//!   PrismGuardRun --ifeo <program.exe> <the command line it was started with>
//! The program has not run at that point. It is then always started protected (in the container unless its mask is
//! on), through --inner, which starts it with the debug flag so that Windows doesn't hand it over again.
//!
//! If the program isn't set to be protected or masked it is started normally. If the container can't be made, or the
//! mask can't be put on, the program is not started at all: it never silently runs unprotected.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg(windows)]

use mxc_sdk::v1::{self, configs::{CaptureDenials, ProcessContainerConfig}, policy::*};
use pg_core::{AppRule, Event, Kind, Lang, Outcome, Place, STAND_IN_DIRS, Settings, mask_id, place_file};
use pg_store::Store;
use std::path::Path;

mod keep;
mod tray;

fn message(text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    // in session 0 (started by a service, for example) nobody would see the box and it would wait for ever; tests read
    // the text instead
    if verbose() || pg_win::session_of(std::process::id()) == Some(0) {
        eprintln!("{text}");
        return;
    }
    // SAFETY: two NUL-terminated strings
    unsafe { MessageBoxW(std::ptr::null_mut(), pg_win::wide(text).as_ptr(), pg_win::wide("PrismGuard").as_ptr(), MB_OK | MB_ICONWARNING) };
}

/// One argument as CommandLineToArgvW reads it back
fn quote(a: &str) -> String {
    if !a.is_empty() && !a.contains([' ', '\t', '"']) {
        return a.to_string();
    }
    let mut out = String::from('"');
    let mut slashes = 0;
    for c in a.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', slashes * 2 + 1));
                out.push('"');
                slashes = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', slashes));
                out.push(c);
                slashes = 0;
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', slashes * 2));
    out.push('"');
    out
}

fn inside(path: &str, folder: &str) -> bool {
    let (p, f) = (path.to_lowercase().replace('/', "\\"), folder.to_lowercase().replace('/', "\\"));
    let f = f.trim_end_matches('\\');
    p == f || p.starts_with(&format!("{f}\\"))
}

const VAR: &str = "PRISMGUARD_MASK";

/// The mask of one start: what the program's environment gets, and whether this program has to be in between
#[derive(Clone)]
pub struct Masked {
    /// The stand-in user folder; empty when only the notification-area icon needs PrismGuardMask.dll (tray.rs)
    pub root: String,
    pub env: Vec<(String, String)>,
    /// --inner is needed (replace inside, or only its own windows)
    pub inner: bool,
    /// PrismGuard's own folder (this program and PrismGuardMask.dll)
    pub home: String,
}

/// A made-up but steady set of device ids for one program: from a secret kept in your records and the program's path
pub fn fake_ids(secret: &[u8], exe: &str) -> (String, u32, String) {
    let mut h: u128 = 0x6c62272e_07bb0142_62b82175_6295c58d;
    let mut more = |b: u8| {
        h ^= b as u128;
        h = h.wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013B);
    };
    for &b in secret {
        more(b);
    }
    more(0);
    for b in exe.to_lowercase().bytes() {
        more(b);
    }
    for _ in 0..16 {
        more(0x5a);
    }
    let x = h;
    // a version-4 GUID, written the way Windows writes MachineGuid
    let guid = format!("{:08x}-{:04x}-4{:03x}-{:x}{:03x}-{:012x}", (x >> 96) as u32, (x >> 80) as u16, (x >> 64) as u16 & 0xfff, 8 + ((x >> 62) as u8 & 3), (x >> 48) as u16 & 0xfff, x as u64 & 0xffff_ffff_ffff);
    let serial = (x >> 17) as u32 ^ (x >> 71) as u32;
    const ABC: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ0123456789";
    let name: String = (0..7).map(|i| ABC[((x >> (i * 9 + 3)) as usize) % ABC.len()] as char).collect();
    (guid, serial, format!("DESKTOP-{name}"))
}

/// What PrismGuardMask.dll needs to show one program its made-up computer (ids.rs), and that computer's name
fn made_up(pc: &pg_core::fakepc::Pc, n: &[u8; 32], serial: u32, cards: &[pg_win::Card], cameras: bool) -> (Vec<String>, String) {
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    let kind = |c: &pg_win::Card| c.luid >> 48;
    let mut seen: Vec<[u8; 6]> = vec![];
    let mut macs = vec![];
    for c in cards {
        for m in &c.macs {
            if seen.contains(m) {
                continue;
            }
            // the first wired card gets the made-up computer's address, every other one another of its own
            let more = seen.len() as u8;
            let mut new = match kind(c) {
                6 if c.hardware => pc.mac,
                71 => [0x8c, 0x1d, 0x96, n[28], n[29], n[30]],
                _ => [m[0], m[1], m[2], n[25], n[26], n[27]],
            };
            while macs.iter().any(|(_, x)| *x == new) {
                new[5] = new[5].wrapping_add(more | 1);
            }
            seen.push(*m);
            macs.push((*m, new));
        }
    }
    let mut v = vec![format!("ids={}", hex(&n[16..])), format!("macs={}", macs.iter().map(|(a, b)| format!("{}>{}", hex(a), hex(b))).collect::<Vec<_>>().join(",")), format!("serial={serial:08x}"), format!("name={}", pc.name), format!("cameras={}", cameras as u8)];
    // a VPN's card and a virtual machine's aren't shown, unless there is no other way to the network
    if cards.iter().any(|c| c.hardware && c.up) {
        v.push(format!("hide={}", cards.iter().filter(|c| !c.hardware && kind(c) != 24).map(|c| format!("{:x}", c.luid)).collect::<Vec<_>>().join(",")));
    }
    v.extend(pc.items());
    (v, pc.name.clone())
}

/// The environment's variables that hold the computer's name, with the made-up one (a company's domain stays), and those
/// that say who is connected by remote desktop
fn names(name: &str, now: impl Fn(&str) -> Option<String>) -> Vec<(String, String)> {
    let real = now("COMPUTERNAME").unwrap_or_default();
    let mut v = vec![("COMPUTERNAME".to_string(), name.to_string())];
    for (k, before) in [("USERDOMAIN", ""), ("USERDOMAIN_ROAMINGPROFILE", ""), ("LOGONSERVER", r"\\")] {
        if now(k).is_none_or(|t| t.trim_start_matches('\\').eq_ignore_ascii_case(&real)) {
            v.push((k.to_string(), format!("{before}{name}")));
        }
    }
    if now("CLIENTNAME").is_some_and(|t| !t.is_empty()) {
        v.push(("CLIENTNAME".to_string(), String::new()));
    }
    if now("SESSIONNAME").is_some_and(|t| !t.is_empty()) {
        v.push(("SESSIONNAME".to_string(), "Console".to_string()));
    }
    v
}

/// The real 文档, 桌面, 下载, 图片, 视频, 音乐 folders, each with the name of its stand-in
fn real_folders() -> Vec<(String, &'static str)> {
    use windows_sys::Win32::UI::Shell::*;
    let ids = [(&FOLDERID_Documents, "Documents"), (&FOLDERID_Desktop, "Desktop"), (&FOLDERID_Downloads, "Downloads"), (&FOLDERID_Pictures, "Pictures"), (&FOLDERID_Videos, "Videos"), (&FOLDERID_Music, "Music")];
    let mut out = vec![];
    for (id, name) in ids {
        let mut p = std::ptr::null_mut();
        // SAFETY: documented call; the string is freed with CoTaskMemFree
        unsafe {
            if SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut p) == 0 && !p.is_null() {
                let n = (0..).take_while(|&i| *p.add(i) != 0).count();
                out.push((String::from_utf16_lossy(std::slice::from_raw_parts(p, n)), name));
            }
            windows_sys::Win32::System::Com::CoTaskMemFree(p as _);
        }
    }
    out
}

/// Makes the stand-in folder and works out what the program is handed
pub fn prepare(store: &Store, exe: &str, rule: &AppRule, lang: Lang) -> Masked {
    let root = store.dir().join("mask").join(mask_id(exe));
    for d in STAND_IN_DIRS.iter().chain(&[r"AppData\Local\Temp"]) {
        let _ = std::fs::create_dir_all(root.join(d));
    }
    let r = root.to_string_lossy().into_owned();
    let home = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_string_lossy().into_owned())).unwrap_or_default();
    let mut env = vec![];
    if rule.mask_folders {
        env.push(("USERPROFILE".to_string(), r.clone()));
        env.push(("HOMEDRIVE".to_string(), r[..2].to_string()));
        env.push(("HOMEPATH".to_string(), r[2..].to_string()));
        env.push(("APPDATA".to_string(), format!(r"{r}\AppData\Roaming")));
        env.push(("LOCALAPPDATA".to_string(), format!(r"{r}\AppData\Local")));
    }
    let inner = rule.mask_inject || rule.mask_windows;
    if inner {
        let (guid, serial, name) = fake_ids(&store.mask_secret(), exe);
        let own = Path::new(exe).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let mut items = vec!["v=1".to_string(), format!("guid={guid}"), format!("serial={serial:08x}"), format!("name={name}"), format!(r"dll={home}\PrismGuardMask.dll")];
        items.push(format!("inject={}", rule.mask_inject as u8));
        items.push(format!("windows={}", rule.mask_windows as u8));
        // the language of PrismGuardRun --inner's messages
        items.push(format!("zh={}", (lang == Lang::Zh) as u8));
        items.push(format!("lang={}", lang.code()));
        if rule.mask_inject {
            for (real, sub) in real_folders() {
                items.push(format!("move={real}\u{1e}{r}\\{sub}"));
            }
            items.push(format!("keep={own}"));
            items.push(format!("keep={home}"));
            env.push(("COMPUTERNAME".to_string(), name));
        }
        env.push((VAR.to_string(), items.join("\u{1f}")));
    }
    Masked { root: r, env, inner, home }
}

/// Adds what PrismGuardMask.dll looks after besides the mask to how the program is started ("tray=": the pipe for
/// the notification-area icon, tray.rs; "local=": your AppData\Local, folders.rs; "ids=": the made-up computer, ids.rs):
/// it then goes through --inner,
/// which loads the library into it, with or without its mask
pub fn with_items(mask: Option<Masked>, items: &[String], home: &str, lang: Lang) -> Masked {
    let mut m = mask.unwrap_or_else(|| Masked { root: String::new(), env: vec![], inner: false, home: home.to_string() });
    if let Some((_, v)) = m.env.iter_mut().find(|(k, _)| k == VAR) {
        for item in items {
            v.push('\u{1f}');
            v.push_str(item);
        }
    } else {
        let mut all = vec!["v=1".to_string(), format!(r"dll={home}\PrismGuardMask.dll"), "inject=0".into(), "windows=0".into(), format!("zh={}", (lang == Lang::Zh) as u8), format!("lang={}", lang.code())];
        all.extend(items.iter().cloned());
        m.env.push((VAR.to_string(), all.join("\u{1f}")));
    }
    m.inner = true;
    m
}

/// What the container allows, from your settings for this program. `via`: PrismGuard's folder, when this program has
/// to go in between inside the container (`PrismGuardRun --inner`): for the mask, and for always-protected programs.
/// `keep`: where what was worked out for it is put by (keep.rs).
pub fn request(exe: &str, tail: &str, rule: &AppRule, places: &[Place], capture: Option<String>, mask: Option<&Masked>, via: Option<&str>, keep: Option<&str>) -> v1::ContainerRequest {
    let mut cmd = command(exe, tail);
    if let Some(home) = via {
        cmd = format!("{} --inner {cmd}", quote(&format!(r"{home}\PrismGuardRun.exe")));
    }
    let mut req = v1::ContainerRequest::new(cmd);
    let mut rw = rule.grants.clone();
    let mut ro = vec![];
    let profile = std::env::var("USERPROFILE").unwrap_or_default();
    let own = Path::new(exe).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    if !profile.is_empty() && inside(&own, &profile) {
        rw.push(own.clone());
    } else if !own.is_empty() {
        // elsewhere (another drive) its own files at least have to be readable: its DLLs, and the program file itself
        // when this program starts it from inside the container
        ro.push(own.clone());
    }
    // its own settings folders too (QQ: AppData\Roaming\QQ): without them it can't start at all
    rw.extend(pg_win::own_settings(exe));
    // its own folders elsewhere (NetEase Cloud Music's songs), unless you protected the folder they are in
    for (f, write) in pg_win::own_elsewhere(exe) {
        if !places.iter().any(|p| inside(&f, &p.path)) {
            if write { rw.push(f) } else { ro.push(f) }
        }
    }
    // the graphics driver's caches, which it uses inside every program that draws; Windows' own caches and the fonts
    // installed for you, which Windows' code reads inside every program
    rw.extend(pg_win::driver_caches());
    rw.extend(keep.map(String::from));
    ro.extend(pg_win::shared_read());
    if let Some(m) = mask {
        if !m.root.is_empty() {
            rw.push(m.root.clone());
        }
        if !m.env.is_empty() {
            req.environment = Some(m.env.clone());
            req.inherit_default_environment = Some(true);
        }
    }
    // this program (and the mask library) must be readable inside, wherever PrismGuard is
    if let Some(home) = via.filter(|h| !h.is_empty()) {
        ro.push(home.to_string());
    }
    // A protected folder needs an explicit "no" only where an allowed folder would otherwise open it;
    // elsewhere the container's default already closes it, and then the attempt is recorded (see main). One you
    // allowed for this program by itself (a chat program's 下载) stays open: that was asked for by name.
    let same = |a: &str, b: &str| inside(a, b) && inside(b, a);
    let denied: Vec<String> = places.iter().filter(|p| rw.iter().any(|g| inside(&p.path, g)) && !rw.iter().any(|g| same(&p.path, g))).map(|p| p.path.clone()).collect();
    // and what of its own settings folder stays closed (Weixin's downloaded update: pg_core::own_closed says why)
    let mut denied = denied;
    denied.extend(pg_win::own_closed(exe));
    req.filesystem = Some(FilesystemPolicy { readwrite_paths: rw, readonly_paths: ro, denied_paths: denied, clear_policy_on_exit: None });
    let allow = |on: bool| Some(if on { NetworkAction::Allow } else { NetworkAction::Deny });
    req.network = Some(NetworkPolicy {
        egress: Some(NetworkEgressPolicy { default: allow(rule.net), ..Default::default() }),
        // the loopback is how a proxy on this computer is reached (the system proxy setting points there)
        ingress: Some(NetworkIngressPolicy { default: allow(false), host_loopback: allow(rule.net) }),
        runtime_config: None,
    });
    req.ui = Some(UiPolicy { disable: false, clipboard: if rule.clipboard { ClipboardPolicy::All } else { ClipboardPolicy::Write }, ..Default::default() });
    let mut pc = ProcessContainerConfig::default();
    // typing through an input method (Chinese, Japanese, Korean…): MXC shuts it out unless asked (it puts the
    // container's job under Windows' input-method UI limit), and then nothing typed in Pinyin reaches the program
    if let Some(ui) = pc.ui.as_mut() {
        ui.ime = true;
    }
    // what lets it see your folders themselves and their desktop.ini, nothing in them (pg_win::acl)
    pc.capabilities = vec![pg_win::acl::CAPABILITY.into()];
    if rule.devices {
        pc.capabilities.extend(["microphone".into(), "webcam".into()]);
    }
    if let Some(path) = capture {
        let mut c = CaptureDenials::default();
        c.output_path = Some(path);
        pc.capture_denials = Some(c);
    }
    req.containment = v1::Containment::ProcessContainer(pc);
    if !own.is_empty() {
        req.working_directory = Some(own);
    }
    req
}

/// A refused file or folder as shown: your user folder written as ~
fn short(res: &str) -> String {
    let profile = std::env::var("USERPROFILE").unwrap_or_default();
    if !profile.is_empty() && res.to_lowercase().starts_with(&profile.to_lowercase()) { format!("~{}", &res[profile.len()..]) } else { res.to_string() }
}

/// What the container refused, as records, and the folders of the program's own among them (pg_core::Refusal::Own:
/// allowed from its next start, not recorded): in protected folders by the folder's name and the path inside it, other
/// files and folders by their path. Windows' shell working inside the program (recent files, jump lists, whole
/// drives) is left out: it stays closed and the program works without it. Only files, folders and the clipboard: registry keys are left out (their names hold your Windows account id).
/// Refusals inside the folders it was allowed are left out too: MXC lists some there (QQ: "read" of its own settings
/// folder) while the program reads and writes in them all the same, so they are not news and nothing to allow.
fn denials(text: &str, app: &str, exe: &str, places: &[Place], allowed: &[String], at: u64) -> (Vec<Event>, Vec<String>) {
    let Ok(doc) = serde_json::from_str::<serde_json::Value>(text) else { return (vec![], vec![]) };
    let shared = pg_win::shared_read_all();
    let (roots, names) = (pg_win::roots(), pg_win::own_names_of(exe));
    let mut own: Vec<String> = vec![];
    let allowed: &[String] = &[allowed, &pg_win::acl::libraries(allowed)].concat();
    let mut seen = std::collections::BTreeMap::<(Kind, String), u32>::new();
    for d in doc["denials"].as_array().into_iter().flatten() {
        let res = d["resource"].as_str().unwrap_or_default();
        let ty = d["resourceType"].as_str().unwrap_or_default().to_lowercase();
        let drive = res.as_bytes().get(1) == Some(&b':');
        // the program touching its own file or Windows' own files (DLLs it loads) is not news
        let windows = std::env::var("SystemRoot").map(|w| res.to_lowercase().starts_with(&format!("{}\\", w.to_lowercase()))).unwrap_or(false);
        // inside a folder it may use, on the way to one, Windows' caches and fonts (pg_core::refusal_is_news); a
        // protected folder inside an allowed one is closed on purpose: that refusal is kept
        if windows || res.eq_ignore_ascii_case(exe) || pg_core::desktop_ini(res) {
            continue;
        }
        if drive {
            match pg_core::classify_refusal(res, &names, allowed, places, &shared, &roots) {
                pg_core::Refusal::Nothing | pg_core::Refusal::Shell => continue,
                pg_core::Refusal::Own(d) => {
                    if !own.iter().any(|o| o.eq_ignore_ascii_case(&d)) {
                        own.push(d);
                    }
                    continue;
                }
                // a folder all users share is recorded: the window offers to open it (with an administrator's yes)
                pg_core::Refusal::Shared(_) | pg_core::Refusal::News => {}
            }
        }
        let key = if ty.contains("clipboard") || res.eq_ignore_ascii_case("ReadClipboard") {
            (Kind::Clipboard, String::new())
        } else if ty == "capability" && res.eq_ignore_ascii_case("microphone") {
            (Kind::Microphone, String::new())
        } else if ty == "capability" && res.eq_ignore_ascii_case("webcam") {
            (Kind::Camera, String::new())
        } else if !drive {
            continue;
        } else if let Some((name, file)) = place_file(res, places) {
            // the file by its path inside the place, as the records of what went through name it: the window then
            // knows which of those were attempts the container refused, not things the program read
            (Kind::Open, if file.is_empty() { name.to_string() } else { pg_core::file_target(name, &file) })
        } else {
            (Kind::Open, short(res.trim_end_matches('\\')))
        };
        *seen.entry(key).or_default() += 1;
    }
    (seen.into_iter().take(200).map(|((kind, target), n)| Event { at, app: app.into(), exe: exe.into(), kind, target: target.into(), outcome: Outcome::Blocked, first: false, count: n }).collect(), own)
}

fn plain(exe: &str, tail: &str) {
    use std::os::windows::process::CommandExt;
    let mut c = std::process::Command::new(exe);
    if !tail.is_empty() {
        c.raw_arg(tail);
    }
    if let Err(e) = c.spawn() {
        message(&pg_core::tr(&format!("无法启动 {exe}：{e}"), &format!("{exe} couldn't be started: {e}")));
    }
}

/// The whole command line this program was started with, as Windows keeps it
fn raw_command_line() -> String {
    // SAFETY: Windows keeps the string for the life of the process
    unsafe {
        let p = windows_sys::Win32::System::Environment::GetCommandLineW();
        let n = (0..).take_while(|&i| *p.add(i) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    }
}

/// A program and its arguments as one command line
fn command(exe: &str, tail: &str) -> String {
    if tail.is_empty() { quote(exe) } else { format!("{} {tail}", quote(exe)) }
}

#[link(name = "ntdll", kind = "raw-dylib")]
unsafe extern "system" {
    /// Takes a process off the debug object of the calling thread (NtRemoveProcessDebug)
    fn DbgUiStopDebugging(process: windows_sys::Win32::Foundation::HANDLE) -> i32;
}

/// Starts the program halted, puts on what only works from inside (the mask library, the window-less job), lets it
/// go and waits for it. Its exit code. Used inside the container (--inner), for a mask without a container, and for an
/// always-protected program.
///
/// The program is created with the debug flag and taken off the debugger again before it runs a single instruction:
/// Windows leaves Image File Execution Options out for a program started that way, so an always-protected program
/// isn't handed back to PrismGuardRun (ifeo.rs). If Windows did start something else in its place, it is ended.
fn inner(exe: &str, tail: &str) -> i32 {
    stage("inside: started");
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError};
    use windows_sys::Win32::System::JobObjects::*;
    use windows_sys::Win32::System::Threading::*;
    let raw = std::env::var(VAR).unwrap_or_default();
    let item = |k: &str| raw.split('\u{1f}').find_map(|i| i.strip_prefix(&format!("{k}=")).map(String::from));
    let (inject, windows) = (item("inject").as_deref() == Some("1"), item("windows").as_deref() == Some("1"));
    // the language PrismGuardRun outside the container read from your settings (inside, they can't be read)
    let lang = item("lang").and_then(|c| Lang::from_code(&c)).or_else(|| item("zh").map(|z| if z != "0" { Lang::Zh } else { Lang::En })).unwrap_or_else(lang_default);
    pg_core::i18n::set(lang);
    // the library only for the notification-area icon (tray.rs), the AppData\Local folder (folders.rs) or the made-up
    // computer (ids.rs), when there is no mask
    let hide = item("ids").is_some();
    let tray = item("tray").is_some() || item("local").is_some() || hide;
    if !inject && !tray {
        // only the library needs it
        // SAFETY: one thread so far
        unsafe { std::env::remove_var(VAR) };
    }
    let masked = inject || windows;
    let app = exe;
    // what Windows worked out for it the last times (keep.rs), before it starts
    let keep = item("keep").map(std::path::PathBuf::from).zip(keep::local_here());
    if let Some((kept, local)) = &keep {
        let n = keep::put_back(kept, local);
        stage(&format!("inside: {n} kept files put back into {}", local.display()));
    }
    let say = |why: String| {
        message(&if masked {
            pg_core::tr(&format!("没有启动 {app}：面具戴不上（{why}）。要启动它，先在 PrismGuard 里关掉它的面具。"), &format!("{app} was not started: the mask couldn't be put on ({why}). To start it, turn its mask off in PrismGuard."))
        } else if hide {
            pg_core::tr(&format!("没有启动 {app}：没能让它看到假电脑（{why}）。要启动它，先在 PrismGuard 里让它看到真的电脑。"), &format!("{app} was not started: it couldn't be shown a made-up computer ({why}). To start it, let it see the real computer in PrismGuard."))
        } else {
            pg_core::tr(&format!("没有启动 {app}：无法在保护下启动（{why}）。"), &format!("{app} was not started: it couldn't be started protected ({why})."))
        })
    };
    let mut line = pg_win::wide(&command(exe, tail));
    let dir = Path::new(exe).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    // SAFETY: documented calls; the process is ended if anything can't be put on; handles closed at the end
    unsafe {
        let mut si: STARTUPINFOW = std::mem::zeroed();
        si.cb = size_of::<STARTUPINFOW>() as u32;
        // the program writes where this one would (as a plain start does), when this one was given somewhere to write
        use windows_sys::Win32::System::Console::*;
        let std = [GetStdHandle(STD_INPUT_HANDLE), GetStdHandle(STD_OUTPUT_HANDLE), GetStdHandle(STD_ERROR_HANDLE)];
        let pass = std.iter().any(|h| !h.is_null() && *h != windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE);
        if pass {
            si.dwFlags = STARTF_USESTDHANDLES;
            (si.hStdInput, si.hStdOutput, si.hStdError) = (std[0], std[1], std[2]);
        }
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
        let flags = CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT | DEBUG_ONLY_THIS_PROCESS;
        if CreateProcessW(pg_win::wide(exe).as_ptr(), line.as_mut_ptr(), std::ptr::null(), std::ptr::null(), pass as i32, flags, std::ptr::null(), pg_win::wide(&dir).as_ptr(), &si, &mut pi) == 0 {
            let code = GetLastError();
            say(pg_core::tr(&format!("错误 {code}"), &format!("error {code}")));
            return 1;
        }
        let fail = |why: String| {
            TerminateProcess(pi.hProcess, 1);
            say(why);
            1
        };
        stage("inside: program made");
        windows_sys::Win32::System::Diagnostics::Debug::DebugSetProcessKillOnExit(0);
        let r = DbgUiStopDebugging(pi.hProcess);
        if r < 0 {
            return fail(pg_core::tr(&format!("调试标志：{r:#x}"), &format!("debug flag: {r:#x}")));
        }
        // what Windows really started: the program, not something put in its place
        let mut buf = vec![0u16; 1024];
        let mut n = buf.len() as u32;
        let image = if QueryFullProcessImageNameW(pi.hProcess, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut n) != 0 { String::from_utf16_lossy(&buf[..n as usize]) } else { String::new() };
        if !pg_win::ifeo::key_name(&image).eq_ignore_ascii_case(&pg_win::ifeo::key_name(exe)) {
            return fail(pg_core::tr(&format!("Windows 启动的不是它，而是 {image}"), &format!("Windows started {image} in its place")));
        }
        // The program and everything it starts go in a job of their own, inside the container's. The container ends
        // every process in it once its first one ends (MXC's wait), and this program is that first one: it stays
        // until the last of the program's processes has ended, not only the program itself. A launcher (WeChat's
        // Weixin.exe) starts the real program and leaves at once, which otherwise ended the real one with it.
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        let port = if job.is_null() { std::ptr::null_mut() } else { windows_sys::Win32::System::IO::CreateIoCompletionPort(windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE, std::ptr::null_mut(), 0, 1) };
        let mut watched = false;
        if !port.is_null() {
            let a = JOBOBJECT_ASSOCIATE_COMPLETION_PORT { CompletionKey: job, CompletionPort: port };
            watched = SetInformationJobObject(job, JobObjectAssociateCompletionPortInformation, (&raw const a).cast(), size_of_val(&a) as u32) != 0;
        }
        // "only its own windows" is a restriction of the job
        let no_windows = |code: u32| pg_core::tr(&format!("无法限制它只用自己的窗口（错误 {code}）"), &format!("it couldn't be limited to its own windows (error {code})"));
        if windows {
            let r = JOBOBJECT_BASIC_UI_RESTRICTIONS { UIRestrictionsClass: JOB_OBJECT_UILIMIT_HANDLES };
            if job.is_null() || SetInformationJobObject(job, JobObjectBasicUIRestrictions, (&raw const r).cast(), size_of_val(&r) as u32) == 0 {
                return fail(no_windows(GetLastError()));
            }
        }
        if !job.is_null() && AssignProcessToJobObject(job, pi.hProcess) == 0 {
            if windows {
                return fail(no_windows(GetLastError()));
            }
            // without it, as before: only the program itself is waited for
            watched = false;
        }
        if inject || tray {
            let dll = item("dll").unwrap_or_default();
            let r = pg_inject::ansi_path(&pg_win::wide(&dll)).and_then(|p| pg_inject::add_import(pi.hProcess, &p));
            match r {
                Err(e) if inject || hide => return fail(e.to_string()),
                // only the icon (or the folder) was asked for: the program still starts protected, just without it
                // (a .NET program)
                Err(e) if verbose() => eprintln!("no PrismGuardMask.dll for it (no notification-area icon): {e}"),
                _ => {}
            }
        }
        if verbose() {
            eprintln!("started {image} (debug flag taken off before it ran)");
        }
        stage("inside: let go");
        ResumeThread(pi.hThread);
        // a chat program often runs until the computer is turned off, and then nothing is put by at its end
        if let Some((kept, local)) = keep.clone() {
            std::thread::spawn(move || {
                for wait in [20, 100] {
                    std::thread::sleep(std::time::Duration::from_secs(wait));
                    keep::put_by(&local, &kept, true);
                }
            });
        }
        WaitForSingleObject(pi.hProcess, INFINITE);
        let mut code = 0u32;
        GetExitCodeProcess(pi.hProcess, &mut code);
        // then until the last process it started has ended too: Windows says so on the port (4: JOB_OBJECT_MSG_ACTIVE_PROCESS_ZERO)
        if watched {
            let (mut msg, mut key, mut ov) = (0u32, 0usize, std::ptr::null_mut());
            while windows_sys::Win32::System::IO::GetQueuedCompletionStatus(port, &mut msg, &mut key, &mut ov, INFINITE) != 0 {
                if key == job as usize && msg == 4 {
                    break;
                }
            }
        }
        if !port.is_null() {
            CloseHandle(port);
        }
        if let Some((kept, local)) = &keep {
            let n = keep::put_by(local, kept, false);
            stage(&format!("inside: ended, {n} files put by"));
        }
        // STATUS_DLL_INIT_FAILED: PrismGuardMask.dll refused to load because it couldn't replace what it should
        if (inject || hide) && code == 0xC000_0142 {
            say(pg_core::tr("面具库无法替换所需的 Windows 函数", "the mask library couldn't replace the Windows functions it needs"));
        }
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
        if !job.is_null() {
            CloseHandle(job);
        }
        code as i32
    }
}

/// The language of the settings, or Windows' when they can't be read
fn lang_default() -> Lang {
    Store::open().map(|s| s.settings().lang).unwrap_or_else(|_| pg_win::ui_lang())
}

fn main() {
    // DLLs by name from System32 first, never one put beside this program (pg_win::safe::harden)
    pg_win::safe::harden();
    // Windows' language until the settings are read (start and inner set theirs)
    pg_core::i18n::set(pg_win::ui_lang());
    let raw = raw_command_line();
    let (head, _) = pg_win::ifeo::split_head(&raw, 2);
    let code = match head.get(1).map(String::as_str) {
        Some("--inner") => {
            let (h, tail) = pg_win::ifeo::split_head(&raw, 3);
            match h.get(2) {
                Some(exe) => inner(exe, tail),
                None => 2,
            }
        }
        // Windows hands an always-protected program over: "PrismGuardRun --ifeo <program> <its command line>"
        Some(pg_win::ifeo::FLAG) => {
            let (h, orig) = pg_win::ifeo::split_head(&raw, 3);
            match h.get(2) {
                Some(exe) => start(exe, pg_win::ifeo::arguments_after_image(orig, exe), true),
                None => 2,
            }
        }
        Some(_) => {
            let a: Vec<String> = std::env::args().skip(1).collect();
            let exe = std::fs::canonicalize(&a[0]).map(|p| p.to_string_lossy().trim_start_matches(r"\\?\").to_string()).unwrap_or_else(|_| a[0].clone());
            let tail = a[1..].iter().map(|x| quote(x)).collect::<Vec<_>>().join(" ");
            start(&exe, &tail, false)
        }
        None => {
            message(&pg_core::tr("PrismGuardRun <程序.exe> [参数]", "PrismGuardRun <program.exe> [arguments]"));
            2
        }
    };
    std::process::exit(code);
}

/// The rule a program is started with. An always-protected program is never started unprotected: without a rule of
/// this person's, or with neither container nor mask left on, it goes into the container; Net's switch doesn't let it
/// out (taking it off the always-protected list does, which needs an administrator).
fn effective_rule(s: &Settings, exe: &str, guarded: bool) -> Option<AppRule> {
    // a chat program keeps its chat history in Documents: without it, it would start with no chats at all
    let mut r = s.app(exe).cloned().or_else(|| guarded.then(|| AppRule { exe: exe.to_lowercase(), net: true, grants: pg_win::chat_defaults(exe), ..Default::default() }))?;
    if !s.net && !guarded {
        r.contained = false;
    }
    if !s.mask {
        (r.mask_folders, r.mask_inject, r.mask_windows) = (false, false, false);
    }
    if guarded && !r.contained && !r.masked() {
        r.contained = true;
    }
    (r.contained || r.masked()).then_some(r)
}

/// Starts a program with this person's settings for it; `from_ifeo`: Windows handed it over
fn start(exe: &str, tail: &str, from_ifeo: bool) -> i32 {
    stage("started");
    let exe = exe.to_string();
    let guarded = from_ifeo || pg_win::ifeo::guarded(&exe);
    let store = match Store::open() {
        Ok(s) => s,
        Err(e) => {
            message(&pg_core::tr(&format!("没有启动 {exe}：PrismGuard 打不开它的记录（{e}）。"), &format!("{exe} was not started: PrismGuard can't open its records ({e}).")));
            return 1;
        }
    };
    let s: Settings = store.settings();
    pg_core::i18n::set(s.lang);
    let Some(mut rule) = effective_rule(&s, &exe, guarded) else {
        plain(&exe, tail);
        return 0;
    };
    stage("settings read");
    let app = if rule.name.is_empty() { pg_win::describe(&exe) } else { rule.name.clone() };
    // the folders of its own PrismGuard found after earlier starts (denials: Refusal::Own), still there and yours
    let mut learned = store.load_blob(pg_core::LEARNED).map(|b| pg_core::Learned::from_text(&String::from_utf8_lossy(&b))).unwrap_or_default();
    rule.grants.extend(learned.of(&exe).into_iter().filter(|d| pg_win::learnable(d, &s.places)));
    // A plain start (no file to open) of a program that runs already: its window comes forward instead of a second
    // copy in a second container (pg_win::single says why that would happen)
    if rule.contained && tail.trim().is_empty() {
        use pg_win::single::{Already, Shown};
        match pg_win::single::already(&exe) {
            Already::No => {}
            Already::Protected(Shown::Front | Shown::Unhidden) => return 0,
            Already::Protected(Shown::NoWindow) => {
                message(&pg_core::tr(&format!("{app} 已在受保护运行，它的图标可能在右下角托盘里。"), &format!("{app} is already running protected; its icon may be in the tray.")));
                return 0;
            }
            Already::Unprotected => {
                message(&pg_core::tr(&format!("{app} 已在无保护运行（可能在托盘里），没有再开一份。要保护它，先退出它，再受保护启动。"), &format!("{app} is already running unprotected (maybe in the tray), so no second copy was started. To protect it, quit it first, then start it protected.")));
                return 0;
            }
        }
    }
    stage("whether it runs already");
    let mask = rule.masked().then(|| prepare(&store, &exe, &rule, s.lang));
    let home = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_string_lossy().into_owned())).unwrap_or_default();
    // the made-up computer it sees; a program the library can't be put into (32-bit, .NET) sees the real one, as the
    // window says on its page
    let fake = s.fake_for(&rule).filter(|_| pg_win::maskable(&exe) != Some(false)).map(|c| {
        let secret = store.mask_secret();
        let n = pg_core::fakepc::noise(&secret, s.fake_turn, &exe);
        made_up(&pg_core::fakepc::pc(c, &s.own_pc, &n), &n, fake_ids(&secret, &exe).1, &pg_win::cards(), rule.devices || !rule.contained)
    });
    stage("made-up computer");
    let named = |m: &mut Masked| {
        if let Some((_, name)) = &fake {
            m.env.retain(|(k, _)| k != "COMPUTERNAME");
            m.env.extend(names(name, |k| std::env::var(k).ok()));
        }
    };
    let masked_event = || Event { at: pg_store::now(), app: app.as_str().into(), exe: exe.as_str().into(), kind: Kind::Mask, target: Default::default(), outcome: Outcome::Seen, first: false, count: 1 };
    if !rule.contained {
        // the mask without a container
        let mut m = mask.expect("masked");
        if let Some((items, _)) = &fake {
            m = with_items(Some(m), items, &home, s.lang);
            named(&mut m);
        }
        for (k, v) in &m.env {
            // SAFETY: one thread so far
            unsafe { std::env::set_var(k, v) };
        }
        let _ = store.append(&masked_event());
        if m.inner || guarded {
            return inner(&exe, tail);
        }
        plain(&exe, tail);
        return 0;
    }
    // Chromium's own sandbox can't be made inside the container: such a program would end at once (0x80000003).
    // Its own settings folder has to be there to be allowed (a program never started before hasn't made it yet).
    let tail = &if pg_win::chromium(&exe) && !tail.split(' ').any(|a| a == "--no-sandbox") { format!("{tail} --no-sandbox").trim_start().to_string() } else { tail.to_string() };
    for d in pg_win::own_settings(&exe) {
        let _ = std::fs::create_dir_all(&d);
    }
    stage("its folders");
    let support = v1::platform_support();
    stage("whether containers work here");
    if !support.is_supported {
        let reason = format!("{:?}", support.reason);
        message(&pg_core::tr(
            &format!("没有启动 {app}：这台电脑不能创建容器（{reason}）。要正常启动，先在 PrismGuard 里关掉对它的保护。"),
            &format!("{app} was not started: this computer can't make a container ({reason}). To start it normally, turn off its protection in PrismGuard first."),
        ));
        return 1;
    }
    // An always-protected program can't be started by the container directly (Windows would hand it to
    // PrismGuardRun again): this program goes in between, inside the container, and starts it with the debug flag
    // Windows refuses a contained program its icon in the notification area: this program puts it there instead
    let broker = if rule.tray_off { None } else { tray::Broker::start() };
    // A folder of its own in your AppData\Local allowed to it (by you, or its settings folder): Windows would still
    // point it at the container's empty one (folders.rs says why), so the library points its own code at yours
    let local = pg_win::local().to_string_lossy().into_owned();
    let in_local = rule.grants.iter().cloned().chain(pg_win::own_settings(&exe)).any(|g| inside(&g, &local) && !inside(&local, &g));
    let mut items = vec![];
    if let Some(b) = &broker {
        items.push(format!("tray={}", b.name));
    }
    if in_local {
        items.push(format!("local={local}"));
    }
    if let Some((list, _)) = &fake {
        items.extend(list.iter().cloned());
    }
    // the icon and the folder are needed in the real program, not in a launcher that ends at once
    if !items.is_empty() && pg_core::real_program(&exe).is_some() {
        items.push("follow=1".into());
    }
    let keep = store.dir().join("keep").join(mask_id(&exe));
    let keep = std::fs::create_dir_all(&keep).is_ok().then(|| keep.to_string_lossy().into_owned());
    items.extend(keep.iter().map(|k| format!("keep={k}")));
    let mut launch = if items.is_empty() { mask.clone() } else { Some(with_items(mask.clone(), &items, &home, s.lang)) };
    if let Some(m) = &mut launch {
        named(m);
        // its half inside the container tells its times too
        if verbose() {
            m.env.push(("PRISMGUARD_RUN_VERBOSE".into(), "1".into()));
        }
    }
    // Always in between now: a launcher's real program would otherwise end with the launcher (inner says why)
    let via = Some(home.as_str());
    // The record of refused accesses names your folders and your Windows account: it is read and deleted right after
    let capdir = store.dir().join("cap");
    let _ = std::fs::create_dir_all(&capdir);
    let cap = capdir.join(format!("denials-{}.json", std::process::id())).to_string_lossy().into_owned();
    let fs = request(&exe, tail, &rule, &s.places, None, launch.as_ref(), via, keep.as_deref()).filesystem.unwrap_or_default();
    let allowed: Vec<String> = fs.readwrite_paths.iter().chain(&fs.readonly_paths).cloned().collect();
    if verbose() {
        eprintln!("command: {}", short(&command(&exe, tail)));
        for (what, l) in [("read and write", &fs.readwrite_paths), ("read only", &fs.readonly_paths), ("closed", &fs.denied_paths)] {
            for f in l {
                eprintln!("{what}: {}", short(f));
            }
        }
    }
    stage("what it may use");
    look(&store, &s.places, &allowed);
    stage("folder looks");
    let t0 = std::time::Instant::now();
    let mut opts = v1::SpawnExtendedOptions::default();
    opts.stdio = v1::SpawnStdio::MergedPipes;
    let spawned = v1::spawn_with_extended_options(request(&exe, tail, &rule, &s.places, Some(cap.clone()), launch.as_ref(), via, keep.as_deref()), opts.clone())
        // recording refusals needs an event session, which a normal user may not be allowed to start: then without it
        .or_else(|_| v1::spawn_with_extended_options(request(&exe, tail, &rule, &s.places, None, launch.as_ref(), via, keep.as_deref()), opts));
    let mut p = match spawned {
        Ok(p) => p,
        Err(e) => {
            let why = e.to_string();
            message(&pg_core::tr(&format!("没有启动 {app}：无法在保护下启动（{why}）。"), &format!("{app} was not started: it couldn't be started protected ({why}).")));
            return 1;
        }
    };
    if let Some(mut out) = p.take_stdout() {
        // the program's own console output goes nowhere, unless PRISMGUARD_RUN_VERBOSE is set (for tests)
        let verbose = verbose();
        std::thread::spawn(move || {
            let _ = if verbose { std::io::copy(&mut out, &mut std::io::stderr()) } else { std::io::copy(&mut out, &mut std::io::sink()) };
        });
    }
    let started = pg_store::now();
    stage("container made");
    if verbose() {
        eprintln!("container made and program started in {} ms{}", t0.elapsed().as_millis(), if from_ifeo { " (handed over by Windows)" } else { "" });
    }
    let _ = store.append(&Event { at: started, app: app.as_str().into(), exe: exe.as_str().into(), kind: Kind::Protected, target: Default::default(), outcome: Outcome::Seen, first: false, count: 1 });
    if mask.is_some() {
        let _ = store.append(&masked_event());
    }
    let code = p.wait().ok().map(|r| format!("{r:?}")).unwrap_or_default();
    if let Some(b) = &broker {
        b.finish();
    }
    // MXC adds a run id to the file name
    if let Ok(rd) = std::fs::read_dir(&capdir) {
        for f in rd.flatten() {
            let path = f.path();
            let name = f.file_name().to_string_lossy().into_owned();
            if name.starts_with(&format!("denials-{}", std::process::id())) {
                if path.is_file() {
                    if let Ok(t) = std::fs::read_to_string(&path) {
                        if verbose() {
                            for d in serde_json::from_str::<serde_json::Value>(&t).ok().and_then(|v| v["denials"].as_array().cloned()).unwrap_or_default() {
                                let res = d["resource"].as_str().unwrap_or_default();
                                let res = if res.starts_with('\\') { format!("(not a file) {d}") } else { short(res) };
                                eprintln!("refused: {} {} {}", d["resourceType"], d["accessType"], res);
                            }
                        }
                        let (events, own) = denials(&t, &app, &exe, &s.places, &allowed, pg_store::now());
                        for e in events {
                            let _ = store.append(&e);
                        }
                        // its own folders, allowed from its next start (read again: another start may have added some)
                        let fresh: Vec<String> = own.into_iter().filter(|d| pg_win::learnable(d, &s.places)).collect();
                        if !fresh.is_empty() {
                            learned = store.load_blob(pg_core::LEARNED).map(|b| pg_core::Learned::from_text(&String::from_utf8_lossy(&b))).unwrap_or_default();
                            if fresh.iter().fold(false, |any, d| learned.add(&exe, d) | any) {
                                let _ = store.save_blob(pg_core::LEARNED, learned.to_text().as_bytes());
                            }
                        }
                    }
                    let _ = std::fs::remove_file(&path);
                } else {
                    let _ = std::fs::remove_dir_all(&path);
                }
            }
        }
    }
    if verbose() {
        eprintln!("exit: {code}");
    }
    0
}

/// Lets the container see your folders themselves and read their desktop.ini (pg_win::acl). What got the entry is
/// kept (encrypted, like the records), so the uninstaller takes off exactly that.
fn look(store: &Store, places: &[Place], allowed: &[String]) {
    let Some(sid) = pg_win::acl::capability_sid() else { return };
    let places: Vec<String> = places.iter().map(|p| p.path.clone()).collect();
    let mut done: Vec<String> = store.load_blob(pg_win::acl::BLOB).map(|b| String::from_utf8_lossy(&b).lines().map(String::from).collect()).unwrap_or_default();
    let before = done.len();
    for (path, mask) in pg_win::acl::targets(&places, allowed) {
        let r = pg_win::acl::allow(&path, &sid, mask);
        if verbose() {
            eprintln!("look {}: {r:?}", short(&path));
        }
        if r.is_ok() && !done.iter().any(|d| d.eq_ignore_ascii_case(&path)) {
            done.push(path);
        }
    }
    if done.len() != before {
        let _ = store.save_blob(pg_win::acl::BLOB, done.join("\n").as_bytes());
    }
}

/// With PRISMGUARD_RUN_VERBOSE: how long after this program was started it got this far (for measuring)
fn stage(what: &str) {
    if verbose() {
        use windows_sys::Win32::Foundation::FILETIME;
        let (mut a, mut b, mut c, mut d) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        // SAFETY: plain calls with live buffers
        let now = unsafe {
            windows_sys::Win32::System::Threading::GetProcessTimes(windows_sys::Win32::System::Threading::GetCurrentProcess(), &mut a, &mut b, &mut c, &mut d);
            windows_sys::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime(&mut b);
            (b.dwHighDateTime as u64) << 32 | b.dwLowDateTime as u64
        };
        eprintln!("[{:6.1} ms] {what} ({now})", now.saturating_sub((a.dwHighDateTime as u64) << 32 | a.dwLowDateTime as u64) as f64 / 10_000.0);
    }
}

fn verbose() -> bool {
    std::env::var_os("PRISMGUARD_RUN_VERBOSE").is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting() {
        assert_eq!(quote("plain"), "plain");
        assert_eq!(quote(r"C:\Program Files\Demo\demo.exe"), r#""C:\Program Files\Demo\demo.exe""#);
        assert_eq!(quote(r#"say "hi""#), r#""say \"hi\"""#);
        assert_eq!(quote(r"ends\ "), r#""ends\ ""#);
        assert_eq!(quote(""), r#""""#);
    }

    #[test]
    fn denials_become_records() {
        // made-up document in the shape mxc-sdk writes
        let places = [Place::new("税务资料", r"D:\Demo\Tax")];
        let doc = r#"{"denials":[
            {"resource":"D:\\Demo\\Tax\\2025.xlsx","resourceType":"file","accessType":"read","pid":1,"filetime":0},
            {"resource":"D:\\Demo\\Tax\\2024.xlsx","resourceType":"file","accessType":"read","pid":1,"filetime":0},
            {"resource":"D:\\Other\\a.txt","resourceType":"file","accessType":"read","pid":1,"filetime":0},
            {"resource":"D:\\Allowed\\log","resourceType":"file","accessType":"read","pid":1,"filetime":0},
            {"resource":"ReadClipboard","resourceType":"ui","accessType":"read","pid":1,"filetime":0},
            {"resource":"microphone","resourceType":"capability","accessType":"unknown","pid":1,"filetime":0},
            {"resource":"shellExperience","resourceType":"capability","accessType":"unknown","pid":1,"filetime":0},
            {"resource":"\\REGISTRY\\USER\\S-1-5-21-0-0-0-1000","resourceType":"registry","accessType":"write","pid":1,"filetime":0}],
            "summary":{}}"#;
        let v = denials(doc, "示例网盘", r"C:\Demo\demo.exe", &places, &[r"D:\Allowed".into(), r"D:\Demo".into()], 5).0;
        assert!(v.iter().all(|e| !e.target.contains("Allowed")), "inside an allowed folder: not news");
        let n = |t: &str| v.iter().filter(|e| e.target == t).map(|e| e.count).sum::<u32>();
        let tax = |f: &str| pg_core::file_target("税务资料", f);
        assert_eq!((n(&tax("2025.xlsx")), n(&tax("2024.xlsx")), n(r"D:\Other\a.txt"), v.iter().filter(|e| e.kind == Kind::Clipboard).count()), (1, 1, 1, 1));
        assert!(v.iter().all(|e| e.outcome == Outcome::Blocked));
        // the microphone refused for want of the capability is a record; other capabilities aren't news
        assert_eq!(v.iter().filter(|e| e.kind == Kind::Microphone).count(), 1);
        assert_eq!(v.len(), 5);
    }

    #[test]
    fn made_up_ids_stay_the_same() {
        let (g, s, n) = fake_ids(b"made-up secret", r"C:\Demo\a.exe");
        assert_eq!((g.clone(), s, n.clone()), fake_ids(b"made-up secret", r"c:\demo\A.EXE"));
        assert_ne!(g, fake_ids(b"made-up secret", r"C:\Demo\b.exe").0, "each program its own");
        assert_ne!(g, fake_ids(b"another secret", r"C:\Demo\a.exe").0, "each computer its own");
        assert_eq!(g.len(), 36);
        assert_eq!(&g[14..15], "4");
        assert!(n.starts_with("DESKTOP-") && n.len() == 15 && n.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-'));
    }

    #[test]
    fn the_name_in_the_environment() {
        let env = |all: &'static [(&str, &str)]| move |k: &str| all.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string());
        let v = names("DESKTOP-EXAMPLE", env(&[("COMPUTERNAME", "OFFICE-7"), ("USERDOMAIN", "Office-7"), ("USERDOMAIN_ROAMINGPROFILE", "COMPANY"), ("LOGONSERVER", r"\\OFFICE-7"), ("CLIENTNAME", "PHONE"), ("SESSIONNAME", "RDP-Tcp#3")]));
        let of = |k: &str| v.iter().find(|(n, _)| n == k).map(|(_, t)| t.as_str());
        assert_eq!((of("COMPUTERNAME"), of("USERDOMAIN"), of("LOGONSERVER")), (Some("DESKTOP-EXAMPLE"), Some("DESKTOP-EXAMPLE"), Some(r"\\DESKTOP-EXAMPLE")));
        assert_eq!((of("USERDOMAIN_ROAMINGPROFILE"), of("CLIENTNAME"), of("SESSIONNAME")), (None, Some(""), Some("Console")), "a company's domain stays; who is connected doesn't");
    }

    #[test]
    fn a_made_up_computer() {
        // made-up secret, program and cards: wired, Wi-Fi, a VPN's, the loopback
        let n = pg_core::fakepc::noise(b"made-up secret", 0, r"C:\Demo\a.exe");
        let pc = pg_core::fakepc::pc("dell", &Default::default(), &n);
        let card = |kind: u64, hardware, macs: &[[u8; 6]]| pg_win::Card { luid: kind << 48 | 1 << 24, hardware, up: true, macs: macs.to_vec() };
        let all = [card(6, true, &[[2, 0, 0, 0, 0, 1], [2, 0, 0, 0, 0, 2]]), card(71, true, &[[2, 0, 0, 0, 0, 3]]), card(53, false, &[[2, 0, 0, 0, 0, 4]]), card(24, false, &[])];
        let (v, name) = made_up(&pc, &n, 7, &all, true);
        assert_eq!(name, pc.name);
        let macs: Vec<&str> = v[1].strip_prefix("macs=").unwrap().split(',').collect();
        assert_eq!(macs.len(), 4);
        assert!(macs[0].starts_with("020000000001>b07b25") && macs[2].contains(">8c1d96") && macs[3].starts_with("020000000004>020000"));
        let new: std::collections::BTreeSet<&str> = macs.iter().map(|m| &m[13..]).collect();
        assert_eq!(new.len(), 4, "each its own");
        assert!(v.contains(&"hide=35000001000000".to_string()) && v.contains(&"pc.maker=Dell Inc.".to_string()));
        assert!(!made_up(&pc, &n, 7, &all[2..], true).0.iter().any(|i| i.starts_with("hide=")), "the only way to the network is shown");
        // without a mask the program still goes through --inner, with the library
        let m = with_items(None, &v, r"C:\PG", Lang::Zh);
        assert!(m.inner && m.env[0].1.contains("inject=0") && m.env[0].1.contains(&v[0]));
    }

    #[test]
    fn the_mask_in_the_container() {
        let rule = AppRule { exe: r"c:\program files\demo\demo.exe".into(), contained: true, mask_inject: true, ..Default::default() };
        let m = Masked { root: r"C:\Users\example\AppData\Local\PrismGuard\mask\demo-1".into(), env: vec![(VAR.into(), "v=1".into())], inner: true, home: r"C:\Users\example\AppData\Local\Programs\PrismGuard".into() };
        let r = request(r"C:\Program Files\Demo\demo.exe", "", &rule, &[], None, Some(&m), Some(&m.home), Some(r"C:\Users\example\AppData\Local\PrismGuard\keep\demo-1"));
        assert_eq!(r.command, r#"C:\Users\example\AppData\Local\Programs\PrismGuard\PrismGuardRun.exe --inner "C:\Program Files\Demo\demo.exe""#);
        let fs = r.filesystem.unwrap();
        assert!(fs.readwrite_paths.contains(&m.root));
        assert!(fs.readwrite_paths.iter().any(|p| p.ends_with(r"keep\demo-1")), "what was worked out for it");
        assert_eq!(r.environment.unwrap()[0].0, VAR);
        assert!(fs.readonly_paths.contains(&m.home));
    }

    #[test]
    fn always_protected_never_starts_unprotected() {
        let exe = r"c:\demo\rogue.exe";
        let mut s = Settings::default();
        assert_eq!(effective_rule(&s, exe, false), None, "no rule, not always protected: a plain start");
        let r = effective_rule(&s, exe, true).expect("always protected without a rule of this person's");
        assert!(r.contained && r.net);
        s.app_mut(exe, "示例").mask_folders = true;
        let r = effective_rule(&s, exe, true).unwrap();
        assert!(!r.contained && r.mask_folders, "its mask is enough");
        s.mask = false;
        assert!(effective_rule(&s, exe, true).unwrap().contained, "Mask switched off: into the container instead");
        assert_eq!(effective_rule(&s, exe, false), None, "not always protected: Mask off means unmasked");
        s.mask = true;
        s.app_mut(exe, "示例").contained = true;
        s.net = false;
        assert!(effective_rule(&s, exe, true).unwrap().contained, "Net's switch doesn't let an always-protected program out");
        assert!(!effective_rule(&s, exe, false).unwrap().contained, "but other programs, yes");
    }

    #[test]
    fn always_protected_goes_through_this_program_in_the_container() {
        let rule = AppRule { exe: r"c:\demo\rogue.exe".into(), contained: true, net: true, ..Default::default() };
        let r = request(r"C:\Demo\rogue.exe", r#"--open "D:\a b.txt""#, &rule, &[], None, None, Some(r"C:\Program Files\PrismGuard"), None);
        assert_eq!(r.command, r#""C:\Program Files\PrismGuard\PrismGuardRun.exe" --inner C:\Demo\rogue.exe --open "D:\a b.txt""#);
        assert!(r.filesystem.unwrap().readonly_paths.contains(&r"C:\Program Files\PrismGuard".to_string()));
        assert_eq!(command(r"C:\Demo\rogue.exe", ""), r"C:\Demo\rogue.exe");
    }

    #[test]
    fn input_methods_reach_the_program() {
        let rule = AppRule { exe: r"c:\demo\chat.exe".into(), contained: true, ..Default::default() };
        match request(r"C:\Demo\chat.exe", "", &rule, &[], None, None, None, None).containment {
            v1::Containment::ProcessContainer(pc) => assert!(pc.ui.is_some_and(|u| u.ime), "typing in Pinyin must work in the container"),
            _ => panic!("not a process container"),
        }
    }

    #[test]
    fn protected_folder_inside_an_allowed_one_is_closed_explicitly() {
        let rule = AppRule { exe: r"c:\program files\demo\demo.exe".into(), grants: vec![r"D:\Demo".into()], net: false, ..Default::default() };
        let places = [Place::new("税务资料", r"D:\Demo\Tax"), Place::new("照片", r"E:\Photos")];
        let r = request(r"C:\Program Files\Demo\demo.exe", r#""a b""#, &rule, &places, None, None, None, None);
        let fs = r.filesystem.unwrap();
        assert_eq!(fs.denied_paths, vec![r"d:\demo\tax".to_string()]);
        // the graphics drivers' caches of this computer come on top
        let caches = pg_win::driver_caches();
        assert_eq!(fs.readwrite_paths.iter().filter(|p| !caches.contains(p)).cloned().collect::<Vec<_>>(), vec![r"D:\Demo".to_string()]);
        // the protected folder itself allowed by name (a chat program's 下载): open
        let rule = AppRule { grants: vec![r"D:\Demo".into(), r"d:\demo\tax\".into()], ..rule };
        let fs = request(r"C:\Program Files\Demo\demo.exe", "", &rule, &places, None, None, None, None).filesystem.unwrap();
        assert!(fs.denied_paths.is_empty(), "{:?}", fs.denied_paths);
    }
}
