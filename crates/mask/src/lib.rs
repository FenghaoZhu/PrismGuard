//! PrismGuardMask.dll: loaded into a program that PrismGuardRun started with "replace inside the program" turned on,
//! before the program's own code runs (pg-inject). It replaces a few functions of Windows inside that program:
//!
//! - opening files: the real 文档, 桌面, 下载, 图片, 视频 and 音乐 folders become the program's stand-in folders, even
//!   when it writes the full path;
//! - reading the registry value MachineGuid: a made-up one;
//! - asking a drive for its serial number: a made-up one (different per drive, the same every time);
//! - asking for the computer's name: a made-up one;
//! - starting a program: the child gets the mask too (64-bit children only).
//!
//! It is also loaded into every contained program, mask or not, for its icon in the notification area, which Windows
//! refuses a program in a container; PrismGuardRun puts it there instead (tray.rs); for a program allowed a folder of
//! its own in AppData\Local, where that folder is (folders.rs); and, for the made-up computer it sees
//! there (ids.rs).
//!
//! What to hand out comes from PrismGuardRun in the PRISMGUARD_MASK environment variable, which is then removed from
//! the program's own environment (children get it explicitly). Without it the library does nothing. This only fools
//! programs that use Windows the ordinary way: one that calls the kernel directly gets past it.
#![cfg(windows)]
#![allow(non_snake_case, clippy::missing_safety_doc)]
use minhook::MinHook;
use std::ffi::c_void;
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::*;
use windows_sys::Win32::System::Threading::*;

mod folders;
mod ids;
mod late;
mod tray;

pub const VAR: &str = "PRISMGUARD_MASK";

#[repr(C)]
pub struct Str {
    len: u16,
    max: u16,
    buf: *mut u16,
}
#[repr(C)]
pub struct Attr {
    len: u32,
    root: HANDLE,
    name: *mut Str,
    flags: u32,
    sd: *const c_void,
    sqos: *const c_void,
}

type Open = unsafe extern "system" fn(*mut HANDLE, u32, *mut Attr, *mut c_void, u32, u32) -> i32;
type Create = unsafe extern "system" fn(*mut HANDLE, u32, *mut Attr, *mut c_void, *mut i64, u32, u32, u32, u32, *mut c_void, u32) -> i32;
type Attrs = unsafe extern "system" fn(*mut Attr, *mut c_void) -> i32;
type QueryKey = unsafe extern "system" fn(HANDLE, *mut Str, u32, *mut c_void, u32, *mut u32) -> i32;
type KeyName = unsafe extern "system" fn(HANDLE, u32, *mut c_void, u32, *mut u32) -> i32;
type QueryVolume = unsafe extern "system" fn(HANDLE, *mut c_void, *mut c_void, u32, u32) -> i32;
type NameExW = unsafe extern "system" fn(i32, *mut u16, *mut u32) -> i32;
type NameExA = unsafe extern "system" fn(i32, *mut u8, *mut u32) -> i32;
type Spawn = unsafe extern "system" fn(HANDLE, *const u16, *mut u16, *const c_void, *const c_void, i32, u32, *const c_void, *const u16, *const STARTUPINFOW, *mut PROCESS_INFORMATION, *mut HANDLE) -> i32;

/// What PrismGuardRun asked for
#[derive(Default, Debug, PartialEq)]
pub struct Config {
    pub guid: Vec<u16>,
    pub serial: u32,
    pub name: String,
    pub dll: Vec<u16>,
    /// Real folder → stand-in, both "\??\c:\…", the real one lower case
    pub moves: Vec<(Vec<u16>, Vec<u16>)>,
    /// Folders never moved (the program's own, PrismGuard's), lower case
    pub keep: Vec<Vec<u16>>,
    /// The whole variable, for children
    pub raw: String,
    /// Replace things inside the program (the mask); without it only the notification-area icon is looked after
    pub inject: bool,
    /// PrismGuardRun's pipe for the notification-area icon, NUL-terminated; empty: none
    pub tray: Vec<u16>,
    /// Your real AppData\Local folder, for the program's own code to find its folder there (folders.rs); empty: none
    pub local: Vec<u16>,
    /// Without the mask: the icon and the folder go on to the program a launcher starts (one step, not to the
    /// helpers that program starts in turn); pg_core::real_program
    pub follow: bool,
    /// Show the program a made-up computer (ids.rs): what its answers are made from; empty: don't
    pub ids: Vec<u8>,
    /// The made-up computer's parts
    pub pc: Vec<(String, String)>,
    /// The network cards' real addresses and the made-up ones
    pub macs: Vec<([u8; 6], [u8; 6])>,
    /// Network cards that aren't shown (their LUIDs); None: all are
    pub hide: Option<Vec<u64>>,
    /// May it see which cameras there are
    pub cameras: bool,
}

fn low(c: u16) -> u16 {
    match c {
        65..=90 => c + 32,
        0..=127 => c,
        _ => char::from_u32(c as u32).filter(|_| !(0xD800..0xE000).contains(&c)).and_then(|ch| {
            let mut l = ch.to_lowercase();
            match (l.next(), l.next()) {
                (Some(x), None) if (x as u32) < 0x10000 => Some(x as u16),
                _ => None,
            }
        }).unwrap_or(c),
    }
}

fn nt(path: &str) -> Vec<u16> {
    format!("\\??\\{}", path.replace('/', "\\").trim_end_matches('\\')).encode_utf16().collect()
}

fn hex(s: &str) -> Option<Vec<u8>> {
    (s.len().is_multiple_of(2) && s.is_ascii()).then(|| (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect())?
}

/// Items split by U+001F, each "key=value"; a move is "from U+001E to"
pub fn parse(raw: &str) -> Option<Config> {
    let mut c = Config { raw: raw.to_string(), ..Default::default() };
    let mut version = false;
    for item in raw.split('\u{1f}') {
        let Some((k, v)) = item.split_once('=') else { continue };
        match k {
            "v" => version = v == "1",
            "guid" if v.len() == 36 => c.guid = v.encode_utf16().collect(),
            "serial" => c.serial = u32::from_str_radix(v, 16).ok()?,
            "name" if !v.is_empty() && v.len() <= 15 => c.name = v.to_string(),
            "dll" => c.dll = v.encode_utf16().chain([0]).collect(),
            "move" => {
                let (f, t) = v.split_once('\u{1e}')?;
                c.moves.push((nt(f).into_iter().map(low).collect(), nt(t)));
            }
            "keep" => c.keep.push(nt(v).into_iter().map(low).collect()),
            "inject" => c.inject = v == "1",
            "tray" if !v.is_empty() => c.tray = v.encode_utf16().chain([0]).collect(),
            "local" if v.len() > 3 => c.local = v.trim_end_matches('\\').encode_utf16().collect(),
            "follow" => c.follow = v == "1",
            "ids" => c.ids = hex(v)?,
            "macs" => {
                let mac = |m: &str| hex(m)?.try_into().ok();
                c.macs = v.split(',').filter_map(|m| m.split_once('>').and_then(|(a, b)| Some((mac(a)?, mac(b)?)))).collect();
            }
            "hide" => c.hide = Some(v.split(',').filter_map(|l| u64::from_str_radix(l, 16).ok()).collect()),
            "cameras" => c.cameras = v == "1",
            k if k.starts_with("pc.") => c.pc.push((k[3..].into(), v.into())),
            _ => {}
        }
    }
    version.then_some(c)
}

struct State {
    c: Config,
    dll_ansi: Vec<u8>,
    open: Open,
    create: Create,
    attrs: Attrs,
    full_attrs: Attrs,
    query_key: QueryKey,
    query_key_name: KeyName,
    query_volume: QueryVolume,
    name_ex_w: NameExW,
    name_ex_a: NameExA,
    spawn: Spawn,
}

static S: OnceLock<State> = OnceLock::new();

/// Without the mask, going on to the programs this one starts: a launcher's real program (one step), or with a
/// made-up computer every one of them. Windows' function, the library's path, and the variable for those programs.
struct Follow {
    spawn: Spawn,
    dll_ansi: Vec<u8>,
    raw: String,
    ids: bool,
}

/// Whether a program started with this command line is left without the library: Chromium's own helpers may refuse
/// libraries not made by Microsoft. With a made-up computer only those of Chromium's kinds: a program's own helpers
/// can be started the same way (WeChat's, "--type=wxpublic") and ask about this computer themselves; Chromium's ask
/// the program that started them.
fn helper(line: &str, ids: bool) -> bool {
    const CHROMIUM: [&str; 10] = ["renderer", "gpu-process", "utility", "crashpad-handler", "ppapi", "ppapi-broker", "zygote", "sandbox-ipc", "nacl-loader", "broker"];
    line.split_once("--type=").is_some_and(|(_, k)| !ids || CHROMIUM.contains(&k.split([' ', '"']).next().unwrap_or_default()))
}

/// The variable for the programs this one starts, when it doesn't wear the mask: "follow" is used up; the icon and
/// the AppData\Local folder go only to a launcher's real program
fn passed_on(raw: &str, follow: bool) -> String {
    raw.split('\u{1f}').filter(|i| !i.starts_with("follow=") && (follow || !i.starts_with("tray=") && !i.starts_with("local="))).collect::<Vec<_>>().join("\u{1f}")
}

static FOLLOW: OnceLock<Follow> = OnceLock::new();

fn st() -> &'static State {
    S.get().expect("hooks run only after the state is set")
}

fn starts(n: &[u16], prefix: &[u16]) -> bool {
    n.len() >= prefix.len() && n.iter().zip(prefix).all(|(x, y)| low(*x) == *y) && n.get(prefix.len()).is_none_or(|c| *c == b'\\' as u16)
}

/// The name the program asked for, with a real folder exchanged for its stand-in
pub fn moved_name(c: &Config, n: &[u16]) -> Option<Vec<u16>> {
    if c.keep.iter().any(|k| starts(n, k)) {
        return None;
    }
    let (from, to) = c.moves.iter().find(|(f, _)| starts(n, f))?;
    Some(to.iter().chain(&n[from.len()..]).copied().collect())
}

/// Calls f with the name exchanged if it lies in a real folder that has a stand-in
unsafe fn moved(a: *mut Attr, f: impl FnOnce(*mut Attr) -> i32) -> i32 {
    // SAFETY: the attributes come from the program's call; a copy with another name is passed on
    unsafe {
        if a.is_null() || (*a).name.is_null() || !(*a).root.is_null() || (*(*a).name).buf.is_null() {
            return f(a);
        }
        let n = std::slice::from_raw_parts((*(*a).name).buf, (*(*a).name).len as usize / 2);
        let Some(mut new) = moved_name(&st().c, n) else { return f(a) };
        if new.len() * 2 > u16::MAX as usize {
            return f(a);
        }
        let mut name = Str { len: new.len() as u16 * 2, max: new.len() as u16 * 2, buf: new.as_mut_ptr() };
        let mut b = Attr { len: (*a).len, root: (*a).root, name: &mut name, flags: (*a).flags, sd: (*a).sd, sqos: (*a).sqos };
        f(&mut b)
    }
}

unsafe extern "system" fn my_open(h: *mut HANDLE, x: u32, a: *mut Attr, io: *mut c_void, sh: u32, o: u32) -> i32 {
    unsafe { moved(a, |a| (st().open)(h, x, a, io, sh, o)) }
}
unsafe extern "system" fn my_create(h: *mut HANDLE, x: u32, a: *mut Attr, io: *mut c_void, z: *mut i64, at: u32, sh: u32, d: u32, o: u32, e: *mut c_void, l: u32) -> i32 {
    unsafe { moved(a, |a| (st().create)(h, x, a, io, z, at, sh, d, o, e, l)) }
}
unsafe extern "system" fn my_attrs(a: *mut Attr, i: *mut c_void) -> i32 {
    unsafe { moved(a, |a| (st().attrs)(a, i)) }
}
unsafe extern "system" fn my_full_attrs(a: *mut Attr, i: *mut c_void) -> i32 {
    unsafe { moved(a, |a| (st().full_attrs)(a, i)) }
}

/// Which made-up value a registry value gets: MachineGuid, and the computer's names that Windows keeps in the registry
/// (some programs, hostname.exe among them, read those instead of asking GetComputerName)
fn replaced(key: &[u16], value: &[u16]) -> Option<u8> {
    let v: String = String::from_utf16_lossy(value).to_lowercase();
    let k: String = String::from_utf16_lossy(key).to_lowercase();
    match v.as_str() {
        "machineguid" if k.ends_with(r"\microsoft\cryptography") => Some(0),
        "hostname" | "nv hostname" if k.ends_with(r"\services\tcpip\parameters") => Some(1),
        "computername" if k.ends_with(r"\control\computername\computername") || k.ends_with(r"\control\computername\activecomputername") => Some(1),
        _ => None,
    }
}

/// The full name of an open key, as \REGISTRY\MACHINE\...
unsafe fn key_name(k: HANDLE) -> Vec<u16> {
    let mut b = [0u32; 260];
    let mut n = 0u32;
    // KeyNameInformation: the name's length in bytes, then the name
    let r = unsafe { (st().query_key_name)(k, 3, b.as_mut_ptr().cast(), size_of_val(&b) as u32, &mut n) };
    if r < 0 {
        return vec![];
    }
    let len = (b[0] as usize / 2).min(b.len() * 2 - 2);
    unsafe { std::slice::from_raw_parts(b.as_ptr().add(1).cast::<u16>(), len).to_vec() }
}

unsafe extern "system" fn my_query_key(k: HANDLE, n: *mut Str, class: u32, d: *mut c_void, len: u32, used: *mut u32) -> i32 {
    unsafe {
        let s = st();
        let r = (s.query_key)(k, n, class, d, len, used);
        // KEY_VALUE_PARTIAL_INFORMATION only (what RegQueryValueEx and RegGetValue ask for); the value must exist
        const TOO_SMALL: i32 = 0xC000_0023u32 as i32;
        const OVERFLOW: i32 = 0x8000_0005u32 as i32;
        if class != 2 || !(r == 0 || r == TOO_SMALL || r == OVERFLOW) || n.is_null() || (*n).buf.is_null() || (*n).len > 32 {
            return r;
        }
        let name = std::slice::from_raw_parts((*n).buf, (*n).len as usize / 2);
        // only a few value names are worth asking the key's name for
        let first = name.first().map(|c| low(*c));
        if !matches!(first, Some(0x6d | 0x68 | 0x6e | 0x63)) {
            return r;
        }
        let Some(which) = replaced(&key_name(k), name) else { return r };
        let value: Vec<u16> = match which {
            0 if s.c.guid.len() == 36 => s.c.guid.clone(),
            1 => s.c.name.encode_utf16().collect(),
            _ => return r,
        };
        // the made-up string in place of the real one, REG_SZ, with the length the caller needs for it
        let size = (value.len() + 1) * 2;
        if !used.is_null() {
            *used = (12 + size) as u32;
        }
        if (len as usize) < 12 || d.is_null() {
            return TOO_SMALL;
        }
        let h = d.cast::<u32>();
        *h.add(1) = 1;
        *h.add(2) = size as u32;
        if (len as usize) < 12 + size {
            return OVERFLOW;
        }
        let out = d.cast::<u8>().add(12).cast::<u16>();
        out.copy_from_nonoverlapping(value.as_ptr(), value.len());
        *out.add(value.len()) = 0;
        0
    }
}

/// A drive's made-up serial number: different for each drive, the same every time
pub fn fake_serial(real: u32, seed: u32) -> u32 {
    real.wrapping_mul(0x9E37_79B1).rotate_left(13) ^ seed
}

unsafe extern "system" fn my_query_volume(h: HANDLE, io: *mut c_void, info: *mut c_void, len: u32, class: u32) -> i32 {
    unsafe {
        let s = st();
        let r = (s.query_volume)(h, io, info, len, class);
        // FileFsVolumeInformation: creation time (8 bytes), then the serial number
        if r >= 0 && class == 1 && len >= 12 && !info.is_null() {
            let p = info.cast::<u8>().add(8).cast::<u32>();
            p.write_unaligned(fake_serial(p.read_unaligned(), s.c.serial));
        }
        r
    }
}

/// Fills a caller's buffer the way GetComputerName does: size in characters, without the end when it fits
unsafe fn give<T: Copy>(text: &[T], buf: *mut T, size: *mut u32, zero: T) -> i32 {
    unsafe {
        if size.is_null() {
            SetLastError(ERROR_INVALID_PARAMETER);
            return 0;
        }
        if buf.is_null() || (*size as usize) < text.len() + 1 {
            *size = text.len() as u32 + 1;
            SetLastError(ERROR_MORE_DATA);
            return 0;
        }
        buf.copy_from_nonoverlapping(text.as_ptr(), text.len());
        *buf.add(text.len()) = zero;
        *size = text.len() as u32;
        1
    }
}

/// NetBIOS, DNS host and the full DNS name, also the "physical" ones; not the domain
fn names_it(kind: i32) -> bool {
    matches!(kind, 0 | 1 | 3 | 4 | 5 | 7)
}

unsafe extern "system" fn my_name_w(buf: *mut u16, size: *mut u32) -> i32 {
    let n: Vec<u16> = st().c.name.encode_utf16().collect();
    unsafe { give(&n, buf, size, 0) }
}
unsafe extern "system" fn my_name_ex_w(kind: i32, buf: *mut u16, size: *mut u32) -> i32 {
    unsafe {
        if !names_it(kind) {
            return (st().name_ex_w)(kind, buf, size);
        }
        let n: Vec<u16> = st().c.name.encode_utf16().collect();
        give(&n, buf, size, 0)
    }
}
unsafe extern "system" fn my_name_a(buf: *mut u8, size: *mut u32) -> i32 {
    unsafe { give(st().c.name.as_bytes(), buf, size, 0) }
}
unsafe extern "system" fn my_name_ex_a(kind: i32, buf: *mut u8, size: *mut u32) -> i32 {
    unsafe {
        if !names_it(kind) {
            return (st().name_ex_a)(kind, buf, size);
        }
        give(st().c.name.as_bytes(), buf, size, 0)
    }
}

/// An environment block (Unicode) with PRISMGUARD_MASK set, from the one given or this process's own
unsafe fn env_with_mask(given: *const c_void, unicode: bool, raw: &str) -> Vec<u16> {
    use windows_sys::Win32::System::Environment::{FreeEnvironmentStringsW, GetEnvironmentStringsW};
    let mut out: Vec<u16> = vec![];
    unsafe {
        if given.is_null() {
            let p = GetEnvironmentStringsW();
            if !p.is_null() {
                let mut i = 0;
                while !(*p.add(i) == 0 && *p.add(i + 1) == 0) {
                    i += 1;
                }
                out.extend_from_slice(std::slice::from_raw_parts(p, i + 1));
                FreeEnvironmentStringsW(p);
            }
        } else if unicode {
            let p = given.cast::<u16>();
            let mut i = 0;
            while !(*p.add(i) == 0 && *p.add(i + 1) == 0) {
                i += 1;
            }
            out.extend_from_slice(std::slice::from_raw_parts(p, i + 1));
        } else {
            use windows_sys::Win32::Globalization::{CP_ACP, MultiByteToWideChar};
            let p = given.cast::<u8>();
            let mut i = 0;
            while !(*p.add(i) == 0 && *p.add(i + 1) == 0) {
                i += 1;
            }
            let n = MultiByteToWideChar(CP_ACP, 0, p, i as i32 + 1, std::ptr::null_mut(), 0);
            let mut w = vec![0u16; n.max(0) as usize];
            MultiByteToWideChar(CP_ACP, 0, p, i as i32 + 1, w.as_mut_ptr(), n);
            out = w;
        }
    }
    // drop an empty first string and any PRISMGUARD_MASK the block already has
    let prefix: Vec<u16> = format!("{VAR}=").encode_utf16().map(low).collect();
    let mut kept: Vec<u16> = vec![];
    for s in out.split(|&c| c == 0).filter(|s| !s.is_empty()) {
        if !(s.len() >= prefix.len() && s.iter().zip(&prefix).all(|(a, b)| low(*a) == *b)) {
            kept.extend_from_slice(s);
            kept.push(0);
        }
    }
    kept.extend(format!("{VAR}={raw}").encode_utf16());
    kept.push(0);
    kept.push(0);
    kept
}

/// The child starts halted, gets the mask in front of its imports, and goes on (if it wasn't asked to start halted)
unsafe extern "system" fn my_spawn(t: HANDLE, app: *const u16, cmd: *mut u16, a: *const c_void, b: *const c_void, inh: i32, flags: u32, env: *const c_void, dir: *const u16, si: *const STARTUPINFOW, pi: *mut PROCESS_INFORMATION, nt: *mut HANDLE) -> i32 {
    unsafe {
        let s = st();
        let block = env_with_mask(env, flags & CREATE_UNICODE_ENVIRONMENT != 0, &s.c.raw);
        let r = (s.spawn)(t, app, cmd, a, b, inh, flags | CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT, block.as_ptr().cast(), dir, si, pi, nt);
        if r != 0 && !pi.is_null() {
            // a 32-bit or .NET child goes on without the mask (see the window's note)
            let _ = pg_inject::add_import((*pi).hProcess, &s.dll_ansi);
            if flags & CREATE_SUSPENDED == 0 {
                ResumeThread((*pi).hThread);
            }
        }
        r
    }
}

/// The same without the mask, for the programs Follow is about
unsafe extern "system" fn my_follow(t: HANDLE, app: *const u16, cmd: *mut u16, a: *const c_void, b: *const c_void, inh: i32, flags: u32, env: *const c_void, dir: *const u16, si: *const STARTUPINFOW, pi: *mut PROCESS_INFORMATION, nt: *mut HANDLE) -> i32 {
    unsafe {
        let f = FOLLOW.get().expect("the hook runs only after FOLLOW is set");
        let alone = !cmd.is_null() && {
            let mut n = 0;
            while *cmd.add(n) != 0 {
                n += 1;
            }
            helper(&String::from_utf16_lossy(std::slice::from_raw_parts(cmd, n)), f.ids)
        };
        if alone {
            return (f.spawn)(t, app, cmd, a, b, inh, flags, env, dir, si, pi, nt);
        }
        let block = env_with_mask(env, flags & CREATE_UNICODE_ENVIRONMENT != 0, &f.raw);
        let r = (f.spawn)(t, app, cmd, a, b, inh, flags | CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT, block.as_ptr().cast(), dir, si, pi, nt);
        if r != 0 && !pi.is_null() {
            let _ = pg_inject::add_import((*pi).hProcess, &f.dll_ansi);
            if flags & CREATE_SUSPENDED == 0 {
                ResumeThread((*pi).hThread);
            }
        }
        r
    }
}

/// What the import added in front of the program's imports names: it does nothing
#[unsafe(no_mangle)]
pub extern "system" fn PrismGuardMask() {}

/// Refusing to load when the mask was asked for but couldn't be put on: Windows then doesn't start the program at all
/// (status 0xC0000142), and PrismGuardRun says so. A program never runs believing it wears the mask when it doesn't.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(_: HMODULE, why: u32, _: *mut c_void) -> i32 {
    if why == 1 {
        return unsafe { start() } as i32;
    }
    1
}

fn find(module: &std::ffi::CStr, f: &std::ffi::CStr) -> *mut c_void {
    // SAFETY: both modules are loaded in every Windows program
    unsafe { GetProcAddress(GetModuleHandleA(module.as_ptr().cast()), f.as_ptr().cast()).map_or(std::ptr::null_mut(), |p| p as *mut c_void) }
}

/// False if the mask was asked for and couldn't be put on
unsafe fn start() -> bool {
    let Ok(raw) = std::env::var(VAR) else { return true };
    let Some(c) = parse(&raw) else { return false };
    let Ok(dll_ansi) = pg_inject::ansi_path(&c.dll) else { return false };
    // the program itself doesn't see the variable; children get it from my_spawn
    // SAFETY: called while the loader holds its lock and before the program's code runs: no other thread uses it
    unsafe { std::env::remove_var(VAR) };
    if !c.tray.is_empty() {
        // SAFETY: as for the mask's own replacements below
        unsafe { tray::start(c.tray.clone()) };
    }
    if !c.local.is_empty() {
        // SAFETY: as above
        unsafe { folders::start(c.local.clone()) };
    }
    let hide = !c.ids.is_empty();
    if hide {
        let own = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| format!(r"\??\{}", d.to_string_lossy().trim_end_matches('\\').to_lowercase()))).unwrap_or_default();
        let i = ids::Ids { seed: c.ids.clone(), pc: c.pc.clone(), name: c.name.encode_utf16().collect(), serial: c.serial, macs: c.macs.clone(), hide: c.hide.clone(), cameras: c.cameras, masked: c.inject, own };
        // SAFETY: as above
        if !unsafe { ids::start(i) } {
            return false;
        }
    }
    if !c.inject {
        if hide || c.follow && (!c.tray.is_empty() || !c.local.is_empty()) {
            let at = find(c"kernelbase.dll", c"CreateProcessInternalW");
            // SAFETY: Windows' function and ours with the same signature; without it (and with nothing to hide) the
            // program still starts, only without the icon in the program its launcher starts
            unsafe {
                if !at.is_null()
                    && let Ok(orig) = MinHook::create_hook(at, my_follow as *mut c_void)
                {
                    let _ = FOLLOW.set(Follow { spawn: std::mem::transmute::<*mut c_void, Spawn>(orig), dll_ansi, raw: passed_on(&c.raw, c.follow), ids: hide });
                    let _ = MinHook::enable_all_hooks();
                } else if hide {
                    // the programs it starts would show what this one hides
                    return false;
                }
            }
        }
        return true;
    }
    let (nt, kb, k32) = (c"ntdll.dll", c"kernelbase.dll", c"kernel32.dll");
    let hook = |m, f, to: *mut c_void| -> Option<*mut c_void> {
        let at = find(m, f);
        // SAFETY: a function of Windows and ours with the same signature
        if at.is_null() { None } else { unsafe { MinHook::create_hook(at, to).ok() } }
    };
    // SAFETY: each original is called through the type of the function it was taken from
    unsafe {
        // GetComputerNameW and A are answered entirely here: their originals aren't kept
        let (Some(open), Some(create), Some(attrs), Some(full_attrs), Some(query_key), Some(query_volume), Some(_), Some(name_ex_w), Some(_), Some(name_ex_a), Some(spawn), Some(key_name_fn)) = (
            hook(nt, c"NtOpenFile", my_open as *mut c_void),
            hook(nt, c"NtCreateFile", my_create as *mut c_void),
            hook(nt, c"NtQueryAttributesFile", my_attrs as *mut c_void),
            hook(nt, c"NtQueryFullAttributesFile", my_full_attrs as *mut c_void),
            hook(nt, c"NtQueryValueKey", my_query_key as *mut c_void),
            hook(nt, c"NtQueryVolumeInformationFile", my_query_volume as *mut c_void),
            hook(k32, c"GetComputerNameW", my_name_w as *mut c_void),
            hook(kb, c"GetComputerNameExW", my_name_ex_w as *mut c_void),
            hook(k32, c"GetComputerNameA", my_name_a as *mut c_void),
            hook(kb, c"GetComputerNameExA", my_name_ex_a as *mut c_void),
            hook(kb, c"CreateProcessInternalW", my_spawn as *mut c_void),
            Some(find(nt, c"NtQueryKey")).filter(|p| !p.is_null()),
        ) else {
            // all or nothing: half a mask would hand out a mix of real and made-up answers
            let _ = MinHook::disable_all_hooks();
            return false;
        };
        let s = State {
            c,
            dll_ansi,
            open: std::mem::transmute::<*mut c_void, Open>(open),
            create: std::mem::transmute::<*mut c_void, Create>(create),
            attrs: std::mem::transmute::<*mut c_void, Attrs>(attrs),
            full_attrs: std::mem::transmute::<*mut c_void, Attrs>(full_attrs),
            query_key: std::mem::transmute::<*mut c_void, QueryKey>(query_key),
            query_key_name: std::mem::transmute::<*mut c_void, KeyName>(key_name_fn),
            query_volume: std::mem::transmute::<*mut c_void, QueryVolume>(query_volume),
            name_ex_w: std::mem::transmute::<*mut c_void, NameExW>(name_ex_w),
            name_ex_a: std::mem::transmute::<*mut c_void, NameExA>(name_ex_a),
            spawn: std::mem::transmute::<*mut c_void, Spawn>(spawn),
        };
        let _ = S.set(s);
        MinHook::enable_all_hooks().is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_and_moves() {
        // made-up values and folders
        let raw = "v=1\u{1f}guid=00000000-1111-4222-8333-444444444444\u{1f}serial=1a2b3c4d\u{1f}name=DESKTOP-EXAMPLE\u{1f}dll=C:\\PG\\PrismGuardMask.dll\u{1f}move=C:\\Users\\Example\\Documents\u{1e}D:\\Stand\\Documents\u{1f}keep=C:\\Users\\Example\\Documents\\Tool";
        let c = parse(raw).unwrap();
        assert_eq!((c.serial, c.name.as_str(), c.moves.len(), c.keep.len()), (0x1a2b3c4d, "DESKTOP-EXAMPLE", 1, 1));
        assert!(!c.inject && c.tray.is_empty(), "neither asked for");
        let l = parse("v=1\u{1f}inject=0\u{1f}local=C:\\Users\\Demo\\AppData\\Local\\").unwrap();
        assert_eq!(String::from_utf16_lossy(&l.local), r"C:\Users\Demo\AppData\Local");
        let t = parse("v=1\u{1f}inject=0\u{1f}tray=\\\\.\\pipe\\Example").unwrap();
        assert!(!t.inject && t.tray.len() == r"\\.\pipe\Example".len() + 1);
        let h = parse("v=1\u{1f}ids=00ff10\u{1f}macs=020000112233>020000445566,02000011223>020000445566,zz\u{1f}hide=6000001000000,x\u{1f}pc.maker=A=B\u{1f}name=DESKTOP-EXAMPLE").unwrap();
        assert_eq!((h.ids, h.macs), (vec![0, 255, 16], vec![([2, 0, 0, 0x11, 0x22, 0x33], [2, 0, 0, 0x44, 0x55, 0x66])]), "what isn't an address is left out");
        assert_eq!((h.hide, h.cameras, h.pc), (Some(vec![0x6000001000000]), false, vec![("maker".to_string(), "A=B".to_string())]));
        assert!(parse("v=1\u{1f}ids=0g").is_none() && t.ids.is_empty());
        assert_eq!(passed_on("v=1\u{1f}tray=p\u{1f}local=C:\\L\u{1f}ids=00\u{1f}follow=1", true), "v=1\u{1f}tray=p\u{1f}local=C:\\L\u{1f}ids=00");
        assert_eq!(passed_on("v=1\u{1f}tray=p\u{1f}local=C:\\L\u{1f}ids=00", false), "v=1\u{1f}ids=00");
        assert!(helper("demo.exe --type=renderer --x", true) && helper("demo.exe --type=anything", false));
        assert!(!helper(r#""demo.exe" --type=own"#, true) && !helper("demo.exe --x", false));
        assert!(!t.follow && parse("v=1\u{1f}tray=\\\\.\\pipe\\Example\u{1f}follow=1").unwrap().follow);
        let w = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        let s = |v: Option<Vec<u16>>| v.map(|v| String::from_utf16_lossy(&v));
        assert_eq!(s(moved_name(&c, &w(r"\??\C:\USERS\example\Documents\tax.xlsx"))), Some(r"\??\D:\Stand\Documents\tax.xlsx".into()));
        assert_eq!(s(moved_name(&c, &w(r"\??\C:\Users\Example\Documents"))), Some(r"\??\D:\Stand\Documents".into()));
        assert_eq!(s(moved_name(&c, &w(r"\??\C:\Users\Example\DocumentsOld\a"))), None, "only the folder itself and what is inside");
        assert_eq!(s(moved_name(&c, &w(r"\??\C:\Users\Example\Documents\Tool\x.dll"))), None, "kept folders stay");
        assert!(parse("guid=x").is_none(), "no version, no mask");
        assert_ne!(fake_serial(1, 7), fake_serial(2, 7));
        assert_eq!(fake_serial(1, 7), fake_serial(1, 7));
        assert_eq!(low('Ä' as u16), 'ä' as u16);
        let r = |k: &str, v: &str| replaced(&w(k), &w(v));
        assert_eq!(r(r"\REGISTRY\MACHINE\SOFTWARE\Microsoft\Cryptography", "MachineGuid"), Some(0));
        assert_eq!(r(r"\REGISTRY\MACHINE\SYSTEM\ControlSet001\Services\Tcpip\Parameters", "NV Hostname"), Some(1));
        assert_eq!(r(r"\REGISTRY\MACHINE\SYSTEM\ControlSet001\Control\ComputerName\ActiveComputerName", "ComputerName"), Some(1));
        assert_eq!(r(r"\REGISTRY\USER\S-1-5-21-0\Software\Example", "ComputerName"), None, "only Windows' own keys");
    }
}
