//! Puts a contained program's icon in the notification area for it. Windows refuses a program in a container its
//! icon there (Explorer takes no messages from it); PrismGuardMask.dll inside sends each Shell_NotifyIconW call over
//! this pipe instead (crates/mask/src/tray.rs), and it is made here, outside the container, for the program's own
//! window: clicks on the icon go from Explorer straight to that window.
//!
//! Only the program's own windows are accepted (the window must belong to the process at the other end of the pipe),
//! and a program's icons are taken away when its container ends, should it not have done so itself.
use std::sync::{Arc, Mutex};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::Authorization::*;
use windows_sys::Win32::Security::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Pipes::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;

/// The largest request: the call's message, the size, and a NOTIFYICONDATAW (976 bytes on 64-bit Windows)
const MAX: usize = 1024;
/// Shell_NotifyIconGetRect, as PrismGuardMask.dll asks for it (crates/mask/src/tray.rs)
const RECT_MSG: u32 = 0xFFFF_0001;

pub struct Broker {
    pub name: String,
    /// The icons made here: (window, id)
    icons: Arc<Mutex<Vec<(usize, u32)>>>,
}

/// Contained programs may connect (all application packages, restricted ones too), at low integrity; nobody from
/// another computer
const SDDL: &str = "D:P(A;;GA;;;SY)(A;;GA;;;OW)(A;;GRGW;;;AC)(A;;GRGW;;;S-1-15-2-2)S:(ML;;NW;;;LW)";

impl Broker {
    pub fn start() -> Option<Broker> {
        let name = format!(r"\\.\pipe\PrismGuardTray-{}-{:08x}", std::process::id(), u32::from_le_bytes(pg_store::random(4).try_into().ok()?));
        let icons: Arc<Mutex<Vec<(usize, u32)>>> = Arc::default();
        // SAFETY: a security descriptor Windows makes from the text and keeps for the life of this process
        let sd = unsafe {
            let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(pg_win::wide(SDDL).as_ptr(), SDDL_REVISION_1, &mut sd, std::ptr::null_mut()) == 0 {
                return None;
            }
            sd as usize
        };
        let first = open_pipe(&name, sd)?;
        let (n, ic) = (name.clone(), icons.clone());
        std::thread::spawn(move || {
            let mut h = first;
            loop {
                // SAFETY: a pipe made here, waited on until a program connects
                let ok = unsafe { ConnectNamedPipe(h as HANDLE, std::ptr::null_mut()) != 0 || GetLastError() == ERROR_PIPE_CONNECTED };
                if ok {
                    let ic = ic.clone();
                    std::thread::spawn(move || serve(h, &ic));
                } else {
                    // SAFETY: the pipe made here
                    unsafe { CloseHandle(h as HANDLE) };
                }
                match open_pipe(&n, sd) {
                    Some(x) => h = x,
                    None => return,
                }
            }
        });
        Some(Broker { name, icons })
    }

    /// Takes away the icons the program left (it ended without doing so)
    pub fn finish(&self) {
        for (hwnd, id) in self.icons.lock().unwrap_or_else(|p| p.into_inner()).drain(..) {
            // SAFETY: a zeroed NOTIFYICONDATAW naming the window and id
            unsafe {
                let mut d: NOTIFYICONDATAW = std::mem::zeroed();
                d.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
                d.hWnd = hwnd as _;
                d.uID = id;
                Shell_NotifyIconW(NIM_DELETE, &d);
            }
        }
    }
}

fn open_pipe(name: &str, sd: usize) -> Option<usize> {
    // SAFETY: a new instance of the pipe with the security descriptor made in start
    unsafe {
        let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd as _, bInheritHandle: 0 };
        let h = CreateNamedPipeW(pg_win::wide(name).as_ptr(), PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, PIPE_UNLIMITED_INSTANCES, 4096, 4096, 0, &sa);
        (h != INVALID_HANDLE_VALUE).then_some(h as usize)
    }
}

fn read_all(h: HANDLE, buf: &mut [u8]) -> bool {
    let mut at = 0;
    while at < buf.len() {
        let mut n = 0u32;
        // SAFETY: reading into the rest of the buffer
        if unsafe { ReadFile(h, buf[at..].as_mut_ptr(), (buf.len() - at) as u32, &mut n, std::ptr::null_mut()) } == 0 || n == 0 {
            return false;
        }
        at += n as usize;
    }
    true
}

/// The id an icon named by a GUID gets here: Windows ties an icon's GUID to the program file that first showed it, and
/// this program isn't that file, so the icon is named by its window and this number instead
fn id_of(guid: &windows_sys::core::GUID) -> u32 {
    (guid.data1 ^ ((guid.data2 as u32) << 16 | guid.data3 as u32) ^ u32::from_le_bytes(guid.data4[..4].try_into().unwrap_or_default()) ^ u32::from_le_bytes(guid.data4[4..].try_into().unwrap_or_default())) | 0x8000_0000
}

/// Takes a program's NOTIFYICONDATAW as it came, and what to call Shell_NotifyIconW with; None if it isn't the
/// program's own window
pub fn prepare(raw: &[u8], client: u32, owner: impl Fn(usize) -> u32) -> Option<NOTIFYICONDATAW> {
    if raw.len() < 32 {
        return None;
    }
    // SAFETY: the bytes are copied into a zeroed struct of the right layout, never more than it holds
    let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    let n = raw.len().min(size_of::<NOTIFYICONDATAW>());
    unsafe { std::ptr::copy_nonoverlapping(raw.as_ptr(), (&raw mut d).cast::<u8>(), n) };
    d.cbSize = n as u32;
    if owner(d.hWnd as usize) != client {
        return None;
    }
    let guid_end = std::mem::offset_of!(NOTIFYICONDATAW, guidItem) + size_of::<windows_sys::core::GUID>();
    if d.uFlags & NIF_GUID != 0 {
        if n >= guid_end {
            d.uID = id_of(&d.guidItem);
        }
        d.uFlags &= !NIF_GUID;
    }
    Some(d)
}

/// Takes a program's NOTIFYICONIDENTIFIER as it came; None if it isn't the program's own window
pub fn prepare_id(raw: &[u8], client: u32, owner: impl Fn(usize) -> u32) -> Option<NOTIFYICONIDENTIFIER> {
    if raw.len() < 24 {
        return None;
    }
    // SAFETY: copied into a zeroed struct of the right layout, never more than it holds
    let mut d: NOTIFYICONIDENTIFIER = unsafe { std::mem::zeroed() };
    let n = raw.len().min(size_of::<NOTIFYICONIDENTIFIER>());
    unsafe { std::ptr::copy_nonoverlapping(raw.as_ptr(), (&raw mut d).cast::<u8>(), n) };
    d.cbSize = size_of::<NOTIFYICONIDENTIFIER>() as u32;
    if owner(d.hWnd as usize) != client {
        return None;
    }
    let g = d.guidItem;
    if (g.data1, g.data2, g.data3, g.data4) != (0, 0, 0, [0; 8]) {
        d.uID = id_of(&g);
        d.guidItem = windows_sys::core::GUID { data1: 0, data2: 0, data3: 0, data4: [0; 8] };
    }
    Some(d)
}

fn serve(h: usize, icons: &Mutex<Vec<(usize, u32)>>) {
    let h = h as HANDLE;
    let mut client = 0u32;
    // SAFETY: the connected pipe
    unsafe { GetNamedPipeClientProcessId(h, &mut client) };
    let owner = |hwnd: usize| {
        let mut pid = 0u32;
        // SAFETY: asking about a window by its handle; 0 when there is no such window
        unsafe { GetWindowThreadProcessId(hwnd as _, &mut pid) };
        pid
    };
    loop {
        let mut head = [0u8; 8];
        if !read_all(h, &mut head) {
            break;
        }
        let msg = u32::from_le_bytes(head[..4].try_into().unwrap_or_default());
        let len = u32::from_le_bytes(head[4..].try_into().unwrap_or_default()) as usize;
        if len > MAX {
            break;
        }
        let mut raw = vec![0u8; len];
        if !read_all(h, &mut raw) {
            break;
        }
        if msg == RECT_MSG {
            let mut back = [0u8; 24];
            let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            let hr = match prepare_id(&raw, client, owner) {
                // SAFETY: a complete NOTIFYICONIDENTIFIER and a RECT to fill
                Some(id) => unsafe { Shell_NotifyIconGetRect(&id, &mut r) },
                None => E_ACCESSDENIED,
            };
            for (i, v) in [hr, 0, r.left, r.top, r.right, r.bottom].into_iter().enumerate() {
                back[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
            }
            let mut n = 0u32;
            // SAFETY: writing the answer to the connected pipe
            if unsafe { WriteFile(h, back.as_ptr(), 24, &mut n, std::ptr::null_mut()) } == 0 {
                break;
            }
            continue;
        }
        let (ok, err) = match prepare(&raw, client, owner) {
            Some(d) => {
                // SAFETY: a complete NOTIFYICONDATAW; its icon handle is the program's, which Explorer copies
                let ok = unsafe { Shell_NotifyIconW(msg, &d) };
                let err = unsafe { GetLastError() };
                if ok != 0 {
                    let mut l = icons.lock().unwrap_or_else(|p| p.into_inner());
                    let key = (d.hWnd as usize, d.uID);
                    match msg {
                        NIM_ADD if !l.contains(&key) => l.push(key),
                        NIM_DELETE => l.retain(|k| *k != key),
                        _ => {}
                    }
                }
                if crate::verbose() {
                    eprintln!("notification-area icon: message {msg} from process {client}: {}", if ok != 0 { "done" } else { "refused by Windows" });
                }
                (ok, err)
            }
            None => (0, ERROR_ACCESS_DENIED),
        };
        let mut back = [0u8; 8];
        back[..4].copy_from_slice(&ok.to_le_bytes());
        back[4..].copy_from_slice(&err.to_le_bytes());
        let mut n = 0u32;
        // SAFETY: writing the answer to the connected pipe
        if unsafe { WriteFile(h, back.as_ptr(), 8, &mut n, std::ptr::null_mut()) } == 0 {
            break;
        }
    }
    // SAFETY: the pipe instance this thread served
    unsafe {
        DisconnectNamedPipe(h);
        CloseHandle(h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_programs_own_window() {
        // SAFETY: a zeroed NOTIFYICONDATAW, as bytes
        let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        d.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        d.hWnd = 0x1234 as _;
        d.uID = 7;
        d.uFlags = NIF_ICON | NIF_GUID;
        d.guidItem = windows_sys::core::GUID { data1: 1, data2: 2, data3: 3, data4: [4, 5, 6, 7, 8, 9, 10, 11] };
        let raw = unsafe { std::slice::from_raw_parts((&raw const d).cast::<u8>(), size_of::<NOTIFYICONDATAW>()) }.to_vec();
        let owner = |hwnd: usize| if hwnd == 0x1234 { 42 } else { 0 };
        assert!(prepare(&raw, 41, owner).is_none(), "another process's window is refused");
        let p = prepare(&raw, 42, owner).unwrap();
        assert_eq!(p.uFlags, NIF_ICON, "named by window and id, not by GUID");
        assert_eq!(p.uID, id_of(&d.guidItem));
        assert_eq!(p.uID, prepare(&raw, 42, owner).unwrap().uID, "the same GUID, the same id");
        // an older, shorter NOTIFYICONDATAW
        let short = prepare(&raw[..88], 42, owner).unwrap();
        assert_eq!(short.cbSize, 88);
        assert!(prepare(&raw[..16], 42, owner).is_none());
        // SAFETY: a zeroed NOTIFYICONIDENTIFIER, as bytes
        let mut i: NOTIFYICONIDENTIFIER = unsafe { std::mem::zeroed() };
        i.cbSize = size_of::<NOTIFYICONIDENTIFIER>() as u32;
        i.hWnd = 0x1234 as _;
        i.uID = 7;
        let raw = unsafe { std::slice::from_raw_parts((&raw const i).cast::<u8>(), size_of::<NOTIFYICONIDENTIFIER>()) }.to_vec();
        assert_eq!(prepare_id(&raw, 42, owner).unwrap().uID, 7, "no GUID: its own id");
        assert!(prepare_id(&raw, 41, owner).is_none());
        i.guidItem = d.guidItem;
        let raw = unsafe { std::slice::from_raw_parts((&raw const i).cast::<u8>(), size_of::<NOTIFYICONIDENTIFIER>()) }.to_vec();
        assert_eq!(prepare_id(&raw, 42, owner).unwrap().uID, p.uID, "a GUID: the same id as when it was added");
    }
}
