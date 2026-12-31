//! Flare's numbers: the five kinds of records, programs ranked, sites, the last hour, one program's week.

use crate::data::key_of;
use pg_core::{Event, Kind, Lang, Outcome, folded, shown_name};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Cat {
    Net,
    Files,
    Clip,
    Device,
    Start,
}

pub const CATS: [Cat; 5] = [Cat::Net, Cat::Files, Cat::Clip, Cat::Device, Cat::Start];

impl Cat {
    /// The kind of thing a record is about; None for PrismGuard's own records (protected and masked starts)
    pub fn of(k: Kind) -> Option<Cat> {
        Some(match k {
            Kind::Lookup | Kind::Connect => Cat::Net,
            Kind::Open | Kind::Read | Kind::Write | Kind::Delete => Cat::Files,
            Kind::Clipboard => Cat::Clip,
            Kind::Camera | Kind::Microphone | Kind::Location | Kind::Keyboard => Cat::Device,
            Kind::Autostart => Cat::Start,
            Kind::Start | Kind::Protected | Kind::Mask => return None,
        })
    }

    pub fn i(self) -> usize {
        self as usize
    }
}

/// One program's records of each kind
#[derive(Clone, Default, Debug)]
pub struct Rank {
    pub key: String,
    pub name: String,
    pub exe: String,
    pub per: [u32; 5],
    /// Different sites it reached
    pub sites: usize,
}

impl Rank {
    pub fn total(&self) -> u32 {
        self.per.iter().sum()
    }
}

/// A site (server names put together by their domain), how often it was reached and by which programs, most first
#[derive(Clone, Default, Debug)]
pub struct Site {
    pub name: String,
    pub count: u32,
    pub apps: Vec<(String, String, String, u32)>,
}

/// Who read the clipboard, and from which program the content came
#[derive(Clone, Default, Debug)]
pub struct ClipPair {
    pub from: String,
    pub key: String,
    pub name: String,
    pub exe: String,
    pub count: u32,
    pub last: u64,
}

/// The records of the last 7 days, summed up for the charts
#[derive(Clone, Debug)]
pub struct Stats {
    /// The minute (seconds since 1970 / 60) the newest of `live` is
    pub live_end: u64,
    /// The last 60 minutes, oldest first, by kind
    pub live: [[u32; 60]; 5],
    /// The local day of the first of the 7 days
    pub day0: i64,
    /// By kind, day (oldest first) and hour of the day
    pub heat: [[[u32; 24]; 7]; 5],
    pub today: [u32; 5],
    pub today_apps: [usize; 5],
    pub today_sites: usize,
    pub new_autostart: usize,
    /// Programs, most records first; Windows' own and unidentified programs count in the totals above, not here
    pub rank_today: Vec<Rank>,
    pub rank_week: Vec<Rank>,
    pub sites_today: Vec<Site>,
    pub sites_week: Vec<Site>,
    /// Program key → site: how often
    pub flows_today: Vec<(String, String, u32)>,
    pub flows_week: Vec<(String, String, u32)>,
    /// Program key → protected folder (by name) whose files it opened, changed or deleted: how often
    pub files_today: Vec<(String, String, u32)>,
    pub files_week: Vec<(String, String, u32)>,
    pub clips: Vec<ClipPair>,
    /// Chat programs using their own chat records (pg_core::own_data), left out of everything above: times today,
    /// times in the 7 days, and the programs' names
    pub own_today: u32,
    pub own_week: u32,
    pub own_names: Vec<String>,
}

impl Default for Stats {
    fn default() -> Stats {
        Stats {
            live_end: 0,
            live: [[0; 60]; 5],
            day0: 0,
            heat: [[[0; 24]; 7]; 5],
            today: [0; 5],
            today_apps: [0; 5],
            today_sites: 0,
            new_autostart: 0,
            rank_today: vec![],
            rank_week: vec![],
            sites_today: vec![],
            sites_week: vec![],
            flows_today: vec![],
            flows_week: vec![],
            files_today: vec![],
            files_week: vec![],
            clips: vec![],
            own_today: 0,
            own_week: 0,
            own_names: vec![],
        }
    }
}

/// The site a server name belongs to: its domain, so that cdn.news.example and news.example count as one. Two labels,
/// three under a country's com/net/org/edu/gov/ac/co (example.com.cn); addresses stay as they are
pub fn site_of(target: &str) -> String {
    let t = target.trim().trim_end_matches('.').to_lowercase();
    let host = match t.rsplit_once(':') {
        Some((h, p)) if !h.contains(':') && !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => h.to_string(),
        _ => t.clone(),
    };
    if host.parse::<std::net::IpAddr>().is_ok() || t.parse::<std::net::IpAddr>().is_ok() {
        return host;
    }
    let parts: Vec<&str> = host.split('.').filter(|p| !p.is_empty()).collect();
    let n = parts.len();
    if n <= 2 {
        return host;
    }
    let keep = if parts[n - 1].len() == 2 && matches!(parts[n - 2], "com" | "net" | "org" | "edu" | "gov" | "ac" | "co" | "or" | "ne" | "go") { 3 } else { 2 };
    parts[n - keep..].join(".")
}

pub fn stats(events: &[Event], now: u64, today: i64, lang: Lang) -> Stats {
    let mut s = Stats { live_end: now / 60, day0: today - 6, ..Default::default() };
    // the time zone's offset, looked up once for each hour of records instead of twice for each record
    let mut offsets: HashMap<u64, i64> = HashMap::new();
    let mut local = |at: u64| -> (i64, usize) {
        let off = *offsets.entry(at / 3600).or_insert_with(|| pg_store::utc_offset(at - at % 3600));
        let t = at as i64 + off;
        (t.div_euclid(86_400), (t.rem_euclid(86_400) / 3600) as usize)
    };
    // programs and sites by number, so that each record costs no new strings
    struct Prog {
        key: String,
        name: String,
        exe: String,
        listed: bool,
    }
    let mut prog_of: HashMap<(&str, &str), usize> = HashMap::new();
    let mut progs: Vec<Prog> = vec![];
    let mut site_of_target: HashMap<&str, usize> = HashMap::new();
    let mut site_by_name: HashMap<String, usize> = HashMap::new();
    let mut site_names: Vec<String> = vec![];
    let mut apps_today: [HashSet<usize>; 5] = Default::default();
    let mut sites_today_all: HashSet<usize> = HashSet::new();
    // [today, the 7 days]
    let mut per: [HashMap<usize, [u32; 5]>; 2] = Default::default();
    let mut reached: [HashMap<(usize, usize), u32>; 2] = Default::default();
    let mut place_idx: HashMap<&str, usize> = HashMap::new();
    let mut place_names: Vec<&str> = vec![];
    let mut touched: [HashMap<(usize, usize), u32>; 2] = Default::default();
    let mut clips: HashMap<(&str, usize), (u32, u64)> = HashMap::new();
    for e in events {
        let Some(cat) = Cat::of(e.kind) else { continue };
        let n = e.count.max(1);
        if cat == Cat::Files && pg_core::own_data(&e.exe, &e.target) {
            let (day, _) = local(e.at);
            if (0..7).contains(&(day - s.day0)) {
                s.own_week += n;
                if day == today {
                    s.own_today += n;
                }
                let name = shown_name(&e.app, &e.exe, lang);
                if !s.own_names.contains(&name) {
                    s.own_names.push(name);
                }
            }
            continue;
        }
        // a file or clipboard read the container stopped was only tried: Net counts it, Flare doesn't
        if e.outcome == Outcome::Blocked && matches!(cat, Cat::Files | Cat::Clip) {
            continue;
        }
        let ci = cat.i();
        let minute = e.at / 60;
        if minute <= s.live_end && s.live_end - minute < 60 {
            s.live[ci][59 - (s.live_end - minute) as usize] += n;
        }
        let (day, h) = local(e.at);
        let d = day - s.day0;
        if !(0..7).contains(&d) {
            continue;
        }
        s.heat[ci][d as usize][h.min(23)] += n;
        let p = *prog_of.entry((e.app.as_str(), e.exe.as_str())).or_insert_with(|| {
            progs.push(Prog { key: key_of(&e.app, &e.exe), name: shown_name(&e.app, &e.exe, lang), exe: e.exe.to_string(), listed: !folded(&e.app, &e.exe) });
            progs.len() - 1
        });
        let is_today = day == today;
        let site = (cat == Cat::Net && e.outcome != Outcome::Blocked && !e.target.is_empty()).then(|| {
            *site_of_target.entry(e.target.as_str()).or_insert_with(|| {
                let name = pg_core::shown_target(&site_of(&e.target), lang);
                let next = site_names.len();
                *site_by_name.entry(name.clone()).or_insert_with(|| {
                    site_names.push(name);
                    next
                })
            })
        });
        if is_today {
            s.today[ci] += n;
            apps_today[ci].insert(p);
            if cat == Cat::Start {
                s.new_autostart += 1;
            }
            if let Some(x) = site {
                sites_today_all.insert(x);
            }
        }
        // the protected folder whose files it used (what it was stopped from is Net's)
        let place = (cat == Cat::Files && e.outcome != Outcome::Blocked).then(|| {
            let name = pg_core::split_target(&e.target).0;
            let next = place_names.len();
            *place_idx.entry(name).or_insert_with(|| {
                place_names.push(name);
                next
            })
        });
        if e.kind == Kind::Clipboard && e.outcome != Outcome::Blocked && !e.target.is_empty() {
            let c = clips.entry((e.target.as_str(), p)).or_default();
            c.0 += n;
            c.1 = c.1.max(e.at);
        }
        // Windows' own and unidentified programs are in the totals above, not in the lists of programs
        if !progs[p].listed {
            continue;
        }
        for wi in [0, 1] {
            if wi == 0 && !is_today {
                continue;
            }
            per[wi].entry(p).or_default()[ci] += n;
            if let Some(x) = site {
                *reached[wi].entry((p, x)).or_default() += n;
            }
            if let Some(x) = place {
                *touched[wi].entry((p, x)).or_default() += n;
            }
        }
    }
    s.today_apps = std::array::from_fn(|i| apps_today[i].len());
    s.today_sites = sites_today_all.len();
    for wi in [0, 1] {
        let mut sites_of: HashMap<usize, usize> = HashMap::new();
        let mut by_site: HashMap<usize, (u32, Vec<(String, String, String, u32)>)> = HashMap::new();
        let mut flows = vec![];
        for (&(p, x), &n) in &reached[wi] {
            *sites_of.entry(p).or_default() += 1;
            let pr = &progs[p];
            let st = by_site.entry(x).or_default();
            st.0 += n;
            st.1.push((pr.key.clone(), pr.name.clone(), pr.exe.clone(), n));
            flows.push((pr.key.clone(), site_names[x].clone(), n));
        }
        let mut ranks: Vec<Rank> = per[wi].iter().map(|(&p, v)| Rank { key: progs[p].key.clone(), name: progs[p].name.clone(), exe: progs[p].exe.clone(), per: *v, sites: sites_of.get(&p).copied().unwrap_or(0) }).collect();
        ranks.sort_by(|a, b| b.total().cmp(&a.total()).then(a.name.cmp(&b.name)));
        ranks.truncate(60);
        let mut sites: Vec<Site> = by_site
            .into_iter()
            .map(|(x, (count, mut apps))| {
                apps.sort_by_key(|a| std::cmp::Reverse(a.3));
                Site { name: site_names[x].clone(), count, apps }
            })
            .collect();
        sites.sort_by(|a, b| b.count.cmp(&a.count).then(a.name.cmp(&b.name)));
        sites.truncate(200);
        let files: Vec<(String, String, u32)> = touched[wi].iter().map(|(&(p, x), &n)| (progs[p].key.clone(), place_names[x].to_string(), n)).collect();
        if wi == 0 {
            (s.rank_today, s.sites_today, s.flows_today, s.files_today) = (ranks, sites, flows, files);
        } else {
            (s.rank_week, s.sites_week, s.flows_week, s.files_week) = (ranks, sites, flows, files);
        }
    }
    let mut cl: Vec<ClipPair> = clips.into_iter().map(|((from, p), (count, last))| ClipPair { from: from.to_string(), key: progs[p].key.clone(), name: progs[p].name.clone(), exe: progs[p].exe.clone(), count, last }).collect();
    cl.sort_by_key(|p| std::cmp::Reverse(p.last));
    s.clips = cl;
    s
}

/// One program's last 7 days, for the charts on its page; a chat program using its own chat records is left out
#[derive(Default)]
pub struct AppStats {
    pub day0: i64,
    pub total: u32,
    pub cats: [u32; 5],
    /// Day (0 = six days ago) × kind
    pub days: [[u32; 5]; 7],
    pub hours: [u32; 24],
    /// The sites it reached most, and how many in all
    pub sites: Vec<(String, u32)>,
    pub site_count: usize,
    /// Protected folders whose files it touched
    pub places: Vec<(String, u32)>,
}

pub fn app_stats(events: &[Event], key: &str, today: i64) -> AppStats {
    let mut s = AppStats { day0: today - 6, ..Default::default() };
    let mut offsets: HashMap<u64, i64> = HashMap::new();
    let mut sites: HashMap<String, u32> = HashMap::new();
    let mut places: HashMap<String, u32> = HashMap::new();
    for e in events {
        let Some(cat) = Cat::of(e.kind) else { continue };
        if !crate::data::is_key(&e.app, &e.exe, key) || cat == Cat::Files && pg_core::own_data(&e.exe, &e.target) {
            continue;
        }
        let off = *offsets.entry(e.at / 3600).or_insert_with(|| pg_store::utc_offset(e.at - e.at % 3600));
        let t = e.at as i64 + off;
        let d = t.div_euclid(86_400) - s.day0;
        if !(0..7).contains(&d) {
            continue;
        }
        let h = (t.rem_euclid(86_400) / 3600) as usize;
        let n = e.count.max(1);
        s.total += n;
        s.cats[cat.i()] += n;
        s.days[d as usize][cat.i()] += n;
        s.hours[h.min(23)] += n;
        match e.kind {
            Kind::Lookup | Kind::Connect if e.outcome != Outcome::Blocked && !e.target.is_empty() => *sites.entry(site_of(&e.target)).or_default() += n,
            Kind::Open | Kind::Read | Kind::Write | Kind::Delete => *places.entry(pg_core::split_target(&e.target).0.to_string()).or_default() += n,
            _ => {}
        }
    }
    let mut sites: Vec<(String, u32)> = sites.into_iter().collect();
    sites.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    s.site_count = sites.len();
    sites.truncate(5);
    s.sites = sites;
    let mut places: Vec<(String, u32)> = places.into_iter().collect();
    places.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    places.truncate(6);
    s.places = places;
    s
}

#[cfg(test)]
mod tests {
    // not `super::*`: GPUI's own `test` attribute would come in with it
    use super::{Cat, site_of, stats};
    use pg_core::{Event, Kind, Lang, Outcome};

    #[test]
    fn sites_put_names_together() {
        assert_eq!(site_of("cdn.news.example"), "news.example");
        assert_eq!(site_of("news.example."), "news.example");
        assert_eq!(site_of("a.b.example.com.cn"), "example.com.cn");
        assert_eq!(site_of("WWW.Example.CO.UK"), "example.co.uk");
        assert_eq!(site_of("192.0.2.7"), "192.0.2.7");
        assert_eq!(site_of("192.0.2.7:443"), "192.0.2.7");
        assert_eq!(site_of("2001:db8::1"), "2001:db8::1");
        assert_eq!(site_of("localhost"), "localhost");
    }

    #[test]
    fn records_are_summed_by_kind_program_and_hour() {
        // half a minute into a minute, so that the record 30 s ago is in the newest minute
        let now = 1_800_000_030;
        let today = pg_store::local_day(now);
        let e = |ago: u64, app: &str, kind, target: &str| Event { at: now - ago, app: app.into(), exe: format!(r"C:\Program Files\{app}\{app}.exe").into(), kind, target: target.into(), outcome: Outcome::Seen, first: false, count: 1 };
        let ev = vec![
            e(30, "甲", Kind::Lookup, "a.news.example"),
            e(90, "甲", Kind::Lookup, "b.news.example"),
            e(150, "甲", Kind::Lookup, "news.example"),
            e(100, "乙", Kind::Lookup, "video.example"),
            e(120, "乙", Kind::Clipboard, "甲"),
            e(9 * 86_400, "乙", Kind::Lookup, "old.example"),
            e(200, "丙", Kind::Protected, ""),
        ];
        let s = stats(&ev, now, today, Lang::Zh);
        assert_eq!(s.live[Cat::Net.i()][59], 1);
        assert_eq!(s.live[Cat::Net.i()].iter().sum::<u32>(), 4);
        assert_eq!(s.live[Cat::Clip.i()].iter().sum::<u32>(), 1);
        let week: u32 = s.heat.iter().flatten().flatten().sum();
        assert_eq!(week, 5, "the 9-day-old record and PrismGuard's own are left out");
        assert_eq!(s.rank_week[0].name, "甲");
        assert_eq!(s.rank_week[0].sites, 1);
        assert_eq!(s.sites_week[0].name, "news.example");
        assert_eq!(s.sites_week[0].count, 3);
        assert_eq!(s.clips.len(), 1);
        assert_eq!(s.clips[0].from, "甲");
    }
}
