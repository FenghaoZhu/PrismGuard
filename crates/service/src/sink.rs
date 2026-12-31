//! Where events go: one encrypted record store per user (data\users\<SID>), only for users who asked PrismGuard to
//! watch something. A burst (a program opening 3 000 files in 「文档」) becomes one record at once and then one record
//! with the count every 5 seconds while it goes on, so that a line appears within a second and the disk isn't flooded.
use crate::places::Places;
use pg_core::{Event, Kind, Outcome, Place};
use pg_store::Store;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::{Duration, Instant};

/// Same program, kind and target within this many seconds: added to the running record
const GAP: u64 = 60;
const EVERY: Duration = Duration::from_secs(5);
/// Files of one program and place recorded one by one in a burst; past that (a backup or sync program going through
/// a folder) the rest is only counted, as a record of the place without a file
const FILES_PER_BURST: u32 = 300;

#[derive(Hash, PartialEq, Eq, Clone)]
struct Key {
    owner: String,
    exe: String,
    app: String,
    kind: Kind,
    target: String,
    outcome: Outcome,
}

struct Pending {
    last_at: u64,
    unwritten: u32,
    written: Instant,
}

pub struct Sink {
    data: PathBuf,
    stores: Mutex<HashMap<String, Arc<Store>>>,
    /// Users who asked to watch places, with their places
    places: RwLock<HashMap<String, Vec<Place>>>,
    /// The places of all users in the kernel's path form; rebuilt when a list changes
    pub compiled: RwLock<Arc<Places>>,
    /// Programs each user wants followed everywhere (rebuilt with `generation` too)
    pub follows: RwLock<Arc<HashMap<String, Follow>>>,
    pub generation: std::sync::atomic::AtomicU64,
    pending: Mutex<HashMap<Key, Pending>>,
    /// (owner, program, kind, place) → (last file at, files recorded in this burst)
    burst_files: Mutex<HashMap<(String, String, Kind, String), (u64, u32)>>,
    seen: Mutex<HashMap<String, HashSet<String>>>,
    /// Bumped on every record written; clients waiting for news wait on it
    pub news: (Mutex<u64>, Condvar),
}

/// What a user wants followed everywhere: programs by file name ("claude.exe", in any folder) or by path (lower case),
/// and the name their records give the files outside the protected folders ("其他位置")
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Follow {
    pub name: String,
    pub programs: Vec<String>,
}

impl Follow {
    pub const MOST: usize = 64;

    /// Whether a program (its path, lower case) is followed
    pub fn has(&self, exe: &str) -> bool {
        let file = exe.rsplit('\\').next().unwrap_or(exe);
        self.programs.iter().any(|p| if p.contains('\\') { p == exe } else { p == file })
    }

    fn text(&self) -> String {
        std::iter::once(self.name.as_str()).chain(self.programs.iter().map(String::as_str)).collect::<Vec<_>>().join("\n")
    }

    fn parse(b: &[u8]) -> Option<Follow> {
        let t = String::from_utf8_lossy(b);
        let mut l = t.lines();
        let name = l.next().filter(|n| !n.is_empty())?.to_string();
        Some(Follow { name, programs: l.filter(|p| !p.is_empty()).map(str::to_lowercase).collect() })
    }
}

/// A SID made only of what SIDs are made of, so that it can't name another folder
pub fn valid_sid(s: &str) -> bool {
    s.starts_with("S-1-") && s.len() < 200 && s.chars().all(|c| c.is_ascii_digit() || c == '-' || c == 'S')
}

impl Sink {
    pub fn new(data: &Path) -> Sink {
        let s = Sink {
            data: data.to_path_buf(),
            stores: Mutex::new(HashMap::new()),
            places: RwLock::new(HashMap::new()),
            compiled: RwLock::new(Arc::new(Places::default())),
            follows: RwLock::new(Arc::new(HashMap::new())),
            generation: 0.into(),
            pending: Mutex::new(HashMap::new()),
            burst_files: Mutex::new(HashMap::new()),
            seen: Mutex::new(HashMap::new()),
            news: (Mutex::new(0), Condvar::new()),
        };
        // the users who asked before the last restart
        if let Ok(rd) = std::fs::read_dir(data.join("users")) {
            for d in rd.flatten() {
                let sid = d.file_name().to_string_lossy().into_owned();
                if !valid_sid(&sid) {
                    continue;
                }
                if let Some(st) = s.store(&sid) {
                    let list = Self::parse_places(&st.load_blob("places").unwrap_or_default());
                    if let Some(f) = Follow::parse(&st.load_blob("follow").unwrap_or_default()) {
                        Arc::make_mut(&mut *s.follows.write().unwrap()).insert(sid.clone(), f);
                    }
                    if !list.is_empty() {
                        s.places.write().unwrap().insert(sid, list);
                    }
                }
            }
        }
        s.recompile();
        s
    }

    fn parse_places(b: &[u8]) -> Vec<Place> {
        String::from_utf8_lossy(b).lines().filter_map(|l| l.split_once('\t')).map(|(n, p)| Place::new(n, p)).collect()
    }

    pub fn store(&self, sid: &str) -> Option<Arc<Store>> {
        if !valid_sid(sid) {
            return None;
        }
        let mut g = self.stores.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(s) = g.get(sid) {
            return Some(s.clone());
        }
        let s = Arc::new(Store::open_at(&self.data.join("users").join(sid)).ok()?);
        g.insert(sid.to_string(), s.clone());
        Some(s)
    }

    /// Everyone with a records folder
    /// The service's own data folder (only administrators and SYSTEM may write there)
    pub fn root(&self) -> &Path {
        &self.data
    }

    pub fn users(&self) -> Vec<String> {
        std::fs::read_dir(self.data.join("users")).map(|rd| rd.flatten().map(|d| d.file_name().to_string_lossy().into_owned()).filter(|s| valid_sid(s)).collect()).unwrap_or_default()
    }

    /// The people whose records are kept now (S-1-5-…)
    pub fn registered_users(&self) -> Vec<String> {
        self.places.read().unwrap().keys().cloned().collect()
    }

    pub fn registered(&self, sid: &str) -> bool {
        self.places.read().unwrap().contains_key(sid)
    }

    pub fn places_of(&self, sid: &str) -> Vec<Place> {
        self.places.read().unwrap().get(sid).cloned().unwrap_or_default()
    }

    /// Sets a user's list; returns false when it couldn't be kept
    pub fn set_places(&self, sid: &str, list: Vec<Place>) -> bool {
        let Some(st) = self.store(sid) else { return false };
        let text: String = list.iter().map(|p| format!("{}\t{}\n", p.name.replace(['\t', '\n'], " "), p.path)).collect();
        if st.save_blob("places", text.as_bytes()).is_err() {
            return false;
        }
        self.places.write().unwrap().insert(sid.to_string(), list);
        self.recompile();
        true
    }

    /// Sets the programs a user wants followed everywhere; returns false when it couldn't be kept
    pub fn set_follow(&self, sid: &str, f: Follow) -> bool {
        let Some(st) = self.store(sid) else { return false };
        if st.save_blob("follow", f.text().as_bytes()).is_err() {
            return false;
        }
        Arc::make_mut(&mut *self.follows.write().unwrap()).insert(sid.to_string(), f);
        self.generation.fetch_add(1, std::sync::atomic::Ordering::Release);
        true
    }

    pub fn recompile(&self) {
        let entries: Vec<(String, Place)> = self.places.read().unwrap().iter().flat_map(|(sid, l)| l.iter().map(move |p| (sid.clone(), p.clone()))).collect();
        *self.compiled.write().unwrap() = Arc::new(Places::build(&entries, &drives()));
        self.generation.fetch_add(1, std::sync::atomic::Ordering::Release);
    }

    fn write(&self, owner: &str, e: Event) {
        if let Some(st) = self.store(owner) {
            let _ = st.append(&e);
            let (m, c) = &self.news;
            *m.lock().unwrap_or_else(|p| p.into_inner()) += 1;
            c.notify_all();
        }
    }

    /// Whether `key` is new for this owner (then it is remembered); `old` are keys that, already there, mean the same
    fn first_time(&self, owner: &str, key: String, old: &[String]) -> bool {
        let mut g = self.seen.lock().unwrap_or_else(|p| p.into_inner());
        let set = g.entry(owner.to_string()).or_insert_with(|| {
            self.store(owner).and_then(|s| s.load_blob("seen")).map(|b| String::from_utf8_lossy(&b).lines().map(String::from).collect()).unwrap_or_default()
        });
        let known = old.iter().any(|k| set.contains(k));
        if set.insert(key) && !known {
            if let Some(s) = self.store(owner) {
                let t: Vec<&str> = set.iter().map(String::as_str).collect();
                let _ = s.save_blob("seen", t.join("\n").as_bytes());
            }
            true
        } else {
            false
        }
    }

    /// Something happened: written at once if it is the start of a burst, otherwise added to the running count
    pub fn hit(&self, owner: &str, exe: &str, app: &str, kind: Kind, target: &str, at: u64) {
        self.hit_as(owner, exe, app, kind, target, Outcome::Seen, at)
    }

    pub fn hit_as(&self, owner: &str, exe: &str, app: &str, kind: Kind, target: &str, outcome: Outcome, at: u64) {
        let mut target = target;
        let (place, file) = pg_core::split_target(target);
        if kind.is_file() && file.is_some() && !self.pending_has(owner, exe, app, kind, target, outcome, at) && self.over_burst(owner, exe, kind, place, at) {
            target = place;
        }
        // records of a place without a file (past the files of a burst) are counted like other things
        let one_by_one = kind.is_file() && pg_core::split_target(target).1.is_some();
        let key = Key { owner: owner.into(), exe: exe.into(), app: app.into(), kind, target: target.into(), outcome };
        {
            let mut g = self.pending.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(p) = g.get_mut(&key)
                && at <= p.last_at + GAP
            {
                // the same file again within the burst is the same use of it (a program opens a file many times to
                // show it once); other things are counted
                if !one_by_one {
                    p.unwritten += 1;
                }
                p.last_at = p.last_at.max(at);
                return;
            }
            g.insert(key.clone(), Pending { last_at: at, unwritten: 0, written: Instant::now() });
        }
        let who = if exe.is_empty() { app } else { exe };
        let first = if kind.is_file() && outcome == Outcome::Seen {
            // once per program and place, whatever it did to which file; the keys of before (one per kind) count too
            let place = pg_core::split_target(target).0;
            let who = who.to_lowercase();
            let old: Vec<String> = [Kind::Open, Kind::Read, Kind::Write, Kind::Delete].iter().map(|k| format!("{who}\t{}\t{place}", k.code())).collect();
            self.first_time(owner, format!("{who}\tfiles\t{place}"), &old)
        } else {
            let mut seen_key = format!("{}\t{}\t{}", who.to_lowercase(), kind.code(), target);
            if outcome != Outcome::Seen {
                seen_key += &format!("\t{}", outcome.code());
            }
            self.first_time(owner, seen_key, &[])
        };
        self.write(owner, Event { at, app: app.into(), exe: exe.into(), kind, target: target.into(), outcome, first, count: 1 });
    }

    fn pending_has(&self, owner: &str, exe: &str, app: &str, kind: Kind, target: &str, outcome: Outcome, at: u64) -> bool {
        let key = Key { owner: owner.into(), exe: exe.into(), app: app.into(), kind, target: target.into(), outcome };
        self.pending.lock().unwrap_or_else(|p| p.into_inner()).get(&key).is_some_and(|p| at <= p.last_at + GAP)
    }

    /// One more new file of this program and place: whether the burst already has as many as are recorded one by one
    fn over_burst(&self, owner: &str, exe: &str, kind: Kind, place: &str, at: u64) -> bool {
        let mut g = self.burst_files.lock().unwrap_or_else(|p| p.into_inner());
        let e = g.entry((owner.into(), exe.into(), kind, place.into())).or_insert((at, 0));
        if at > e.0 + GAP {
            e.1 = 0;
        }
        e.0 = e.0.max(at);
        e.1 += 1;
        e.1 > FILES_PER_BURST
    }

    /// Writes the running counts that are due (all of them with `all`); forgets bursts that ended
    pub fn flush(&self, all: bool) {
        let mut due = vec![];
        {
            let mut g = self.pending.lock().unwrap_or_else(|p| p.into_inner());
            let now = pg_store::now();
            for (k, p) in g.iter_mut() {
                if p.unwritten > 0 && (all || p.written.elapsed() >= EVERY) {
                    due.push((k.clone(), p.last_at, p.unwritten));
                    p.unwritten = 0;
                    p.written = Instant::now();
                }
            }
            g.retain(|_, p| p.unwritten > 0 || now.saturating_sub(p.last_at) <= GAP);
            self.burst_files.lock().unwrap_or_else(|p| p.into_inner()).retain(|_, (last, _)| now.saturating_sub(*last) <= GAP);
        }
        for (k, at, n) in due {
            self.write(&k.owner, Event { at, app: k.app.into(), exe: k.exe.into(), kind: k.kind, target: k.target.into(), outcome: k.outcome, first: false, count: n });
        }
    }

    pub fn prune(&self) {
        let today = pg_store::today();
        for s in self.stores.lock().unwrap_or_else(|p| p.into_inner()).values() {
            let _ = s.prune(today);
            let _ = s.pack(pg_store::now());
        }
    }
}

/// Drive letters and the kernel's names for them ("c:", "\Device\HarddiskVolume3")
pub fn drives() -> Vec<(String, String)> {
    use windows_sys::Win32::Storage::FileSystem::QueryDosDeviceW;
    let mut out = vec![];
    for l in b'A'..=b'Z' {
        let d = format!("{}:", l as char);
        let w = pg_win::wide(&d);
        let mut buf = vec![0u16; 1024];
        // SAFETY: buffer of the given length
        let n = unsafe { QueryDosDeviceW(w.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
        if n > 0 {
            let s = String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(0)]);
            if !s.is_empty() {
                out.push((d.to_lowercase(), s));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bursts_become_few_records() {
        let dir = std::env::temp_dir().join(format!("pgsink{}", std::process::id()));
        let s = Sink::new(&dir);
        let me = "S-1-5-21-0-0-0-1001";
        let base = pg_store::now();
        for i in 0..300 {
            s.hit(me, r"C:\Program Files\Demo\demo.exe", "示例网盘", Kind::Open, "文档", base + i / 100);
        }
        s.flush(true);
        let v = s.store(me).unwrap().read(pg_core::Shelf::Log, pg_store::local_day(base));
        assert_eq!(v.len(), 2, "one at once, one with the rest");
        assert_eq!((v[0].count, v[0].first, v[1].count, v[1].first), (1, true, 299, false));
        // a new burst after a quiet minute is a new record, no longer the first time
        s.hit(me, r"C:\Program Files\Demo\demo.exe", "示例网盘", Kind::Open, "文档", base + 200);
        let v = s.store(me).unwrap().read(pg_core::Shelf::Log, pg_store::local_day(base));
        assert_eq!((v.len(), v[2].first), (3, false));
        assert!(s.store("..\\x").is_none() && !valid_sid("S-1-5-21\\..") && valid_sid(me));
        assert!(s.set_places(me, vec![Place::new("文档", r"C:\Users\example\Documents")]));
        drop(s);
        let again = Sink::new(&dir);
        assert!(again.registered(me), "the list is kept across restarts");
        assert_eq!(again.places_of(me)[0].name, "文档");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn files_one_by_one() {
        let dir = std::env::temp_dir().join(format!("pgsinkf{}", std::process::id()));
        let s = Sink::new(&dir);
        let me = "S-1-5-21-0-0-0-1002";
        let exe = r"C:\Program Files\Demo\reader.exe";
        let base = pg_store::now();
        let read = |s: &Sink| s.store(me).unwrap().read(pg_core::Shelf::Log, pg_store::local_day(base));
        // a reader opens one file forty times to show it once, then a second file
        for i in 0..40 {
            s.hit(me, exe, "示例阅读器", Kind::Open, &pg_core::file_target("下载", "示例甲.pdf"), base + i / 20);
        }
        s.hit(me, exe, "示例阅读器", Kind::Open, &pg_core::file_target("下载", "示例乙.pdf"), base + 2);
        s.hit(me, exe, "示例阅读器", Kind::Write, &pg_core::file_target("下载", "示例乙.pdf"), base + 3);
        s.flush(true);
        let v = read(&s);
        assert_eq!(v.len(), 3, "one record per file and kind: {v:?}");
        assert!(v.iter().all(|e| e.count == 1));
        // only the first touch of the place is a first time, whatever the kind or the file
        assert_eq!(v.iter().map(|e| e.first).collect::<Vec<_>>(), [true, false, false]);
        // a backup program going through a whole folder: past the first files, only counted
        let backup = r"C:\Program Files\Demo\backup.exe";
        for i in 0..(FILES_PER_BURST + 50) {
            s.hit(me, backup, "示例备份", Kind::Open, &pg_core::file_target("文档", &format!("示例{i}.txt")), base + 10);
        }
        s.flush(true);
        let v: Vec<_> = read(&s).into_iter().filter(|e| e.exe == backup).collect();
        let named = v.iter().filter(|e| pg_core::split_target(&e.target).1.is_some()).count();
        let rest: u32 = v.iter().filter(|e| e.target == "文档").map(|e| e.count).sum();
        assert_eq!((named, rest), (FILES_PER_BURST as usize, 50));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn firsts_of_before_still_count() {
        let dir = std::env::temp_dir().join(format!("pgsinko{}", std::process::id()));
        let me = "S-1-5-21-0-0-0-1003";
        let exe = r"C:\Program Files\Demo\reader.exe";
        // a list of first times kept by the version before, one per kind
        let s = Sink::new(&dir);
        s.store(me).unwrap().save_blob("seen", format!("{}\t1\t下载", exe.to_lowercase()).as_bytes()).unwrap();
        drop(s);
        let s = Sink::new(&dir);
        let base = pg_store::now();
        s.hit(me, exe, "示例阅读器", Kind::Delete, &pg_core::file_target("下载", "示例.pdf"), base);
        s.hit(me, exe, "示例阅读器", Kind::Open, &pg_core::file_target("图片", "示例.png"), base);
        let v = s.store(me).unwrap().read(pg_core::Shelf::Log, pg_store::local_day(base));
        assert_eq!(v.iter().map(|e| e.first).collect::<Vec<_>>(), [false, true]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
