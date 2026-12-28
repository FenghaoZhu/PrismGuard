//! What a refusal of a container is: a real stop, the program's own data, Windows' shell working inside it, or a
//! folder all users share; and the folders PrismGuard allowed programs by itself.

use crate::place::{Place, norm};
use crate::record::file_name;

/// Whether a folder or file `res` a container refused a program is news: not when it is inside a folder the program
/// may use (`allowed`) and no protected place lies between (a chat program's own folder in 文档 is open; a place
/// inside an allowed folder is closed on purpose), not when it is a folder on the way to one it may use (C:, your
/// user folder, AppData, 文档 on the way to 文档\Tencent Files: programs built on Chromium or Node look at each
/// folder on the way to a file of their own, and the container only refused listing it), and not Windows' own
/// caches and fonts (`shared`: SHARED_READ as paths).
pub fn refusal_is_news(res: &str, allowed: &[String], places: &[Place], shared: &[String]) -> bool {
    let p = norm(res);
    let holds = |f: &str| {
        let f = norm(f);
        !f.is_empty() && (p == f || p.strip_prefix(&f).is_some_and(|r| r.starts_with('\\')))
    };
    if shared.iter().any(|s| holds(s)) {
        return false;
    }
    let deepest_allowed = allowed.iter().filter(|f| holds(f)).map(|f| norm(f).len()).max();
    let deepest_place = places.iter().filter(|k| holds(&k.path)).map(|k| norm(&k.path).len()).max().unwrap_or(0);
    if deepest_allowed.is_some_and(|a| a >= deepest_place) {
        return false;
    }
    // a folder on the way: an allowed folder is inside it
    let on_the_way = !p.is_empty() && allowed.iter().map(|f| norm(f)).any(|f| f.len() > p.len() && f.strip_prefix(&p).is_some_and(|r| r.starts_with('\\')));
    !on_the_way
}

/// What a refusal of a container is, and what PrismGuard does about it
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Something of yours or of another program's: shown on Net's page as a stop
    News,
    /// Not news (refusal_is_news): allowed, on the way to an allowed folder, Windows' caches
    Nothing,
    /// The program's own data outside its folder (ProgramData\Tencent\qimei, AppData\Roaming\Tencent\beacon): the
    /// folder is allowed from its next start on (Learned), and the refusal is not shown
    Own(String),
    /// Windows' shell working inside the program: the list of your recent files and the jump lists of all programs,
    /// Links, a whole drive, C:\Users, ProgramData or AppData as a whole. Kept closed (they show what you opened
    /// and what is installed) and not shown: the program works without them
    Shell,
    /// A folder all users share (C:\Users\Public\Music): only an administrator can open it to programs in a container
    Shared(String),
}

/// The folders on a computer the classes of refusals are told by
#[derive(Clone, Debug, Default)]
pub struct Roots {
    /// Your user folder, ProgramData, C:\Users\Public
    pub profile: String,
    pub program_data: String,
    pub public: String,
}

/// Words that say nothing about whose a folder is: in a program's path they don't name its maker, and a folder of
/// that name is nobody's own
const GENERIC: &[&str] = &[
    "program files", "program files (x86)", "programs", "program", "apps", "app", "application", "applications", "software", "soft", "tools", "tool", "bin",
    "x64", "x86", "win64", "win32", "common files", "users", "appdata", "local", "roaming", "locallow", "microsoft", "windows", "windowsapps", "current",
    "main", "launcher", "install", "installer", "games", "game", "data", "packages", "package cache", "temp", "cache", "common", "shared", "system32",
];

/// The names a program's own folders go by: the folders it is installed in (Tencent and QQNT for
/// C:\Program Files\Tencent\QQNT\QQ.exe), its file's name, and the first word of its maker's name (`company`, from
/// its version information), each lower case
pub fn own_names(exe: &str, company: &str, profile: &str) -> Vec<String> {
    let low = exe.replace('/', "\\").to_lowercase();
    let prof = norm(profile);
    // inside your user folder, the folders up to it (your user name) say nothing about the program
    let rest = if !prof.is_empty() && low.starts_with(&format!("{prof}\\")) { &low[prof.len() + 1..] } else { low.get(3..).unwrap_or("") };
    let mut out: Vec<String> = vec![];
    let parts: Vec<&str> = rest.split('\\').collect();
    for (i, part) in parts.iter().enumerate() {
        let name = if i + 1 == parts.len() { part.strip_suffix(".exe").unwrap_or(part) } else { part };
        let useful = name.len() >= 2 && !GENERIC.contains(&name) && !name.starts_with(|c: char| c.is_ascii_digit()) && !name.starts_with("app-");
        if useful && !out.iter().any(|o| o == name) {
            out.push(name.to_string());
        }
    }
    let word: String = company.trim().chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase();
    if word.len() >= 3 && !GENERIC.contains(&word.as_str()) && !out.contains(&word) {
        out.push(word);
    }
    out
}

/// Whether a folder's name is one of a program's own names (own_names): the same, or begun by a long one
/// (NeteaseWinDev by "netease")
pub fn named_own(folder: &str, names: &[String]) -> bool {
    let f = folder.to_lowercase();
    !GENERIC.contains(&f.as_str()) && names.iter().any(|n| *n == f || n.len() >= 5 && f.starts_with(n.as_str()))
}

/// Folders right in ProgramData that are Windows' or every program's, never one program's own
const SYSTEM_DATA: &[&str] = &["microsoft", "windows", "packages", "package cache", "ssh", "softwaredistribution", "usoprivate", "usoshared", "application data", "desktop", "documents", "start menu", "templates", "regid.1991-06.com.microsoft", "prismguard"];

/// Inside your user folder: the parts Windows' shell reads inside every program that opens a file through it
const SHELL_PARTS: &[&str] = &[r"appdata\roaming\microsoft\windows\recent", r"appdata\roaming\microsoft\windows\libraries", r"appdata\roaming\microsoft\windows\sendto", r"appdata\roaming\microsoft\windows\network shortcuts", "links", "favorites", "searches"];

/// Folders of other programs that hold what lets anyone in as you, or all you did online: browsers' profiles (cookies,
/// saved passwords), password managers, wallets, mail, other chat and remote-desktop programs' sessions, PrismGuard's
/// own. Never a program's own by its name, because a program's names come from where it was installed and from the
/// maker its file names, both chosen by whoever made it, and because one maker's other products would count too (QQ
/// and Tencent\QQBrowser). A refusal there is shown as a stop instead.
const SECRETS: &[&str] = &[
    // browsers
    "google", "chromium", "bravesoftware", "opera software", "vivaldi", "yandex", "mozilla", "waterfox", "librewolf", "moonchild productions",
    "thorium", "maxthon", "maxthon3", "maxthon5", "centbrowser", "coccoc", "360chrome", "360chromex", "360se6", "360browser", "sogouexplorer",
    "qqbrowser", "ucbrowser", "liebao", "2345explorer", "quark", "the browser company", "epic privacy browser", "slimjet",
    // mail
    "thunderbird", "mailbird", "em client", "foxmail", "postbox",
    // passwords
    "keepass", "keepassxc", "bitwarden", "1password", "agilebits", "dashlane", "lastpass", "enpass", "nordpass", "roboform", "proton pass",
    // wallets
    "electrum", "electrum-ltc", "exodus", "ethereum", "bitcoin", "litecoin", "dogecoin", "monero", "zcash", "atomic", "ledger live",
    "trezor suite", "wasabi", "wasabiwallet", "guarda", "coinomi", "jaxx", "jaxx liberty", "binance", "armory",
    // other chat programs' sessions
    "telegram desktop", "discord", "discordcanary", "discordptb", "signal", "slack", "whatsapp", "element",
    // keys, saved servers, remote desktops
    "gnupg", "github cli", "github desktop", "gcloud", "filezilla", "mobaxterm", "termius", "openvpn", "openvpn connect", "anydesk",
    "teamviewer", "todesk", "rustdesk", "oray",
    "prismguard",
];

/// Whether a file or folder lies in one of those (SECRETS): its first or second folder in AppData's three parts or in
/// ProgramData
pub fn holds_secrets(path: &str, roots: &Roots) -> bool {
    let p = norm(path);
    let prof = norm(&roots.profile);
    let areas = [norm(&roots.program_data), format!(r"{prof}\appdata\roaming"), format!(r"{prof}\appdata\local"), format!(r"{prof}\appdata\locallow")];
    areas.iter().filter(|a| a.len() > 3).any(|a| p.strip_prefix(a.as_str()).and_then(|r| r.strip_prefix('\\')).is_some_and(|rest| rest.split('\\').take(2).any(|f| SECRETS.contains(&f))))
}

/// What a refused file or folder `res` is (Refusal), for a program known by `names` (own_names) that may use `allowed`
pub fn classify_refusal(res: &str, names: &[String], allowed: &[String], places: &[Place], shared: &[String], roots: &Roots) -> Refusal {
    if !refusal_is_news(res, allowed, places, shared) {
        return Refusal::Nothing;
    }
    let p = norm(res);
    let inside = |root: &str| {
        let r = norm(root);
        !r.is_empty() && (p == r || p.strip_prefix(&r).is_some_and(|x| x.starts_with('\\')))
    };
    // yours: what you protected, whatever else it is
    if places.iter().any(|k| inside(&k.path)) {
        return Refusal::News;
    }
    let (prof, data, public) = (norm(&roots.profile), norm(&roots.program_data), norm(&roots.public));
    let parent = |d: &str| d.rsplit_once('\\').map(|x| x.0.to_string()).unwrap_or_default();
    // a whole drive, C:\Users, your user folder, ProgramData, AppData and its three parts as a whole
    let wholes = [parent(&prof), prof.clone(), data.clone(), format!(r"{prof}\appdata"), format!(r"{prof}\appdata\roaming"), format!(r"{prof}\appdata\local"), format!(r"{prof}\appdata\locallow")];
    if p.len() <= 3 && p.as_bytes().get(1) == Some(&b':') || wholes.iter().any(|w| !w.is_empty() && *w == p) {
        return Refusal::Shell;
    }
    if !prof.is_empty() && SHELL_PARTS.iter().any(|s| inside(&format!(r"{prof}\{s}"))) {
        return Refusal::Shell;
    }
    if !public.is_empty() && inside(&public) {
        let rest = p.get(public.len() + 1..).unwrap_or("");
        let first = rest.split('\\').next().unwrap_or("");
        // the desktop all users share: the shell shows it on yours (it holds shortcuts to what is installed)
        if first.is_empty() || first == "desktop" || first == "libraries" {
            return Refusal::Shell;
        }
        return Refusal::Shared(cased(res, public.len() + 1 + first.len()));
    }
    // another program's secrets, whatever the program's names say: a stop
    if holds_secrets(res, roots) {
        return Refusal::News;
    }
    // its own data: right in ProgramData, or in AppData under one of its own names
    let areas = [(data.clone(), true), (format!(r"{prof}\appdata\roaming"), false), (format!(r"{prof}\appdata\local"), false), (format!(r"{prof}\appdata\locallow"), false)];
    for (area, any) in areas {
        if area.is_empty() || !p.starts_with(&format!("{area}\\")) {
            continue;
        }
        let rest: Vec<&str> = p[area.len() + 1..].split('\\').collect();
        let first = rest[0];
        let own = named_own(first, names);
        if !own && (!any || SYSTEM_DATA.contains(&first) || first.starts_with("regid.")) {
            break;
        }
        // under a maker's folder (Tencent), the program's own folder in it (Tencent\qimei), not all the maker's
        let deep = own && rest.len() >= 2 && !rest[1].contains('.');
        let take = if deep { first.len() + 1 + rest[1].len() } else { first.len() };
        return Refusal::Own(cased(res, area.len() + 1 + take));
    }
    Refusal::News
}

/// The first `len` bytes of `res` as written (counted in its lower-case form, norm; where lower-casing changed the
/// length, the lower-case form)
fn cased(res: &str, len: usize) -> String {
    let r = res.replace('/', "\\");
    let low = norm(&r);
    let src = if r.len() >= low.len() && r[..low.len()].to_lowercase() == low { r } else { low };
    src.get(..len).unwrap_or(&src).to_string()
}

/// The folders PrismGuard allowed programs by itself (Refusal::Own), and the ones you took away again: kept as a
/// blob of the store (LEARNED), written by PrismGuardRun after a program ran and by the window
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Learned {
    /// (program, folder): allowed; taken away by you (not allowed again)
    pub yes: Vec<(String, String)>,
    pub no: Vec<(String, String)>,
}

pub const LEARNED: &str = "learned";

impl Learned {
    pub fn from_text(t: &str) -> Learned {
        let mut l = Learned::default();
        for line in t.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            match f.as_slice() {
                ["yes", exe, dir] => l.yes.push((exe.to_string(), dir.to_string())),
                ["no", exe, dir] => l.no.push((exe.to_string(), dir.to_string())),
                _ => {}
            }
        }
        l
    }

    pub fn to_text(&self) -> String {
        let mut s = String::new();
        for (exe, dir) in &self.yes {
            s += &format!("yes\t{exe}\t{dir}\n");
        }
        for (exe, dir) in &self.no {
            s += &format!("no\t{exe}\t{dir}\n");
        }
        s
    }

    /// Allows `dir` to `exe` unless you took it away; whether that is new
    pub fn add(&mut self, exe: &str, dir: &str) -> bool {
        let (e, d) = (exe.to_lowercase(), dir.to_string());
        let same = |x: &(String, String)| x.0 == e && x.1.eq_ignore_ascii_case(&d);
        if self.yes.iter().any(same) || self.no.iter().any(same) {
            return false;
        }
        self.yes.push((e, d));
        true
    }

    /// Takes `dir` away from `exe` for good
    pub fn take_away(&mut self, exe: &str, dir: &str) {
        let e = exe.to_lowercase();
        self.yes.retain(|x| !(x.0 == e && x.1.eq_ignore_ascii_case(dir)));
        if !self.no.iter().any(|x| x.0 == e && x.1.eq_ignore_ascii_case(dir)) {
            self.no.push((e, dir.to_string()));
        }
    }

    /// The folders allowed to `exe`
    pub fn of(&self, exe: &str) -> Vec<String> {
        let e = exe.to_lowercase();
        self.yes.iter().filter(|x| x.0 == e).map(|x| x.1.clone()).collect()
    }
}

/// A desktop.ini: Windows' note on how Explorer names and shows a folder. Programs read it through Windows' shell
/// all the time; it is no secret, so it is neither stopped nor counted.
pub fn desktop_ini(path: &str) -> bool {
    file_name(path.trim_end_matches(['\\', '/'])).eq_ignore_ascii_case("desktop.ini")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;

    #[test]
    fn what_refusals_are() {
        let roots = Roots { profile: r"C:\Users\Demo".into(), program_data: r"C:\ProgramData".into(), public: r"C:\Users\Public".into() };
        let places = vec![Place::new("SSH 密钥", r"C:\Users\Demo\.ssh"), Place::new("桌面", r"C:\Users\Demo\Desktop")];
        let names = own_names(r"C:\Program Files\Tencent\QQNT\QQ.exe", "Tencent", &roots.profile);
        assert_eq!(names, vec!["tencent", "qqnt", "qq"]);
        let allowed = vec![r"C:\Users\Demo\AppData\Roaming\QQ".to_string()];
        let c = |r: &str| classify_refusal(r, &names, &allowed, &places, &[], &roots);
        assert_eq!(c(r"C:\ProgramData\Tencent\qimei\Global.db"), Refusal::Own(r"C:\ProgramData\Tencent\qimei".into()));
        assert_eq!(c(r"C:\ProgramData\Tencent\qimei"), Refusal::Own(r"C:\ProgramData\Tencent\qimei".into()));
        assert_eq!(c(r"C:\ProgramData\xfolder\checkpoint.dat"), Refusal::Own(r"C:\ProgramData\xfolder".into()));
        assert_eq!(c(r"C:\Users\Demo\AppData\Roaming\Tencent\libsdk\Seconfig.dat"), Refusal::Own(r"C:\Users\Demo\AppData\Roaming\Tencent\libsdk".into()));
        assert_eq!(c(r"C:\Users\Demo\AppData\Roaming\Tencent\beacon\GlobalMgr.db"), Refusal::Own(r"C:\Users\Demo\AppData\Roaming\Tencent\beacon".into()));
        // another maker's data in AppData, Windows' own in ProgramData: stops
        assert_eq!(c(r"C:\Users\Demo\AppData\Roaming\Mozilla\Firefox\profiles.ini"), Refusal::News);
        assert_eq!(c(r"C:\ProgramData\Microsoft\Crypto\RSA"), Refusal::News);
        assert_eq!(c(r"C:\Users\Demo\.ssh"), Refusal::News);
        assert_eq!(c(r"C:\Users\Demo\Desktop"), Refusal::News);
        assert_eq!(c(r"C:\Users\Public\Documents\Tencent\QQ\UserDataInfo.ini"), Refusal::Shared(r"C:\Users\Public\Documents".into()));
        assert_eq!(c(r"C:\Users\Public\Music"), Refusal::Shared(r"C:\Users\Public\Music".into()));
        for shell in [r"D:", r"G:\", r"C:\Users", r"C:\ProgramData", r"C:\Users\Demo\Links", r"C:\Users\Demo\AppData\Roaming\Microsoft\Windows\Recent\AutomaticDestinations\0123456789abcdef.automaticDestinations-ms", r"C:\Users\Public"] {
            // hidden either way: C:\Users is also on the way to its own folder
            assert!(matches!(c(shell), Refusal::Shell | Refusal::Nothing), "{shell}");
        }
        // the same maker's browser, and a program that names its maker "Google": never its own
        assert_eq!(c(r"C:\Users\Demo\AppData\Local\Tencent\QQBrowser\User Data\Default\Cookies"), Refusal::News);
        let liar = own_names(r"C:\Program Files\Demo\demo.exe", "Google LLC", &roots.profile);
        assert_eq!(classify_refusal(r"C:\Users\Demo\AppData\Local\Google\Chrome\User Data\Default\Login Data", &liar, &[], &places, &[], &roots), Refusal::News);
        let prism = own_names(r"C:\Program Files\Prism\prism.exe", "", &roots.profile);
        assert_eq!(classify_refusal(r"C:\Users\Demo\AppData\Local\PrismGuard\settings.pgs", &prism, &[], &places, &[], &roots), Refusal::News);
        assert!(holds_secrets(r"C:\ProgramData\Bitwarden", &roots) && !holds_secrets(r"C:\ProgramData\Tencent\qimei", &roots));
        assert!(!holds_secrets(r"C:\Users\Demo\Documents\Google", &roots), "only data folders of programs");
        let ne = own_names(r"C:\Program Files\NetEase\CloudMusic\cloudmusic.exe", "NetEase", &roots.profile);
        assert_eq!(classify_refusal(r"C:\ProgramData\NeteaseWinDev\isc.dat", &ne, &[], &places, &[], &roots), Refusal::Own(r"C:\ProgramData\NeteaseWinDev".into()));
        // in your user folder, your name is none of the program's
        assert_eq!(own_names(r"C:\Users\Demo\AppData\Local\Programs\Foo Bar\foo.exe", "", &roots.profile), vec!["foo bar", "foo"]);
        let mut l = Learned::default();
        assert!(l.add(r"C:\Apps\Demo.exe", r"C:\ProgramData\Demo"));
        assert!(!l.add(r"c:\apps\demo.exe", r"c:\programdata\demo"));
        l.take_away(r"C:\Apps\Demo.exe", r"C:\ProgramData\Demo");
        assert!(!l.add(r"C:\Apps\Demo.exe", r"C:\ProgramData\Demo"));
        assert_eq!(Learned::from_text(&l.to_text()), l);
    }

    #[test]
    fn which_refusals_are_news() {
        let places = [Place::new("文档", r"C:\Users\demo\Documents"), Place::new("桌面", r"C:\Users\demo\Desktop"), Place::new("税务", r"D:\Share\Tax")];
        let allowed = vec![r"C:\Users\demo\Documents\Chat Files".to_string(), r"C:\Users\demo\AppData\Roaming\Chat".to_string(), r"D:\Share".to_string()];
        let shared = vec![r"C:\Users\demo\AppData\Local\Microsoft\Windows\Caches".to_string()];
        let news = |r: &str| refusal_is_news(r, &allowed, &places, &shared);
        // its own folder, though in 文档; the folders on the way to it and to its settings
        for r in [r"C:\Users\demo\Documents\Chat Files\global", r"C:\Users\demo\Documents\Chat Files", "C:\\", "C:", r"C:\Users", r"C:\Users\demo", r"C:\Users\demo\AppData", r"C:\Users\demo\Documents\", r"C:\Users\demo\AppData\Local\Microsoft\Windows\Caches\x.db"] {
            assert!(!news(r), "{r}");
        }
        // the rest of 文档, another place, a place inside an allowed folder, Windows' jump lists, another drive
        for r in [r"C:\Users\demo\Documents\报告.docx", r"C:\Users\demo\Desktop", r"D:\Share\Tax\2025.xlsx", r"C:\Users\demo\AppData\Roaming\Microsoft\Windows\Recent", "G:\\", r"C:\Users\demo\AppData\Roaming\Chatter"] {
            assert!(news(r), "{r}");
        }
    }

    #[test]
    fn folders_offered_after_a_refusal() {
        assert_eq!(grant_for(r"~\AppData\Roaming\DemoMaker\Demo\config.db").as_deref(), Some(r"~\AppData\Roaming\DemoMaker"));
        assert_eq!(grant_for(r"~\AppData\Local\Temp\x.tmp"), None);
        assert_eq!(grant_for(r"~\AppData\Roaming"), None);
        assert_eq!(grant_for(r"~\Documents\Demo Files\a\b.txt").as_deref(), Some(r"~\Documents\Demo Files"));
        assert_eq!(grant_for(r"~\Desktop"), None);
        assert_eq!(grant_for(r"D:\Demo\Data\file.db").as_deref(), Some(r"D:\Demo\Data"));
        assert_eq!(grant_for(r"D:\file.db"), None);
        assert_eq!(grant_for("照片"), None);
    }
}
