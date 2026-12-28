//! Updates of the installed PrismGuard (the one PrismGuardSetup put in %LOCALAPPDATA%\Programs\PrismGuard; the portable
//! zip has none of this). At most once a day when the window opens, unless switched off in Settings, or when you click
//! "Check for updates", GitHub is asked for PrismGuard's newest release. One click on "Update" downloads its
//! installer, checks it against the SHA-256 GitHub gives for it, and runs it with --update: it closes this
//! PrismGuard, puts the new one in place and opens it again. Nothing else ever goes on the internet (pg_win::http).
use serde_json::Value;
use std::sync::Mutex;

/// Where the releases are
const LATEST: &str = "https://api.github.com/repos/FenghaoZhu/PrismGuard/releases/latest";
/// What an installer's address must begin with: PrismGuard's own releases, nothing else is downloaded
const DOWNLOADS: &str = "https://github.com/FenghaoZhu/PrismGuard/releases/download/";
/// The store's blob with the time of the last check made by itself (seconds)
pub const CHECKED: &str = "update-checked";
const DAY: u64 = 24 * 3600;

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    /// "0.0.19"
    pub version: String,
    /// The installer's address, its size and SHA-256
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum State {
    #[default]
    Idle,
    Checking,
    /// This is the newest
    Latest,
    Found(Release),
    /// Percent downloaded
    Downloading(u8),
    /// The installer runs (and closes this window)
    Starting,
    /// Why the check didn't work, in words for people
    Failed(String),
    /// Why the update didn't work, and what to try again
    InstallFailed(String, Release),
}

static STATE: Mutex<State> = Mutex::new(State::Idle);

pub fn state() -> State {
    STATE.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

fn set(s: State) {
    *STATE.lock().unwrap_or_else(|p| p.into_inner()) = s;
    crate::service::wake();
}

/// Whether this copy can update itself: PrismGuardSetup put it where it is
pub fn available() -> bool {
    crate::sys::installed()
}

/// "v0.0.19" newer than "0.0.18": numbers compared one by one
pub fn newer(tag: &str, mine: &str) -> bool {
    let nums = |v: &str| v.trim().trim_start_matches(['v', 'V']).split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    let (a, b) = (nums(tag), nums(mine));
    (0..a.len().max(b.len())).map(|i| (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0))).find(|(x, y)| x != y).is_some_and(|(x, y)| x > y)
}

/// The installer of GitHub's answer for the newest release, with what it must be. Its SHA-256 from GitHub's own
/// "digest" of the file, or else from the release's notes (each release lists "`PrismGuardSetup-<v>.exe`: `<sha>`").
pub fn parse(json: &[u8]) -> Result<Release, String> {
    let v: Value = serde_json::from_slice(json).map_err(|_| "not GitHub's answer".to_string())?;
    let tag = v["tag_name"].as_str().ok_or("no version")?;
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    if version.is_empty() || !version.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return Err(format!("odd version {tag}"));
    }
    let name = format!("PrismGuardSetup-{version}.exe");
    let asset = v["assets"].as_array().into_iter().flatten().find(|a| a["name"] == name.as_str()).ok_or("no installer in it")?;
    let url = asset["browser_download_url"].as_str().unwrap_or("").to_string();
    if !url.starts_with(DOWNLOADS) {
        return Err("installer elsewhere".into());
    }
    let hex = |s: &str| s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit());
    let digest = asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).filter(|d| hex(d)).map(str::to_lowercase);
    let noted = || {
        let body = v["body"].as_str().unwrap_or("");
        body.lines().filter(|l| l.contains(&name)).flat_map(|l| l.split(|c: char| !c.is_ascii_hexdigit())).find(|w| hex(w)).map(str::to_lowercase)
    };
    let sha256 = digest.or_else(noted).ok_or("no SHA-256 for it")?;
    Ok(Release { version, url, size: asset["size"].as_u64().unwrap_or(0), sha256 })
}

/// Whether the window should ask by itself now: switched on, an installed copy (available), and a day since the last
/// time (or the clock went back)
pub fn due(on: bool, installed: bool, last: Option<u64>, now: u64) -> bool {
    on && installed && last.is_none_or(|t| now.saturating_sub(t) >= DAY || t > now)
}

/// Asks GitHub, in the background
pub fn check() {
    if matches!(state(), State::Checking | State::Downloading(_) | State::Starting) {
        return;
    }
    set(State::Checking);
    std::thread::spawn(|| {
        let r = pg_win::http::get(LATEST, "application/vnd.github+json", 1 << 20, |_, _| {}).and_then(|b| parse(&b));
        set(match r {
            Ok(rel) if newer(&rel.version, env!("CARGO_PKG_VERSION")) => State::Found(rel),
            Ok(_) => State::Latest,
            Err(e) => State::Failed(why(&e)),
        });
    });
}

/// An error in words for people
fn why(e: &str) -> String {
    if e.starts_with("error ") {
        pg_core::tr("连不上 GitHub", "Couldn't reach GitHub")
    } else if e == "HTTP 404" {
        pg_core::tr("还没有发布", "Nothing released yet")
    } else {
        pg_core::tr(&format!("没成功（{e}）"), &format!("Didn't work ({e})"))
    }
}

/// Downloads the installer, checks it and runs it, in the background
pub fn install(rel: Release) {
    if matches!(state(), State::Downloading(_) | State::Starting) {
        return;
    }
    set(State::Downloading(0));
    std::thread::spawn(move || match fetch_and_run(&rel) {
        Ok(()) => set(State::Starting),
        Err(e) => set(State::InstallFailed(why(&e), rel)),
    });
}

/// The release's installer, byte for byte what was published (its SHA-256 and size), or why not
fn download(rel: &Release, mut percent: impl FnMut(u8)) -> Result<Vec<u8>, String> {
    let mut shown = 0u8;
    let bytes = pg_win::http::get(&rel.url, "application/octet-stream", 64 << 20, |n, whole| {
        let pct = whole.filter(|w| *w > 0).map(|w| (n * 100 / w).min(99) as u8).unwrap_or(0);
        if pct != shown {
            shown = pct;
            percent(pct);
        }
    })?;
    if pg_win::http::sha256(&bytes) != rel.sha256 || (rel.size > 0 && bytes.len() as u64 != rel.size) {
        return Err("the download isn't the released file".into());
    }
    Ok(bytes)
}

fn fetch_and_run(rel: &Release) -> Result<(), String> {
    use std::io::{Read, Write};
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::process::CommandExt;
    let bytes = download(rel, |p| set(State::Downloading(p)))?;
    // a folder of its own under a name nobody can guess; the file is made new there (nothing can be waiting at it)
    let hex: String = pg_store::random(8).iter().map(|b| format!("{b:02x}")).collect();
    let dir = std::env::temp_dir().join(format!("PrismGuard-update-{hex}"));
    std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let exe = dir.join(format!("PrismGuardSetup-{}.exe", rel.version));
    std::fs::OpenOptions::new().write(true).create_new(true).open(&exe).and_then(|mut f| f.write_all(&bytes)).map_err(|e| e.to_string())?;
    // held open, others may only read it, and checked once more through this very handle, until the installer runs
    const FILE_SHARE_READ: u32 = 1;
    let mut held = std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(&exe).map_err(|e| e.to_string())?;
    let mut again = vec![];
    held.read_to_end(&mut again).map_err(|e| e.to_string())?;
    if pg_win::http::sha256(&again) != rel.sha256 {
        return Err("the installer changed on disk".into());
    }
    const DETACHED_PROCESS: u32 = 0x8;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
    std::process::Command::new(&exe).arg("--update").current_dir(&dir).creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP).spawn().map_err(|e| e.to_string())?;
    drop(held);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert!(newer("v0.0.19", "0.0.18"));
        assert!(newer("v0.1.0", "0.0.99"));
        assert!(newer("0.0.10", "0.0.9"));
        assert!(!newer("v0.0.18", "0.0.18"));
        assert!(!newer("v0.0.17", "0.0.18"));
    }

    #[test]
    fn what_a_release_offers() {
        let sha = "ab".repeat(32);
        let with_digest = format!(
            r#"{{"tag_name":"v0.0.19","body":"","assets":[{{"name":"PrismGuard-0.0.19-windows-x64.zip","browser_download_url":"https://github.com/FenghaoZhu/PrismGuard/releases/download/v0.0.19/PrismGuard-0.0.19-windows-x64.zip","size":1}},
            {{"name":"PrismGuardSetup-0.0.19.exe","browser_download_url":"https://github.com/FenghaoZhu/PrismGuard/releases/download/v0.0.19/PrismGuardSetup-0.0.19.exe","size":9000000,"digest":"sha256:{sha}"}}]}}"#
        );
        let r = parse(with_digest.as_bytes()).unwrap();
        assert_eq!((r.version.as_str(), r.size, r.sha256.as_str()), ("0.0.19", 9_000_000, sha.as_str()));
        // without GitHub's digest: from the notes
        let noted = r#"{"tag_name":"v0.0.20","body":"SHA-256\n- `PrismGuard-0.0.20-windows-x64.zip`: `1111111111111111111111111111111111111111111111111111111111111111`\n- `PrismGuardSetup-0.0.20.exe`: `2222222222222222222222222222222222222222222222222222222222222222`","assets":[{"name":"PrismGuardSetup-0.0.20.exe","browser_download_url":"https://github.com/FenghaoZhu/PrismGuard/releases/download/v0.0.20/PrismGuardSetup-0.0.20.exe","size":5}]}"#;
        assert_eq!(parse(noted.as_bytes()).unwrap().sha256, "2".repeat(64));
        // an installer from anywhere else, or none to check it by: refused
        let elsewhere = with_digest.replace("https://github.com/FenghaoZhu/PrismGuard/releases/download/v0.0.19/PrismGuardSetup", "https://example.com/PrismGuardSetup");
        assert!(parse(elsewhere.as_bytes()).is_err());
        let unchecked = noted.replace("2222222222222222222222222222222222222222222222222222222222222222", "");
        assert!(parse(unchecked.as_bytes()).is_err());
        assert!(parse(b"{\"message\":\"Not Found\"}").is_err());
    }

    #[test]
    fn once_a_day() {
        let now = 1_800_000_000;
        assert!(due(true, true, None, now) && due(true, true, Some(now - DAY), now));
        assert!(!due(true, true, Some(now - 3600), now), "asked an hour ago");
        assert!(due(true, true, Some(now + 3600), now), "the clock went back");
        assert!(!due(false, true, None, now) && !due(true, false, None, now), "switched off, or the portable copy");
    }

    /// Goes on the internet, and only downloads (the installer isn't run): cargo test -p prismguard -- --ignored published
    #[test]
    #[ignore]
    fn the_published_release_checks_out() {
        let json = pg_win::http::get(LATEST, "application/vnd.github+json", 4 << 20, |_, _| {}).unwrap();
        let rel = parse(&json).unwrap();
        let mut last = 0;
        let bytes = download(&rel, |p| last = p).unwrap();
        assert!(bytes.starts_with(b"MZ") && bytes.len() as u64 == rel.size && last > 0, "{} {}", rel.version, last);
        let mut wrong = rel.clone();
        wrong.sha256 = "0".repeat(64);
        assert!(download(&wrong, |_| {}).is_err(), "a download that doesn't match is refused");
    }
}
