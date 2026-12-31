//! The records as the window has them: read from the tray program and the service, put right, summed up beside
//! the window, and the settings.

pub(crate) mod stats;
pub(crate) mod summary;
pub(crate) mod sums;

use crate::data::summary::summarize;
use crate::data::sums::{AppSum, Stops};
use pg_core::*;
use pg_store::Store;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

pub fn key_of(app: &str, exe: &str) -> String {
    if exe.is_empty() { app.to_lowercase() } else { exe.to_lowercase() }
}

/// Whether `key_of(app, exe) == key`, without making a string: a program's page goes through all the records
pub fn is_key(app: &str, exe: &str, key: &str) -> bool {
    let s = if exe.is_empty() { app } else { exe };
    // most paths are plain letters: compare them as they are, lower-cased
    if s.len() == key.len() && s.bytes().zip(key.bytes()).all(|(a, b)| a.to_ascii_lowercase() == b) {
        return true;
    }
    !s.is_ascii() && s.chars().flat_map(char::to_lowercase).eq(key.chars())
}

/// Every text of the records in memory, once: they are mostly the same programs, files and servers
static TEXTS: Mutex<Option<Pool>> = Mutex::new(None);

/// Records as they are taken into memory: commands tried as paths left out, those of a day that is over put together by
/// the hour (as the files are later: Store::pack), and equal texts shared
pub fn taken(v: Vec<Event>, over: bool) -> Vec<Event> {
    let mut v = if over {
        packed(v)
    } else {
        v.into_iter().filter(|e| !(e.kind.is_file() && split_target(&e.target).1.is_some_and(not_a_file))).collect()
    };
    TEXTS.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert_default().share(&mut v);
    v
}

pub struct Data {
    pub store: Option<Store>,
    pub error: Option<String>,
    pub settings: Settings,
    /// Settings were never saved before this window opened
    pub fresh: bool,
    /// Shared with the summing that runs beside the window (Summary); changed in place when nothing else holds it
    pub events: Arc<Vec<Event>>,
    offsets: HashMap<(Shelf, i64), u64>,
    pub today: i64,
    pub lines_today: Vec<Line>,
    pub apps: Vec<AppSum>,
    pub agent: bool,
    pub status: HashMap<String, String>,
    pub demo: bool,
    /// Server-name records arrive all the time while you browse; they are summed up at most every 5 seconds
    lookups_waiting: bool,
    pub rebuilt: std::time::Instant,
    /// PrismGuardService, as last heard
    pub svc: crate::service::State,
    pub svc_status: serde_json::Value,
    pub svc_places: Vec<Place>,
    pub svc_refused: Vec<String>,
    pub svc_events: u64,
    pub svc_lost: u64,
    pub svc_blocks: Vec<crate::service::Block>,
    pub svc_other_blocks: u64,
    /// Always-protected programs: what Windows hands to PrismGuardRun (Image File Execution Options), lower-case paths
    pub guarded: Vec<String>,
    /// The service as Windows' service manager sees it, and whether its copy in Program Files is older than this one's
    pub svc_info: pg_win::svc::Info,
    pub svc_outdated: bool,
    /// The always-protected programs' PrismGuardRun in Program Files is older than the one beside this window
    pub run_outdated: bool,
    system_read: Option<std::time::Instant>,
    /// settings.bin as last read or written here: the tray program writes it too (its Flare switch)
    stamp: Option<(std::time::SystemTime, u64)>,
    /// The records of the last 7 days summed up for Flare's pictures
    pub stats: crate::data::stats::Stats,
    /// The latest recorded use of each device by each program in the last 7 days (the agent sees them as they
    /// happen); Windows' own record is read apart and put together with these
    pub device_uses: Vec<pg_win::DeviceUse>,
    /// Every recorded use of a device in the last 7 days: device, when, the program's name and key
    pub device_events: Vec<(pg_win::Device, u64, String, String)>,
    /// Each protected folder's files on each of the last 7 days: opened, changed, deleted (chat programs' own
    /// chat records left out)
    pub place_days: HashMap<String, [[u32; 3]; 7]>,
    /// The same by program: folder → program key → opened, changed, deleted
    pub place_progs: HashMap<String, HashMap<String, [u32; 3]>>,
    /// What was stopped in the last 7 days, for Net's page; the stops themselves, oldest first
    pub stops: Stops,
    pub blocked: Vec<Event>,
    /// The last 24 hours by hour (oldest first) and in all, for the overview: seen, stopped, masked
    pub hourly: [(u32, Vec<f32>); 3],
    /// The hour (seconds since 1970 / 3600) `hourly` ends with
    pub hour: u64,
    /// Today: programs that looked up server names and how many names; programs that connected and to how many servers
    pub today_net: [(usize, usize); 2],
    /// The records are being summed up beside the window
    pub summing: bool,
    /// The folders PrismGuard allowed programs by itself (pg_core::Learned), as last read
    pub learned: pg_core::Learned,
    /// Folders all users share that contained programs were refused and only an administrator can open to them:
    /// (program's path, folder)
    pub shared_need: Vec<(String, String)>,
    /// The names each program's own folders go by (pg_win::own_names_of reads its version information)
    names_of: HashMap<String, Vec<String>>,
    /// The records of programs Flare leaves alone (Settings::is_trusted), set aside: back when you watch one again
    pub aside: Vec<Event>,
    /// Whether each program is left alone, for the trusted lists below
    trust_cache: HashMap<String, bool>,
    trust_key: (Vec<String>, Vec<String>),
}

/// What the records come to: everything the pages show of them. Summed up beside the window (`Data::begin`,
/// `Job::run`) so that a busy week never holds up drawing, then taken in at once (`Data::apply`).
pub struct Summary {
    lines_today: Vec<Line>,
    apps: Vec<AppSum>,
    place_days: HashMap<String, [[u32; 3]; 7]>,
    place_progs: HashMap<String, HashMap<String, [u32; 3]>>,
    stats: crate::data::stats::Stats,
    stops: Stops,
    blocked: Vec<Event>,
    device_uses: Vec<pg_win::DeviceUse>,
    device_events: Vec<(pg_win::Device, u64, String, String)>,
    hourly: [(u32, Vec<f32>); 3],
    hour: u64,
    today_net: [(usize, usize); 2],
}

/// The records and settings to sum up, away from the window
pub struct Job {
    events: Arc<Vec<Event>>,
    settings: Settings,
    today: i64,
}

impl Job {
    pub fn run(self) -> Summary {
        summarize(&self.events, &self.settings, self.today, pg_store::now())
    }
}

pub const DAYS: i64 = 7;

impl Data {
    pub fn load() -> Data {
        let (store, error) = match Store::open() {
            Ok(s) => (Some(s), None),
            Err(e) => (None, Some(e.to_string())),
        };
        let fresh = store.as_ref().is_some_and(|s| s.load_blob("settings").is_none());
        let mut settings = store.as_ref().map(Store::settings).unwrap_or_default();
        // the first time: the language Windows is shown in
        if fresh {
            settings.lang = pg_win::ui_lang();
        }
        let mut d = Data { store, error, settings, fresh, events: Arc::new(vec![]), offsets: HashMap::new(), today: pg_store::today(), lines_today: vec![], apps: vec![], agent: false, status: HashMap::new(), demo: false, lookups_waiting: false, rebuilt: std::time::Instant::now(), svc: Default::default(), svc_status: Default::default(), svc_places: vec![], svc_refused: vec![], svc_events: 0, svc_lost: 0, svc_blocks: vec![], svc_other_blocks: 0, guarded: vec![], svc_info: Default::default(), svc_outdated: false, run_outdated: false, system_read: None, stamp: None, stats: Default::default(), device_uses: vec![], device_events: vec![], place_days: HashMap::new(), place_progs: HashMap::new(), stops: Default::default(), blocked: vec![], hourly: Default::default(), hour: 0, today_net: [(0, 0); 2], summing: false, learned: Default::default(), shared_need: vec![], names_of: HashMap::new(), aside: vec![], trust_cache: HashMap::new(), trust_key: Default::default() };
        d.stamp = d.read_stamp();
        d.read_system(true);
        crate::service::want(&d.settings.places);
        d.want_follow();
        crate::service::start(DAYS);
        d.read_new(true);
        d.check_agent();
        d.rebuild();
        d
    }

    /// Made-up records for showing the window without touching any real record
    pub fn demo(events: Vec<Event>) -> Data {
        let mut d = Data { store: None, error: None, settings: Settings::default(), fresh: false, events: Arc::new(events), offsets: HashMap::new(), today: 0, lines_today: vec![], apps: vec![], agent: true, status: HashMap::new(), demo: true, lookups_waiting: false, rebuilt: std::time::Instant::now(), svc: crate::service::State::Running, svc_status: Default::default(), svc_places: vec![], svc_refused: vec![], svc_events: 0, svc_lost: 0, svc_blocks: vec![], svc_other_blocks: 0, guarded: vec![], svc_info: pg_win::svc::Info { state: pg_win::svc::Svc::Running, exe: String::new(), auto: true }, svc_outdated: false, run_outdated: false, system_read: None, stamp: None, stats: Default::default(), device_uses: vec![], device_events: vec![], place_days: HashMap::new(), place_progs: HashMap::new(), stops: Default::default(), blocked: vec![], hourly: Default::default(), hour: 0, today_net: [(0, 0); 2], summing: false, learned: Default::default(), shared_need: vec![], names_of: HashMap::new(), aside: vec![], trust_cache: HashMap::new(), trust_key: Default::default() };
        d.today = d.events.iter().map(|e| pg_store::local_day(e.at)).max().unwrap_or(0);
        d.status.insert("dns".into(), "etw".into());
        // made-up decisions, so that the Net and Rules pages show something
        d.settings.places = vec![Place::new("照片", r"D:\示例\照片"), Place::new("工作文档", r"D:\示例\工作"), Place::new("SSH 密钥", r"D:\示例\.ssh")];
        d.settings.set_follow(r"C:\Program Files\示例助手\示例助手.exe", true);
        let disk = r"C:\Program Files\示例网盘\示例网盘.exe";
        let r = d.settings.app_mut(disk, "示例网盘");
        r.contained = true;
        r.grants = vec![r"D:\示例\网盘同步".into()];
        let reader = d.settings.app_mut(r"C:\Program Files\示例阅读器\示例阅读器.exe", "示例阅读器");
        reader.mask_folders = true;
        d.rebuild();
        d
    }

    /// Reads what was added to the files since last time; `all` looks at every day kept, otherwise only today.
    /// True when something other than server names came in.
    fn read_new(&mut self, all: bool) -> bool {
        let Some(store) = &self.store else { return false };
        let mut got = false;
        let mut news = false;
        let first = if all { self.today - DAYS + 1 } else { self.today };
        for day in first..=self.today {
            for shelf in Shelf::ALL {
                let path = store.dir().join(shelf.file(day));
                let Ok(meta) = std::fs::metadata(&path) else { continue };
                let at = self.offsets.get(&(shelf, day)).copied().unwrap_or(0);
                if meta.len() > at {
                    let (v, next) = store.read_from(shelf, day, at);
                    let v = taken(v, day < self.today);
                    got |= !v.is_empty();
                    news |= v.iter().any(|e| e.kind != Kind::Lookup);
                    self.lookups_waiting |= v.iter().any(|e| e.kind == Kind::Lookup);
                    Arc::make_mut(&mut self.events).extend(v);
                    self.offsets.insert((shelf, day), next);
                }
            }
        }
        if got {
            let ev = Arc::make_mut(&mut self.events);
            ev.sort_by_key(|e| e.at);
            if all {
                ev.shrink_to_fit();
            }
        }
        news
    }

    fn check_agent(&mut self) -> bool {
        let running = crate::sys::agent_running();
        let status: HashMap<String, String> = self
            .store
            .as_ref()
            .and_then(|s| std::fs::read_to_string(s.dir().join("agent.status")).ok())
            .map(|t| t.lines().filter_map(|l| l.split_once(' ')).map(|(k, v)| (k.to_string(), v.to_string())).collect())
            .unwrap_or_default();
        let changed = running != self.agent || status != self.status;
        self.agent = running;
        self.status = status;
        changed
    }

    /// Takes what the service sent since last time; true when something on screen should change
    fn from_service(&mut self) -> bool {
        let mut g = crate::service::SHARED.lock().unwrap_or_else(|p| p.into_inner());
        let news = std::mem::take(&mut g.news);
        let mut changed = self.svc != g.state || self.svc_status != g.status || self.svc_places != g.places || self.svc_refused != g.refused || self.svc_lost != g.lost || self.svc_blocks != g.blocks || self.svc_other_blocks != g.other_blocks;
        self.svc_blocks = g.blocks.clone();
        self.svc_other_blocks = g.other_blocks;
        self.svc = g.state.clone();
        self.svc_status = g.status.clone();
        self.svc_places = g.places.clone();
        self.svc_refused = g.refused.clone();
        self.svc_events = g.events;
        self.svc_lost = g.lost;
        drop(g);
        if !news.is_empty() {
            changed |= news.iter().any(|e| !matches!(e.kind, Kind::Lookup | Kind::Connect) || e.outcome == Outcome::Blocked);
            self.lookups_waiting |= news.iter().any(|e| matches!(e.kind, Kind::Lookup | Kind::Connect));
            let ev = Arc::make_mut(&mut self.events);
            // the first time all of the week comes at once
            let week = news.len() > ev.len();
            ev.extend(news);
            ev.sort_by_key(|e| e.at);
            if week {
                ev.shrink_to_fit();
            }
        }
        changed
    }

    /// Reads what Windows keeps about PrismGuard's system part: the always-protected programs and the service. `files`:
    /// also compares the copies in Program Files with the ones beside this window (after a change, and at the start).
    pub fn read_system(&mut self, files: bool) -> bool {
        self.system_read = Some(std::time::Instant::now());
        let mut guarded: Vec<String> = pg_win::ifeo::entries().into_iter().map(|e| e.exe.to_lowercase()).collect();
        guarded.sort();
        guarded.dedup();
        let info = pg_win::svc::info(crate::service::SERVICE);
        let mut changed = guarded != self.guarded || info != self.svc_info;
        self.guarded = guarded;
        self.svc_info = info;
        if files {
            let (s, r) = (self.svc_info.state != pg_win::svc::Svc::Absent && crate::sys::outdated("PrismGuardService.exe"), !self.guarded.is_empty() && crate::sys::RUN_FILES.iter().any(|f| crate::sys::outdated(f)));
            changed |= s != self.svc_outdated || r != self.run_outdated;
            (self.svc_outdated, self.run_outdated) = (s, r);
        }
        changed
    }

    pub fn is_guarded(&self, exe: &str) -> bool {
        if self.demo {
            return self.settings.app(exe).is_some_and(|r| r.always);
        }
        self.guarded.iter().any(|g| g.eq_ignore_ascii_case(exe))
    }

    /// Called when the agent or the service has news, and every 2 seconds: whether something on screen should change
    /// at once, and whether the records should be summed up again (begin)
    pub fn refresh(&mut self) -> (bool, bool) {
        if self.demo {
            // made-up records keep coming in, so that the pictures move as they do with real ones
            let now = pg_store::now();
            let r = now.wrapping_mul(2_654_435_761) >> 7;
            let e = |app: &str, kind, target: &str| Event { at: now, app: app.into(), exe: format!(r"C:\Program Files\{app}\{app}.exe").into(), kind, target: target.into(), outcome: Outcome::Seen, first: false, count: 1 };
            for i in 0..(r % 4) {
                let (app, sites) = crate::demo::SAMPLE_SITES[((r >> 3) + i) as usize % 3];
                Arc::make_mut(&mut self.events).push(e(app, Kind::Lookup, sites[((r >> 5) + i) as usize % sites.len()]));
            }
            if r.is_multiple_of(11) {
                Arc::make_mut(&mut self.events).push(e("示例网盘", Kind::Open, &pg_core::file_target("照片", "IMG_2042.jpg")));
            }
            return (false, true);
        }
        let mut changed = self.check_agent();
        // the settings, when someone else (the tray program) changed them
        let stamp = self.read_stamp();
        if stamp != self.stamp {
            self.stamp = stamp;
            if let Some(s) = &self.store {
                let now = s.settings();
                if now != self.settings {
                    self.settings = now;
                    changed = true;
                }
            }
        }
        if self.system_read.is_none_or(|t| t.elapsed().as_secs() >= 3) {
            changed |= self.read_system(false);
        }
        changed |= self.from_service();
        let today = pg_store::today();
        if today != self.today {
            self.today = today;
            let first = today - DAYS + 1;
            let (mut before, now): (Vec<Event>, Vec<Event>) = self.events.iter().filter(|e| pg_store::local_day(e.at) >= first).cloned().partition(|e| pg_store::local_day(e.at) < today);
            before = taken(before, true);
            before.extend(now);
            self.events = Arc::new(before);
            self.aside.retain(|e| pg_store::local_day(e.at) >= first);
            if let Some(p) = TEXTS.lock().unwrap_or_else(|p| p.into_inner()).as_mut() {
                p.sweep();
            }
            changed = true;
        }
        let news = self.read_new(false);
        // the overview's last 24 hours move on by the hour
        let hour = pg_store::now() / 3600 != self.hour;
        (changed, news || changed || hour || (self.lookups_waiting && self.rebuilt.elapsed().as_secs() >= 5))
    }

    /// Puts the records right before they are summed up.
    ///
    /// A file in a protected folder that the container refused a program (PrismGuardRun names it) was only tried:
    /// the service sees every attempt to open a file, not whether Windows allowed it, so its records of those
    /// attempts that day are left out; the refusal is a record of its own.
    ///
    /// A chat program's records of the folder holding its chat history without a file name (past the first files
    /// of a burst the service only counts) are its own chat records: in its container its chat folder is all it can
    /// open there, and hundreds of files a minute in it are its message database and cache. They are named so, and
    /// then summed up apart like the rest of its chat records.
    fn tidy(&mut self) {
        let file_kind = |k: Kind| matches!(k, Kind::Open | Kind::Read | Kind::Write | Kind::Delete);
        let norm = |f: &str| f.replace('/', "\\").trim_end_matches('\\').to_lowercase();
        // programs Flare leaves alone: their records go aside (and come back when the lists change)
        let key = (self.settings.trusted.clone(), self.settings.trust_off.clone());
        if self.trust_key != key {
            self.trust_key = key;
            self.trust_cache.clear();
            let back = std::mem::take(&mut self.aside);
            if !back.is_empty() {
                let ev = Arc::make_mut(&mut self.events);
                ev.extend(back);
                ev.sort_by_key(|e| e.at);
            }
        }
        let (settings, cache) = (&self.settings, &mut self.trust_cache);
        let mut trusted = |exe: &str| match cache.get(exe) {
            Some(t) => *t,
            None => *cache.entry(exe.to_string()).or_insert_with(|| settings.is_trusted(exe)),
        };
        if self.events.iter().any(|e| trusted(&e.exe)) {
            let mut aside = vec![];
            Arc::make_mut(&mut self.events).retain(|e| {
                let t = trusted(&e.exe);
                if t {
                    aside.push(e.clone());
                }
                !t
            });
            self.aside.extend(aside);
        }
        // a folder's desktop.ini is read through Windows' shell all the time and is no secret: not counted at all
        Arc::make_mut(&mut self.events).retain(|e| {
            let (p, f) = split_target(&e.target);
            !(file_kind(e.kind) && pg_core::desktop_ini(f.unwrap_or(p)))
        });
        let refused: HashSet<(String, i64, String, String)> = self
            .events
            .iter()
            .filter(|e| e.outcome == Outcome::Blocked && file_kind(e.kind))
            .filter_map(|e| {
                let (p, f) = split_target(&e.target);
                f.map(|f| (e.exe.to_lowercase(), pg_store::local_day(e.at), p.to_string(), norm(f)))
            })
            .collect();
        if !refused.is_empty() {
            Arc::make_mut(&mut self.events).retain(|e| {
                let (p, f) = split_target(&e.target);
                !(e.outcome == Outcome::Seen && file_kind(e.kind) && f.is_some_and(|f| refused.contains(&(e.exe.to_lowercase(), pg_store::local_day(e.at), p.to_string(), norm(f)))))
            });
        }
        if self.demo {
            return;
        }
        // what each refusal is (pg_core::classify_refusal): the program's own folders are allowed from its next start
        // and not shown, Windows' shell working inside it is not shown, folders all users share are offered apart
        // (they need an administrator); also for records made before PrismGuardRun told these apart
        let profile = std::env::var("USERPROFILE").unwrap_or_default();
        let shared = pg_win::shared_read_all();
        let roots = pg_win::roots();
        let mut learned = self.store.as_ref().and_then(|st| st.load_blob(pg_core::LEARNED)).map(|b| pg_core::Learned::from_text(&String::from_utf8_lossy(&b))).unwrap_or_default();
        let mut learned_new = false;
        let mut shared_need: Vec<(String, String)> = vec![];
        let mut allowed_of: HashMap<String, Vec<String>> = HashMap::new();
        let names_of = &mut self.names_of;
        let (places, apps) = (&self.settings.places, &self.settings.apps);
        Arc::make_mut(&mut self.events).retain(|e| {
            if e.outcome != Outcome::Blocked || !file_kind(e.kind) {
                return true;
            }
            let (p, f) = split_target(&e.target);
            let base = if let Some(rest) = p.strip_prefix('~') {
                format!("{profile}{rest}")
            } else if let Some(k) = places.iter().find(|k| k.name == p) {
                k.path.clone()
            } else if p.as_bytes().get(1) == Some(&b':') {
                p.to_string()
            } else {
                return true;
            };
            let path = match f {
                Some(f) if !f.is_empty() => format!("{}\\{}", base.trim_end_matches('\\'), f.trim_end_matches('\\')),
                _ => base,
            };
            let key = e.exe.to_lowercase();
            let allowed = allowed_of.entry(key.clone()).or_insert_with(|| {
                let mut v: Vec<String> = apps.iter().find(|r| r.exe.eq_ignore_ascii_case(&e.exe)).map(|r| r.grants.clone()).unwrap_or_default();
                v.extend(pg_win::own_settings(&e.exe));
                v.extend(pg_win::own_elsewhere(&e.exe).into_iter().map(|x| x.0));
                v.extend(std::path::Path::new(e.exe.as_str()).parent().map(|d| d.to_string_lossy().into_owned()));
                v.extend(learned.of(&e.exe));
                v.extend(pg_win::acl::libraries(&v));
                v
            });
            let names = names_of.entry(key).or_insert_with(|| pg_win::own_names_of(&e.exe));
            match pg_core::classify_refusal(&path, names, allowed, places, &shared, &roots) {
                pg_core::Refusal::News => true,
                pg_core::Refusal::Nothing | pg_core::Refusal::Shell => false,
                pg_core::Refusal::Own(d) => {
                    if pg_win::learnable(&d, places) && learned.add(&e.exe, &d) {
                        learned_new = true;
                        allowed.push(d);
                    }
                    false
                }
                pg_core::Refusal::Shared(d) => {
                    if !shared_need.iter().any(|x| x.0.eq_ignore_ascii_case(&e.exe) && x.1.eq_ignore_ascii_case(&d)) {
                        shared_need.push((e.exe.to_string(), d));
                    }
                    false
                }
            }
        });
        if learned_new && let Some(st) = &self.store {
            let _ = st.save_blob(pg_core::LEARNED, learned.to_text().as_bytes());
        }
        // a folder opened since (by an administrator) is no longer asked for
        let sid = pg_win::acl::capability_sid();
        shared_need.retain(|(_, d)| sid.as_ref().is_none_or(|sid| !pg_win::acl::has(d, sid)));
        self.learned = learned;
        self.shared_need = shared_need;
        let docs_dir = pg_win::documents();
        let docs_path = norm(&docs_dir.to_string_lossy());
        let Some(docs) = self.settings.places.iter().find(|p| p.path == docs_path).map(|p| p.name.clone()) else { return };
        let mut chat_folder: HashMap<String, Option<Text>> = HashMap::new();
        for e in Arc::make_mut(&mut self.events).iter_mut().filter(|e| e.outcome == Outcome::Seen && file_kind(e.kind) && e.target == docs) {
            let names = pg_core::chat_folders(&e.exe);
            if names.is_empty() {
                continue;
            }
            let f = chat_folder.entry(e.exe.to_lowercase()).or_insert_with(|| names.iter().find(|n| docs_dir.join(n).is_dir()).or(names.first()).map(|n| file_target(&docs, &format!("{n}\\")).into()));
            if let Some(f) = f {
                e.target = f.clone();
            }
        }
    }

    /// Sums up the records at once (at the start, and after something you did)
    pub fn rebuild(&mut self) {
        self.tidy();
        let s = summarize(&self.events, &self.settings, self.today, pg_store::now());
        self.apply(s);
    }

    /// What to sum up beside the window: the records put right (tidy) and the settings, as they are now
    pub fn begin(&mut self) -> Job {
        self.tidy();
        self.lookups_waiting = false;
        self.summing = true;
        Job { events: self.events.clone(), settings: self.settings.clone(), today: self.today }
    }

    /// Takes in what the records came to
    pub fn apply(&mut self, s: Summary) {
        self.lookups_waiting = false;
        self.summing = false;
        self.rebuilt = std::time::Instant::now();
        (self.lines_today, self.apps, self.place_days, self.place_progs, self.stats, self.stops, self.blocked) = (s.lines_today, s.apps, s.place_days, s.place_progs, s.stats, s.stops, s.blocked);
        (self.device_uses, self.device_events, self.hourly, self.hour, self.today_net) = (s.device_uses, s.device_events, s.hourly, s.hour, s.today_net);
    }

    /// This program is cut off the network for the whole computer (by you)
    pub fn blocked_net(&self, exe: &str) -> Option<&crate::service::Block> {
        self.svc_blocks.iter().find(|b| b.path.eq_ignore_ascii_case(exe))
    }

    fn read_stamp(&self) -> Option<(std::time::SystemTime, u64)> {
        let m = std::fs::metadata(self.store.as_ref()?.dir().join("settings.bin")).ok()?;
        Some((m.modified().ok()?, m.len()))
    }

    /// Services PrismGuard switched from starting by themselves to manual, so that they can be switched back (they
    /// no longer show among the services that start by themselves); kept sealed like the settings
    pub fn services_off(&self) -> Vec<String> {
        self.store.as_ref().and_then(|s| s.load_blob("services-off")).map(|b| String::from_utf8_lossy(&b).lines().filter(|l| !l.is_empty()).map(String::from).collect()).unwrap_or_default()
    }

    pub fn set_service_off(&mut self, name: &str, off: bool) {
        let mut v = self.services_off();
        v.retain(|n| !n.eq_ignore_ascii_case(name));
        if off {
            v.push(name.to_string());
        }
        if let Some(s) = &self.store
            && let Err(e) = s.save_blob("services-off", v.join("\n").as_bytes())
        {
            self.error = Some(e.to_string());
        }
    }

    pub fn app(&self, key: &str) -> Option<&AppSum> {
        self.apps.iter().find(|a| a.key == key)
    }

    pub fn save(&mut self) {
        if let Some(s) = &self.store {
            if let Err(e) = s.save_settings(&self.settings) {
                self.error = Some(e.to_string());
            }
            self.stamp = self.read_stamp();
            self.fresh = false;
            crate::service::want(&self.settings.places);
            self.want_follow();
        }
        self.rebuild();
    }

    /// Tells the service which programs to follow everywhere, and what to call the files outside the protected folders
    fn want_follow(&self) {
        let l = self.settings.lang;
        let name = if l == pg_core::Lang::Zh { "其他位置".to_string() } else { pg_core::i18n::te_in(l, "Other places") };
        crate::service::want_follow(self.settings.followed(), name);
    }

    /// Deletes every record of this computer's PrismGuard (yours: what the tray program and PrismGuardRun wrote, and
    /// what the tray program noted as seen before); the settings, your rules and the key stay. The tray program is
    /// stopped meanwhile, so that it doesn't write back what it had noted. The service's records are deleted apart,
    /// by an administrator (crate::service::forget).
    pub fn forget(&mut self) {
        let was = crate::sys::agent_running();
        crate::sys::stop_agent();
        for _ in 0..40 {
            if !crate::sys::agent_running() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if let Some(s) = &self.store {
            let dir = s.dir().to_path_buf();
            for f in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let name = f.file_name().to_string_lossy().into_owned();
                if name.ends_with(".pgl") || ["seen.bin", "devices.bin", "autostart.bin"].contains(&name.as_str()) {
                    if let Err(e) = std::fs::remove_file(f.path()) {
                        self.error = Some(format!("{name}: {e}"));
                    }
                }
            }
            for f in std::fs::read_dir(dir.join("cap")).into_iter().flatten().flatten() {
                let _ = std::fs::remove_file(f.path());
            }
        }
        let error = self.error.take();
        *self = Data::load();
        self.error = error;
        if was {
            let _ = crate::sys::start_agent();
        }
    }

    /// Deletes every record and the key; the agent is stopped first so that it doesn't go on with the old key
    #[allow(dead_code)]
    pub fn wipe(&mut self) -> bool {
        let was = crate::sys::agent_running();
        crate::sys::stop_agent();
        for _ in 0..40 {
            if !crate::sys::agent_running() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if let Some(s) = self.store.take()
            && let Err(e) = s.wipe()
        {
            self.error = Some(e.to_string());
        }
        *self = Data::load();
        if was {
            let _ = crate::sys::start_agent();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::sums::Stop;

    #[test]
    fn keys_compared_without_strings() {
        for (app, exe) in [("示例聊天", r"C:\Program Files\示例聊天\示例聊天.exe"), ("Demo", r"C:\Apps\Demo.EXE"), ("Ärger", ""), ("ÄRGER", r"D:\Spiele\ÄRGER.exe")] {
            let key = key_of(app, exe);
            assert!(is_key(app, exe, &key), "{app} {exe}");
            assert!(!is_key(app, exe, &format!("{key}x")));
        }
        assert!(!is_key("Demo", r"C:\Apps\Demo.exe", r"c:\apps\demo2.exe"));
    }

    /// Made-up records: desktop.ini is open to every program and not counted at all; an attempt the container
    /// refused is not a read, and every stop is in Net's picture once
    #[test]
    fn refused_attempts_and_stops() {
        let at = pg_store::now() - 600;
        let ev = |kind, target: &str, outcome, count| Event { at, app: "示例聊天".into(), exe: r"C:\Program Files\示例聊天\示例聊天.exe".into(), kind, target: target.into(), outcome, first: false, count };
        let ini = file_target("工作文档", "desktop.ini");
        let events = vec![
            ev(Kind::Open, &ini, Outcome::Seen, 3),
            ev(Kind::Open, &file_target("工作文档", "Desktop.ini\\"), Outcome::Seen, 1),
            ev(Kind::Open, &file_target("工作文档", "报告.docx"), Outcome::Seen, 1),
            ev(Kind::Open, &ini, Outcome::Blocked, 4),
            ev(Kind::Open, r"~\AppData\Roaming\示例统计", Outcome::Blocked, 2),
            ev(Kind::Connect, "stats.example", Outcome::Blocked, 5),
            ev(Kind::Microphone, "", Outcome::Blocked, 1),
        ];
        let d = Data::demo(events);
        let seen: Vec<&Event> = d.events.iter().filter(|e| e.outcome == Outcome::Seen).collect();
        assert_eq!(seen.len(), 1, "only the file it really opened is left: {seen:?}");
        assert_eq!(split_target(&seen[0].target).1, Some("报告.docx"));
        let a = d.apps.iter().find(|a| a.name == "示例聊天").unwrap();
        assert_eq!(a.blocked.get(&(Kind::Open, "工作文档".into())), None);
        let st = &d.stops;
        assert_eq!((st.total, st.days[6], st.progs.len()), (8, 8, 1));
        let n = |s: Stop| st.whats.iter().find(|w| w.0 == s).map(|w| w.1);
        assert_eq!((n(Stop::Network), n(Stop::Place("工作文档".into())), n(Stop::Elsewhere), n(Stop::Microphone)), (Some(5), None, Some(2), Some(1)));
        assert_eq!(st.bands.iter().map(|b| b.2).sum::<u32>(), 8);
    }
}
