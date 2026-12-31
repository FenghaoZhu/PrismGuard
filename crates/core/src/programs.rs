//! What PrismGuard knows about particular programs: the folders they keep their own settings and data in, which
//! ones are chat programs or launchers, which are Windows' own.

use crate::record::split_target;
use crate::words::unidentified;

/// The folders a program keeps its own settings and logs in, in your AppData folders, without which it can't
/// start at all. In a container they are allowed along with the program's own folder. Found by starting the
/// program in a container (QQ: "EPERM: operation not permitted, mkdir …\\AppData\\Roaming\\QQ\\log"). A name
/// ending in "*" stands for every folder there whose name starts so (pg_win::own_settings finds them).
pub fn own_settings(exe: &str) -> &'static [(AppData, &'static str)] {
    match exe_name(exe).as_str() {
        "qq.exe" => &[(AppData::Roaming, "QQ")],
        // Weixin 4 (WeChat): its settings, sign-in and plugins; without it, it ends right after starting
        "weixin.exe" => &[(AppData::Roaming, r"Tencent\xwechat")],
        // NetEase Cloud Music: its settings and sign-in; without it, it starts as if it had never been used
        "cloudmusic.exe" => &[(AppData::Local, r"NetEase\CloudMusic"), (AppData::Local, "CEF")],
        // DingTalk (its launcher hands over to DingTalk.exe): its settings, sign-in and chats in Roaming; its built-in
        // browser's data in Local, in a folder named after the browser's version ("DingTalk_133")
        "dingtalk.exe" | "dingtalklauncher.exe" => &[(AppData::Roaming, "DingTalk"), (AppData::Local, "DingTalk_*")],
        // Zoom: without its data folder no window of it ever comes up
        "zoom.exe" => &[(AppData::Roaming, "Zoom"), (AppData::Local, "Zoom")],
        // Tencent Meeting: without it only a small window with an error comes up
        "wemeetapp.exe" => &[(AppData::Roaming, r"Tencent\WeMeet"), (AppData::Local, r"Tencent\WeMeet")],
        _ => &[],
    }
}

/// Which of your AppData folders a program's own folder is in
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppData {
    /// AppData\Roaming
    Roaming,
    /// AppData\Local, which Windows replaces with an empty folder of the container's own when the program asks for it
    Local,
    /// AppData\LocalLow
    LocalLow,
}

/// Folders outside AppData a program uses as its own: (folder, may write). "Music" is your Music folder, wherever
/// you keep it. Only the ones that are there are allowed, and none inside a folder you protected.
pub fn own_elsewhere(exe: &str) -> &'static [(&'static str, bool)] {
    match exe_name(exe).as_str() {
        // NetEase Cloud Music saves the songs you download in C:\CloudMusic (its own choice), and looks for the
        // songs you have in your Music folder
        "cloudmusic.exe" => &[(r"C:\CloudMusic", true), ("Music", false)],
        _ => &[],
    }
}

/// Caches of the graphics card's driver: the driver works inside every program that draws, and keeps the shaders
/// it made there. Every program in a container may use them (they hold nothing of yours). "%ProgramData%" is
/// Windows' ProgramData folder.
pub const DRIVER_CACHES: &[(Option<AppData>, &str)] = &[
    (Some(AppData::Local), "NVIDIA"),
    (Some(AppData::LocalLow), "NVIDIA"),
    (Some(AppData::Local), "AMD"),
    (Some(AppData::LocalLow), "AMD"),
    (Some(AppData::LocalLow), "Intel"),
    (Some(AppData::Local), "D3DSCache"),
    (None, r"%ProgramData%\NVIDIA Corporation\ShadowPlay"),
    (None, r"%ProgramData%\NVIDIA Corporation\umdlogs"),
];

/// Windows' own caches and the fonts installed for you or by Office: Windows' code reads them inside every program,
/// and they hold nothing of yours. Readable in every container where Windows lets you change who reads them; a
/// refusal of one is not news either way. "%ProgramData%" is Windows' ProgramData folder.
pub const SHARED_READ: &[(Option<AppData>, &str)] = &[
    (Some(AppData::Local), r"Microsoft\Windows\Caches"),
    (Some(AppData::Local), r"Microsoft\Windows\Fonts"),
    (None, r"%ProgramData%\Microsoft\Windows\Caches"),
    (None, r"%ProgramData%\Microsoft Office\Windows\Fonts"),
];

/// Folders inside a program's own settings folder (own_settings) that stay closed to it. Weixin keeps the update
/// it downloaded there; at its next start it hands over to its updater, which needs administrator rights to put
/// it into Program Files. A program in a container never gets those (tried: Windows refuses, Weixin shows "更新出现
/// 问题", and no window of Weixin ever comes), so with the folder closed it starts the version that is installed.
/// You update it yourself, with the installer from its website.
pub fn own_closed(exe: &str) -> &'static [(AppData, &'static str)] {
    match exe_name(exe).as_str() {
        "weixin.exe" => &[(AppData::Roaming, r"Tencent\xwechat\update")],
        _ => &[],
    }
}

/// Programs built on Chromium (Electron) that this list knows; others are recognised by their files (pg_win::chromium).
/// Chromium's own sandbox can't be made inside the container, and the program then ends at once (0x80000003): it is
/// started with "--no-sandbox". The container still holds the whole program.
pub fn known_chromium(exe: &str) -> bool {
    // Weixin 4 is not built on Chromium, but its library for helper programs (mmmojo_64.dll) has Chromium's sandbox
    // in it: without "--no-sandbox" it stops itself (0x80000003) within half a minute, before any window (tried)
    matches!(exe_name(exe).as_str(), "qq.exe" | "weixin.exe")
}

/// A program's file name, lower case
pub(crate) fn exe_name(exe: &str) -> String {
    exe.rsplit(['\\', '/']).next().unwrap_or(exe).to_ascii_lowercase()
}

/// Where a chat program keeps its chat history unless you chose another folder in it: folders in your Documents
/// folder. A container keeps them closed until they are allowed, and then the program starts without any chats.
pub fn chat_folders(exe: &str) -> &'static [&'static str] {
    match exe_name(exe).as_str() {
        // QQ (the new QQ too) and TIM
        "qq.exe" | "tim.exe" => &["Tencent Files"],
        // WeChat 3 keeps "WeChat Files"; Weixin 4 keeps "xwechat_files"
        "wechat.exe" | "weixin.exe" => &["WeChat Files", "xwechat_files"],
        _ => &[],
    }
}

/// A chat program: it may use your 下载 folder and the network from the start when put in its container. Those
/// with chat folders in Documents (chat_folders), and DingTalk, which keeps its chats in its own settings folder.
/// A launcher that starts the real program and ends (DingTalk's, through Windows' ShellExecuteEx): the real program's
/// path. A running copy is looked for under both, and the container's two helpers (the notification-area icon, the
/// AppData\Local folder) go on from the launcher to the real program.
pub fn real_program(exe: &str) -> Option<String> {
    let dir = exe.replace('/', "\\");
    let dir = dir.rsplit_once('\\')?.0;
    match exe_name(exe).as_str() {
        "dingtalklauncher.exe" => Some(format!(r"{dir}\main\current\DingTalk.exe")),
        _ => None,
    }
}

pub fn chat_program(exe: &str) -> bool {
    !chat_folders(exe).is_empty() || matches!(exe_name(exe).as_str(), "dingtalk.exe" | "dingtalklauncher.exe")
}

/// A record of a program using its own data: a file in its chat folder (chat_folders), such as QQ reading and
/// writing its message database in 文档\Tencent Files, many times a minute. Such records are summed up apart, so
/// that they don't drown what other programs did.
pub fn own_data(exe: &str, target: &str) -> bool {
    let names = chat_folders(exe);
    match split_target(target) {
        (_, Some(file)) if !names.is_empty() => file.split('\\').any(|c| names.iter().any(|n| c.eq_ignore_ascii_case(n))),
        _ => false,
    }
}

/// The folder to offer a contained program that was refused `target` (a record's target: "~\\…" or a full path):
/// in AppData, the folder of the program's maker ("~\\AppData\\Roaming\\Maker"); elsewhere in your user folder,
/// two levels in ("~\\Documents\\Project"); on another drive, the folder holding it. None where that would open too
/// much (your whole user folder, all of AppData, the temporary files, a drive). The caller checks it is a folder.
pub fn grant_for(target: &str) -> Option<String> {
    let parts: Vec<&str> = target.split('\\').filter(|p| !p.is_empty()).collect();
    if parts.first() == Some(&"~") {
        if parts.get(1).is_some_and(|p| p.eq_ignore_ascii_case("AppData")) {
            (parts.len() >= 4 && !parts[3].eq_ignore_ascii_case("Temp")).then(|| parts[..4].join("\\"))
        } else {
            (parts.len() >= 3).then(|| parts[..3].join("\\"))
        }
    } else if parts.len() >= 3 && parts[0].len() == 2 && parts[0].ends_with(':') {
        Some(parts[..parts.len() - 1].join("\\"))
    } else {
        None
    }
}

/// The folders made inside a program's stand-in user folder (its %USERPROFILE% while masked)
pub const STAND_IN_DIRS: [&str; 8] = ["Documents", "Desktop", "Downloads", "Pictures", "Videos", "Music", r"AppData\Roaming", r"AppData\Local"];

/// The name of a program's stand-in folder: the same for the same program file, whatever the case of its path
pub fn mask_id(exe: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in exe.to_lowercase().replace('/', "\\").bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let file = exe.rsplit(['\\', '/']).next().unwrap_or("").trim_end_matches(".exe").trim_end_matches(".EXE");
    let file: String = file.chars().filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_').take(24).collect();
    format!("{file}-{:08x}", h as u32)
}

/// Folded away with Windows' own components: those, and programs that can't be told
pub fn folded(app: &str, exe: &str) -> bool {
    is_system(exe) || unidentified(app, exe).is_some()
}

/// Programs that come with Windows, told apart so that they can be folded away
pub fn is_system(exe: &str) -> bool {
    let e = exe.to_lowercase();
    e.starts_with(r"c:\windows\") || e.starts_with(r"\systemroot\")
}

/// Programs that only do what whoever started them asks: Windows' own (cmd, PowerShell) and the trusted open-source
/// tools (Git's bash, Python). What one does for another program is that program's doing: Claude Code reading a
/// file through bash is Claude Code reading it.
pub fn is_tool(exe: &str) -> bool {
    is_system(exe) || crate::trusted_builtin(exe).is_some()
}

/// Where people act themselves: File Explorer, and the terminals they type commands in. What runs from there is their
/// own doing, not a program's (a folder window another program opened is browsed by you).
const YOURS: [&str; 11] = ["explorer.exe", "windowsterminal.exe", "openconsole.exe", "wt.exe", "conhost.exe", "alacritty.exe", "wezterm-gui.exe", "mintty.exe", "tabby.exe", "hyper.exe", "warp.exe"];

/// One step up from a tool to the program that started it
#[derive(Debug, PartialEq)]
pub enum Step {
    /// another tool: look at what started it
    Tool,
    /// File Explorer or a terminal (a person), or a process that can't be told: the tool's doing stays its own
    Stop,
    /// the program the tool works for
    Actor,
}

/// What a starter of a tool is (`exe` empty: it has ended or can't be told)
pub fn step(exe: &str) -> Step {
    let file = exe.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
    if exe.is_empty() || YOURS.contains(&file.as_str()) {
        Step::Stop
    } else if is_tool(exe) {
        Step::Tool
    } else {
        Step::Actor
    }
}

/// The target of a connection to a proxy on this computer (the address and the port a program set as its proxy):
/// where the proxy takes it can't be seen
pub const PROXY: &str = "@proxy";

/// The ports of proxies on this computer in a proxy setting: Windows' ("127.0.0.1:8118", "http=localhost:7890;
/// socks=127.0.0.1:7891") or a program's ("http://127.0.0.1:8118", "socks5h://[::1]:1080")
pub fn proxy_ports(setting: &str) -> Vec<u16> {
    let mut v = vec![];
    for part in setting.split([';', ' ', ',']) {
        let part = part.trim();
        let part = part.rsplit_once('=').map_or(part, |(_, a)| a);
        let part = part.split_once("://").map_or(part, |(_, a)| a);
        let part = part.rsplit_once('@').map_or(part, |(_, a)| a).trim_end_matches('/');
        let Some((host, port)) = part.rsplit_once(':') else { continue };
        let host = host.trim_start_matches('[').trim_end_matches(']').to_lowercase();
        let local = host == "localhost" || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback());
        if let (true, Ok(p)) = (local, port.parse::<u16>())
            && p != 0
            && !v.contains(&p)
        {
            v.push(p);
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;

    #[test]
    fn a_chat_programs_own_files() {
        let qq = r"c:\program files\tencent\qqnt\qq.exe";
        assert!(own_data(qq, &file_target("文档", r"Tencent Files\10001\nt_qq\nt_db\nt_msg.db")));
        assert!(!own_data(qq, &file_target("文档", r"工作\报告.docx")));
        assert!(!own_data(qq, "文档"));
        // another program in QQ's folder is news
        assert!(!own_data(r"c:\tools\reader.exe", &file_target("文档", r"Tencent Files\10001\FileRecv\a.pdf")));
    }

    #[test]
    fn unidentified_programs() {
        assert_eq!(unidentified("#3488", ""), Some("3488"));
        assert_eq!(unidentified("#3488", r"C:\Program Files\Demo\demo.exe"), None);
        assert_eq!(unidentified("#", ""), None);
        assert_eq!(unidentified("#Demo", ""), None);
        assert_eq!(unidentified("demo", ""), None);
        assert_eq!(shown_name("#12", "", Lang::Zh), "认不出的程序（进程 12）");
        assert_eq!(shown_name("#12", "", Lang::En), "Unidentified program (process 12)");
        assert_eq!(shown_name("Demo Chat", "", Lang::Zh), "Demo Chat");
        assert!(folded("#12", ""));
        assert!(!folded("Demo Chat", r"C:\Program Files\Demo\demo.exe"));
        let l = Line { app: "#12".into(), exe: Default::default(), kind: Kind::Clipboard, target: "它自己".into(), outcome: Outcome::Seen, count: 1, first: 0, last: 0, new: false, files: vec![], more: false };
        assert!(sentence(&l, Lang::Zh).starts_with("认不出的程序（进程 12）"));
    }

    #[test]
    fn whom_a_tool_works_for() {
        let claude_code = r"C:\Users\Demo\AppData\Local\Demo\claude-code\2.1.0\claude.exe";
        assert_eq!(step(r"C:\Program Files\Git\usr\bin\bash.exe"), Step::Tool);
        assert_eq!(step(r"C:\WINDOWS\System32\cmd.exe"), Step::Tool);
        assert_eq!(step(claude_code), Step::Actor);
        assert_eq!(step(r"C:\Program Files\WindowsApps\Microsoft.WindowsTerminal_1.0_x64__8wekyb3d8bbwe\WindowsTerminal.exe"), Step::Stop, "you typing");
        assert_eq!(step(""), Step::Stop);
        assert_eq!(step(r"C:\WINDOWS\Explorer.EXE"), Step::Stop, "you, in File Explorer");
        assert!(is_tool(r"C:\Users\Demo\.cargo\bin\cargo.exe") && !is_tool(claude_code));
    }

    #[test]
    fn proxies_on_this_computer() {
        assert_eq!(proxy_ports("127.0.0.1:8118"), vec![8118]);
        assert_eq!(proxy_ports("http=127.0.0.1:7890;https=127.0.0.1:7890;socks=localhost:7891"), vec![7890, 7891]);
        assert_eq!(proxy_ports("http://127.0.0.1:8118/"), vec![8118]);
        assert_eq!(proxy_ports("socks5h://user:pw@[::1]:1080"), vec![1080]);
        assert!(proxy_ports("proxy.example.com:8080").is_empty(), "a proxy elsewhere is seen as the connection it is");
        assert!(proxy_ports("192.0.2.1:3128").is_empty() && proxy_ports("").is_empty() && proxy_ports("127.0.0.1").is_empty());
    }
}
