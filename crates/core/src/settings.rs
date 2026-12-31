//! What a person decided: the settings and the rule of each program, and how they are written down.

use crate::place::Place;
use crate::trusted::trusted_builtin;
use crate::Lang;

/// What a person decided for one program
#[derive(Clone, Debug, PartialEq, Default)]
pub struct AppRule {
    /// Full path, lower case
    pub exe: String,
    pub name: String,
    /// Start it inside an MXC container when started from PrismGuard. Off for every program until turned on.
    pub contained: bool,
    /// In the container: may it use the network
    pub net: bool,
    /// In the container: may it read the clipboard (it may always write to it)
    pub clipboard: bool,
    /// In the container: may it use the camera and the microphone (calls need them). Without this a container
    /// refuses the camera outright and the microphone's permission.
    pub devices: bool,
    /// In the container: no icon in the notification area through PrismGuard (PrismGuardRun puts it there for the
    /// program, which Windows refuses to do itself; off only if a program won't start with that)
    pub tray_off: bool,
    /// Mask: which made-up computer it sees, in the container or with "replace inside": empty for the one all programs
    /// get (Settings::fake), else a choice of fakepc (AUTO, one of MODELS, OWN, or REAL for the real one). Windows
    /// itself hides nothing of the computer in a container.
    pub fake: String,
    /// Folders it may read and write in the container, besides its own
    pub grants: Vec<String>,
    /// Mask, when started from PrismGuard: its user folders (文档, 桌面, 下载, settings) are stand-ins
    pub mask_folders: bool,
    /// Mask: replaced inside the program (made-up device ids; stand-ins even for paths written out in full)
    pub mask_inject: bool,
    /// Mask: it sees only its own windows
    pub mask_windows: bool,
    /// Always protected, as last set from this window. What counts is Windows' Image File Execution Options entry
    /// (pg_win::ifeo), which hands the program to PrismGuardRun however it is started; an administrator sets and removes it.
    pub always: bool,
}

impl AppRule {
    pub fn masked(&self) -> bool {
        self.mask_folders || self.mask_inject || self.mask_windows
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub lang: Lang,
    /// Folders no contained program may use, with the names shown for them
    pub places: Vec<Place>,
    pub apps: Vec<AppRule>,
    /// Start the agent when you sign in to Windows
    pub autostart: bool,
    /// Show a Windows notification the first time a program reads the clipboard, uses a device or is set to start with Windows
    pub notify: bool,
    /// The three tools, each switched on or off as a whole. Flare: recording (the tray program stays, recording
    /// nothing). Net: containers and network cut-offs; always-protected programs stay protected. Mask: the masks.
    pub flare: bool,
    pub net: bool,
    pub mask: bool,
    /// The made-up computer programs see, unless a program has one of its own (AppRule::fake): a choice of fakepc
    pub fake: String,
    /// How often "another one" was asked for: every made-up computer changes with it
    pub fake_turn: u32,
    /// The made-up computer filled in by hand (fakepc::FIELDS: key, value)
    pub own_pc: std::collections::BTreeMap<String, String>,
    /// Programs Flare doesn't watch, besides the trusted ones it knows (TRUSTED): their paths, lower case
    pub trusted: Vec<String>,
    /// Trusted programs it knows (TRUSTED, by id) that you want watched after all
    pub trust_off: Vec<String>,
    /// How the window looks
    pub look: Look,
    /// The installed PrismGuard asks GitHub once a day whether there is a new version
    pub updates: bool,
    /// Programs whose files Flare records wherever they are, not only in the protected folders: their paths, lower case
    pub follow: Vec<String>,
    /// Programs followed from the start (FOLLOWED, by file name) that you don't want followed
    pub follow_off: Vec<String>,
}

/// Programs followed from the start, by file name (lower case), whatever folder or version they are in: AI assistants,
/// which read and write files of yours all the time (Claude's desktop app and Claude Code are both claude.exe)
pub const FOLLOWED: [&str; 1] = ["claude.exe"];

fn file_of(exe: &str) -> String {
    exe.rsplit('\\').next().unwrap_or(exe).to_lowercase()
}

/// What is behind the window's pages
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Backdrop {
    /// Windows' acrylic: the desktop shows through, blurred
    #[default]
    Acrylic,
    /// Windows' mica: tinted by the wallpaper, hardly see-through
    Mica,
    /// A plain colour
    Solid,
}

/// The window's look: light or dark, its backdrop, how see-through the backdrop is (0 least, 2 most) and the accent
/// colour (an index into the window's accents)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub light: bool,
    pub backdrop: Backdrop,
    pub clear: u8,
    pub accent: u8,
}

impl Default for Look {
    fn default() -> Look {
        Look { light: false, backdrop: Backdrop::Acrylic, clear: 1, accent: 0 }
    }
}

impl Look {
    fn to_text(self) -> String {
        let b = match self.backdrop {
            Backdrop::Acrylic => "acrylic",
            Backdrop::Mica => "mica",
            Backdrop::Solid => "solid",
        };
        format!("look {} {b} {} {}\n", self.light as u8, self.clear, self.accent)
    }

    fn from_text(l: &str) -> Look {
        let f: Vec<&str> = l.split(' ').collect();
        let n = |i: usize, or: u8| f.get(i).and_then(|v| v.parse::<u8>().ok()).unwrap_or(or);
        Look {
            light: n(1, 0) == 1,
            backdrop: match f.get(2) {
                Some(&"mica") => Backdrop::Mica,
                Some(&"solid") => Backdrop::Solid,
                _ => Backdrop::Acrylic,
            },
            clear: n(3, 1).min(2),
            accent: n(4, 0),
        }
    }
}

/// Before anything is saved: Chinese, nothing contained, no notifications, the agent not started with Windows, the
/// three tools on (each program is still off until you turn it on)
impl Default for Settings {
    fn default() -> Settings {
        Settings { lang: Lang::Zh, places: vec![], apps: vec![], autostart: false, notify: false, flare: true, net: true, mask: true, fake: crate::fakepc::AUTO.into(), fake_turn: 0, own_pc: Default::default(), trusted: vec![], trust_off: vec![], look: Look::default(), updates: true, follow: vec![], follow_off: vec![] }
    }
}

impl Settings {
    /// Whether Flare leaves this program alone: you said so, or it is a trusted open-source program (TRUSTED) you
    /// didn't take off
    pub fn is_trusted(&self, exe: &str) -> bool {
        !exe.is_empty() && (self.trusted.iter().any(|t| t.eq_ignore_ascii_case(exe)) || trusted_builtin(exe).is_some_and(|t| !self.trust_off.iter().any(|o| o == t.id)))
    }

    /// Whether Flare records this program's files wherever they are
    pub fn follows(&self, exe: &str) -> bool {
        let f = file_of(exe);
        (FOLLOWED.contains(&f.as_str()) && !self.follow_off.contains(&f)) || self.follow.iter().any(|x| x.eq_ignore_ascii_case(exe))
    }

    pub fn set_follow(&mut self, exe: &str, on: bool) {
        let (f, e) = (file_of(exe), exe.to_lowercase());
        if FOLLOWED.contains(&f.as_str()) {
            self.follow_off.retain(|x| *x != f);
            if !on {
                self.follow_off.push(f);
            }
        } else {
            self.follow.retain(|x| *x != e);
            if on {
                self.follow.push(e);
            }
        }
    }

    /// What the service follows: file names (no '\\') of the programs followed from the start, and paths
    pub fn followed(&self) -> Vec<String> {
        FOLLOWED.iter().filter(|f| !self.follow_off.iter().any(|o| o == *f)).map(|f| f.to_string()).chain(self.follow.iter().cloned()).collect()
    }

    /// The made-up computer this program sees: the choice (fakepc); None: the real one. A program in a container sees a
    /// made-up one unless you said otherwise; without a container it takes "replace inside the program".
    pub fn fake_for<'a>(&'a self, r: &'a AppRule) -> Option<&'a str> {
        let c = self.fake_choice(r);
        (self.mask && (r.contained || r.mask_inject) && c != crate::fakepc::REAL).then_some(c)
    }

    /// The choice for a program: its own, or the one for all
    pub fn fake_choice<'a>(&'a self, r: &'a AppRule) -> &'a str {
        if r.fake.is_empty() { &self.fake } else { &r.fake }
    }

    pub fn app(&self, exe: &str) -> Option<&AppRule> {
        let e = exe.to_lowercase();
        self.apps.iter().find(|a| a.exe == e)
    }

    pub fn app_mut(&mut self, exe: &str, name: &str) -> &mut AppRule {
        let e = exe.to_lowercase();
        match self.apps.iter().position(|a| a.exe == e) {
            Some(i) => &mut self.apps[i],
            None => {
                self.apps.push(AppRule { exe: e, name: name.into(), net: true, ..Default::default() });
                self.apps.last_mut().unwrap()
            }
        }
    }

    /// One item per line, fields split by tabs; Windows paths and the names here never hold tabs or line breaks
    pub fn to_text(&self) -> String {
        let clean = |t: &str| t.replace(['\t', '\n', '\r'], " ");
        let mut s = format!(
            "prismguard-settings 2\nlang {}\nautostart {}\nnotify {}\nflare {}\nnet {}\nmask {}\n",
            self.lang.code(),
            self.autostart as u8,
            self.notify as u8,
            self.flare as u8,
            self.net as u8,
            self.mask as u8
        );
        if !self.updates {
            s += "updates 0\n";
        }
        for p in &self.places {
            s += &format!("place\t{}\t{}\n", clean(&p.name), clean(&p.path));
        }
        for t in &self.trusted {
            s += &format!("trusted\t{}\n", clean(t));
        }
        for t in &self.trust_off {
            s += &format!("trust-off\t{}\n", clean(t));
        }
        for t in &self.follow {
            s += &format!("follow\t{}\n", clean(t));
        }
        for t in &self.follow_off {
            s += &format!("follow-off\t{}\n", clean(t));
        }
        if self.fake != crate::fakepc::AUTO || self.fake_turn != 0 {
            s += &format!("fake\t{}\t{}\n", clean(&self.fake), self.fake_turn);
        }
        for (k, v) in &self.own_pc {
            s += &format!("own-pc\t{}\t{}\n", clean(k), clean(v));
        }
        s += &self.look.to_text();
        for a in &self.apps {
            let b = |v: bool| if v { "1" } else { "0" };
            let mask: String = [(a.mask_folders, 'f'), (a.mask_inject, 'i'), (a.mask_windows, 'w'), (a.always, 'a'), (a.devices, 'd'), (a.tray_off, 'n')].iter().filter(|(on, _)| *on).map(|(_, c)| *c).collect();
            s += &format!("app\t{}\t{}\t{}\t{}\t{}\t{}\t{mask}\t{}\n", clean(&a.exe), clean(&a.name), b(a.contained), b(a.net), b(a.clipboard), a.grants.iter().map(|g| clean(g)).collect::<Vec<_>>().join("|"), clean(&a.fake));
        }
        s
    }

    pub fn from_text(t: &str) -> Settings {
        let mut s = Settings::default();
        // version 1 wrote notifications on by default, so its "notify 1" says nothing about a choice: off from now on
        let v2 = t.lines().next().is_some_and(|l| l.strip_prefix("prismguard-settings ").and_then(|v| v.parse::<u32>().ok()).is_some_and(|v| v >= 2));
        for line in t.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            match f[0] {
                l if l.starts_with("lang ") => s.lang = Lang::from_code(&l[5..]).unwrap_or_default(),
                "autostart 1" => s.autostart = true,
                "notify 1" => s.notify = v2,
                "notify 0" => s.notify = false,
                "flare 0" => s.flare = false,
                "net 0" => s.net = false,
                "mask 0" => s.mask = false,
                "updates 0" => s.updates = false,
                "place" if f.len() == 3 => s.places.push(Place { name: f[1].into(), path: f[2].into() }),
                "trusted" if f.len() == 2 => s.trusted.push(f[1].to_lowercase()),
                "trust-off" if f.len() == 2 => s.trust_off.push(f[1].into()),
                "follow" if f.len() == 2 => s.follow.push(f[1].to_lowercase()),
                "follow-off" if f.len() == 2 => s.follow_off.push(f[1].to_lowercase()),
                l if l.starts_with("look ") => s.look = Look::from_text(l),
                "fake" if f.len() == 3 => (s.fake, s.fake_turn) = (f[1].into(), f[2].parse().unwrap_or(0)),
                "own-pc" if f.len() == 3 => _ = s.own_pc.insert(f[1].into(), f[2].into()),
                // the mask field came later, and the made-up computer after it: settings saved before have 7 or 8 fields
                "app" if (7..=9).contains(&f.len()) => s.apps.push(AppRule {
                    exe: f[1].into(),
                    name: f[2].into(),
                    contained: f[3] == "1",
                    net: f[4] == "1",
                    clipboard: f[5] == "1",
                    grants: f[6].split('|').filter(|g| !g.is_empty()).map(String::from).collect(),
                    mask_folders: f.get(7).is_some_and(|m| m.contains('f')),
                    mask_inject: f.get(7).is_some_and(|m| m.contains('i')),
                    mask_windows: f.get(7).is_some_and(|m| m.contains('w')),
                    always: f.get(7).is_some_and(|m| m.contains('a')),
                    devices: f.get(7).is_some_and(|m| m.contains('d')),
                    tray_off: f.get(7).is_some_and(|m| m.contains('n')),
                    fake: f.get(8).map(|x| x.to_string()).unwrap_or_default(),
                }),
                _ => {}
            }
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;

    #[test]
    fn settings_round_trip() {
        let mut s = Settings { lang: Lang::En, places: vec![Place::new("文档", r"C:\Users\example\Documents")], ..Default::default() };
        let a = s.app_mut(r"C:\Program Files\Demo\Demo.exe", "示例网盘");
        a.contained = true;
        a.grants = vec![r"c:\users\example\demo sync".into(), r"d:\shared".into()];
        a.mask_folders = true;
        a.mask_windows = true;
        a.fake = "dell".into();
        s.app_mut(r"C:\Demo\plain.exe", "示例").mask_inject = true;
        s.notify = false;
        (s.fake, s.fake_turn) = ("own".into(), 3);
        s.own_pc = [("name".to_string(), "DEMO-PC".to_string())].into();
        let t = Settings::from_text(&s.to_text());
        assert_eq!(t, s);
        assert!(t.apps[0].masked() && !t.apps[0].mask_inject && t.apps[1].mask_inject);
        // the made-up computer: its own choice, the one for all, none without a container or a mask inside, the real one
        assert_eq!((t.fake_for(&t.apps[0]), t.fake_for(&t.apps[1])), (Some("dell"), Some("own")));
        assert_eq!(t.fake_for(&AppRule::default()), None);
        assert_eq!(t.fake_for(&AppRule { contained: true, fake: "real".into(), ..Default::default() }), None);
        let before = Settings::from_text("app\tc:\\demo\\old.exe\t示例\t1\t1\t0\t\tn\n");
        assert_eq!((before.fake_for(&before.apps[0]), before.apps[0].tray_off), (Some("auto"), true), "a contained program from before gets one, too");
        assert_eq!(Settings { mask: false, ..before.clone() }.fake_for(&before.apps[0]), None, "not with the mask off");
        // a line saved before the mask existed
        let old = Settings::from_text("app\tc:\\demo\\old.exe\t示例\t1\t1\t0\t\n");
        assert!(old.apps[0].contained && !old.apps[0].masked());
        assert!(t.app(r"C:\PROGRAM FILES\demo\demo.exe").unwrap().contained);
        assert!(t.app(r"C:\Program Files\Other.exe").is_none());
        assert!(!t.autostart && !t.notify);
        assert!(!Settings::from_text("").notify, "notifications are off unless turned on");
        // version 1 saved notifications on by default: off once; version 2 keeps what was chosen
        assert!(!Settings::from_text("prismguard-settings 1\nnotify 1\n").notify);
        let mut on = Settings { notify: true, ..Default::default() };
        assert!(Settings::from_text(&on.to_text()).notify);
        // the three switches, and always-protected programs
        on.net = false;
        on.mask = false;
        on.app_mut(r"C:\Demo\rogue.exe", "示例").always = true;
        // followed programs: Claude from the start, in any folder; others by path
        let claude = r"C:\Users\example\AppData\Local\Demo\9.9\claude.exe";
        assert!(on.follows(claude) && on.follows(r"C:\Program Files\WindowsApps\Demo\Claude.exe"));
        assert!(!on.follows(r"C:\Demo\helper.exe"));
        on.set_follow(claude, false);
        on.set_follow(r"C:\Demo\Helper.exe", true);
        assert!(!on.follows(r"D:\other\claude.exe") && on.follows(r"c:\demo\helper.exe"));
        assert_eq!(on.followed(), vec![r"c:\demo\helper.exe".to_string()]);
        on.look = Look { light: true, backdrop: Backdrop::Mica, clear: 2, accent: 3 };
        on.updates = false;
        let back = Settings::from_text(&on.to_text());
        assert_eq!(back.look, on.look);
        assert_eq!((&back.follow, &back.follow_off), (&on.follow, &on.follow_off));
        assert!(back.flare && !back.net && !back.mask && back.apps[0].always && !back.apps[0].masked());
        assert!(!back.updates && Settings::default().updates && Settings::from_text("").updates, "update checks are on unless switched off");
        assert!(Settings::default().flare && Settings::default().net && Settings::default().mask);
    }
}
