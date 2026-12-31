//! What the records come to for one program and for Net: the shapes the pages draw from.

use pg_core::*;
use std::collections::{BTreeMap, BTreeSet};

/// One program, summed over the records in memory
#[derive(Clone, Debug, Default)]
pub struct AppSum {
    /// Lower-case path, or the name when the path isn't known
    pub key: String,
    pub name: String,
    pub exe: String,
    pub clip: u32,
    pub clip_from: BTreeSet<Text>,
    pub domains: BTreeMap<Text, u32>,
    pub lookups: u32,
    /// What it was stopped from, by (kind, place or thing): a protected folder by its name, other files by path
    pub blocked: BTreeMap<(Kind, String), u32>,
    /// Which files in a protected folder it was stopped from, by their path inside it
    pub blocked_files: BTreeMap<(Kind, String), BTreeSet<String>>,
    pub devices: BTreeMap<Kind, u32>,
    pub autostart: Vec<String>,
    pub protected: u32,
    /// Files opened, changed or deleted in each protected folder (from the service), by (kind, place)
    pub files: BTreeMap<(Kind, String), FileSum>,
    /// Servers connected to (from the service)
    pub connects: BTreeMap<Text, u32>,
    /// Times it started watching the whole keyboard (from the service)
    pub keyboard: u32,
    /// Times it used its own chat records (pg_core::own_data); not among `files`
    pub own: u32,
    /// Records on each of the last 7 days (0 = six days ago), its own chat records left out
    pub days: [u32; 7],
    pub last: u64,
    pub system: bool,
    pub new: bool,
}

/// What a program did to the files of one place
#[derive(Clone, Debug, Default)]
pub struct FileSum {
    /// Records: one per file and burst (older records: one per burst of the place)
    pub count: u32,
    /// Which files, as the records name them (pg_core::split_target: the place, then the path inside it), so that the names
    /// aren't kept twice; empty for records made before file names were kept
    pub files: BTreeSet<Text>,
    /// More files than are named (past the first ones of a burst only counted)
    pub more: bool,
}

/// What a program was stopped from, for Net's picture
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Stop {
    /// A protected folder, by its name
    Place(String),
    /// Other files and folders outside what it may use (its maker's folders, Windows' caches…)
    Elsewhere,
    Clipboard,
    Microphone,
    Camera,
    /// Going online while cut off the network
    Network,
    /// Starting without PrismGuard while always protected (started again under protection)
    Unprotected,
}

impl Stop {
    pub fn of(kind: Kind, target: &str) -> Stop {
        match kind {
            Kind::Clipboard => Stop::Clipboard,
            Kind::Microphone => Stop::Microphone,
            Kind::Camera => Stop::Camera,
            Kind::Connect => Stop::Network,
            Kind::Protected => Stop::Unprotected,
            Kind::Open | Kind::Read | Kind::Write | Kind::Delete => {
                let place = split_target(target).0;
                if place.starts_with('~') || place.as_bytes().get(1) == Some(&b':') || place.is_empty() { Stop::Elsewhere } else { Stop::Place(place.to_string()) }
            }
            _ => Stop::Elsewhere,
        }
    }
}

/// What was stopped in the last 7 days
#[derive(Clone, Debug, Default)]
pub struct Stops {
    /// Programs that were stopped: key, name, path, times; most first
    pub progs: Vec<(String, String, String, u32)>,
    /// What they were stopped from, and how many times; most first
    pub whats: Vec<(Stop, u32)>,
    /// (program, what, times), by their places in the two lists
    pub bands: Vec<(usize, usize, u32)>,
    pub total: u32,
    /// Times on each of the 7 days (0 = six days ago)
    pub days: [u32; 7],
    /// Each stop as a line, latest first
    pub lines: Vec<Line>,
}
