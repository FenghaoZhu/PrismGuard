//! PrismGuardAgent: stays running as the signed-in user, without administrator rights, and writes down
//! - which program read the clipboard and whose content it was (Windows' own clipboard log),
//! - which server names programs looked up (DNS-Client events; needs a real-time event session, see dns.rs),
//! - when a program started using the camera, microphone or location (Windows' own records in the registry),
//! - new programs set to start with Windows.
//!
//! Everything goes encrypted into %LOCALAPPDATA%\PrismGuard (pg-store). The first time a program does one of
//! these things it is marked, and Windows may show a notification (off unless turned on). The tray icon opens the
//! window. This program is PrismGuard's running part: the window starts it, and quitting it from the tray menu closes
//! the window too (the window waits on pg_win::QUIT_EVENT). With Flare switched off it stays in the tray and records
//! nothing.
//!   PrismGuardAgent [--quiet]      --quiet: no notifications whatever the settings say
//!   PrismGuardAgent --show <text>  prints today's records of programs whose name or path holds <text>, then ends
//!                                  (for tests: only the made-up test program's records need to be looked at)
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg(windows)]

mod ask;
mod clip;
mod dns;
mod live;
mod note;
mod svc;
mod tray;
mod watch;

use pg_core::{Event, Kind, Outcome, is_system};
use pg_store::Store;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows_sys::Win32::System::Threading::CreateMutexW;

/// Only one agent per signed-in user; the window checks this name to see whether the agent runs
pub const MUTEX: &str = "Local\\PrismGuardAgent";

pub struct Rec {
    pub store: Store,
    /// "exe or name \t kind" pairs seen before; kept sealed in seen.bin
    seen: Mutex<HashSet<String>>,
    pub quiet: bool,
    /// Lines for agent.status, which the window reads to say what works
    status: Mutex<Vec<(String, String)>>,
    pub stop: AtomicBool,
    /// Flare is switched off in PrismGuard: the tray stays, nothing is recorded
    pub paused: AtomicBool,
    /// The settings as last read (every two seconds): programs Flare leaves alone (Settings::is_trusted)
    pub settings: Mutex<pg_core::Settings>,
}

impl Rec {
    /// Writes one record; returns whether it was a first time
    pub fn record(&self, at: u64, app: &str, exe: &str, kind: Kind, target: &str) -> bool {
        if self.paused.load(Ordering::Relaxed) || self.settings.lock().unwrap_or_else(|p| p.into_inner()).is_trusted(exe) {
            return false;
        }
        let id = format!("{}\t{}", if exe.is_empty() { app.to_lowercase() } else { exe.to_lowercase() }, kind.code());
        let first = {
            let mut s = self.seen.lock().unwrap_or_else(|p| p.into_inner());
            let new = s.insert(id);
            if new {
                let text: Vec<&str> = s.iter().map(String::as_str).collect();
                let _ = self.store.save_blob("seen", text.join("\n").as_bytes());
            }
            new
        };
        let e = Event { at, app: app.into(), exe: exe.into(), kind, target: target.into(), outcome: Outcome::Seen, first, count: 1 };
        if let Err(err) = self.store.append(&e) {
            self.set("write", &format!("error {err}"));
        }
        let worth = matches!(kind, Kind::Clipboard | Kind::Camera | Kind::Microphone | Kind::Location | Kind::Autostart);
        if first && worth && !self.quiet && !is_system(exe) && self.store.settings().notify {
            let lang = self.store.settings().lang;
            pg_core::i18n::set(lang);
            let line = pg_core::Line { app: app.into(), exe: exe.into(), kind, target: target.into(), outcome: Outcome::Seen, count: 1, first: at, last: at, new: true, files: vec![], more: false };
            note::tell(self, if exe.is_empty() { app } else { exe }, pg_core::sentence(&line, lang));
        }
        first
    }

    pub fn set(&self, what: &str, state: &str) {
        let mut s = self.status.lock().unwrap_or_else(|p| p.into_inner());
        match s.iter_mut().find(|(k, _)| k == what) {
            Some(x) => x.1 = state.into(),
            None => s.push((what.into(), state.into())),
        }
        let text: String = s.iter().map(|(k, v)| format!("{k} {v}\n")).collect();
        // Says what works and what doesn't; nothing about what was recorded
        let _ = std::fs::write(self.store.dir().join("agent.status"), text);
    }
}

fn show(what: &str) {
    let Ok(store) = Store::open() else { return };
    let w = what.to_lowercase();
    let today = pg_store::today();
    for e in store.read_days(today - 1, today) {
        if e.app.to_lowercase().contains(&w) || e.exe.to_lowercase().contains(&w) {
            println!("{} {:?} {:?} first={} {} -> {}", e.at, e.kind, e.outcome, e.first, e.app, e.target);
        }
    }
}

fn main() {
    // DLLs by name from System32 first, never one put beside this program (pg_win::safe::harden)
    pg_win::safe::harden();
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--show") {
        return show(args.get(i + 1).map(String::as_str).unwrap_or("\u{1}"));
    }
    let quiet = args.iter().any(|a| a == "--quiet");
    // SAFETY: a named mutex and the quit event, kept for the life of the process
    unsafe {
        let m = CreateMutexW(std::ptr::null(), 0, pg_win::wide(MUTEX).as_ptr());
        if m.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        // set when you quit from the tray menu; the window waits on it and closes too
        let q = windows_sys::Win32::System::Threading::CreateEventW(std::ptr::null(), 1, 0, pg_win::wide(pg_win::QUIT_EVENT).as_ptr());
        windows_sys::Win32::System::Threading::ResetEvent(q);
    }
    // the settings can't be read without the records: Windows' language until then
    pg_core::i18n::set(pg_win::ui_lang());
    let store = match Store::open() {
        Ok(s) => s,
        Err(e) => {
            tray::message(&pg_core::tr(&format!("PrismGuard 打不开它的记录：{e}"), &format!("PrismGuard can't open its records: {e}")));
            return;
        }
    };
    pg_core::i18n::set(store.settings().lang);
    let seen = store.load_blob("seen").map(|b| String::from_utf8_lossy(&b).lines().map(String::from).collect()).unwrap_or_default();
    // Flare off from the start: nothing is recorded, not even in the first moment
    let paused = AtomicBool::new(!store.settings().flare);
    let settings = Mutex::new(store.settings());
    let rec = Arc::new(Rec { store, seen: Mutex::new(seen), quiet, status: Mutex::new(vec![]), stop: AtomicBool::new(false), paused, settings });
    // Flare's switch and the language, read again every two seconds: off, the tray stays and nothing is recorded
    let p = rec.clone();
    std::thread::spawn(move || {
        let mut last = None;
        while !p.stop.load(Ordering::Relaxed) {
            let s = p.store.settings();
            pg_core::i18n::set(s.lang);
            let off = !s.flare;
            p.paused.store(off, Ordering::Relaxed);
            *p.settings.lock().unwrap_or_else(|x| x.into_inner()) = s.clone();
            // the tip over the icon is written again in the new language too
            if last != Some((off, s.lang)) {
                p.set("flare", if off { "off" } else { "on" });
                tray::refresh();
                last = Some((off, s.lang));
            }
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
    });
    rec.set("pid", &std::process::id().to_string());
    rec.set("started", &pg_store::now().to_string());
    let _ = rec.store.prune(pg_store::today());
    let _ = rec.store.pack(pg_store::now());

    clip::start(rec.clone());
    let d = rec.clone();
    std::thread::spawn(move || dns::run(d));
    let w = rec.clone();
    std::thread::spawn(move || watch::run(w));
    let l = rec.clone();
    std::thread::spawn(move || live::run(l));
    let v = rec.clone();
    std::thread::spawn(move || svc::run(v));
    let n = rec.clone();
    std::thread::spawn(move || note::run(n));

    tray::run(rec.clone());
    rec.stop.store(true, Ordering::SeqCst);
    dns::stop();
    rec.set("stopped", &pg_store::now().to_string());
}
