//! Summing the records up (away from the window): programs, places, Net's stops, Flare's pictures.

use crate::data::sums::{AppSum, Stop, Stops};
use crate::data::{DAYS, Summary, key_of};
use pg_core::*;
use std::collections::{HashMap, HashSet};

/// What was stopped in the last 7 days, by program and by what (Net's picture), and each stop as a line
/// The stops of the last 7 days, oldest first; a blocked connection is told as "wanted to go online", whatever the
/// server
fn blocked_week(events: &[Event], today: i64) -> Vec<Event> {
    events
        .iter()
        .filter(|e| e.outcome == Outcome::Blocked && e.kind != Kind::Lookup && (0..DAYS).contains(&(today - pg_store::local_day(e.at))))
        .map(|e| if e.kind == Kind::Connect { Event { target: Text::default(), ..e.clone() } } else { e.clone() })
        .collect()
}

/// Net's picture of `week` (blocked_week, or a stretch of it): by program and by what, and each stop as a line
pub(crate) fn stops_of(week: &[Event], today: i64, lang: Lang) -> Stops {
    let mut st = Stops::default();
    let mut per_prog: HashMap<String, (String, String, u32)> = HashMap::new();
    let mut per_what: HashMap<Stop, u32> = HashMap::new();
    let mut pair: HashMap<(String, Stop), u32> = HashMap::new();
    for e in week {
        let n = e.count.max(1);
        let k = key_of(&e.app, &e.exe);
        per_prog.entry(k.clone()).or_insert_with(|| (shown_name(&e.app, &e.exe, lang), e.exe.to_string(), 0)).2 += n;
        let w = Stop::of(e.kind, &e.target);
        *per_what.entry(w.clone()).or_default() += n;
        *pair.entry((k, w)).or_default() += n;
        st.total += n;
        st.days[(DAYS - 1 - (today - pg_store::local_day(e.at))) as usize] += n;
    }
    let mut progs: Vec<(String, String, String, u32)> = per_prog.into_iter().map(|(k, (name, exe, n))| (k, name, exe, n)).collect();
    progs.sort_by(|a, b| b.3.cmp(&a.3).then(a.1.cmp(&b.1)));
    let mut whats: Vec<(Stop, u32)> = per_what.into_iter().collect();
    whats.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    st.bands = pair
        .into_iter()
        .filter_map(|((k, w), n)| Some((progs.iter().position(|p| p.0 == k)?, whats.iter().position(|x| x.0 == w)?, n)))
        .collect();
    st.bands.sort();
    st.progs = progs;
    st.whats = whats;
    st.lines = group(week, 60);
    st
}

/// Everything the pages show of the records (Summary), from the records and the settings alone, so that it can be
/// done beside the window
pub(crate) fn summarize(events: &[Event], settings: &Settings, today: i64, now: u64) -> Summary {
    // server names and connections are summed up per program instead of one line each
    // a blocked connection is news, told as "wanted to go online" whatever the server
    // the time zone's offset, looked up once for each hour of records
    let mut offsets: HashMap<u64, i64> = HashMap::new();
    let mut day_of = |at: u64| -> i64 {
        let off = *offsets.entry(at / 3600).or_insert_with(|| pg_store::utc_offset(at - at % 3600));
        (at as i64 + off).div_euclid(86_400)
    };
    let days: Vec<i64> = events.iter().map(|e| day_of(e.at)).collect();
    let todays: Vec<Event> = events
        .iter()
        .zip(&days)
        .filter(|(e, d)| (!matches!(e.kind, Kind::Lookup | Kind::Connect) || (e.kind == Kind::Connect && e.outcome == Outcome::Blocked)) && **d == today)
        .map(|(e, _)| e)
        // a chat program using its own chat records is summed up on its own page, not listed
        .filter(|e| !(matches!(e.kind, Kind::Open | Kind::Read | Kind::Write | Kind::Delete) && pg_core::own_data(&e.exe, &e.target)))
        .map(|e| if e.kind == Kind::Connect { Event { target: Text::default(), ..e.clone() } } else { e.clone() })
        .collect();
    let lines_today = group(&todays, 60);
    let mut m: HashMap<String, AppSum> = HashMap::new();
    let mut place_days: HashMap<String, [[u32; 3]; 7]> = HashMap::new();
    let mut place_progs: HashMap<String, HashMap<String, [u32; 3]>> = HashMap::new();
    for (e, &day) in events.iter().zip(&days) {
        let k = key_of(&e.app, &e.exe);
        let a = m.entry(k.clone()).or_insert_with(|| AppSum { key: k, name: shown_name(&e.app, &e.exe, settings.lang), exe: e.exe.to_string(), system: folded(&e.app, &e.exe), ..Default::default() });
        a.last = a.last.max(e.at);
        a.new |= e.first && day == today;
        let n = e.count.max(1);
        let own = matches!(e.kind, Kind::Open | Kind::Read | Kind::Write | Kind::Delete) && pg_core::own_data(&e.exe, &e.target);
        if let Some(d) = usize::try_from(day - (today - 6)).ok().filter(|d| *d < 7)
            && !own
            && !matches!(e.kind, Kind::Protected | Kind::Mask)
        {
            a.days[d] += n;
            // what it did, not what it was stopped from doing (that is listed apart)
            if let (Some(act), false, true) = (match e.kind { Kind::Open | Kind::Read => Some(0), Kind::Write => Some(1), Kind::Delete => Some(2), _ => None }, own, e.outcome != Outcome::Blocked) {
                let place = split_target(&e.target).0;
                place_days.entry(place.to_string()).or_insert([[0; 3]; 7])[d][act] += n;
                place_progs.entry(place.to_string()).or_default().entry(a.key.clone()).or_insert([0; 3])[act] += n;
            }
        }
        match (e.kind, e.outcome) {
            (Kind::Connect, Outcome::Blocked) => *a.blocked.entry((Kind::Connect, String::new())).or_default() += n,
            (_, Outcome::Blocked) => {
                let (place, file) = split_target(&e.target);
                *a.blocked.entry((e.kind, place.to_string())).or_default() += n;
                if let Some(f) = file {
                    a.blocked_files.entry((e.kind, place.to_string())).or_default().insert(f.to_string());
                }
            }
            (Kind::Clipboard, _) => {
                a.clip += n;
                a.clip_from.insert(e.target.clone());
            }
            (Kind::Lookup, _) => {
                a.lookups += n;
                *a.domains.entry(e.target.clone()).or_default() += n;
            }
            (Kind::Camera | Kind::Microphone | Kind::Location, _) => *a.devices.entry(e.kind).or_default() += n,
            (Kind::Autostart, _) => a.autostart.push(e.target.to_string()),
            (Kind::Protected | Kind::Mask, _) => a.protected += n,
            (Kind::Open | Kind::Read | Kind::Write | Kind::Delete, _) if pg_core::own_data(&e.exe, &e.target) => a.own += n,
            (Kind::Open | Kind::Read | Kind::Write | Kind::Delete, _) => {
                let (place, file) = split_target(&e.target);
                let s = a.files.entry((e.kind, place.to_string())).or_default();
                s.count += n;
                match file {
                    Some(_) if s.files.len() < MAX_FILES => {
                        s.files.insert(e.target.clone());
                    }
                    Some(_) => s.more = true,
                    None => s.more |= !s.files.is_empty(),
                }
            }
            (Kind::Connect, _) => *a.connects.entry(e.target.clone()).or_default() += n,
            (Kind::Keyboard, _) => a.keyboard += n,
            _ => {}
        }
    }
    // programs you set up but that have no records yet
    for r in &settings.apps {
        m.entry(r.exe.clone()).or_insert_with(|| AppSum { key: r.exe.clone(), name: if r.name.is_empty() { pg_win::describe(&r.exe) } else { r.name.clone() }, exe: r.exe.clone(), ..Default::default() });
    }
    let mut apps: Vec<AppSum> = m.into_values().collect();
    apps.sort_by(|a, b| b.last.cmp(&a.last).then(a.name.cmp(&b.name)));
    let stats = crate::data::stats::stats(events, now, today, settings.lang);
    let blocked = blocked_week(events, today);
    let stops = stops_of(&blocked, today, settings.lang);
    let mut uses: HashMap<(pg_win::Device, String), pg_win::DeviceUse> = HashMap::new();
    let mut device_events = vec![];
    let week_start = now.saturating_sub(7 * 86_400);
    // the last 24 hours by hour, for the overview: connections and server names are Flare's own pictures, a
    // blocked connection is a stop like any other
    let mut hourly: [(u32, Vec<f32>); 3] = std::array::from_fn(|_| (0, vec![0f32; 24]));
    // today's server names and connections: programs, names
    let mut net: [(HashSet<String>, HashSet<&str>); 2] = Default::default();
    for (e, &day) in events.iter().zip(&days) {
        if e.at + 86_400 > now && e.at <= now && e.kind != Kind::Lookup {
            let i = match e.outcome {
                Outcome::Seen if e.kind != Kind::Connect => Some(0),
                Outcome::Blocked => Some(1),
                Outcome::Masked if e.kind != Kind::Connect => Some(2),
                _ => None,
            };
            if let Some(i) = i {
                let h = ((now - e.at) / 3600).min(23) as usize;
                hourly[i].1[23 - h] += e.count.max(1) as f32;
                hourly[i].0 += e.count.max(1);
            }
        }
        if day == today && matches!(e.kind, Kind::Lookup | Kind::Connect) {
            let w = &mut net[(e.kind == Kind::Connect) as usize];
            w.0.insert(key_of(&e.app, &e.exe));
            w.1.insert(e.target.as_str());
        }
    }
    for e in events {
        let device = match e.kind {
            Kind::Camera => pg_win::Device::Camera,
            Kind::Microphone => pg_win::Device::Microphone,
            Kind::Location => pg_win::Device::Location,
            _ => continue,
        };
        // refused in a container: not a use (it is among what was stopped)
        if e.outcome == Outcome::Blocked {
            continue;
        }
        let k = key_of(&e.app, &e.exe);
        let u = uses.entry((device, k.clone())).or_insert_with(|| pg_win::DeviceUse { device, id: k, exe: e.exe.to_string(), name: shown_name(&e.app, &e.exe, settings.lang), start: 0, stop: 0 });
        if e.at > u.start {
            // when it stopped isn't known: the same moment stands for both
            (u.start, u.stop) = (e.at, e.at);
        }
        if e.at >= week_start {
            device_events.push((device, e.at, u.name.clone(), u.id.clone()));
        }
    }
    Summary { lines_today, apps, place_days, place_progs, stats, stops, blocked, device_uses: uses.into_values().collect(), device_events, hourly, hour: now / 3600, today_net: [(net[0].0.len(), net[0].1.len()), (net[1].0.len(), net[1].1.len())] }
}
