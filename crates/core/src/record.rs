//! What happened: the kinds of things programs do, one record of it, records grouped into lines, and how records
//! are written down (by day, on shelves).


use crate::Text;

/// What a program did
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// Opened a file without saying more; Windows doesn't tell whether it read it
    Open,
    Read,
    Write,
    Delete,
    Clipboard,
    Connect,
    Start,
    /// Watched the keyboard of the whole system (hook, raw input)
    Keyboard,
    Camera,
    Microphone,
    Location,
    /// Looked up the address of a server name (DNS)
    Lookup,
    /// Was added to the programs that start with Windows; `target` says where
    Autostart,
    /// Was started from PrismGuard inside a container
    Protected,
    /// Was started from PrismGuard wearing the mask: stand-in folders, made-up device ids
    Mask,
}

impl Kind {
    /// The number a record is written with; never change one, only add
    pub fn code(self) -> u8 {
        match self {
            Kind::Open => 1,
            Kind::Read => 2,
            Kind::Write => 3,
            Kind::Delete => 4,
            Kind::Clipboard => 5,
            Kind::Connect => 6,
            Kind::Start => 7,
            Kind::Keyboard => 8,
            Kind::Camera => 9,
            Kind::Microphone => 10,
            Kind::Location => 11,
            Kind::Lookup => 12,
            Kind::Autostart => 13,
            Kind::Protected => 14,
            Kind::Mask => 15,
        }
    }

    pub fn from_code(c: u8) -> Option<Kind> {
        ALL_KINDS.iter().copied().find(|k| k.code() == c)
    }
}

pub const ALL_KINDS: [Kind; 15] = [
    Kind::Open,
    Kind::Read,
    Kind::Write,
    Kind::Delete,
    Kind::Clipboard,
    Kind::Connect,
    Kind::Start,
    Kind::Keyboard,
    Kind::Camera,
    Kind::Microphone,
    Kind::Location,
    Kind::Lookup,
    Kind::Autostart,
    Kind::Protected,
    Kind::Mask,
];

/// What came of it
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Outcome {
    /// Only seen; it went through
    Seen,
    Blocked,
    /// Went through, but the program got made-up or empty data
    Masked,
}

/// One thing that happened, already reduced to what a person cares about
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// Seconds since 1970
    pub at: u64,
    /// The name people know the program by
    pub app: Text,
    /// Full path of the program, which tells programs with the same name apart; empty when not known
    pub exe: Text,
    pub kind: Kind,
    /// A place or thing as people call it: "文档", "剪贴板", a server name, the program that owned the clipboard
    pub target: Text,
    pub outcome: Outcome,
    /// The first time this program did this kind of thing since PrismGuard started recording
    pub first: bool,
    /// How many times it happened (the service sums up a burst of file opens into one record)
    pub count: u32,
}

/// Many equal events in a row, told as one line
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub app: Text,
    pub exe: Text,
    pub kind: Kind,
    pub target: Text,
    pub outcome: Outcome,
    pub count: u32,
    pub first: u64,
    pub last: u64,
    /// One of the events was a first time
    pub new: bool,
    /// For files in a place: which files (paths inside the place), each once, in the order they came
    pub files: Vec<String>,
    /// More files than are listed (a program went through many of them; only counted past the first ones)
    pub more: bool,
}

/// The most file names a line keeps (the count of files goes on past it)
pub const MAX_FILES: usize = 2000;

impl Kind {
    /// Opening, changing or deleting files in a place
    pub fn is_file(self) -> bool {
        matches!(self, Kind::Open | Kind::Read | Kind::Write | Kind::Delete)
    }
}

/// A file record's target: the place's name, a tab, and the file's path inside the place (a tab can't be in a path)
pub fn file_target(place: &str, file: &str) -> String {
    format!("{place}\t{file}")
}

/// (place, file inside it) of a target; records made before file names were kept have only the place
pub fn split_target(t: &str) -> (&str, Option<&str>) {
    match t.split_once('\t') {
        Some((p, f)) => (p, Some(f)),
        None => (t, None),
    }
}

/// Whether a file record's path can't be a file: a program tried a whole command as if it were a path (AI assistants do,
/// before they run it). Such a text has what no file name has: a quote, a line break or "|" (written the way Cygwin
/// writes them), a space at the end of a folder's name, a name longer than Windows allows, or no end of folders.
pub fn not_a_file(path: &str) -> bool {
    path.chars().any(|c| c < ' ' && c != '\t' || matches!(c, '"' | '|' | '<' | '>' | '\u{f00a}' | '\u{f00d}' | '\u{f022}' | '\u{f03c}' | '\u{f03e}' | '\u{f07c}'))
        || path.split('\\').enumerate().any(|(i, p)| i > 60 || p.ends_with(' ') || p.len() > 255 && p.encode_utf16().count() > 255)
}

/// The records of a day that is over: what isn't a file left out, and what a program did again and again within an hour
/// (the same file, the same server) as one record with the number of times. What was stopped, devices, the clipboard and
/// the like stay one by one.
pub fn packed(events: Vec<Event>) -> Vec<Event> {
    let mut at: std::collections::HashMap<(Text, Text, Kind, Text, u64), usize> = Default::default();
    let mut out: Vec<Event> = Vec::with_capacity(events.len() / 2);
    for e in events {
        if e.kind.is_file() && split_target(&e.target).1.is_some_and(not_a_file) {
            continue;
        }
        if e.outcome == Outcome::Seen && (e.kind.is_file() || matches!(e.kind, Kind::Lookup | Kind::Connect)) {
            let key = (e.app.clone(), e.exe.clone(), e.kind, e.target.clone(), e.at / 3600);
            if let Some(&i) = at.get(&key) {
                let o: &mut Event = &mut out[i];
                o.count = o.count.max(1).saturating_add(e.count.max(1));
                o.first |= e.first;
                o.at = o.at.min(e.at);
                continue;
            }
            at.insert(key, out.len());
        }
        out.push(e);
    }
    out.sort_by_key(|e| e.at);
    out.shrink_to_fit();
    out
}

/// The last part of a path inside a place: the file's own name
pub fn file_name(f: &str) -> &str {
    f.rsplit('\\').next().unwrap_or(f)
}

/// Puts together events of the same program, kind, target and outcome that follow each other within `gap` seconds;
/// files in the same place make one line that lists them. Newest line first.
pub fn group<'a>(events: impl IntoIterator<Item = &'a Event>, gap: u64) -> Vec<Line> {
    let mut sorted: Vec<&Event> = events.into_iter().collect();
    sorted.sort_by_key(|e| e.at);
    let mut out: Vec<Line> = vec![];
    // the files of each line, for telling a new one quickly
    let mut sets: Vec<std::collections::HashSet<String>> = vec![];
    // the latest line of each program, kind, target and outcome: found at once, however many lines there are
    let mut latest: std::collections::HashMap<(&str, &str, Kind, &str, Outcome), usize> = std::collections::HashMap::new();
    for e in sorted {
        let (target, file) = split_target(&e.target);
        let key = (e.exe.as_str(), e.app.as_str(), e.kind, target, e.outcome);
        let open = latest.get(&key).copied();
        match open {
            Some(i) if e.at <= out[i].last + gap => {
                let l = &mut out[i];
                l.count = l.count.saturating_add(e.count.max(1));
                l.last = e.at;
                l.new |= e.first;
                match file {
                    Some(f) if l.files.len() < MAX_FILES => {
                        if sets[i].insert(f.to_string()) {
                            l.files.push(f.to_string());
                        }
                    }
                    Some(_) => l.more = true,
                    None => l.more |= !l.files.is_empty(),
                }
            }
            _ => {
                latest.insert(key, out.len());
                out.push(Line { app: e.app.clone(), exe: e.exe.clone(), kind: e.kind, target: if file.is_none() { e.target.clone() } else { target.into() }, outcome: e.outcome, count: e.count.max(1), first: e.at, last: e.at, new: e.first, files: file.map(|f| vec![f.to_string()]).unwrap_or_default(), more: false });
                sets.push(file.map(|f| std::collections::HashSet::from([f.to_string()])).unwrap_or_default());
            }
        }
    }
    out.sort_by(|a, b| b.last.cmp(&a.last));
    out
}

impl Outcome {
    pub fn code(self) -> u8 {
        match self {
            Outcome::Seen => 1,
            Outcome::Blocked => 2,
            Outcome::Masked => 3,
        }
    }

    pub fn from_code(c: u8) -> Option<Outcome> {
        [Outcome::Seen, Outcome::Blocked, Outcome::Masked].into_iter().find(|o| o.code() == c)
    }
}

/// Version 2: version, time (u64), kind, outcome, flags, count (u32), then app, exe and target as u16 length + UTF-8.
/// Version 1 had no count.
pub fn encode(e: &Event) -> Vec<u8> {
    let mut v = vec![2u8];
    v.extend(e.at.to_le_bytes());
    v.push(e.kind.code());
    v.push(e.outcome.code());
    v.push(e.first as u8);
    v.extend(e.count.max(1).to_le_bytes());
    for t in [&e.app, &e.exe, &e.target] {
        let b = &t.as_bytes()[..t.len().min(u16::MAX as usize)];
        v.extend((b.len() as u16).to_le_bytes());
        v.extend(b);
    }
    v
}

pub fn decode(b: &[u8]) -> Option<Event> {
    let ver = *b.first()?;
    if !(1..=2).contains(&ver) || b.len() < 12 {
        return None;
    }
    let at = u64::from_le_bytes(b[1..9].try_into().ok()?);
    let (kind, outcome, first) = (Kind::from_code(b[9])?, Outcome::from_code(b[10])?, b[11] & 1 == 1);
    let (count, mut o) = if ver == 2 { (u32::from_le_bytes(b.get(12..16)?.try_into().ok()?).max(1), 16) } else { (1, 12) };
    let mut text = || -> Option<Text> {
        let n = u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?) as usize;
        let t = std::str::from_utf8(b.get(o + 2..o + 2 + n)?).ok()?.into();
        o += 2 + n;
        Some(t)
    };
    let (app, exe, target) = (text()?, text()?, text()?);
    Some(Event { at, app, exe, kind, target, outcome, first, count })
}

// ---- days ----

/// Days since 1970-01-01 for a calendar date (proleptic Gregorian)
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { yoe + era * 400 + 1 } else { yoe + era * 400 }, m, d)
}

/// The kinds of record file, each with how many days it is kept
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shelf {
    /// What the agent saw: clipboard, devices, start with Windows
    Log,
    /// The server names programs looked up; close to a browsing history, so kept a week
    Dns,
    /// Protected launches, written by the launcher
    Run,
}

impl Shelf {
    pub const ALL: [Shelf; 3] = [Shelf::Log, Shelf::Dns, Shelf::Run];

    pub fn prefix(self) -> &'static str {
        match self {
            Shelf::Log => "log",
            Shelf::Dns => "dns",
            Shelf::Run => "run",
        }
    }

    pub fn keep_days(self) -> i64 {
        match self {
            Shelf::Dns => 7,
            _ => 30,
        }
    }

    pub fn of(k: Kind) -> Shelf {
        match k {
            // which servers you go to is kept as briefly as which names you look up
            Kind::Lookup | Kind::Connect => Shelf::Dns,
            Kind::Protected | Kind::Mask => Shelf::Run,
            _ => Shelf::Log,
        }
    }

    /// "dns-2026-12-25.pgl" for local day number `day`
    pub fn file(self, day: i64) -> String {
        let (y, m, d) = civil_from_days(day);
        format!("{}-{y:04}-{m:02}-{d:02}.pgl", self.prefix())
    }

    /// Which shelf and day a file name is, if it is one of ours
    pub fn parse(name: &str) -> Option<(Shelf, i64)> {
        let (p, rest) = name.split_once('-')?;
        let shelf = Shelf::ALL.into_iter().find(|s| s.prefix() == p)?;
        let date = rest.strip_suffix(".pgl")?;
        let mut it = date.split('-').map(|x| x.parse::<i64>().ok());
        let (y, m, d) = (it.next()??, it.next()??, it.next()??);
        if it.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
            return None;
        }
        Some((shelf, days_from_civil(y, m as u32, d as u32)))
    }

    /// A file of this day is deleted once `today` is this many days later; a week means today and the six days before stay
    pub fn expired(self, day: i64, today: i64) -> bool {
        day <= today - self.keep_days()
    }
}

/// Records of these kinds are kept 7 days instead of 30: the server names a program looked up and the servers it
/// connected to are close to a browsing history
pub fn short_lived(k: Kind) -> bool {
    matches!(k, Kind::Lookup | Kind::Connect)
}

// ---- settings ----

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;

    // Made-up programs and folders: none of this comes from a real computer.
    fn e(at: u64, app: &str, kind: Kind, target: &str, outcome: Outcome) -> Event {
        Event { at, app: app.into(), exe: format!(r"C:\Program Files\{app}\{app}.exe").into(), kind, target: target.into(), outcome, first: false, count: 1 }
    }

    #[test]
    fn repeats_become_one_line() {
        let v = [
            e(100, "示例聊天", Kind::Read, "文档", Outcome::Seen),
            e(101, "示例聊天", Kind::Read, "文档", Outcome::Seen),
            e(102, "示例聊天", Kind::Read, "文档", Outcome::Seen),
            e(103, "示例相册", Kind::Read, "文档", Outcome::Seen),
            e(500, "示例聊天", Kind::Read, "文档", Outcome::Seen),
        ];
        let l = group(&v, 60);
        assert_eq!(l.len(), 3);
        assert_eq!((l[0].count, l[0].first), (1, 500));
        assert_eq!(l.iter().find(|x| x.first == 100).unwrap().count, 3);
    }

    #[test]
    fn records_round_trip() {
        let mut a = e(1_766_000_000, "示例聊天", Kind::Clipboard, "示例记事本", Outcome::Seen);
        a.first = true;
        assert_eq!(decode(&encode(&a)), Some(a.clone()));
        let b = encode(&a);
        assert_eq!(decode(&b[..b.len() - 1]), None);
        assert_eq!(decode(&[2]), None);
        // a burst summed up by the service
        let mut c = a.clone();
        c.count = 300;
        assert_eq!(decode(&encode(&c)).unwrap().count, 300);
        // version 1, written before counts existed, reads as once
        let mut v1 = vec![1u8];
        v1.extend(a.at.to_le_bytes());
        v1.extend([a.kind.code(), a.outcome.code(), 1]);
        for t in [&a.app, &a.exe, &a.target] {
            v1.extend((t.len() as u16).to_le_bytes());
            v1.extend(t.as_bytes());
        }
        assert_eq!(decode(&v1), Some(a.clone()));
        // counts add up in a line
        let l = group(&[c.clone(), Event { at: c.at + 5, ..c.clone() }], 60);
        assert_eq!((l.len(), l[0].count), (1, 600));
        for k in ALL_KINDS {
            assert_eq!(Kind::from_code(k.code()), Some(k));
        }
    }

    #[test]
    fn commands_are_no_files() {
        for f in [r"D:\示例\项目\cat \c\Users\example\a.txt", "D:\\示例\\grep \u{f022}x\u{f022} b.txt", "D:\\示例\\for f in a b\u{f00a}do", r"D:\示例\a | sort"] {
            assert!(not_a_file(f), "{f}");
        }
        assert!(not_a_file(&format!(r"D:\{}", "长".repeat(300))) && not_a_file(&r"a\".repeat(80)));
        for f in [r"D:\示例\项目\报告 (最终).docx", "log-10\u{f03a}20.txt", r"node_modules\@a\b-c\index.js", "", r"文件夹\", &format!(r"D:\{}.txt", "长".repeat(200))] {
            assert!(!not_a_file(f), "{f}");
        }
    }

    #[test]
    fn a_day_that_is_over() {
        let h = 1_766_016_000 / 3600 * 3600;
        let f = |at, file: &str| e(at, "示例助手", Kind::Open, &file_target("文档", file), Outcome::Seen);
        let mut again = f(h + 600, "甲.txt");
        again.count = 4;
        let v = vec![
            f(h + 5, "甲.txt"),
            again,
            f(h + 60, "乙.txt"),
            f(h + 3700, "甲.txt"),
            f(h + 9, "echo \u{f022}你好\u{f022}"),
            e(h + 7, "示例聊天", Kind::Connect, "a.example", Outcome::Seen),
            e(h + 8, "示例聊天", Kind::Connect, "a.example", Outcome::Seen),
            e(h + 8, "示例聊天", Kind::Connect, "a.example", Outcome::Blocked),
            e(h + 9, "示例聊天", Kind::Connect, "a.example", Outcome::Blocked),
            e(h + 10, "示例聊天", Kind::Clipboard, "示例记事本", Outcome::Seen),
            e(h + 11, "示例聊天", Kind::Clipboard, "示例记事本", Outcome::Seen),
        ];
        let total: u32 = v.iter().map(|e| e.count).sum();
        let p = packed(v);
        assert_eq!(p.len(), 8);
        assert_eq!((p[0].at, p[0].count, split_target(&p[0].target).1), (h + 5, 5, Some("甲.txt")));
        assert_eq!(p.iter().filter(|e| e.outcome == Outcome::Blocked).count(), 2, "what was stopped stays one by one");
        assert_eq!(p.iter().filter(|e| e.kind == Kind::Clipboard).count(), 2);
        assert_eq!(p.iter().map(|e| e.count).sum::<u32>(), total - 1, "nothing is lost but the command");
        assert!(p.windows(2).all(|w| w[0].at <= w[1].at));
        assert_eq!(packed(p.clone()), p, "packing again changes nothing");
    }

    #[test]
    fn days_and_files() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2026, 12, 25), 20_812);
        for z in [-1000, 0, 59, 60, 20_812, 50_000] {
            let (y, m, d) = civil_from_days(z);
            assert_eq!(days_from_civil(y, m, d), z);
        }
        let today = days_from_civil(2026, 12, 25);
        assert_eq!(Shelf::Dns.file(today), "dns-2026-12-25.pgl");
        assert_eq!(Shelf::parse("dns-2026-12-25.pgl"), Some((Shelf::Dns, today)));
        assert_eq!(Shelf::parse("dns-2026-13-25.pgl"), None);
        assert_eq!(Shelf::parse("key.bin"), None);
        assert!(!Shelf::Dns.expired(today - 6, today));
        assert!(Shelf::Dns.expired(today - 7, today));
        assert!(!Shelf::Log.expired(today - 29, today));
        assert!(Shelf::Log.expired(today - 30, today));
        assert_eq!(Shelf::of(Kind::Lookup), Shelf::Dns);
        assert!(is_system(r"C:\Windows\System32\svchost.exe"));
        assert!(!is_system(r"C:\Program Files\Demo\Demo.exe"));
    }
}
