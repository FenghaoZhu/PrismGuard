//! The made-up computer (隐匿面具, "假电脑"; pg_core::fakepc): what tells this computer from every other one, answered
//! inside a program that sees another one (PrismGuardRun passes "ids", "pc.…", "macs"…). A container closes files, the
//! network and other programs' windows, but Windows lets every program in it read the machine-wide part of the
//! registry, ask for the network cards, disks, monitors and cameras, and see how long nobody has touched the keyboard
//! (tried, 2026-12-31; a rule in Windows' permissions for PrismGuard's containers alone is not heeded there either).
//! So here:
//!
//! - registry values that name the computer: made up, the same every time for a program;
//! - registry lists: installed software, USB sticks and disks that were ever plugged in: refused, like the rest that
//!   is closed in a container; so are lists of disks, monitors, network cards, Bluetooth devices and open pipes;
//! - network cards: made-up addresses and names; virtual ones (a VPN's, a virtual machine's) aren't shown;
//! - drives: a made-up serial number, disk model, size and time they were made, and no label;
//! - the graphics card and monitors as Windows names them (a program that draws can still ask the card itself);
//! - the computer's name also where Windows gives it as part of an account's, and who is connected by remote desktop;
//! - lists that show what is installed: software, services, start-up, the program folders: empty; programs that show or
//!   control this computer from afar (Sunshine, ToDesk…): not there; whether a key or mouse message came from such a
//!   program or from the keyboard: not told;
//! - how long nobody has touched the keyboard or mouse: only what happens in the program itself counts.
//!
//! Little of Windows' code is changed for this (the last one, and two functions that name accounts): the calls of Windows' own libraries into
//! ntdll.dll go through a table each library has (its imports), and the entry there is exchanged. Every program that
//! uses Windows the ordinary way goes through them; one that calls ntdll.dll or the kernel directly gets past it.
use crate::{Attr, Str, low};
use minhook::MinHook;
use std::ffi::{CStr, c_void};
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicPtr, AtomicU32, Ordering};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Globalization::{CP_ACP, MultiByteToWideChar};
use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows_sys::w;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleA;
use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};

const DENIED: i32 = 0xC000_0022u32 as i32;
const TOO_SMALL: i32 = 0xC000_0023u32 as i32;
const OVERFLOW: i32 = 0x8000_0005u32 as i32;
const NO_MORE_ENTRIES: i32 = 0x8000_001Au32 as i32;
const NO_MORE_FILES: i32 = 0x8000_0006u32 as i32;
const NO_SUCH_FILE: i32 = 0xC000_000Fu32 as i32;
const NOT_THERE: i32 = 0xC000_0034u32 as i32;
const NOT_SUPPORTED: i32 = 0xC000_00BBu32 as i32;

type QueryValue = unsafe extern "system" fn(HANDLE, *mut Str, u32, *mut c_void, u32, *mut u32) -> i32;
type EnumValue = unsafe extern "system" fn(HANDLE, u32, u32, *mut c_void, u32, *mut u32) -> i32;
type QueryKey = unsafe extern "system" fn(HANDLE, u32, *mut c_void, u32, *mut u32) -> i32;
type OpenKey = unsafe extern "system" fn(*mut HANDLE, u32, *mut Attr) -> i32;
type OpenKeyEx = unsafe extern "system" fn(*mut HANDLE, u32, *mut Attr, u32) -> i32;
type CreateKey = unsafe extern "system" fn(*mut HANDLE, u32, *mut Attr, u32, *mut Str, u32, *mut u32) -> i32;
type FileInfo = unsafe extern "system" fn(HANDLE, *mut c_void, *mut c_void, u32, u32) -> i32;
type Ioctl = unsafe extern "system" fn(HANDLE, HANDLE, *mut c_void, *mut c_void, *mut c_void, u32, *mut c_void, u32, *mut c_void, u32) -> i32;
type OpenFile = unsafe extern "system" fn(*mut HANDLE, u32, *mut Attr, *mut c_void, u32, u32) -> i32;
type CreateFile = unsafe extern "system" fn(*mut HANDLE, u32, *mut Attr, *mut c_void, *mut i64, u32, u32, u32, u32, *mut c_void, u32) -> i32;
type Attributes = unsafe extern "system" fn(*mut Attr, *mut i64) -> i32;
type Display = unsafe extern "system" fn(*const Str, u32, *mut u8, u32) -> i32;
type Exists = unsafe extern "system" fn(*mut Attr, *mut c_void) -> i32;
type ListEx = unsafe extern "system" fn(HANDLE, HANDLE, *mut c_void, *mut c_void, *mut c_void, *mut c_void, u32, i32, u32, *const Str) -> i32;
type List = unsafe extern "system" fn(HANDLE, HANDLE, *mut c_void, *mut c_void, *mut c_void, *mut c_void, u32, i32, u8, *const Str, u8) -> i32;
type Source = unsafe extern "system" fn(*mut [u32; 2]) -> i32;
type Station = unsafe extern "system" fn(HANDLE, u32, u32, *mut u8, u32, *mut u32) -> u8;
type Account = unsafe extern "system" fn(*const u16, *mut c_void, *mut u16, *mut u32, *mut u16, *mut u32, *mut i32) -> i32;
type AccountA = unsafe extern "system" fn(*const u8, *mut c_void, *mut u8, *mut u32, *mut u8, *mut u32, *mut i32) -> i32;
type User = unsafe extern "system" fn(i32, *mut u16, *mut u32) -> u8;
type LastInput = unsafe extern "system" fn(*mut [u32; 2]) -> i32;
type Register = unsafe extern "system" fn(u32, unsafe extern "system" fn(u32, *const Loaded, *mut c_void), *mut c_void, *mut *mut c_void) -> i32;

static QUERY: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static ENUM: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static OPEN: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static OPEN_EX: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static CREATE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static VOLUME: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static FILE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static IOCTL: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static DEVICE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static OPEN_FILE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static CREATE_FILE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static ATTRIBUTES: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static DISPLAY: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static IDLE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static SUBKEY: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static EXISTS: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static LIST_EX: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static LIST: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static SOURCE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static STATION: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static ACCOUNT: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static ACCOUNT_A: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static USER: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
/// The computer's real name, to know it by where it is part of something longer
static REAL: OnceLock<Vec<u16>> = OnceLock::new();
/// When this program was last used, as GetLastInputInfo counts; 0: not yet
static USED: AtomicU32 = AtomicU32::new(0);

/// What the made-up answers are made from
pub struct Ids {
    /// From PrismGuard's secret and the program's path: other programs and other computers get other answers
    pub seed: Vec<u8>,
    /// The made-up computer's parts, by key (pg_core::fakepc::Pc::items)
    pub pc: Vec<(String, String)>,
    pub name: Vec<u16>,
    pub serial: u32,
    /// The network cards' real addresses, as PrismGuardRun found them, each with the made-up one
    pub macs: Vec<([u8; 6], [u8; 6])>,
    /// Network cards that aren't shown (their LUIDs), besides those Windows calls virtual; None: all are shown
    pub hide: Option<Vec<u64>>,
    /// Whether it may see which cameras there are
    pub cameras: bool,
    /// The mask replaces drives' serial numbers already
    pub masked: bool,
    /// The program's own folder, lower case, as Windows' kernel names it (\??\c:\…)
    pub own: String,
}

impl Ids {
    fn part(&self, key: &str) -> &str {
        self.pc.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str()).unwrap_or_default()
    }
    fn number(&self, key: &str) -> u64 {
        self.part(key).parse().unwrap_or(0)
    }
}

static I: OnceLock<Ids> = OnceLock::new();

fn ids() -> &'static Ids {
    I.get().expect("replacements run only after the values are set")
}

/// Steady made-up bytes for one thing
fn noise(seed: &[u8], of: &[u8]) -> impl Iterator<Item = u8> {
    const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013B;
    let mut h: u128 = 0x6c62272e_07bb0142_62b82175_6295c58d;
    for b in seed.iter().chain(&[0]).chain(of).chain(&[0x5a; 16]) {
        h = (h ^ *b as u128).wrapping_mul(PRIME);
    }
    std::iter::repeat_with(move || {
        h = (h ^ 0x5a).wrapping_mul(PRIME);
        (h >> 64) as u8 ^ (h >> 101) as u8
    })
}

/// Text with every GUID in it exchanged for another one of the same shape; the same GUID gives the same one
pub fn other_guids(seed: &[u8], text: &[u16]) -> Vec<u16> {
    let hex = |c: u16| u8::try_from(c).is_ok_and(|c| c.is_ascii_hexdigit());
    let mut out = text.to_vec();
    let mut i = 0;
    while i + 36 <= text.len() {
        let t = &text[i..i + 36];
        if !(0..36).all(|k| if matches!(k, 8 | 13 | 18 | 23) { t[k] == b'-' as u16 } else { hex(t[k]) }) {
            i += 1;
            continue;
        }
        let of: Vec<u8> = t.iter().map(|c| low(*c) as u8).collect();
        for (k, n) in noise(seed, &of).take(36).enumerate() {
            // the dashes, and the two digits that say what kind of GUID it is
            if !matches!(k, 8 | 13 | 14 | 18 | 19 | 23) {
                let d = b"0123456789abcdef"[n as usize & 15];
                out[i + k] = if (b'A' as u16..=b'F' as u16).contains(&t[k]) { d.to_ascii_uppercase() } else { d } as u16;
            }
        }
        i += 36;
    }
    out
}

/// A product number with other digits after its first group
pub fn other_digits(seed: &[u8], text: &[u16]) -> Vec<u16> {
    let from = text.iter().position(|c| *c == b'-' as u16).unwrap_or(0);
    let of: Vec<u8> = text.iter().flat_map(|c| c.to_le_bytes()).collect();
    text.iter().zip(noise(seed, &of)).enumerate().map(|(i, (c, n))| if i > from && (b'0' as u16..=b'9' as u16).contains(c) { b'0' as u16 + n as u16 % 10 } else { *c }).collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum How {
    /// GUIDs: others of the same shape
    Guids,
    Digits,
    /// The same length, all zero
    Zero,
    /// When Windows was installed: in seconds, or in 100 ns
    Seconds,
    Ticks,
    /// The made-up computer name
    Name,
    Text(&'static str),
    /// A part of the made-up computer
    Part(&'static str),
}
use How::*;

const NT: &str = r"\microsoft\windows nt\currentversion";
const HW: &str = r"\hardware\description\system";
const BIOS: &str = r"\hardware\description\system\bios";
const INFO: &str = r"\control\systeminformation";
/// (the end of the key's name, the value, what it is answered with); lower case. A key ending in "\": anywhere below it
const VALUES: &[(&str, &str, How)] = &[
    (r"\microsoft\cryptography", "machineguid", Guids),
    (r"\microsoft\sqmclient", "machineid", Guids),
    (r"\currentversion\windowsupdate", "susclientid", Guids),
    (r"\currentversion\windowsupdate", "susclientidvalidation", Zero),
    (r"\hardware profiles\0001", "hwprofileguid", Guids),
    (NT, "installdate", Seconds),
    (NT, "installtime", Ticks),
    (NT, "productid", Digits),
    (NT, "digitalproductid", Zero),
    (NT, "digitalproductid4", Zero),
    (NT, "registeredowner", Part("owner")),
    (NT, "registeredorganization", Text("")),
    (r"\microsoft\windows nt\currentversion\defaultproductkey", "productid", Digits),
    (r"\microsoft\windows nt\currentversion\defaultproductkey", "digitalproductid", Zero),
    (r"\microsoft\windows nt\currentversion\defaultproductkey", "digitalproductid4", Zero),
    (r"\microsoft\windows nt\currentversion\networkcards\", "description", Part("nic")),
    (HW, "systembiosversion", Part("bios")),
    (HW, "systembiosdate", Part("biosdate")),
    (HW, "videobiosversion", Text("1.0")),
    (BIOS, "baseboardmanufacturer", Part("boardmaker")),
    (BIOS, "baseboardproduct", Part("board")),
    (BIOS, "baseboardversion", Text("1.0")),
    (BIOS, "biosvendor", Part("biosmaker")),
    (BIOS, "biosversion", Part("bios")),
    (BIOS, "biosreleasedate", Part("biosdate")),
    (BIOS, "systemmanufacturer", Part("maker")),
    (BIOS, "systemproductname", Part("model")),
    (BIOS, "systemfamily", Part("family")),
    (BIOS, "systemsku", Part("sku")),
    (BIOS, "systemversion", Text("1.0")),
    (INFO, "computerhardwareid", Guids),
    (INFO, "computerhardwareids", Guids),
    (INFO, "systemmanufacturer", Part("maker")),
    (INFO, "systemproductname", Part("model")),
    (INFO, "biosversion", Part("bios")),
    (INFO, "biosreleasedate", Part("biosdate")),
    (NET_CLASS, "driverdesc", Part("nic")),
    (GPU_CLASS, "driverdesc", Part("gpu")),
    (r"\control\class\{745a17a0-74d3-11d0-b6fe-00a0c90f57da}\", "driverdesc", Text("USB Input Device")),
    (GPU_CLASS, "hardwareinformation.adapterstring", Part("gpu")),
    (GPU_CLASS, "hardwareinformation.chiptype", Part("gpu")),
    (r"\control\video\", "driverdesc", Part("gpu")),
    (r"\services\tcpip\parameters", "hostname", Name),
    (r"\services\tcpip\parameters", "nv hostname", Name),
    (r"\control\computername\computername", "computername", Name),
    (r"\control\computername\activecomputername", "computername", Name),
];
const NET_CLASS: &str = r"\control\class\{4d36e972-e325-11ce-bfc1-08002be10318}\";
const GPU_CLASS: &str = r"\control\class\{4d36e968-e325-11ce-bfc1-08002be10318}\";

/// Lists of what is or was on the computer, refused: (a word in the name asked for, the key it must be in); lower case
const CLOSED: &[(&str, &str)] = &[
    ("uninstall", r"\microsoft\windows\currentversion\uninstall"),
    ("userdata", r"\currentversion\installer\userdata"),
    ("products", r"\classes\installer\products"),
    ("usbstor", r"\enum\usbstor"),
    ("scsi", r"\enum\scsi"),
    ("scsi", r"\hardware\devicemap\scsi"),
    ("storage", r"\enum\storage"),
    ("display", r"\enum\display"),
    ("enum", r"\services\disk\enum"),
    ("devices", r"\services\bthport\parameters\devices"),
    ("mounteddevices", r"\system\mounteddevices"),
    // mice, screens and gamepads that are only programs (Sunshine's)
    ("hidclass", r"\enum\root\hidclass"),
    ("display", r"\enum\root\display"),
    ("system", r"\enum\root\system"),
];

/// What a value is answered with, by the key it is in and its name, both lower case
pub fn how(key: &str, value: &str) -> Option<How> {
    if !key.starts_with(r"\registry\machine\") {
        return None;
    }
    VALUES.iter().find(|(k, v, _)| *v == value && if k.ends_with('\\') { key.contains(k) } else { key.ends_with(k) }).map(|r| r.2)
}

/// Whether a key (its full name, lower case) is in one of the closed lists
/// Keys whose lists (of keys, or of values) show what is installed; what is in them opens by its name as before
const LISTS: &[&str] = &[r"\software", r"\software\wow6432node", r"\software\classes", r"\software\wow6432node\classes", r"\services", r"\currentversion\app paths", r"\software\clients", r"\software\registeredapplications", r"\currentversion\run", r"\currentversion\runonce", r"\enum", r"\enum\root"];
/// Folders whose lists show it, without the drive
const FOLDERS: &[&str] = &[r"\program files", r"\program files (x86)", r"\programdata", r"\users"];

pub fn listed(key: &str) -> bool {
    key.starts_with(r"\registry\machine\") && LISTS.iter().any(|l| key.ends_with(l))
}

/// Programs that show or control this computer from afar, as their folders, keys and services begin
const REMOTE: &[&str] = &["sunshine", "foundationsunshine", "lizardbyte", "vigembus", "steamstreaming", "apollo", "moonlight", "parsec", "rustdesk", "todesk", "anydesk", "teamviewer", "sunlogin", "oray", "gameviewer", "realvnc", "tightvnc", "ultravnc", "tigervnc", "nomachine", "splashtop", "zako", "usbip"];
const PLACES: &[&str] = &[r"\software\", r"\software\wow6432node\", r"\services\", r"\program files\", r"\program files (x86)\", r"\programdata\"];

/// Whether a key or file (lower case) belongs to one of them; not when the program is that one itself (`own`: its folder)
pub fn remote(path: &str, own: &str) -> bool {
    PLACES.iter().any(|p| path.find(p).is_some_and(|at| REMOTE.iter().any(|r| path[at + p.len()..].starts_with(r) && !own.contains(r))))
}

pub fn closed(key: &str) -> bool {
    key.starts_with(r"\registry\machine\") && CLOSED.iter().any(|(_, k)| key.find(k).is_some_and(|at| matches!(key.as_bytes().get(at + k.len()), None | Some(b'\\'))))
}

fn wide_bytes(t: &[u16]) -> Vec<u8> {
    t.iter().flat_map(|c| c.to_le_bytes()).collect()
}

/// The made-up value for a real one (its registry type and data)
pub fn answer(i: &Ids, how: How, ty: u32, data: &[u8]) -> Vec<u8> {
    const SZ: u32 = 1;
    const EXPAND: u32 = 2;
    const MULTI: u32 = 7;
    let text = matches!(ty, SZ | EXPAND | MULTI);
    let wide = || data.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<u16>>();
    let given = |t: &[u16]| {
        let mut t = t.to_vec();
        t.push(0);
        if ty == MULTI {
            t.push(0);
        }
        wide_bytes(&t)
    };
    let earlier = i.number("earlier");
    match (how, data) {
        (Guids, _) if text => wide_bytes(&other_guids(&i.seed, &wide())),
        (Digits, _) if text => wide_bytes(&other_digits(&i.seed, &wide())),
        (Name, _) if text => given(&i.name),
        (Text(t), _) if text => given(&t.encode_utf16().collect::<Vec<u16>>()),
        (Part(k), _) if text => given(&i.part(k).encode_utf16().collect::<Vec<u16>>()),
        (Seconds, &[a, b, c, d]) => u32::from_le_bytes([a, b, c, d]).saturating_sub(earlier as u32).to_le_bytes().to_vec(),
        (Ticks, &[a, b, c, d, e, f, g, h]) => u64::from_le_bytes([a, b, c, d, e, f, g, h]).saturating_sub(earlier * 10_000_000).to_le_bytes().to_vec(),
        // Zero, and what isn't in the form Windows keeps it in: nothing is better than the real one
        _ => vec![0; data.len()],
    }
}

fn lower(t: &[u16]) -> String {
    String::from_utf16_lossy(&t.iter().map(|c| low(*c)).collect::<Vec<u16>>())
}

unsafe fn text_of(s: *const Str) -> &'static [u16] {
    // SAFETY: a UNICODE_STRING the program or Windows hands over; the text is used during the call only
    unsafe { if s.is_null() || (*s).buf.is_null() { &[] } else { std::slice::from_raw_parts((*s).buf, (*s).len as usize / 2) } }
}

/// The full name of an open key, lower case; empty when Windows doesn't say
unsafe fn key_name(k: HANDLE) -> String {
    let at = crate::find(c"ntdll.dll", c"NtQueryKey");
    if at.is_null() {
        return String::new();
    }
    let mut b = [0u32; 520];
    let mut n = 0u32;
    // SAFETY: KeyNameInformation: the name's length in bytes, then the name, into a buffer of the given size
    unsafe {
        let f: QueryKey = std::mem::transmute(at);
        if f(k, 3, b.as_mut_ptr().cast(), size_of_val(&b) as u32, &mut n) < 0 {
            return String::new();
        }
        lower(std::slice::from_raw_parts(b.as_ptr().add(1).cast::<u16>(), (b[0] as usize / 2).min(b.len() * 2 - 2)))
    }
}

/// What this value is answered with; only a value of a known name costs looking up its key's name
unsafe fn wanted(k: HANDLE, name: &[u16]) -> Option<How> {
    if name.len() < 4 || name.len() > 40 {
        return None;
    }
    let v = lower(name);
    if !VALUES.iter().any(|r| r.1 == v) {
        return None;
    }
    // SAFETY: the program's open key
    how(&unsafe { key_name(k) }, &v)
}

/// Where the data begins in an answer of this class, for a value whose name has this many bytes; None: no data in it
fn data_at(class: u32, name: usize) -> Option<usize> {
    match class {
        // KeyValueFullInformation, KeyValueFullInformationAlign64
        1 | 3 => Some((20 + name + 7) & !7),
        // KeyValuePartialInformation
        2 => Some(12),
        // KeyValuePartialInformationAlign64
        4 => Some(8),
        _ => None,
    }
}

unsafe extern "system" fn my_query(k: HANDLE, n: *mut Str, class: u32, d: *mut c_void, len: u32, used: *mut u32) -> i32 {
    // SAFETY: the original as it was asked for; an answer of our own is written within `len`
    unsafe {
        let orig: QueryValue = std::mem::transmute(QUERY.load(Ordering::Relaxed));
        let name = text_of(n);
        let (Some(at), Some(how)) = (data_at(class, name.len() * 2), wanted(k, name)) else { return orig(k, n, class, d, len, used) };
        // the real one first, into a buffer of our own
        let mut real = vec![0u64; 1024];
        let mut need = 0u32;
        let mut r = orig(k, n, 2, real.as_mut_ptr().cast(), 8192, &mut need);
        if r == OVERFLOW || r == TOO_SMALL {
            real = vec![0u64; need as usize / 8 + 1];
            r = orig(k, n, 2, real.as_mut_ptr().cast(), real.len() as u32 * 8, &mut need);
        }
        if r < 0 {
            return r;
        }
        let head = real.as_ptr().cast::<u32>();
        let (ty, size) = (*head.add(1), *head.add(2) as usize);
        let new = answer(ids(), how, ty, std::slice::from_raw_parts(head.add(3).cast::<u8>(), size));
        let total = at + new.len();
        if !used.is_null() {
            *used = total as u32;
        }
        let len = len as usize;
        if d.is_null() || len < if matches!(class, 1 | 3) { 20 } else { at } {
            return TOO_SMALL;
        }
        let out = d.cast::<u32>();
        match class {
            4 => {
                *out = ty;
                *out.add(1) = new.len() as u32;
            }
            2 => {
                *out = 0;
                *out.add(1) = ty;
                *out.add(2) = new.len() as u32;
            }
            _ => {
                *out = 0;
                *out.add(1) = ty;
                *out.add(2) = at as u32;
                *out.add(3) = new.len() as u32;
                *out.add(4) = name.len() as u32 * 2;
                let fits = (len - 20).min(name.len() * 2);
                std::ptr::copy_nonoverlapping(name.as_ptr().cast::<u8>(), out.add(5).cast::<u8>(), fits);
            }
        }
        if len < total {
            return OVERFLOW;
        }
        std::ptr::copy_nonoverlapping(new.as_ptr(), d.cast::<u8>().add(at), new.len());
        0
    }
}

unsafe extern "system" fn my_enum(k: HANDLE, index: u32, class: u32, d: *mut c_void, len: u32, used: *mut u32) -> i32 {
    // SAFETY: the original's own answer (KeyValueFullInformation) is changed in place, within the data it holds
    unsafe {
        if listed(&key_name(k)) {
            return NO_MORE_ENTRIES;
        }
        let orig: EnumValue = std::mem::transmute(ENUM.load(Ordering::Relaxed));
        let r = orig(k, index, class, d, len, used);
        if r < 0 || !matches!(class, 1 | 3) || d.is_null() || len < 20 {
            return r;
        }
        let h = d.cast::<u32>();
        let (ty, at, size, nlen) = (*h.add(1), *h.add(2) as usize, *h.add(3) as usize, *h.add(4) as usize);
        if 20 + nlen > len as usize || at + size > len as usize {
            return r;
        }
        let name = std::slice::from_raw_parts(h.add(5).cast::<u16>(), nlen / 2);
        if let Some(how) = wanted(k, name) {
            let data = std::slice::from_raw_parts_mut(d.cast::<u8>().add(at), size);
            let mut new = answer(ids(), how, ty, data);
            if new.len() > size {
                // no room for all of it: as much as there is, and the text still ends
                new.truncate(size);
                if matches!(ty, 1 | 2 | 7) && size >= 2 {
                    new[size - 2..].fill(0);
                }
            }
            data.fill(0);
            data[..new.len()].copy_from_slice(&new);
            *h.add(3) = new.len() as u32;
        }
        r
    }
}

/// Whether the key asked for is in one of the closed lists
unsafe fn refused(a: *const Attr) -> Option<i32> {
    // SAFETY: the attributes come from the program's call
    unsafe {
        if a.is_null() {
            return None;
        }
        let name = text_of((*a).name);
        if name.len() < 4 {
            return None;
        }
        let name = lower(name);
        let far = REMOTE.iter().any(|w| name.contains(w));
        if !far && !CLOSED.iter().any(|(w, _)| name.contains(w)) {
            return None;
        }
        let key = if (*a).root.is_null() { name } else { format!(r"{}\{name}", key_name((*a).root)) };
        if far && key.starts_with(r"\registry\machine\") && remote(&key, &ids().own) {
            return Some(NOT_THERE);
        }
        closed(&key).then_some(DENIED)
    }
}

/// The keys in a key, one by one
unsafe extern "system" fn my_subkey(k: HANDLE, index: u32, class: u32, d: *mut c_void, len: u32, used: *mut u32) -> i32 {
    // SAFETY: the original as it was asked for
    unsafe { if listed(&key_name(k)) { NO_MORE_ENTRIES } else { std::mem::transmute::<*mut c_void, EnumValue>(SUBKEY.load(Ordering::Relaxed))(k, index, class, d, len, used) } }
}

/// Whether an open folder is one whose list shows what is installed, and all of it is asked for: the status then. A file
/// asked for by its whole name is still found (Windows makes long names out of short ones that way).
unsafe fn no_list(h: HANDLE, name: *const Str) -> Option<i32> {
    // SAFETY: the program's open folder; FILE_NAME_INFORMATION: the name's length in bytes, then the name
    unsafe {
        let t = text_of(name);
        if !t.is_empty() && !t.iter().any(|c| [b'*', b'?', b'<', b'>', b'"'].contains(&(*c as u8)) && *c < 128) {
            return None;
        }
        let at = crate::find(c"ntdll.dll", c"NtQueryInformationFile");
        if at.is_null() {
            return None;
        }
        let (mut io, mut b) = ([0u64; 2], [0u32; 24]);
        // a longer name than fits isn't one of these
        if std::mem::transmute::<*mut c_void, FileInfo>(at)(h, io.as_mut_ptr().cast(), b.as_mut_ptr().cast(), size_of_val(&b) as u32, 9) < 0 {
            return None;
        }
        let n = lower(std::slice::from_raw_parts(b.as_ptr().add(1).cast::<u16>(), (b[0] as usize / 2).min(b.len() * 2 - 2)));
        FOLDERS.contains(&n.as_str()).then_some(if t.is_empty() { NO_MORE_FILES } else { NO_SUCH_FILE })
    }
}

#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn my_list_ex(h: HANDLE, e: HANDLE, apc: *mut c_void, ctx: *mut c_void, io: *mut c_void, o: *mut c_void, len: u32, class: i32, flags: u32, name: *const Str) -> i32 {
    // SAFETY: the original as it was asked for
    unsafe { no_list(h, name).unwrap_or_else(|| std::mem::transmute::<*mut c_void, ListEx>(LIST_EX.load(Ordering::Relaxed))(h, e, apc, ctx, io, o, len, class, flags, name)) }
}

#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn my_list(h: HANDLE, e: HANDLE, apc: *mut c_void, ctx: *mut c_void, io: *mut c_void, o: *mut c_void, len: u32, class: i32, one: u8, name: *const Str, again: u8) -> i32 {
    // SAFETY: the original as it was asked for
    unsafe { no_list(h, name).unwrap_or_else(|| std::mem::transmute::<*mut c_void, List>(LIST.load(Ordering::Relaxed))(h, e, apc, ctx, io, o, len, class, one, name, again)) }
}

/// A file or folder of a program that shows this computer from afar
unsafe fn far_file(a: *const Attr) -> bool {
    // SAFETY: the attributes come from the program's call
    unsafe {
        let n = if a.is_null() { &[] } else { text_of((*a).name) };
        (12..600).contains(&n.len()) && { let n = lower(n); n.contains(r":\program") && remote(&n, &ids().own) }
    }
}

/// What a refusal of a file in AppData is told as: "not there". Databases (SQLite, inside many programs) take "access
/// denied" for something that passes and try again and again: DingTalk's usage statistics, whose folder a container
/// keeps closed, held up its start for 12 seconds. And whether a file is refused or isn't there tells which software
/// you have. Folders are still refused as they are: a program that makes a path level by level would go on forever.
pub fn told(status: i32, path: &str, options: u32) -> i32 {
    const NOT_A_FOLDER: u32 = 0x40;
    const NO_SUCH_PATH: i32 = 0xC000_003Au32 as i32;
    let appdata = || path.find(r"\appdata\").is_some_and(|at| path[..at].contains(r":\users\"));
    if status == DENIED && options & NOT_A_FOLDER != 0 && appdata() { NO_SUCH_PATH } else { status }
}

unsafe fn told_of(status: i32, a: *const Attr, options: u32) -> i32 {
    // SAFETY: the attributes come from the program's call
    unsafe { if status == DENIED && !a.is_null() && (*a).root.is_null() { told(status, &lower(text_of((*a).name)), options) } else { status } }
}

/// The same when only asked about: there Windows doesn't say whether a file is meant; what has an ending is one
unsafe fn asked_of(status: i32, a: *const Attr) -> i32 {
    // SAFETY: the attributes come from the program's call
    unsafe {
        let ending = || text_of((*a).name).rsplit(|c| *c == b'\\' as u16).next().is_some_and(|n| n.iter().skip(1).any(|c| *c == b'.' as u16));
        if status == DENIED && !a.is_null() && ending() { told_of(status, a, 0x40) } else { status }
    }
}

/// A folder of FOLDERS opened to list it (as Node.js does, which then asks ntdll.dll itself); Windows' own search for
/// files opens it another way (no_list)
unsafe fn whole_folder(a: *const Attr, access: u32) -> bool {
    // SAFETY: the attributes come from the program's call
    unsafe {
        let n = if a.is_null() || access & (1 | GENERIC_READ | GENERIC_ALL) == 0 { &[] } else { text_of((*a).name) };
        (10..=32).contains(&n.len()) && FOLDERS.contains(&lower(&n[6..]).trim_end_matches('\\'))
    }
}

unsafe extern "system" fn my_exists(a: *mut Attr, info: *mut c_void) -> i32 {
    // SAFETY: the original as it was asked for
    unsafe { if far_file(a) { NOT_THERE } else { asked_of(std::mem::transmute::<*mut c_void, Exists>(EXISTS.load(Ordering::Relaxed))(a, info), a) } }
}

/// What the message being worked on came from: which device stays; whether a program put it in (as one that controls
/// this computer from afar does) isn't told: "unavailable"
unsafe extern "system" fn my_source(s: *mut [u32; 2]) -> i32 {
    // SAFETY: the original, then its INPUT_MESSAGE_SOURCE: the device, and where it came from
    unsafe {
        let r = std::mem::transmute::<*mut c_void, Source>(SOURCE.load(Ordering::SeqCst))(s);
        if r != 0 && !s.is_null() {
            (*s)[1] = 0;
        }
        r
    }
}

unsafe extern "system" fn my_open(h: *mut HANDLE, x: u32, a: *mut Attr) -> i32 {
    // SAFETY: the original as it was asked for
    unsafe { refused(a).unwrap_or_else(|| std::mem::transmute::<*mut c_void, OpenKey>(OPEN.load(Ordering::Relaxed))(h, x, a)) }
}
unsafe extern "system" fn my_open_ex(h: *mut HANDLE, x: u32, a: *mut Attr, o: u32) -> i32 {
    // SAFETY: the original as it was asked for
    unsafe { refused(a).unwrap_or_else(|| std::mem::transmute::<*mut c_void, OpenKeyEx>(OPEN_EX.load(Ordering::Relaxed))(h, x, a, o)) }
}
unsafe extern "system" fn my_create(h: *mut HANDLE, x: u32, a: *mut Attr, t: u32, c: *mut Str, o: u32, d: *mut u32) -> i32 {
    // SAFETY: the original as it was asked for
    unsafe { refused(a).unwrap_or_else(|| std::mem::transmute::<*mut c_void, CreateKey>(CREATE.load(Ordering::Relaxed))(h, x, a, t, c, o, d)) }
}

/// Numbers in a buffer Windows filled
unsafe fn at<T: Copy>(p: *mut c_void, offset: usize) -> *mut T {
    // SAFETY: callers stay within the buffer
    unsafe { p.cast::<u8>().add(offset).cast::<T>() }
}

unsafe extern "system" fn my_volume(h: HANDLE, io: *mut c_void, info: *mut c_void, len: u32, class: u32) -> i32 {
    // SAFETY: each structure as Windows documents it, within the length asked for
    unsafe {
        let r = std::mem::transmute::<*mut c_void, FileInfo>(VOLUME.load(Ordering::Relaxed))(h, io, info, len, class);
        if r < 0 && r != OVERFLOW || info.is_null() {
            return r;
        }
        let i = ids();
        // how many clusters a disk of the made-up size has, and no more of them free than would look right on it
        let total = |unit: u64| (i.number("diskgb") * 998_000_000).checked_div(unit).unwrap_or(0) as i64;
        let cap = |p: *mut i64, total: i64| p.write_unaligned(p.read_unaligned().min(total / 10 * 7));
        match (class, len) {
            // FileFsVolumeInformation: when it was made, its serial number, the length of its label, the label
            (1, 18..) => {
                let made = at::<i64>(info, 0);
                made.write_unaligned(made.read_unaligned().saturating_sub(i.number("earlier") as i64 * 10_000_000));
                let p = at::<u32>(info, 8);
                if !i.masked {
                    p.write_unaligned(crate::fake_serial(p.read_unaligned(), i.serial));
                }
                let label = at::<u32>(info, 12);
                let n = (label.read_unaligned() as usize).min(len as usize - 18);
                std::ptr::write_bytes(at::<u8>(info, 18), 0, n);
                label.write_unaligned(0);
            }
            // FileFsSizeInformation: all clusters, free ones, sectors in one, bytes in a sector
            (3, 24..) => {
                let t = total(at::<u32>(info, 16).read_unaligned() as u64 * at::<u32>(info, 20).read_unaligned() as u64);
                if t > 0 {
                    at::<i64>(info, 0).write_unaligned(t);
                    cap(at(info, 8), t);
                }
            }
            // FileFsFullSizeInformation: all, free for this user, free
            (7, 32..) => {
                let t = total(at::<u32>(info, 24).read_unaligned() as u64 * at::<u32>(info, 28).read_unaligned() as u64);
                if t > 0 {
                    at::<i64>(info, 0).write_unaligned(t);
                    cap(at(info, 8), t);
                    cap(at(info, 16), t);
                }
            }
            // FileFsFullSizeInformationEx: all, free, …, all and free for this user, …, used
            (32, 96..) => {
                let t = total(at::<u32>(info, 88).read_unaligned() as u64 * at::<u32>(info, 92).read_unaligned() as u64);
                if t > 0 {
                    for o in [0, 24] {
                        at::<i64>(info, o).write_unaligned(t);
                        cap(at(info, o + 8), t);
                    }
                    at::<i64>(info, 48).write_unaligned(t - at::<i64>(info, 8).read_unaligned());
                }
            }
            _ => {}
        }
        r
    }
}

/// Drives' ids (the GUID in \\?\Volume{…}) this program was given, lower case: the real one and the made-up one
static VOLUMES: Mutex<Vec<(Vec<u16>, Vec<u16>)>> = Mutex::new(vec![]);

/// Where a GUID begins in text such as "…Volume{GUID}…"
fn volume_ids(t: &[u16]) -> Vec<usize> {
    const WORD: &[u8] = b"volume{";
    (0..t.len().saturating_sub(WORD.len() + 36)).filter(|&i| WORD.iter().zip(&t[i..]).all(|(a, b)| low(*b) == *a as u16)).map(|i| i + WORD.len()).collect()
}

/// Exchanges drives' ids in what Windows handed over, and remembers which stands for which
pub fn swap_volumes(i: &Ids, t: &mut [u16]) {
    for at in volume_ids(t) {
        let real: Vec<u16> = t[at..at + 36].iter().map(|c| low(*c)).collect();
        let fake = other_guids(&i.seed, &real);
        if fake != real {
            t[at..at + 36].copy_from_slice(&fake);
            let mut v = VOLUMES.lock().unwrap_or_else(|p| p.into_inner());
            if !v.iter().any(|(r, _)| *r == real) {
                v.push((real, fake));
            }
        }
    }
}

/// A name with the real drive's id in place of the made-up one the program was given; None: there is none in it
pub fn real_volume(t: &[u16]) -> Option<Vec<u16>> {
    let v = VOLUMES.lock().unwrap_or_else(|p| p.into_inner());
    let mut out: Option<Vec<u16>> = None;
    for at in volume_ids(t) {
        let given: Vec<u16> = t[at..at + 36].iter().map(|c| low(*c)).collect();
        if let Some((real, _)) = v.iter().find(|(_, f)| *f == given) {
            out.get_or_insert_with(|| t.to_vec())[at..at + 36].copy_from_slice(real);
        }
    }
    out
}

/// Calls f with a made-up drive's id in the name exchanged for the real one
unsafe fn on_real(a: *mut Attr, f: impl FnOnce(*mut Attr) -> i32) -> i32 {
    // SAFETY: the attributes come from the program's call; a copy with another name is passed on
    unsafe {
        let name = if a.is_null() { &[] } else { text_of((*a).name) };
        // \??\Volume{…}: only such a name is looked at
        let Some(mut new) = (name.len() > 46 && low(name[4]) == b'v' as u16).then(|| real_volume(name)).flatten() else { return f(a) };
        let mut s = Str { len: new.len() as u16 * 2, max: new.len() as u16 * 2, buf: new.as_mut_ptr() };
        let mut b = Attr { len: (*a).len, root: (*a).root, name: &mut s, flags: (*a).flags, sd: (*a).sd, sqos: (*a).sqos };
        f(&mut b)
    }
}

/// Whether a file name is the list of all open pipes, which names the programs that made them
unsafe fn all_pipes(a: *const Attr) -> bool {
    // SAFETY: the attributes come from the program's call
    let n = unsafe { if a.is_null() { &[] } else { text_of((*a).name) } };
    (8..=19).contains(&n.len()) && matches!(lower(n).trim_end_matches('\\'), r"\??\pipe" | r"\device\namedpipe")
}

unsafe extern "system" fn my_open_file(h: *mut HANDLE, x: u32, a: *mut Attr, io: *mut c_void, sh: u32, o: u32) -> i32 {
    // SAFETY: the original as it was asked for
    unsafe { if all_pipes(a) { DENIED } else if far_file(a) { NOT_THERE } else { told_of(on_real(a, |a| std::mem::transmute::<*mut c_void, OpenFile>(OPEN_FILE.load(Ordering::Relaxed))(h, x, a, io, sh, o)), a, o) } }
}
unsafe extern "system" fn my_create_file(h: *mut HANDLE, x: u32, a: *mut Attr, io: *mut c_void, z: *mut i64, at: u32, sh: u32, d: u32, o: u32, e: *mut c_void, l: u32) -> i32 {
    // SAFETY: the original as it was asked for
    unsafe { if all_pipes(a) || whole_folder(a, x) { DENIED } else if far_file(a) { NOT_THERE } else { told_of(on_real(a, |a| std::mem::transmute::<*mut c_void, CreateFile>(CREATE_FILE.load(Ordering::Relaxed))(h, x, a, io, z, at, sh, d, o, e, l)), a, o) } }
}

/// Whether a folder was made when Windows (or the program) was installed, and so tells when that was
pub fn made_with_windows(name: &str, own: &str) -> bool {
    let n = name.trim_end_matches('\\');
    if !own.is_empty() && n == own {
        return true;
    }
    let b = n.as_bytes();
    b.len() >= 6 && n.starts_with(r"\??\") && b[5] == b':' && {
        let p = &n[6..];
        matches!(p, "" | r"\windows" | r"\windows\system32" | r"\users" | r"\users\public" | r"\program files" | r"\program files (x86)" | r"\programdata" | r"\pagefile.sys") || p.strip_prefix(r"\users\").is_some_and(|u| !u.contains('\\'))
    }
}

unsafe extern "system" fn my_attributes(a: *mut Attr, info: *mut i64) -> i32 {
    // SAFETY: the original as it was asked for; FILE_NETWORK_OPEN_INFORMATION begins with when the file was made
    unsafe {
        if far_file(a) {
            return NOT_THERE;
        }
        let r = asked_of(on_real(a, |a| std::mem::transmute::<*mut c_void, Attributes>(ATTRIBUTES.load(Ordering::Relaxed))(a, info)), a);
        if r >= 0 && !info.is_null() && !a.is_null() && (*a).root.is_null() {
            let n = text_of((*a).name);
            if n.len() < 300 && made_with_windows(&lower(n), &ids().own) {
                info.write_unaligned(info.read_unaligned().saturating_sub(ids().number("earlier") as i64 * 10_000_000));
            }
        }
        r
    }
}

/// Letters and digits exchanged for others, the rest (and the length) as it is
fn other_letters(seed: &[u8], t: &mut [u8]) {
    let of = t.to_vec();
    for (c, n) in t.iter_mut().zip(noise(seed, &of)) {
        *c = match *c {
            b'0'..=b'9' => b'0' + n % 10,
            b'A'..=b'Z' => b'A' + n % 26,
            b'a'..=b'z' => b'a' + n % 26,
            c => c,
        };
    }
}

/// A disk's description (STORAGE_DEVICE_DESCRIPTOR) with another model and serial number
pub fn swap_disk(i: &Ids, b: &mut [u8]) {
    let at = |b: &[u8], o: usize| b.get(o..o + 4).map(|v| u32::from_le_bytes(v.try_into().unwrap()) as usize).filter(|v| *v >= 36 && *v < b.len());
    let text = |b: &[u8], from: usize| from..from + b[from..].iter().position(|c| *c == 0).unwrap_or(b.len() - from);
    if let Some(p) = at(b, 16) {
        let r = text(b, p);
        let new = i.part("disk").bytes().filter(|c| c.is_ascii_graphic() || *c == b' ').chain(std::iter::repeat(b' '));
        b[r].iter_mut().zip(new).for_each(|(o, n)| *o = n);
    }
    for o in [20, 24] {
        if let Some(p) = at(b, o) {
            let r = text(b, p);
            other_letters(&i.seed, &mut b[r]);
        }
    }
}

/// Devices whose ids name them one by one: disks, USB sticks and phones, monitors, Bluetooth devices
const DEVICES: [&str; 10] = [r"scsi\", r"usbstor\", r"display\", r"storage\", r"swd\wpdbusenum\", r"bth", r"nvme\", r"root\hidclass\", r"root\display\", r"root\system\"];
/// The same as Windows sorts them (device setup classes): disks, monitors, network cards, volumes, phones, Bluetooth
const CLASSES: [&str; 6] = ["{4d36e967-", "{4d36e96e-", "{4d36e972-", "{71a27cdd-", "{eec5ad98-", "{e0cbf06c-"];
const CAMERA_CLASSES: [&str; 2] = ["{ca3e7ab9-", "{6bdd1fc6-"];
/// And by what they can do (the first part of the interface's GUID): disk, volume, monitor, network card
const INTERFACES: [u32; 4] = [0x53f5_6307, 0x53f5_630d, 0xe6f0_7b5f, 0xcac8_8484];
const CAMERA_INTERFACES: [u32; 4] = [0xe532_3777, 0x65e8_773d, 0x6994_ad05, 0x24e5_52d7];

/// Whether a list of devices asked for by class or by bus is refused
pub fn no_devices(filter: &str, cameras: bool) -> bool {
    CLASSES.iter().any(|c| filter.starts_with(c)) || !cameras && CAMERA_CLASSES.iter().any(|c| filter.starts_with(c)) || DEVICES.iter().any(|d| filter.starts_with(d.trim_end_matches('\\')))
}

/// Takes devices out of a list of ids (texts one after the other, each ended, the list ended once more); how long the
/// list is now. `all`: the list of every device, not of a class the program may see
pub fn fewer_devices(list: &mut [u16], all: bool) -> usize {
    let mut kept: Vec<u16> = vec![];
    for id in list.split(|c| *c == 0).take_while(|i| !i.is_empty()) {
        let l = lower(id);
        // an id of a USB device can hold its serial number
        if !DEVICES.iter().any(|d| l.starts_with(d)) && !(all && l.starts_with(r"usb\")) {
            kept.extend_from_slice(id);
            kept.push(0);
        }
    }
    kept.push(0);
    let n = kept.len().min(list.len());
    list[..n].copy_from_slice(&kept[..n]);
    list[n..].fill(0);
    n
}

unsafe fn wide_at(p: *const u16) -> String {
    // SAFETY: a NUL-terminated text the program handed over
    unsafe {
        if p.is_null() {
            return String::new();
        }
        let n = (0..400).take_while(|&i| *p.add(i) != 0).count();
        lower(std::slice::from_raw_parts(p, n))
    }
}

/// DeviceIoControl: everything Windows' libraries and a program ask a device comes through here. Requests that name
/// this computer's disks, devices or drives are answered or refused; all others pass.
unsafe extern "system" fn my_device(h: HANDLE, e: HANDLE, apc: *mut c_void, ctx: *mut c_void, io: *mut c_void, code: u32, i: *mut c_void, il: u32, o: *mut c_void, ol: u32) -> i32 {
    // SAFETY: the original as it was asked for; the buffers are the program's, with the sizes it gave
    unsafe {
        let orig: Ioctl = std::mem::transmute(DEVICE.load(Ordering::Relaxed));
        let done = |r: i32| (r >= 0 && r != 0x103 || r == OVERFLOW) && !o.is_null();
        let input = |least: u32| !i.is_null() && il >= least;
        match code {
            // the serial number, and ways to talk to a disk past Windows (SCSI, ATA, SMART, NVMe)
            0x2D_0C10 | 0x07_4080 | 0x07_C084 | 0x07_C088 | 0x04_D004 | 0x04_D014 | 0x04_D02C | 0x04_D030 | 0x2D_D3C0 => NOT_SUPPORTED,
            // IOCTL_STORAGE_QUERY_PROPERTY: the description; other properties that name the disk; the rest
            0x2D_1400 if input(4) => match *i.cast::<u32>() {
                0 => {
                    let r = orig(h, e, apc, ctx, io, code, i, il, o, ol);
                    if done(r) && ol >= 36 {
                        swap_disk(ids(), std::slice::from_raw_parts_mut(o.cast::<u8>(), ol as usize));
                    }
                    r
                }
                2 | 3 | 10 | 49 | 50 | 53 | 54 | 57 | 58 | 61 | 62 | 65 => NOT_SUPPORTED,
                _ => orig(h, e, apc, ctx, io, code, i, il, o, ol),
            },
            // the device list (cfgmgr32.dll): all, or those of a class or a bus
            0x47_0803 if input(24) => {
                let filter = wide_at(*i.cast::<*const u16>().add(1));
                if no_devices(&filter, ids().cameras) {
                    return DENIED;
                }
                let r = orig(h, e, apc, ctx, io, code, i, il, o, ol);
                if done(r) && ol > 24 {
                    // the list's length, in bytes, then the list
                    let n = at::<u32>(o, 8);
                    let have = (*n as usize).min(ol as usize - 16) / 2;
                    *n = fewer_devices(std::slice::from_raw_parts_mut(at::<u16>(o, 16), have), filter.is_empty()) as u32 * 2;
                }
                r
            }
            // devices that can do one thing
            0x47_0807 if input(24) => {
                let g = at::<u32>(i, 8).read_unaligned();
                if INTERFACES.contains(&g) || !ids().cameras && CAMERA_INTERFACES.contains(&g) { DENIED } else { orig(h, e, apc, ctx, io, code, i, il, o, ol) }
            }
            // something about one device, named by its id
            0x47_081B if input(24) => {
                let id = wide_at(*i.cast::<*const u16>().add(2));
                if DEVICES.iter().any(|d| id.starts_with(d)) { DENIED } else { orig(h, e, apc, ctx, io, code, i, il, o, ol) }
            }
            // the mount manager: drives' ids and letters
            0x6D_0008 | 0x6D_0030 | 0x6D_0034 => {
                let real = (input(80) && i as usize & 1 == 0).then(|| real_volume(std::slice::from_raw_parts(i.cast::<u16>(), il as usize / 2))).flatten();
                let from = real.as_ref().map_or(i, |v| v.as_ptr() as *mut c_void);
                let r = orig(h, e, apc, ctx, io, code, from, il, o, ol);
                if done(r) && o as usize & 1 == 0 {
                    swap_volumes(ids(), std::slice::from_raw_parts_mut(o.cast::<u16>(), ol as usize / 2));
                }
                r
            }
            _ => orig(h, e, apc, ctx, io, code, i, il, o, ol),
        }
    }
}

/// Writes a text into a field of a fixed number of characters
unsafe fn field(p: *mut u16, chars: usize, t: &str) {
    // SAFETY: callers give a field of that size
    unsafe {
        let b = std::slice::from_raw_parts_mut(p, chars);
        b.fill(0);
        b[..chars - 1].iter_mut().zip(t.encode_utf16()).for_each(|(o, c)| *o = c);
    }
}

/// EnumDisplayDevices: the graphics card and the monitors by their names
unsafe extern "system" fn my_display(of: *const Str, n: u32, out: *mut u8, flags: u32) -> i32 {
    // SAFETY: the original as it was asked for; DISPLAY_DEVICEW: size, name (32 characters), description (128), state,
    // id (128), registry key (128)
    unsafe {
        let r = std::mem::transmute::<*mut c_void, Display>(DISPLAY.load(Ordering::SeqCst))(of, n, out, flags);
        let p = out.cast::<c_void>();
        if out.is_null() || *at::<u32>(p, 0) < 840 || *at::<u16>(p, 4) == 0 {
            return r;
        }
        if text_of(of).is_empty() {
            field(at(p, 68), 128, ids().part("gpu"));
            field(at(p, 328), 128, ids().part("gpuid"));
            let key = std::slice::from_raw_parts_mut(at::<u16>(p, 584), 128);
            let new = other_guids(&ids().seed, key);
            key.copy_from_slice(&new);
        } else {
            field(at(p, 68), 128, "Generic PnP Monitor");
            field(at(p, 328), 128, &if flags & 1 != 0 { format!(r"\\?\DISPLAY#Default_Monitor#1&8713bca&0&UID{n}#{{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}}") } else { format!(r"MONITOR\Default_Monitor\{{4d36e96e-e325-11ce-bfc1-08002be10318}}\{n:04}") });
            field(at(p, 584), 128, &format!(r"\Registry\Machine\System\CurrentControlSet\Control\Class\{{4d36e96e-e325-11ce-bfc1-08002be10318}}\{n:04}"));
        }
        r
    }
}

unsafe extern "system" fn my_file(h: HANDLE, io: *mut c_void, info: *mut c_void, len: u32, class: u32) -> i32 {
    // SAFETY: FileIdInformation: the drive's serial number (8 bytes, the lower half is the one above), then the file's id
    unsafe {
        let r = std::mem::transmute::<*mut c_void, FileInfo>(FILE.load(Ordering::Relaxed))(h, io, info, len, class);
        if r >= 0 && class == 59 && len >= 8 && !info.is_null() && !ids().masked {
            let p = info.cast::<u32>();
            p.write_unaligned(crate::fake_serial(p.read_unaligned(), ids().serial));
            let q = p.add(1);
            q.write_unaligned(crate::fake_serial(q.read_unaligned(), !ids().serial));
        }
        r
    }
}

/// Exchanges the network cards' addresses in what Windows handed over, wherever they are: the numbers (GUIDs) Windows
/// gives its filters on a card can end in the card's own address, too
pub fn swap_macs(i: &Ids, b: &mut [u8]) {
    let mut at = 0;
    while at + 6 <= b.len() {
        match i.macs.iter().find(|(m, _)| b[at] == m[0] && b[at..at + 6] == m[..]) {
            Some((_, new)) => {
                b[at..at + 6].copy_from_slice(new);
                at += 6;
            }
            None => at += 1,
        }
    }
}

/// The kind of network card in its LUID: 6 a wired one, 71 Wi-Fi, 53 a virtual one, 131 a tunnel
fn kind_of(luid: u64) -> u64 {
    luid >> 48
}

/// Whether a row's key (it holds the LUID of the card it is about) is of a card that isn't shown
pub fn not_shown(i: &Ids, key: &[u8]) -> bool {
    let Some(hide) = &i.hide else { return false };
    key.chunks_exact(8).map(|c| u64::from_le_bytes(c.try_into().unwrap())).any(|l| hide.contains(&l) || matches!(kind_of(l), 53 | 131) && l & 0xff_ffff == 0)
}

/// Takes rows out of a table that Windows handed over in up to four parts (address, size of a row); how many are left
unsafe fn fewer_rows(i: &Ids, parts: &[(*mut u8, usize)], count: usize) -> usize {
    let (key, size) = parts[0];
    if key.is_null() || size < 8 || i.hide.is_none() {
        return count;
    }
    let mut left = 0;
    for k in 0..count {
        // SAFETY: each part has `count` rows of its size
        unsafe {
            if not_shown(i, std::slice::from_raw_parts(key.add(k * size), size)) {
                continue;
            }
            for (p, s) in parts.iter().filter(|(p, _)| !p.is_null()) {
                std::ptr::copy(p.add(k * s), p.add(left * s), *s);
            }
        }
        left += 1;
    }
    left
}

/// A network card's name in its row (the length in bytes, then up to 256 characters)
unsafe fn name_card(i: &Ids, luid: u64, row: *mut u8) {
    let t = match kind_of(luid) {
        6 => i.part("nic"),
        71 => i.part("wifi"),
        _ => return,
    };
    // SAFETY: the row is at least 568 bytes, the name begins at the fourth
    unsafe {
        field(row.add(6).cast(), 257, t);
        row.add(4).cast::<u16>().write_unaligned(t.encode_utf16().count() as u16 * 2);
    }
}

/// NSI.dll asks the network store for its tables: every way to a network card's address (GetAdaptersInfo,
/// GetAdaptersAddresses, GetIfTable, GetIfTable2…) comes through here. The request names up to four buffers, each as
/// an address and the size of one entry (looked at on Windows 11 build 26300): the key, what can be set, what changes,
/// what stays; the last one of a network card's row (tables 0 and 1 of the NDIS module) begins with its number and name.
unsafe extern "system" fn my_ioctl(h: HANDLE, e: HANDLE, apc: *mut c_void, ctx: *mut c_void, io: *mut c_void, code: u32, i: *mut c_void, il: u32, o: *mut c_void, ol: u32) -> i32 {
    // SAFETY: the original as it was asked for; the buffers are the ones Windows has just filled, with their sizes
    unsafe {
        let r = std::mem::transmute::<*mut c_void, Ioctl>(IOCTL.load(Ordering::Relaxed))(h, e, apc, ctx, io, code, i, il, o, ol);
        if (r >= 0 || r == OVERFLOW) && !i.is_null() {
            let q = i.cast::<u64>();
            let words = il as usize / 8;
            let (from, pairs, mut count) = match code {
                // all entries of a table; one entry; one thing of an entry
                0x12001B if words >= 14 => (5, 4, *q.add(13) as u32 as usize),
                0x12000F if words >= 13 => (5, 4, 1),
                0x120007 if words >= 10 => (8, 1, 1),
                _ => return r,
            };
            let mut parts = [(std::ptr::null_mut::<u8>(), 0usize); 4];
            for (p, part) in parts.iter_mut().enumerate().take(pairs) {
                *part = (*q.add(from + p * 2) as *mut u8, *q.add(from + p * 2 + 1) as u32 as usize);
            }
            if count > 0x1_0000 || parts.iter().any(|p| p.1 > 0x1_0000) {
                return r;
            }
            if code == 0x12001B {
                let left = fewer_rows(ids(), &parts, count);
                if left != count {
                    *q.add(13).cast::<u32>() = left as u32;
                    count = left;
                }
            }
            // {eb004a11-9b1a-11d4-9123-0050047759bc}: the network cards themselves
            let module = *q.add(2) as *const u8;
            if code != 0x120007 && !module.is_null() && std::slice::from_raw_parts(module.add(8), 4) == [0x11, 0x4a, 0x00, 0xeb] && *q.add(3) <= 1 && !parts[0].0.is_null() && parts[0].1 == 8 && !parts[3].0.is_null() && parts[3].1 >= 568 {
                for k in 0..count {
                    name_card(ids(), parts[0].0.add(k * 8).cast::<u64>().read_unaligned(), parts[3].0.add(k * parts[3].1));
                }
            }
            for (at, size) in parts.iter().filter(|(p, s)| !p.is_null() && *s >= 6) {
                swap_macs(ids(), std::slice::from_raw_parts_mut(*at, size * count));
            }
        }
        r
    }
}

fn same_name(a: &[u16], b: &[u16]) -> bool {
    !a.is_empty() && lower(a) == lower(b)
}

/// What Windows tells about a session, without who is connected to it from where (classes 6 and 29: all zero, as at
/// the computer itself), and with the made-up name wherever a field holds the real one
pub fn session(real: &[u16], name: &[u16], class: u32, b: &mut [u8]) {
    if matches!(class, 6 | 29) {
        b.fill(0);
        return;
    }
    let at = |b: &[u8], k: usize| b.get(k * 2..k * 2 + 2).map_or(0, |c| u16::from_le_bytes([c[0], c[1]]));
    let put = |b: &mut [u8], k: usize, t: &[u16], old: usize| {
        for i in 0..t.len().max(old) {
            b[(k + i) * 2..(k + i) * 2 + 2].copy_from_slice(&t.get(i).copied().unwrap_or(0).to_le_bytes());
        }
    };
    let console: Vec<u16> = "Console".encode_utf16().collect();
    let mut k = 0;
    while k < b.len() / 2 {
        let word: Vec<u16> = (k..b.len() / 2).map(|i| at(b, i)).take_while(|c| *c != 0).take(64).collect();
        let new = if same_name(&word, real) { name } else if lower(&word).starts_with("rdp-") { &console[..] } else { &[][..] };
        // the longer one only where the field goes on empty
        if !new.is_empty() && (k + new.len()) * 2 < b.len() && (k + word.len()..=k + new.len()).all(|i| at(b, i) == 0) {
            put(b, k, new, word.len());
        }
        k += word.len().max(1);
    }
}

/// wtsapi32.dll asks winsta.dll, which it loads on first use: so does this
unsafe extern "system" fn my_station(server: HANDLE, id: u32, class: u32, out: *mut u8, size: u32, got: *mut u32) -> u8 {
    use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExA};
    // SAFETY: Windows' own library and its function; then the buffer it has filled, with its size
    unsafe {
        let mut at = STATION.load(Ordering::SeqCst);
        if at.is_null() {
            LoadLibraryExA(c"winsta.dll".as_ptr().cast(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            at = crate::find(c"winsta.dll", c"WinStationQueryInformationW");
            if at.is_null() {
                SetLastError(ERROR_ACCESS_DENIED);
                return 0;
            }
            STATION.store(at, Ordering::SeqCst);
        }
        let r = std::mem::transmute::<*mut c_void, Station>(at)(server, id, class, out, size, got);
        if r != 0 && !out.is_null() {
            let n = if got.is_null() { size } else { (*got).min(size) };
            session(REAL.get().map_or(&[], |r| r), &ids().name, class, std::slice::from_raw_parts_mut(out, n as usize));
        }
        r
    }
}

/// An account's name comes with the computer's when it is an account of this computer
#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn my_account(system: *const u16, sid: *mut c_void, who: *mut u16, who_n: *mut u32, domain: *mut u16, domain_n: *mut u32, kind: *mut i32) -> i32 {
    // SAFETY: the original as it was asked for; the caller's buffers with their sizes in characters
    unsafe {
        let room = if domain_n.is_null() { 0 } else { *domain_n };
        let r = std::mem::transmute::<*mut c_void, Account>(ACCOUNT.load(Ordering::SeqCst))(system, sid, who, who_n, domain, domain_n, kind);
        let (name, need) = (&ids().name, ids().name.len() as u32 + 1);
        if domain_n.is_null() {
            return r;
        }
        if r == 0 {
            // asked how long they are: the made-up one may be the longer one
            if GetLastError() == ERROR_INSUFFICIENT_BUFFER {
                *domain_n = (*domain_n).max(need);
            }
        } else if !domain.is_null() && same_name(std::slice::from_raw_parts(domain, *domain_n as usize), REAL.get().map_or(&[], |r| r)) {
            *domain_n = if room < need { need } else { need - 1 };
            if room < need {
                SetLastError(ERROR_INSUFFICIENT_BUFFER);
                return 0;
            }
            std::ptr::copy_nonoverlapping(name.as_ptr(), domain, name.len());
            *domain.add(name.len()) = 0;
        }
        r
    }
}

/// The same for programs that ask in the old 8-bit letters; a made-up name is plain letters and digits
#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn my_account_a(system: *const u8, sid: *mut c_void, who: *mut u8, who_n: *mut u32, domain: *mut u8, domain_n: *mut u32, kind: *mut i32) -> i32 {
    // SAFETY: as my_account, the sizes in bytes
    unsafe {
        let room = if domain_n.is_null() { 0 } else { *domain_n };
        let r = std::mem::transmute::<*mut c_void, AccountA>(ACCOUNT_A.load(Ordering::SeqCst))(system, sid, who, who_n, domain, domain_n, kind);
        let name: Vec<u8> = ids().name.iter().map(|c| *c as u8).collect();
        let need = name.len() as u32 + 1;
        if domain_n.is_null() {
            return r;
        }
        if r == 0 {
            if GetLastError() == ERROR_INSUFFICIENT_BUFFER {
                *domain_n = (*domain_n).max(need);
            }
        } else if !domain.is_null() {
            let mut wide = [0u16; 64];
            let n = MultiByteToWideChar(CP_ACP, 0, domain, *domain_n as i32, wide.as_mut_ptr(), wide.len() as i32).max(0) as usize;
            if same_name(&wide[..n], REAL.get().map_or(&[], |r| r)) {
                *domain_n = if room < need { need } else { need - 1 };
                if room < need {
                    SetLastError(ERROR_INSUFFICIENT_BUFFER);
                    return 0;
                }
                std::ptr::copy_nonoverlapping(name.as_ptr(), domain, name.len());
                *domain.add(name.len()) = 0;
            }
        }
        r
    }
}

/// COMPUTER\user with the made-up name; None when it isn't the real one's
pub fn renamed(real: &[u16], name: &[u16], t: &[u16]) -> Option<Vec<u16>> {
    let cut = t.iter().position(|c| *c == b'\\' as u16)?;
    same_name(&t[..cut], real).then(|| [name, &t[cut..]].concat())
}

unsafe extern "system" fn my_user(format: i32, out: *mut u16, n: *mut u32) -> u8 {
    // SAFETY: the original as it was asked for; the caller's buffer with its size in characters
    unsafe {
        let room = if n.is_null() { 0 } else { *n };
        let r = std::mem::transmute::<*mut c_void, User>(USER.load(Ordering::SeqCst))(format, out, n);
        if n.is_null() || out.is_null() && r != 0 {
            return r;
        }
        if r == 0 {
            if GetLastError() == ERROR_MORE_DATA {
                *n += ids().name.len() as u32;
            }
        } else if let Some(t) = renamed(REAL.get().map_or(&[], |r| r), &ids().name, std::slice::from_raw_parts(out, *n as usize)) {
            let need = t.len() as u32 + 1;
            *n = if room < need { need } else { need - 1 };
            if room < need {
                SetLastError(ERROR_MORE_DATA);
                return 0;
            }
            std::ptr::copy_nonoverlapping(t.as_ptr(), out, t.len());
            *out.add(t.len()) = 0;
        }
        r
    }
}

unsafe extern "system" fn my_idle(info: *mut [u32; 2]) -> i32 {
    // SAFETY: the original, then its LASTINPUTINFO: its size and the time of the last key or mouse movement
    unsafe {
        let r = std::mem::transmute::<*mut c_void, LastInput>(IDLE.load(Ordering::SeqCst))(info);
        if r != 0 && !info.is_null() {
            use windows_sys::Win32::System::Threading::GetCurrentProcessId;
            let (front, owner) = (crate::find(c"user32.dll", c"GetForegroundWindow"), crate::find(c"user32.dll", c"GetWindowThreadProcessId"));
            let mut pid = 0u32;
            if !front.is_null() && !owner.is_null() {
                let w = std::mem::transmute::<*mut c_void, unsafe extern "system" fn() -> HWND>(front)();
                std::mem::transmute::<*mut c_void, unsafe extern "system" fn(HWND, *mut u32) -> u32>(owner)(w, &mut pid);
            }
            // only while you use this very program does it learn anything new; the first time it asks counts as use
            if pid == GetCurrentProcessId() || USED.load(Ordering::Relaxed) == 0 {
                USED.store((*info)[1].max(1), Ordering::Relaxed);
            }
            (*info)[1] = USED.load(Ordering::Relaxed);
        }
        r
    }
}

/// Puts in what user32.dll needs once it is there; whether nothing is left to do. GetLastInputInfo reads a page Windows shares
/// with every program and calls nothing, so there is no table entry to exchange: its code is replaced.
pub unsafe fn hook_user() -> bool {
    if I.get().is_none() || !IDLE.load(Ordering::SeqCst).is_null() {
        return true;
    }
    let at = crate::find(c"user32.dll", c"GetLastInputInfo");
    if at.is_null() {
        return false;
    }
    // SAFETY: user32.dll is loaded
    unsafe {
        let base = GetModuleHandleA(c"user32.dll".as_ptr().cast()) as usize;
        exchange(base, c"NtUserEnumDisplayDevices", my_display as *mut c_void, &DISPLAY);
        exchange(base, c"NtUserGetCurrentInputMessageSource", my_source as *mut c_void, &SOURCE);
    }
    // SAFETY: Windows' function and ours have the same signature
    unsafe {
        if let Ok(orig) = MinHook::create_hook(at, my_idle as *mut c_void) {
            IDLE.store(orig, Ordering::SeqCst);
            let _ = MinHook::enable_hook(at);
        }
    }
    true
}

/// Exchanges one entry in a loaded library's table of the functions it calls in others; whether it was there
unsafe fn exchange(base: usize, function: &CStr, to: *mut c_void, keep: &AtomicPtr<c_void>) -> bool {
    // SAFETY: as there
    unsafe { exchange_in(base, false, function, to, Some(keep)) }
}

/// As exchange; `late`: in the table of the libraries it loads on first use. What stands there is a step that would put
/// the original back in once called, so it isn't kept.
unsafe fn exchange_in(base: usize, late: bool, function: &CStr, to: *mut c_void, keep: Option<&AtomicPtr<c_void>>) -> bool {
    // SAFETY: a library Windows has loaded: its headers and import table are where they say, for as long as it stays
    unsafe {
        let u32_at = |at: usize| (at as *const u32).read_unaligned() as usize;
        let head = base + u32_at(base + 0x3c);
        let (table, size, library, names_at, slots_at) = if late { (u32_at(head + 24 + 216), 32, 4, 16, 12) } else { (u32_at(head + 24 + 120), 20, 12, 0, 16) };
        if table == 0 {
            return false;
        }
        let mut found = false;
        for d in (base + table..).step_by(size) {
            let (names, slots) = (u32_at(d + names_at), u32_at(d + slots_at));
            if u32_at(d + library) == 0 {
                break;
            }
            if names == 0 {
                continue;
            }
            for k in 0.. {
                let n = *((base + names) as *const usize).add(k);
                if n == 0 {
                    break;
                }
                if n >> 63 != 0 || CStr::from_ptr((base + n + 2) as *const _) != function {
                    continue;
                }
                let slot = ((base + slots) as *mut usize).add(k);
                let now = *slot;
                // not filled in yet (an offset, not an address), or ours already
                if now < 0x1_0000_0000 || now == to as usize {
                    continue;
                }
                let mut old = 0;
                if VirtualProtect(slot.cast(), 8, PAGE_READWRITE, &mut old) == 0 {
                    continue;
                }
                if let Some(keep) = keep {
                    let _ = keep.compare_exchange(std::ptr::null_mut(), now as *mut c_void, Ordering::SeqCst, Ordering::SeqCst);
                }
                slot.write_volatile(to as usize);
                VirtualProtect(slot.cast(), 8, old, &mut old);
                found = true;
            }
        }
        found
    }
}

/// What Windows' loader tells about a library it has loaded
#[repr(C)]
struct Loaded {
    flags: u32,
    full: *const Str,
    base_name: *const Str,
    base: *mut c_void,
    size: u32,
}

unsafe extern "system" fn on_load(why: u32, d: *const Loaded, _: *mut c_void) {
    // SAFETY: the loader's own record; its table is filled in and none of its code has run yet
    unsafe {
        if why == 1 && !d.is_null() {
            put_into(&lower(text_of((*d).base_name)), (*d).base as usize);
        }
    }
}

/// Where a loaded library's own function is
unsafe fn exported(base: usize, function: &CStr) -> *mut c_void {
    // SAFETY: a library Windows has loaded: its headers and export table are where they say
    unsafe {
        let u32_at = |at: usize| (at as *const u32).read_unaligned() as usize;
        let head = base + u32_at(base + 0x3c);
        let (table, size) = (u32_at(head + 24 + 112), u32_at(head + 24 + 116));
        if table == 0 {
            return std::ptr::null_mut();
        }
        let t = base + table;
        let (count, functions, names, numbers) = (u32_at(t + 24), base + u32_at(t + 28), base + u32_at(t + 32), base + u32_at(t + 36));
        for k in 0..count {
            if CStr::from_ptr((base + u32_at(names + k * 4)) as *const _) == function {
                let at = u32_at(functions + (numbers as *const u16).add(k).read_unaligned() as usize * 4);
                // one that only names another library's function isn't code
                return if (table..table + size).contains(&at) { std::ptr::null_mut() } else { (base + at) as *mut c_void };
            }
        }
        std::ptr::null_mut()
    }
}

/// Replaces the code of a library's own function; whether it is replaced
unsafe fn replace(base: usize, function: &CStr, to: *mut c_void, keep: &AtomicPtr<c_void>) -> bool {
    if !keep.load(Ordering::SeqCst).is_null() {
        return true;
    }
    // SAFETY: Windows' function and ours have the same signature
    unsafe {
        let at = exported(base, function);
        !at.is_null()
            && MinHook::create_hook(at, to).is_ok_and(|orig| {
                keep.store(orig, Ordering::SeqCst);
                MinHook::enable_hook(at).is_ok()
            })
    }
}

/// Puts in what belongs into one library that not every program loads; false if it couldn't be
unsafe fn put_into(library: &str, base: usize) -> bool {
    // SAFETY: the library is loaded; ours have the signatures of the functions they stand for
    unsafe {
        match library {
            "nsi.dll" => exchange(base, c"NtDeviceIoControlFile", my_ioctl as *mut c_void, &IOCTL),
            "wtsapi32.dll" => exchange_in(base, true, c"WinStationQueryInformationW", my_station as *mut c_void, None),
            "advapi32.dll" => replace(base, c"LookupAccountSidW", my_account as *mut c_void, &ACCOUNT) & replace(base, c"LookupAccountSidA", my_account_a as *mut c_void, &ACCOUNT_A),
            "sspicli.dll" => replace(base, c"GetUserNameExW", my_user as *mut c_void, &USER),
            _ => true,
        }
    }
}

/// Puts everything in; false if something that must be there couldn't be
pub unsafe fn start(i: Ids) -> bool {
    let _ = I.set(i);
    let mut real = [0u16; 256];
    let mut n = std::mem::size_of_val(&real) as u32;
    // from where Windows keeps it: GetComputerName would remember the real name for the program's own calls
    // SAFETY: documented call with the buffer's size; nothing is exchanged yet
    if unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, w!(r"SYSTEM\CurrentControlSet\Control\ComputerName\ActiveComputerName"), w!("ComputerName"), RRF_RT_REG_SZ, std::ptr::null_mut(), real.as_mut_ptr().cast(), &mut n) } == 0 {
        let _ = REAL.set(real.iter().copied().take_while(|c| *c != 0).collect());
    }
    let loaded = |m: &CStr| {
        // SAFETY: plain call with a NUL-terminated name
        unsafe { GetModuleHandleA(m.as_ptr().cast()) as usize }
    };
    // SAFETY: Windows' libraries as loaded; ours have the signatures of the functions they stand for
    unsafe {
        let mut all = true;
        // everything else in Windows comes through kernelbase.dll; kernel32.dll and advapi32.dll have a few calls of their own
        for (m, must) in [(c"kernelbase.dll", true), (c"kernel32.dll", false), (c"advapi32.dll", false)] {
            let base = loaded(m);
            if base == 0 {
                all &= !must;
                continue;
            }
            for (f, to, keep, needed) in [
                (c"NtQueryValueKey", my_query as *mut c_void, &QUERY, true),
                (c"NtEnumerateValueKey", my_enum as *mut c_void, &ENUM, true),
                (c"NtEnumerateKey", my_subkey as *mut c_void, &SUBKEY, true),
                (c"NtQueryDirectoryFileEx", my_list_ex as *mut c_void, &LIST_EX, true),
                (c"NtQueryDirectoryFile", my_list as *mut c_void, &LIST, false),
                (c"NtQueryAttributesFile", my_exists as *mut c_void, &EXISTS, true),
                (c"NtOpenKeyEx", my_open_ex as *mut c_void, &OPEN_EX, true),
                (c"NtOpenKey", my_open as *mut c_void, &OPEN, false),
                (c"NtCreateKey", my_create as *mut c_void, &CREATE, false),
                (c"NtQueryVolumeInformationFile", my_volume as *mut c_void, &VOLUME, true),
                (c"NtQueryInformationFile", my_file as *mut c_void, &FILE, false),
                (c"NtDeviceIoControlFile", my_device as *mut c_void, &DEVICE, true),
                (c"NtOpenFile", my_open_file as *mut c_void, &OPEN_FILE, true),
                (c"NtCreateFile", my_create_file as *mut c_void, &CREATE_FILE, true),
                (c"NtQueryFullAttributesFile", my_attributes as *mut c_void, &ATTRIBUTES, true),
            ] {
                all &= exchange(base, f, to, keep) || !(must && needed);
            }
        }
        let mut later = false;
        for (m, must) in [(c"nsi.dll", true), (c"wtsapi32.dll", false), (c"advapi32.dll", false), (c"sspicli.dll", false)] {
            let base = loaded(m);
            if base == 0 {
                later = true;
            } else {
                all &= put_into(m.to_str().unwrap_or_default(), base) || !must;
            }
        }
        if later {
            let at = crate::find(c"ntdll.dll", c"LdrRegisterDllNotification");
            let mut cookie = std::ptr::null_mut();
            all &= !at.is_null() && std::mem::transmute::<*mut c_void, Register>(at)(0, on_load, std::ptr::null_mut(), &mut cookie) >= 0;
        }
        if !hook_user() {
            crate::late::watch();
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }
    fn sz(s: &str) -> Vec<u8> {
        wide_bytes(&w(&format!("{s}\0")))
    }
    fn text(b: Vec<u8>) -> String {
        String::from_utf16(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<u16>>()).unwrap()
    }
    // made-up values throughout
    const REAL_MAC: [u8; 6] = [2, 0, 0, 0x11, 0x22, 0x33];
    const NEW_MAC: [u8; 6] = [2, 0, 0, 0xaa, 0xbb, 0xcc];
    fn made() -> Ids {
        let pc = [("maker", "Example"), ("nic", "Example Card"), ("disk", "EXAMPLE DISK"), ("diskgb", "512"), ("earlier", "8640000"), ("owner", "User")].map(|(k, v)| (k.to_string(), v.to_string())).into();
        Ids { seed: vec![1, 2, 3], pc, name: w("DESKTOP-EXAMPLE"), serial: 7, macs: vec![(REAL_MAC, NEW_MAC)], hide: Some(vec![0x6_0000_0100_0000]), cameras: false, masked: false, own: r"\??\c:\demo".into() }
    }

    #[test]
    fn refused_files_are_not_there() {
        let f = r"\??\c:\users\example\appdata\roaming\statistics\ut.db";
        assert_eq!(told(DENIED, f, 0x60), 0xC000_003Au32 as i32);
        assert_eq!(told(DENIED, f, 0x21), DENIED, "a folder");
        assert_eq!(told(DENIED, r"\??\c:\users\example\documents\a.db", 0x60), DENIED, "your own folders say no");
        assert_eq!((told(0, f, 0x60), told(NOT_THERE, f, 0x60)), (0, NOT_THERE));
        let asked = |p: &str| {
            let mut n = w(p);
            let mut s = Str { len: n.len() as u16 * 2, max: n.len() as u16 * 2, buf: n.as_mut_ptr() };
            let mut a: Attr = unsafe { std::mem::zeroed() };
            a.name = &mut s;
            unsafe { asked_of(DENIED, &a) }
        };
        assert_eq!((asked(r"\??\C:\Users\example\AppData\Roaming\statistics\ut.db"), asked(r"\??\C:\Users\example\AppData\Roaming\statistics"), asked(r"\??\C:\Users\example\AppData\Roaming\.config")), (0xC000_003Au32 as i32, DENIED, DENIED));
    }

    #[test]
    fn what_is_installed() {
        let m = |k: &str| format!(r"\registry\machine\{k}");
        for k in ["software", r"software\wow6432node", r"system\controlset001\services", r"software\microsoft\windows\currentversion\run", r"software\microsoft\windows\currentversion\app paths"] {
            assert!(listed(&m(k)), "{k}");
        }
        for k in [r"software\example", r"system\controlset001\services\tcpip\parameters\interfaces", r"software\microsoft\windows\currentversion"] {
            assert!(!listed(&m(k)), "{k}");
        }
        assert!(closed(&m(r"system\controlset001\enum\root\hidclass\0000")) && listed(&m(r"system\controlset001\enum\root")));
        let mut l = w("ROOT\\HIDCLASS\\0000\0HID\\VID_046D\\1\0\0");
        assert_eq!(fewer_devices(&mut l, false), 16, "a real mouse stays, one that is a program doesn't");
        assert!(!listed(r"\registry\user\s-1-5-21-1\software"), "its own settings stay");
        let own = r"\??\c:\program files\demo";
        assert!(remote(&m(r"system\controlset001\services\sunshineservice"), own) && remote(&m(r"software\lizardbyte\sunshine"), own) && remote(&m(r"software\wow6432node\todesk"), own));
        assert!(remote(r"\??\c:\program files\sunshine\sunshine.exe", own));
        assert!(!remote(&m(r"software\microsoft\sunshine"), own) && !remote(&m(r"system\controlset001\services\tcpip"), own) && !remote(r"\??\d:\sunshine\a.txt", own));
        let mut name = w(r"\??\C:\Program Files\");
        let mut s = Str { len: name.len() as u16 * 2, max: name.len() as u16 * 2, buf: name.as_mut_ptr() };
        let mut a: Attr = unsafe { std::mem::zeroed() };
        a.name = &mut s;
        assert!(unsafe { whole_folder(&a, 0x10_0001) && !whole_folder(&a, 0x80) }, "to list it, not to look at it");
        assert!(!remote(&m(r"software\todesk"), r"\??\c:\program files\todesk"), "its own");
    }

    #[test]
    fn names_and_sessions() {
        let (real, name) = (w("OFFICE-7"), w("DESKTOP-EXAMPLE"));
        // a state, a session's name, a number, the computer's name with room behind it
        let mut b = [&4u32.to_le_bytes()[..], &wide_bytes(&w("RDP-Tcp#12\0\0")), &7u32.to_le_bytes(), &wide_bytes(&w("Office-7")), &[0; 20], &wide_bytes(&w("someone\0"))].concat();
        let size = b.len();
        session(&real, &name, 8, &mut b);
        assert_eq!(b.len(), size);
        let t = text(b);
        assert!(t.contains("Console\0\0\0\0\0") && t.contains("DESKTOP-EXAMPLE\0") && t.contains("someone") && !t.contains("RDP") && !t.contains("ffice"), "{t:?}");
        // no room: left alone rather than written over what follows
        let mut b = wide_bytes(&w("OFFICE-7\0someone\0"));
        session(&real, &name, 8, &mut b);
        assert!(text(b).starts_with("OFFICE-7\0someone"));
        let mut b = vec![9u8; 40];
        session(&real, &name, 29, &mut b);
        assert_eq!(b, vec![0; 40], "where a remote desktop comes from");
        assert_eq!(renamed(&real, &name, &w(r"office-7\someone")), Some(w(r"DESKTOP-EXAMPLE\someone")));
        assert_eq!(renamed(&real, &name, &w(r"COMPANY\someone")), None, "a company's domain stays");
        assert_eq!(renamed(&[], &name, &w(r"\someone")), None);
    }

    #[test]
    fn which_values_and_lists() {
        let m = |k: &str| format!(r"\registry\machine\{k}");
        assert_eq!(how(&m(r"software\microsoft\windows nt\currentversion"), "installdate"), Some(Seconds));
        assert_eq!(how(&m(r"software\wow6432node\microsoft\windows nt\currentversion"), "productid"), Some(Digits));
        assert_eq!(how(&m(r"software\microsoft\windows nt\currentversion"), "currentbuild"), None, "which Windows it is stays");
        assert_eq!(how(&m(r"system\controlset001\control\systeminformation"), "computerhardwareid"), Some(Guids));
        assert_eq!(how(&m(r"system\controlset001\control\class\{4d36e972-e325-11ce-bfc1-08002be10318}\0001"), "driverdesc"), Some(Part("nic")));
        assert_eq!(how(r"\registry\user\s-1-5-21-0\software\microsoft\cryptography", "machineguid"), None, "only Windows' own keys");
        assert!(closed(&m(r"software\microsoft\windows\currentversion\uninstall")) && closed(&m(r"software\wow6432node\microsoft\windows\currentversion\uninstall\{demo}")));
        assert!(closed(&m(r"system\controlset001\enum\usbstor")) && closed(&m(r"system\mounteddevices")) && closed(&m(r"hardware\devicemap\scsi\scsi port 0")));
        assert!(!closed(&m(r"software\microsoft\windows\currentversion\uninstaller")) && !closed(&m(r"system\controlset001\enum\usb")));
    }

    #[test]
    fn answers_keep_their_shape() {
        let i = made();
        let g = "{0a1b2c3d-1111-4222-8333-ABCDEF012345}";
        let a = text(answer(&i, Guids, 1, &sz(g)));
        assert!(a.len() == g.len() + 1 && a != format!("{g}\0") && &a[15..16] == "4" && &a[20..21] == "8", "{a}");
        assert_eq!(answer(&i, Guids, 1, &sz(g)), answer(&i, Guids, 1, &sz(g)), "the same every time");
        // the one id is one of the list's: still so with the made-up ones
        let list = text(answer(&i, Guids, 7, &sz(&format!("{{11111111-1111-5111-8111-111111111111}}\0{g}\0"))));
        assert!(list.contains(a.trim_end_matches('\0')), "{list:?}");
        assert_ne!(answer(&Ids { seed: vec![9], ..made() }, Guids, 1, &sz(g)), answer(&i, Guids, 1, &sz(g)), "another program, another answer");
        let p = text(answer(&i, Digits, 1, &sz("00330-11111-22222-AA333")));
        assert!(p.starts_with("00330-") && p.contains("-AA") && p != "00330-11111-22222-AA333\0", "{p}");
        let (d, t) = (1_700_000_000u32, 133_444_736_000_000_000u64);
        assert_eq!(answer(&i, Seconds, 4, &d.to_le_bytes()), (d - 8_640_000).to_le_bytes());
        assert_eq!(answer(&i, Ticks, 11, &t.to_le_bytes()), (t - 86_400_000_000_000).to_le_bytes(), "both say the same day");
        assert_eq!(text(answer(&i, Name, 1, &sz("REAL-PC"))), "DESKTOP-EXAMPLE\0");
        assert_eq!(text(answer(&i, Part("maker"), 1, &sz("Real maker"))), "Example\0");
        assert_eq!(text(answer(&i, Text("x"), 7, &sz("Board 1\0Board 2\0"))), "x\0\0");
        assert_eq!(answer(&i, Zero, 3, &[1, 2, 3]), [0, 0, 0]);
        assert_eq!(answer(&i, Part("maker"), 3, &[1, 2]), [0, 0], "never the real one");
    }

    #[test]
    fn network_cards() {
        let i = made();
        let mut b = [&[9u8, 9][..], &REAL_MAC, &[0, 0], &[2, 0, 0, 0x11, 0x22, 0x34], &REAL_MAC].concat();
        swap_macs(&i, &mut b);
        assert_eq!(b, [&[9u8, 9][..], &NEW_MAC, &[0, 0], &[2, 0, 0, 0x11, 0x22, 0x34], &NEW_MAC].concat());
        // rows: a wired card, a virtual one, the one named, Wi-Fi; a second part follows along
        let luids: [u64; 4] = [6 << 48 | 1 << 24, 53 << 48, 0x6_0000_0100_0000 | 1 << 24, 71 << 48 | 1 << 24];
        assert!(not_shown(&i, &luids[0].to_le_bytes()) && not_shown(&i, &luids[1].to_le_bytes()) && !not_shown(&i, &luids[3].to_le_bytes()));
        let mut keys: Vec<u8> = luids.iter().flat_map(|l| l.to_le_bytes()).collect();
        let mut rest = [10u8, 11, 12, 13];
        let hidden = Ids { hide: Some(vec![luids[3]]), ..made() };
        // SAFETY: two parts of four rows each
        let n = unsafe { fewer_rows(&hidden, &[(keys.as_mut_ptr(), 8), (rest.as_mut_ptr(), 1), (std::ptr::null_mut(), 9), (std::ptr::null_mut(), 0)], 4) };
        assert_eq!((n, rest[0], rest[1]), (2, 10, 12), "the virtual one and the one named are gone");
        // SAFETY: as above
        assert_eq!(unsafe { fewer_rows(&Ids { hide: None, ..made() }, &[(keys.as_mut_ptr(), 8), (rest.as_mut_ptr(), 1), (std::ptr::null_mut(), 0), (std::ptr::null_mut(), 0)], 4) }, 4);
        let mut row = vec![0xffu8; 568];
        // SAFETY: a row of its size
        unsafe { name_card(&i, luids[0], row.as_mut_ptr()) };
        assert_eq!((row[4], row[5], &row[6..30]), (24, 0, &wide_bytes(&w("Example Card"))[..]));
    }

    #[test]
    fn disks_and_devices() {
        let i = made();
        // a description: product at 40, revision at 60, serial number at 70
        let mut d = vec![0u8; 100];
        d[16] = 40;
        d[20] = 60;
        d[24] = 70;
        d[40..52].copy_from_slice(b"REAL MODEL 1");
        d[60..64].copy_from_slice(b"1B2Q");
        d[70..82].copy_from_slice(b"S1AB_0000_X.");
        swap_disk(&i, &mut d);
        assert_eq!(&d[40..53], b"EXAMPLE DISK\0");
        assert!(&d[70..82] != b"S1AB_0000_X." && d[74] == b'_' && d[81] == b'.' && d[82] == 0);
        let mut broken = vec![0xffu8; 40];
        swap_disk(&i, &mut broken);
        let mut l = w("PCI\\VEN_0000\0SCSI\\Disk&Demo\0USB\\VID_0000\\SERIAL\0ROOT\\X\0\0");
        let mut some = l.clone();
        let n = fewer_devices(&mut l, true);
        assert_eq!(String::from_utf16_lossy(&l[..n]), "PCI\\VEN_0000\0ROOT\\X\0\0");
        let n = fewer_devices(&mut some, false);
        assert!(String::from_utf16_lossy(&some[..n]).contains("USB\\VID_0000"), "a camera asked for by its class stays");
        assert!(no_devices("{4d36e967-e325-11ce-bfc1-08002be10318}", true) && no_devices("scsi", true) && !no_devices("", false) && !no_devices("pci", false));
        assert!(no_devices("{ca3e7ab9-b4c3-4ae6-8251-579ef933890f}", false) && !no_devices("{ca3e7ab9-b4c3-4ae6-8251-579ef933890f}", true));
    }

    #[test]
    fn drives_and_folders() {
        let i = made();
        let mut t = w(r"\\?\Volume{11111111-2222-4333-8444-555555555555}\demo.txt");
        let real = t.clone();
        swap_volumes(&i, &mut t);
        assert!(t != real && t.len() == real.len());
        assert_eq!(real_volume(&t), Some(real), "a path with the made-up id still leads to the drive");
        assert_eq!(real_volume(&w(r"\??\Volume{99999999-2222-4333-8444-555555555555}\x")), None);
        for n in [r"\??\c:\", r"\??\C:\Windows", r"\??\c:\users\demo", r"\??\c:\demo"] {
            assert!(made_with_windows(&n.to_lowercase(), &i.own), "{n}");
        }
        assert!(!made_with_windows(r"\??\c:\users\demo\documents", &i.own) && !made_with_windows(r"\??\c:\demo\a.exe", &i.own));
    }
}
