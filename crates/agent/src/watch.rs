//! Waits for Windows to change the camera/microphone/location records or the start-with-Windows entries,
//! then compares with what it saw before. Also deletes old record files once an hour.
use crate::Rec;
use pg_core::Kind;
use pg_win::{Autostart, CONSENT, Device, Key, RUN, RUN32};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::{FILE_NOTIFY_CHANGE_FILE_NAME, FindFirstChangeNotificationW, FindNextChangeNotification};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForMultipleObjects};

fn arm(k: &Key, ev: HANDLE) {
    // SAFETY: a key we hold open and an event we made
    unsafe { RegNotifyChangeKeyValue(k.raw(), 1, REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET, ev, 1) };
}

/// Windows' own record says a camera or microphone is in use now
pub static IN_USE: AtomicBool = AtomicBool::new(false);

fn kind(d: Device) -> Kind {
    match d {
        Device::Camera => Kind::Camera,
        Device::Microphone => Kind::Microphone,
        Device::Location => Kind::Location,
    }
}

/// device + id -> start time of the last use
fn device_state() -> HashMap<String, u64> {
    pg_win::devices().into_iter().map(|u| (format!("{:?}\t{}", u.device, u.id), u.start)).collect()
}

fn save_map(rec: &Rec, name: &str, m: &HashMap<String, u64>) {
    let t: Vec<String> = m.iter().map(|(k, v)| format!("{k}\t{v}")).collect();
    let _ = rec.store.save_blob(name, t.join("\n").as_bytes());
}

fn load_map(rec: &Rec, name: &str) -> Option<HashMap<String, u64>> {
    let b = rec.store.load_blob(name)?;
    Some(String::from_utf8_lossy(&b).lines().filter_map(|l| l.rsplit_once('\t').and_then(|(k, v)| Some((k.to_string(), v.parse().ok()?)))).collect())
}

fn devices(rec: &Rec, known: &mut HashMap<String, u64>) {
    let now = pg_win::devices();
    let mut changed = false;
    for u in &now {
        let id = format!("{:?}\t{}", u.device, u.id);
        if known.get(&id).is_none_or(|&s| u.start > s) {
            if !crate::live::seen_around(&u.exe, kind(u.device), u.start) {
                rec.record(u.start, &u.name, &u.exe, kind(u.device), "");
            }
            known.insert(id, u.start);
            changed = true;
        }
    }
    if changed {
        save_map(rec, "devices", known);
    }
    IN_USE.store(now.iter().any(|u| u.in_use() && u.device != Device::Location), Ordering::SeqCst);
    crate::tray::refresh_dot();
}

/// Marks a baseline that includes scheduled tasks
const TASKS_NOTED: &str = "#tasks";

fn autostart(rec: &Rec, known: &mut HashSet<String>, services: bool) {
    let lang = rec.store.settings().lang;
    pg_core::i18n::set(lang);
    let list: Vec<Autostart> = pg_win::autostart(services);
    let mut changed = false;
    // Scheduled tasks were not read at first: a baseline made without them takes note of them silently, once
    let tasks_known = !services || known.contains(TASKS_NOTED);
    if !tasks_known {
        known.insert(TASKS_NOTED.into());
        changed = true;
    }
    for a in &list {
        if a.source == pg_win::Source::Task && !tasks_known {
            known.insert(a.id());
            continue;
        }
        // services are only looked at once an hour; their absence in between is not news
        if known.insert(a.id()) {
            let name = if std::path::Path::new(&a.exe).exists() { pg_win::describe(&a.exe) } else { a.name.clone() };
            rec.record(pg_store::now(), &name, &a.exe, Kind::Autostart, &a.source.label());
            changed = true;
        }
    }
    if changed {
        let t: Vec<&str> = known.iter().map(String::as_str).collect();
        let _ = rec.store.save_blob("autostart", t.join("\n").as_bytes());
    }
}

pub fn run(rec: Arc<Rec>) {
    // The first run ever only takes note of what is there; later runs report what is new since
    let mut dev = match load_map(&rec, "devices") {
        Some(m) => m,
        None => {
            let m = device_state();
            save_map(&rec, "devices", &m);
            m
        }
    };
    let mut auto: HashSet<String> = match rec.store.load_blob("autostart") {
        Some(b) => String::from_utf8_lossy(&b).lines().map(String::from).collect(),
        None => {
            let s: HashSet<String> = pg_win::autostart(true).iter().map(Autostart::id).collect();
            let t: Vec<&str> = s.iter().map(String::as_str).collect();
            let _ = rec.store.save_blob("autostart", t.join("\n").as_bytes());
            s
        }
    };
    devices(&rec, &mut dev);
    autostart(&rec, &mut auto, true);
    rec.set("devices", "ok");
    rec.set("autostart", "ok");

    // SAFETY: plain event objects and change notifications, kept for the life of the thread
    let new_event = || unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
    let keys: Vec<Key> = [(HKEY_CURRENT_USER, CONSENT), (HKEY_CURRENT_USER, RUN), (HKEY_LOCAL_MACHINE, RUN), (HKEY_LOCAL_MACHINE, RUN32)].into_iter().filter_map(|(r, p)| Key::open(r, p)).collect();
    let mut handles: Vec<HANDLE> = keys.iter().map(|_| new_event()).collect();
    for (k, &e) in keys.iter().zip(&handles) {
        arm(k, e);
    }
    let first_folder = handles.len();
    for (_, dir) in pg_win::startup_folders() {
        let h = unsafe { FindFirstChangeNotificationW(pg_win::wide(&dir.to_string_lossy()).as_ptr(), 0, FILE_NOTIFY_CHANGE_FILE_NAME) };
        if h != INVALID_HANDLE_VALUE {
            handles.push(h);
        }
    }
    let mut last_hour = pg_store::now();
    while !rec.stop.load(Ordering::SeqCst) {
        // SAFETY: valid handles
        let r = unsafe { WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, 60_000) };
        let i = r.wrapping_sub(WAIT_OBJECT_0) as usize;
        if i < handles.len() {
            if i < first_folder {
                arm(&keys[i], handles[i]);
            } else {
                unsafe { FindNextChangeNotification(handles[i]) };
            }
            // Windows writes a change in several steps; wait for it to settle
            std::thread::sleep(std::time::Duration::from_millis(300));
            if i == 0 {
                devices(&rec, &mut dev);
            }
            if i > 0 || keys.is_empty() {
                autostart(&rec, &mut auto, false);
            }
        }
        if pg_store::now() - last_hour >= 3600 {
            last_hour = pg_store::now();
            let _ = rec.store.prune(pg_store::today());
            let _ = rec.store.pack(pg_store::now());
            autostart(&rec, &mut auto, true);
            devices(&rec, &mut dev);
        }
    }
}
