//! The first time a program opens files in a protected folder, starts watching the whole keyboard, or tries to go
//! online while cut off, PrismGuardService records it with "first time" set; this follows the service's records of today and shows such a line as a
//! notification, so that it reaches you without the window open. Records that were there when the agent started are
//! not shown again.
use crate::{Rec, note};
use pg_core::{Kind, Line, Outcome, Shelf, folded, split_target};
use pg_win::pipe::Conn;
use serde_json::json;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

pub fn run(rec: Arc<Rec>) {
    // (day, where the next read starts); None until the records already there were skipped
    let mut at: Option<(i64, u64)> = None;
    // the same for the shelf where connections (and blocked ones) are kept
    let mut at_net: Option<(i64, u64)> = None;
    while !rec.stop.load(Ordering::Relaxed) {
        let Ok(mut c) = Conn::open() else {
            rec.set("service", "absent");
            std::thread::sleep(Duration::from_secs(10));
            continue;
        };
        rec.set("service", "ok");
        while !rec.stop.load(Ordering::Relaxed) {
            let Some(st) = c.ask(&json!({"op": "status"})) else { break };
            let Some(today) = st["today"].as_i64() else { break };
            let (from, show) = match at {
                Some((d, n)) if d == today => (n, true),
                Some(_) => (0, true),
                None => (0, false),
            };
            let Some((mut v, next)) = pg_win::pipe::read(&mut c, Shelf::Log, today, from) else { break };
            at = Some((today, next));
            let net_from = match at_net {
                Some((d, n)) if d == today => n,
                _ => 0,
            };
            let net_show = at_net.is_some();
            if let Some((w, next)) = pg_win::pipe::read(&mut c, Shelf::Dns, today, net_from) {
                at_net = Some((today, next));
                if net_show {
                    v.extend(w.into_iter().filter(|e| e.kind == Kind::Connect && e.outcome == Outcome::Blocked));
                }
            }
            let s = rec.store.settings();
            pg_core::i18n::set(s.lang);
            if show && !rec.quiet && s.notify {
                for e in v.iter().filter(|e| e.first && !folded(&e.app, &e.exe) && !s.is_trusted(&e.exe) && (matches!(e.kind, Kind::Open | Kind::Write | Kind::Delete | Kind::Keyboard) || e.outcome == Outcome::Blocked)) {
                    // a blocked connection is told as "wanted to go online", whatever the server
                    let (place, file) = split_target(&e.target);
                    let target = if e.kind == Kind::Connect { String::new() } else { place.to_string() };
                    let line = Line { app: e.app.clone(), exe: e.exe.clone(), kind: e.kind, target: target.into(), outcome: e.outcome, count: 1, first: e.at, last: e.at, new: true, files: file.map(|f| vec![f.to_string()]).unwrap_or_default(), more: false };
                    note::tell(&rec, if e.exe.is_empty() { &e.app } else { &e.exe }, pg_core::sentence(&line, s.lang));
                }
            }
            let seen = st["news"].as_u64().unwrap_or(0);
            if c.ask(&json!({"op": "wait", "seen": seen, "ms": 10_000})).is_none() {
                break;
            }
        }
        std::thread::sleep(Duration::from_secs(3));
    }
}
