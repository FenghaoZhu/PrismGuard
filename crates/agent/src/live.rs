//! Records which program starts using the microphone or the camera, as it happens (pg_win::live), looking every
//! two seconds. Windows' own record (watch.rs) stopped being updated on newer Windows 11; both are kept.
use crate::Rec;
use pg_core::Kind;
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};

/// A device is in use now, as seen here (the tray's red dot)
pub static IN_USE: AtomicBool = AtomicBool::new(false);

/// "program path \t kind" -> when it was last seen using the device here, so that Windows' own record of the same
/// use (watch.rs, where it is still written) is not recorded a second time
static SEEN: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);

/// Whether this program's use of the device around `at` was already recorded here
pub fn seen_around(exe: &str, kind: Kind, at: u64) -> bool {
    let k = format!("{}\t{}", exe.to_lowercase(), kind.code());
    SEEN.lock().unwrap_or_else(|p| p.into_inner()).as_ref().and_then(|m| m.get(&k)).is_some_and(|&t| t.abs_diff(at) <= 120 || t >= at)
}

/// The same program starting again this soon after it stopped counts as the same use
const SAME_USE: u64 = 60;

struct Kept {
    /// pid -> program path, while it uses the device
    now: HashMap<u32, String>,
    /// program path -> when it was last seen using the device
    last: HashMap<String, u64>,
}

impl Kept {
    fn new() -> Kept {
        Kept { now: HashMap::new(), last: HashMap::new() }
    }

    fn update(&mut self, rec: &Arc<Rec>, kind: Kind, pids: BTreeSet<u32>, at: u64) {
        let me = std::process::id();
        self.now.retain(|p, _| pids.contains(p));
        for pid in pids {
            if pid == me || self.now.contains_key(&pid) {
                continue;
            }
            let exe = pg_win::exe_of(pid).unwrap_or_default();
            // a protected program without the microphone gets silence: not recorded as a use (its container records
            // the refusal when it ends), and you are asked whether it may
            if kind == Kind::Microphone && crate::ask::microphone(rec, pid, &exe, at) {
                self.now.insert(pid, exe);
                continue;
            }
            let fresh = self.last.get(&exe).is_none_or(|&t| at.saturating_sub(t) > SAME_USE);
            if fresh && !exe.is_empty() {
                rec.record(at, &pg_win::describe(&exe), &exe, kind, "");
            }
            self.now.insert(pid, exe);
        }
        let mut seen = SEEN.lock().unwrap_or_else(|p| p.into_inner());
        let seen = seen.get_or_insert_with(HashMap::new);
        for exe in self.now.values() {
            self.last.insert(exe.clone(), at);
            seen.insert(format!("{}\t{}", exe.to_lowercase(), kind.code()), at);
        }
        self.last.retain(|_, t| at.saturating_sub(*t) <= SAME_USE);
    }
}

pub fn run(rec: Arc<Rec>) {
    let live = pg_win::live::Live::start();
    let (mic_ok, cam_ok) = live.working();
    rec.set("live", &format!("microphone {} camera {}", if mic_ok { "ok" } else { "no" }, if cam_ok { "ok" } else { "no" }));
    let (mut mic, mut cam) = (Kept::new(), Kept::new());
    while !rec.stop.load(Ordering::SeqCst) {
        let at = pg_store::now();
        mic.update(&rec, Kind::Microphone, live.microphone(), at);
        cam.update(&rec, Kind::Camera, live.camera(), at);
        let on = !mic.now.is_empty() || !cam.now.is_empty();
        if IN_USE.swap(on, Ordering::SeqCst) != on {
            crate::tray::refresh_dot();
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
}
