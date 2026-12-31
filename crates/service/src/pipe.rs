//! The pipe the window talks to, \\.\pipe\PrismGuard: each message is a length (u32, little endian) and JSON.
//! Who is asking comes from the client's own token (impersonation), never from what it says. Anyone signed in at this
//! computer may ask for the status, read their own records, add places they can open themselves and cut programs they
//! could run off the network; removing places, stopping the recording and letting a program back on the network are
//! only taken from an elevated client (PrismGuard.exe --apply, started through UAC).
use crate::procs::{token_elevated, token_sid};
use crate::sink::{Sink, valid_sid};
use crate::trace;
use crate::{guard, wall};
use pg_core::{Event, Place, Shelf};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::Authorization::*;
use windows_sys::Win32::Security::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Pipes::*;
use windows_sys::Win32::System::Threading::*;

use pg_win::pipe::{CLIENT_ACCESS, read_msg, write_msg};
const MAX_REQUEST: usize = 1 << 20;
const MAX_REPLY: usize = 32 << 20;
const MAX_CLIENTS: usize = 16;
const MAX_PLACES: usize = 64;

static CLIENTS: AtomicUsize = AtomicUsize::new(0);

struct Client {
    sid: String,
    elevated: bool,
    token: HANDLE,
}

impl Drop for Client {
    fn drop(&mut self) {
        if !self.token.is_null() {
            // SAFETY: our own handle
            unsafe { CloseHandle(self.token) };
        }
    }
}

/// The user behind the other end, from its token. Needs one message read first.
fn identify(h: HANDLE) -> Client {
    // SAFETY: documented calls; the thread goes back to itself before anything else happens
    unsafe {
        if ImpersonateNamedPipeClient(h) == 0 {
            return Client { sid: String::new(), elevated: false, token: std::ptr::null_mut() };
        }
        let mut t = std::ptr::null_mut();
        let ok = OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, 1, &mut t) != 0;
        RevertToSelf();
        if !ok {
            return Client { sid: String::new(), elevated: false, token: std::ptr::null_mut() };
        }
        Client { sid: token_sid(t), elevated: token_elevated(t), token: t }
    }
}

/// Whether the client may list a folder, by the folder's own permissions
fn can_list(token: HANDLE, path: &str) -> bool {
    can(token, path, true, FILE_LIST_DIRECTORY)
}

/// Whether the client may open a file or folder with `access`, by its own permissions
fn can(token: HANDLE, path: &str, folder: bool, access: u32) -> bool {
    if token.is_null() {
        return false;
    }
    let w = pg_win::wide(path);
    let info = OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    // SAFETY: buffers sized as Windows reports; the token is an impersonation token opened with TOKEN_QUERY
    unsafe {
        let a = GetFileAttributesW(w.as_ptr());
        if a == INVALID_FILE_ATTRIBUTES || (a & FILE_ATTRIBUTE_DIRECTORY != 0) != folder {
            return false;
        }
        let mut need = 0u32;
        GetFileSecurityW(w.as_ptr(), info, std::ptr::null_mut(), 0, &mut need);
        if need == 0 {
            return false;
        }
        let mut sd = vec![0u64; need as usize / 8 + 1];
        if GetFileSecurityW(w.as_ptr(), info, sd.as_mut_ptr().cast(), need, &mut need) == 0 {
            return false;
        }
        let map = GENERIC_MAPPING { GenericRead: FILE_GENERIC_READ, GenericWrite: FILE_GENERIC_WRITE, GenericExecute: FILE_GENERIC_EXECUTE, GenericAll: FILE_ALL_ACCESS };
        let mut ps = [0u64; 32];
        let mut ps_len = size_of_val(&ps) as u32;
        let (mut granted, mut status) = (0u32, 0i32);
        AccessCheck(sd.as_ptr() as _, token, access, &map, ps.as_mut_ptr().cast(), &mut ps_len, &mut granted, &mut status) != 0 && status != 0
    }
}

/// "C:\Users\..." with a drive letter, nothing relative, no "..", not too long
pub fn plain_path(p: &str) -> bool {
    let b = p.as_bytes();
    p.len() >= 3 && p.len() < 400 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\' && !p.split('\\').any(|c| c == ".." || c == ".") && !p.contains(['/', '*', '?', '"', '<', '>', '|'])
}

/// A program that may be cut off the network: a plain path to an .exe the client could run, and not one of
/// Windows' own (cutting off one of those could take the whole computer off the network)
fn may_block(token: HANDLE, path: &str) -> Result<(), &'static str> {
    let p = path.to_lowercase();
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase();
    if !plain_path(&p) || !p.ends_with(".exe") {
        return Err("not a program path");
    }
    if p.starts_with(&format!("{windows}\\")) {
        return Err("Windows' own programs can't be cut off");
    }
    if !can(token, path, false, FILE_EXECUTE) {
        return Err("you can't run that program");
    }
    Ok(())
}

fn event_json(e: &Event) -> Value {
    json!({"at": e.at, "app": e.app.as_str(), "exe": e.exe.as_str(), "kind": e.kind.code(), "target": e.target.as_str(), "outcome": e.outcome.code(), "first": e.first, "count": e.count})
}

/// The reply to "read", written out record by record: a busy day as one tree of values would take many times its size
fn records(sink: &Sink, me: &str, req: &Value) -> Vec<u8> {
    let shelf = match req["shelf"].as_str() {
        Some("dns") => Shelf::Dns,
        _ => Shelf::Log,
    };
    let (Some(day), from) = (req["day"].as_i64(), req["from"].as_u64().unwrap_or(0)) else { return serde_json::to_vec(&no("which day?")).unwrap_or_default() };
    let (v, next) = if sink.registered(me) {
        let Some(st) = sink.store(me) else { return serde_json::to_vec(&no("records not readable")).unwrap_or_default() };
        // a window older than 0.0.23 doesn't ask for pieces and gets all; a piece holds at least one record
        st.read_part(shelf, day, from, req["max"].as_u64().map_or(u64::MAX, |m| m.max(256 << 10)))
    } else {
        (vec![], from)
    };
    let mut b = format!("{{\"ok\":true,\"next\":{next},\"events\":[").into_bytes();
    for (i, e) in v.iter().enumerate() {
        if i > 0 {
            b.push(b',');
        }
        let _ = serde_json::to_writer(&mut b, &event_json(e));
    }
    b.extend(b"]}");
    b
}

fn no(why: &str) -> Value {
    json!({"ok": false, "error": why})
}

fn answer(sink: &Sink, c: &Client, req: &Value) -> Value {
    let op = req["op"].as_str().unwrap_or("");
    let me = c.sid.as_str();
    match op {
        "status" => {
            let (r, d) = wall::net_events();
            let kinds: Vec<_> = wall::kinds().into_iter().map(|(w, k)| json!({"what": w, "n": k})).collect();
            let net = json!({"received": r, "drops": d, "kinds": kinds});
            let parts: serde_json::Map<String, Value> = trace::status().into_iter().map(|(k, v)| (k.to_string(), Value::from(v))).collect();
            json!({
                "ok": true, "version": env!("CARGO_PKG_VERSION"), "user": me, "elevated": c.elevated,
                "registered": sink.registered(me), "places": sink.places_of(me).len(),
                "events": trace::EVENTS.load(Ordering::Relaxed), "lost": trace::LOST.load(Ordering::Relaxed),
                "keyboard_seen": trace::KEYBOARD_SEEN.load(Ordering::Relaxed), "today": pg_store::today(),
                "paused": trace::PAUSED.load(Ordering::Relaxed), "news": *sink.news.0.lock().unwrap_or_else(|p| p.into_inner()),
                "blocked_attempts": wall::blocked_attempts(),
                "net_off": wall::net_off(),
                "guarded": guard::list().len(),
                "net_events": net,
                "parts": parts,
            })
        }
        "places" => json!({"ok": true, "places": sink.places_of(me).iter().map(|p| json!({"name": p.name, "path": p.path})).collect::<Vec<_>>()}),
        "follow" => {
            if !valid_sid(me) {
                return no("unknown user");
            }
            // only the user's own processes are followed, into their own records: nothing they couldn't see anyway
            let name = req["name"].as_str().unwrap_or("").trim();
            let programs: Vec<String> = req["programs"].as_array().into_iter().flatten().filter_map(|p| p.as_str()).map(|p| p.trim().to_lowercase()).filter(|p| !p.is_empty() && p.len() < 400 && !p.contains(['\t', '\n', '\r'])).take(crate::sink::Follow::MOST).collect();
            if name.is_empty() || name.chars().count() > 40 || name.contains(['\t', '\n', '\r']) {
                return no("bad name");
            }
            if !sink.set_follow(me, crate::sink::Follow { name: name.to_string(), programs }) {
                return no("could not keep the list");
            }
            json!({"ok": true})
        }
        "watch" => {
            if !valid_sid(me) {
                return no("unknown user");
            }
            let mut list = sink.places_of(me);
            let (mut added, mut refused) = (0, vec![]);
            for p in req["places"].as_array().into_iter().flatten() {
                let (Some(name), Some(path)) = (p["name"].as_str(), p["path"].as_str()) else { continue };
                let place = Place::new(name.trim(), path);
                if name.trim().is_empty() || name.len() > 100 || !plain_path(&place.path) || !can_list(c.token, &place.path) {
                    refused.push(path.to_string());
                    continue;
                }
                match list.iter().position(|q| q.path == place.path) {
                    Some(i) => list[i].name = place.name,
                    None if list.len() < MAX_PLACES => {
                        list.push(place);
                        added += 1;
                    }
                    None => refused.push(path.to_string()),
                }
            }
            if !sink.set_places(me, list) {
                return no("could not keep the list");
            }
            json!({"ok": true, "added": added, "refused": refused})
        }
        "blocks" => {
            let (list, others) = wall::list(me, c.elevated);
            let v: Vec<Value> = list.iter().map(|(who, path, once, failed)| json!({"path": path, "mine": who == me, "user": if c.elevated { who.as_str() } else { "" }, "once": once, "error": failed})).collect();
            json!({"ok": true, "blocks": v, "others": others})
        }
        "block" => {
            if !valid_sid(me) {
                return no("unknown user");
            }
            let path = req["path"].as_str().unwrap_or("");
            if let Err(why) = may_block(c.token, path) {
                return no(why);
            }
            match wall::block(me, path) {
                Ok(()) => json!({"ok": true}),
                Err(e) => no(&e),
            }
        }
        // always-protected programs: Image File Execution Options' list (an administrator adds and removes there)
        "guards" => json!({"ok": true, "exes": guard::list()}),
        "guard" | "unguard" => no("always-protected programs are set in Image File Execution Options (PrismGuard.exe --apply protect)"),
        "net_on" => {
            wall::set_net_off(false);
            json!({"ok": true, "net_off": false})
        }
        // recording more, cutting off and protecting are anyone's call; recording less, letting back on and switching
        // Net off need an administrator who said yes to UAC
        "unwatch" | "pause" | "unblock" | "allow_once" | "net_off" if !c.elevated => no("needs an elevated client (PrismGuard.exe --apply)"),
        "net_off" => json!({"ok": wall::set_net_off(true), "net_off": true}),
        "unblock" => {
            let paths: Vec<String> = req["paths"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
            json!({"ok": true, "removed": wall::unblock(&paths)})
        }
        "allow_once" => match wall::allow_once(req["path"].as_str().unwrap_or("")) {
            Ok(()) => json!({"ok": true}),
            Err(e) => no(&e),
        },
        "unwatch" => {
            let user = req["user"].as_str().unwrap_or(me);
            if !sink.registered(user) {
                return no("that user watches nothing");
            }
            let gone: Vec<String> = req["paths"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|p| Place::new("", p).path).collect();
            let before = sink.places_of(user);
            let list: Vec<Place> = before.iter().filter(|p| !gone.contains(&p.path)).cloned().collect();
            let removed = before.len() - list.len();
            if !sink.set_places(user, list) {
                return no("could not keep the list");
            }
            json!({"ok": true, "removed": removed})
        }
        "pause" | "resume" => {
            trace::PAUSED.store(op == "pause", Ordering::Relaxed);
            json!({"ok": true, "paused": op == "pause"})
        }
        "wait" => {
            let seen = req["seen"].as_u64().unwrap_or(0);
            let ms = req["ms"].as_u64().unwrap_or(10_000).min(30_000);
            let (m, cv) = &sink.news;
            let g = m.lock().unwrap_or_else(|p| p.into_inner());
            let (g, _) = cv.wait_timeout_while(g, Duration::from_millis(ms), |n| *n == seen).unwrap_or_else(|p| p.into_inner());
            json!({"ok": true, "news": *g})
        }
        _ => no("unknown request"),
    }
}

fn handle(h: HANDLE, sink: Arc<Sink>) {
    let mut client: Option<Client> = None;
    while let Some(req) = read_msg(h, MAX_REQUEST) {
        let c = client.get_or_insert_with(|| identify(h));
        let mut body = match serde_json::from_slice::<Value>(&req) {
            Ok(v) if v["op"] == "read" => records(&sink, &c.sid, &v),
            Ok(v) => serde_json::to_vec(&answer(&sink, c, &v)).unwrap_or_default(),
            Err(_) => serde_json::to_vec(&no("not JSON")).unwrap_or_default(),
        };
        if body.len() > MAX_REPLY {
            body = serde_json::to_vec(&no("too much at once")).unwrap_or_default();
        }
        if !write_msg(h, &body) {
            break;
        }
    }
    drop(client);
    // SAFETY: our own instance
    unsafe {
        DisconnectNamedPipe(h);
        CloseHandle(h);
    }
    CLIENTS.fetch_sub(1, Ordering::Relaxed);
}

/// Answers clients until the process ends
pub fn serve(sink: Arc<Sink>, name: &str) {
    let me = {
        let mut t = std::ptr::null_mut();
        // SAFETY: our own token
        unsafe {
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t);
            let s = token_sid(t);
            CloseHandle(t);
            s
        }
    };
    // SYSTEM, administrators and the account the service runs as: everything; people signed in here: read and write
    let sddl = pg_win::wide(&format!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;{me})(A;;0x{CLIENT_ACCESS:x};;;IU)"));
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: the descriptor is made by Windows and kept for the life of the process
    if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), SDDL_REVISION_1, &mut sd, std::ptr::null_mut()) } == 0 {
        trace::set("pipe", "no security descriptor");
        return;
    }
    let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd, bInheritHandle: 0 };
    let w = pg_win::wide(name);
    let mut first = true;
    loop {
        // the first instance must be new: if another program took the name first, it is not us who answers
        let flags = PIPE_ACCESS_DUPLEX | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 };
        // SAFETY: documented call with a live name and security descriptor
        let h = unsafe { CreateNamedPipeW(w.as_ptr(), flags, PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, PIPE_UNLIMITED_INSTANCES, 65536, 65536, 0, &sa) };
        if h == INVALID_HANDLE_VALUE {
            // SAFETY: plain call
            let e = unsafe { GetLastError() };
            if first {
                trace::set("pipe", if e == ERROR_ACCESS_DENIED { "name already taken by another program".to_string() } else { format!("error {e}") });
                return;
            }
            std::thread::sleep(Duration::from_secs(1));
            continue;
        }
        if first {
            trace::set("pipe", "ok");
            first = false;
        }
        // SAFETY: waits for a client on our instance
        let ok = unsafe { ConnectNamedPipe(h, std::ptr::null_mut()) != 0 || GetLastError() == ERROR_PIPE_CONNECTED };
        if !ok || CLIENTS.load(Ordering::Relaxed) >= MAX_CLIENTS {
            // SAFETY: our own instance
            unsafe {
                DisconnectNamedPipe(h);
                CloseHandle(h);
            }
            continue;
        }
        CLIENTS.fetch_add(1, Ordering::Relaxed);
        let s = sink.clone();
        let hv = h as usize;
        std::thread::spawn(move || handle(hv as HANDLE, s));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_people_write() {
        assert!(plain_path(r"c:\users\example\documents"));
        assert!(plain_path(r"d:\"));
        assert!(!plain_path(r"\\server\share"));
        assert!(!plain_path(r"c:\users\..\windows"));
        assert!(!plain_path(r"documents"));
        assert!(!plain_path(r"c:\a\*"));
    }
}
