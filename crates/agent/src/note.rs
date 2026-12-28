//! Notifications, kept rare: a program is told about at most once a day, and at most one notification goes out every
//! 15 minutes; first times that come in between wait and go out together as one.
use crate::{Rec, tray};
use pg_core::tr;
use std::collections::BTreeSet;
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(15 * 60);

struct State {
    last: Option<Instant>,
    /// (day, program) told about already
    told: BTreeSet<(i64, String)>,
    waiting: Vec<String>,
}

static STATE: Mutex<State> = Mutex::new(State { last: None, told: BTreeSet::new(), waiting: Vec::new() });

fn lock() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|p| p.into_inner())
}

/// A first time worth telling: `who` is the program (its path, or its name), `text` the sentence about it
pub fn tell(rec: &Rec, who: &str, text: String) {
    let day = pg_store::today();
    let mut s = lock();
    s.told.retain(|(d, _)| *d >= day);
    if !s.told.insert((day, who.to_lowercase())) {
        return;
    }
    s.waiting.push(text);
    flush(rec, &mut s);
}

/// Every 30 seconds: sends what waits once the quiet time is over
pub fn run(rec: std::sync::Arc<Rec>) {
    while !rec.stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_secs(30));
        flush(&rec, &mut lock());
    }
}

fn flush(rec: &Rec, s: &mut State) {
    let settings = rec.store.settings();
    if !settings.notify || rec.quiet {
        s.waiting.clear();
        return;
    }
    if s.waiting.is_empty() || s.last.is_some_and(|t| t.elapsed() < EVERY) {
        return;
    }
    pg_core::i18n::set(settings.lang);
    let title = tr("PrismGuard：第一次", "PrismGuard: First time");
    let more = s.waiting.len() - 1;
    let first = &s.waiting[0];
    let body = match more {
        0 => first.clone(),
        1 => tr(&format!("{first}；另有 1 个程序也有第一次，见 PrismGuard"), &format!("{first}; 1 more program had a first time too: see PrismGuard")),
        _ => tr(&format!("{first}；另有 {more} 个程序也有第一次，见 PrismGuard"), &format!("{first}; {more} more programs had a first time too: see PrismGuard")),
    };
    tray::notify(&title, &body);
    s.waiting.clear();
    s.last = Some(Instant::now());
}
