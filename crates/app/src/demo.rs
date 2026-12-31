//! Made-up records, programs and start-up entries for --demo: pictures with nobody's data.

use pg_core::{Event, Kind, Outcome};
use std::collections::HashMap;

/// Made up for showing the window: no real program or person is meant
pub(crate) fn sample() -> Vec<Event> {
    let base = pg_store::now() - 3600 * 20;
    let e = |at: u64, app: &str, kind, target: &str, outcome, first| Event { at: base + at, app: app.into(), exe: format!(r"C:\Program Files\{app}\{app}.exe").into(), kind, target: target.into(), outcome, first, count: 1 };
    let mut v = vec![];
    for i in 0..23 {
        v.push(e([48_000, 61_000, 69_000][i as usize % 3] + i * 4, "示例网盘", Kind::Open, "照片", Outcome::Blocked, false));
    }
    v.push(e(59_800, "示例网盘", Kind::Protected, "", Outcome::Seen, false));
    for i in 0..4 {
        v.push(e(52_000 + i * 2400, "示例聊天", Kind::Clipboard, "示例浏览器", Outcome::Seen, i == 0));
    }
    for (i, f) in ["季度报告.docx", "预算.xlsx", "会议纪要.docx"].iter().enumerate() {
        v.push(e(40_000 + i as u64 * 600, "示例阅读器", Kind::Open, &pg_core::file_target("工作文档", f), Outcome::Seen, i == 0));
    }
    v.push(e(43_000, "示例阅读器", Kind::Open, &pg_core::file_target("下载", "示例说明.pdf"), Outcome::Seen, true));
    v.push(e(46_500, "示例游戏启动器", Kind::Autostart, "注册表（只对你）", Outcome::Seen, true));
    v.push(e(35_200, "示例会议", Kind::Microphone, "", Outcome::Seen, true));
    for i in 0..6 {
        v.push(e(20_000 + i * 3000, "示例工具", Kind::Mask, "", Outcome::Masked, false));
    }
    for (i, d) in ["chat.example.com", "cdn.example.net", "stats.example.org", "files.example.com"].iter().enumerate() {
        v.push(e(30_000 + i as u64 * 4000, "示例聊天", Kind::Lookup, d, Outcome::Seen, i == 0));
    }
    for i in 0..8 {
        v.push(e(10_000 + i * 5000, "示例下载器", Kind::Lookup, "files.example.com", Outcome::Seen, i == 0));
    }
    v.push(e(68_000, "示例备份", Kind::Protected, "", Outcome::Blocked, true));
    // more made-up stops, of every kind, for Net's picture
    for (i, f) in ["desktop.ini", "季度报告.docx", "desktop.ini"].iter().enumerate() {
        v.push(e(62_000 + i as u64 * 900, "示例聊天", Kind::Open, &pg_core::file_target(["工作文档", "工作文档", "照片"][i], f), Outcome::Blocked, false));
    }
    for i in 0..5 {
        v.push(e(55_000 + i * 1800, "示例聊天", Kind::Open, r"~\AppData\Roaming\示例统计", Outcome::Blocked, false));
    }
    v.push(e(57_000, "示例聊天", Kind::Clipboard, "", Outcome::Blocked, false));
    v.push(e(64_500, "示例会议", Kind::Microphone, "", Outcome::Blocked, true));
    for i in 0..9 {
        v.push(e(44_000 + i * 2600, "示例下载器", Kind::Connect, "files.mirror.example", Outcome::Blocked, false));
    }
    v.push(e(15_000, "Windows 资源管理器", Kind::Clipboard, "示例笔记", Outcome::Seen, false));
    // a program going online through a proxy on this computer: where to can't be seen
    for i in 0..60 {
        v.push(e(26_000 + i * 700, "示例助手", Kind::Connect, pg_core::PROXY, Outcome::Seen, i == 0));
    }
    // and, followed everywhere, reading and changing files of a project outside the protected folders
    let project = [r"D:\示例\项目\README.md", r"D:\示例\项目\src\main.rs", r"D:\示例\项目\src\lib.rs", r"D:\示例\项目\notes.txt"];
    for i in 0..24u64 {
        let kind = if i % 4 == 3 { Kind::Write } else { Kind::Open };
        v.push(e(27_000 + i * 1500, "示例助手", kind, &pg_core::file_target("其他位置", project[i as usize % 4]), Outcome::Seen, i == 0));
    }
    v.extend(sample_week(pg_store::now()));
    v.sort_by_key(|e| e.at);
    v
}

/// Fictional sites (.example names are reserved for examples) of the fictional programs of the demo
pub(crate) const SAMPLE_SITES: [(&str, &[&str]); 5] = [
    ("示例浏览器", &["www.news.example", "img.news.example", "video.example", "cdn.video.example", "shop.example", "maps.example", "search.example", "stats.tracker.example"]),
    ("示例聊天", &["chat.example", "files.chat.example", "stats.tracker.example"]),
    ("示例网盘", &["sync.drive.example", "drive.example"]),
    ("示例下载器", &["files.mirror.example", "update.example"]),
    ("示例游戏启动器", &["store.games.example", "cdn.games.example", "stats.tracker.example"]),
];

/// Made up, for the demo: the made-up cloud drive runs
pub(crate) fn demo_running() -> HashMap<String, pg_win::single::Running> {
    let mut m = HashMap::new();
    m.insert(r"c:\program files\示例网盘\示例网盘.exe".to_string(), pg_win::single::Running { pids: vec![1, 2, 3], main: vec![], memory: 186 << 20 });
    m
}

/// `--many N` with --demo: N times as many made-up records, for measuring how the window copes with a busy week
pub(crate) static MANY: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

/// A made-up week for Flare's pictures: more in the day than at night, most in the last hour
fn sample_week(now: u64) -> Vec<Event> {
    let many = MANY.load(std::sync::atomic::Ordering::Relaxed) as u64;
    let mut seed: u64 = 0x5EED_1234;
    let mut rnd = move |n: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % n.max(1)
    };
    let e = |at: u64, app: &str, kind, target: &str, count: u32| Event { at, app: app.into(), exe: format!(r"C:\Program Files\{app}\{app}.exe").into(), kind, target: target.into(), outcome: Outcome::Seen, first: false, count };
    let weights = [10u64, 4, 3, 2, 2];
    let mut v = vec![];
    for ago in 1..(7 * 24) {
        let at_h = now - ago * 3600;
        let (h, _) = pg_store::local_hm(at_h);
        let n = many * if (9..=23).contains(&h) { 18 + rnd(30) } else { rnd(5) };
        for _ in 0..n {
            let mut pick = rnd(weights.iter().sum());
            let p = weights.iter().position(|w| if pick < *w { true } else { pick -= w; false }).unwrap_or(0);
            let (app, sites) = SAMPLE_SITES[p];
            v.push(e(at_h + rnd(3600), app, Kind::Lookup, sites[rnd(sites.len() as u64) as usize], 1 + rnd(3) as u32));
        }
        if (9..=22).contains(&h) && rnd(3) == 0 {
            v.push(e(at_h + rnd(3600), "示例网盘", [Kind::Open, Kind::Write][rnd(2) as usize], &pg_core::file_target("照片", &format!("IMG_{:04}.jpg", rnd(9000) + 1000)), 1 + rnd(4) as u32));
        }
        // an open-source program PrismGuard trusts (pg_core::TRUSTED): set aside, listed on "Programs not watched"
        if (9..=22).contains(&h) && rnd(3) == 0 {
            let file = ["notes.md", "todo.md"][rnd(2) as usize];
            v.push(Event { exe: r"C:\Program Files\Git\cmd\git.exe".into(), ..e(at_h + rnd(3600), "Git", Kind::Open, &pg_core::file_target("工作文档", file), 1 + rnd(3) as u32) });
        }
        if (9..=18).contains(&h) && rnd(4) == 0 {
            v.push(e(at_h + rnd(3600), "示例阅读器", Kind::Open, &pg_core::file_target("工作文档", ["季度报告.docx", "预算.xlsx", "会议纪要.docx"][rnd(3) as usize]), 1));
        }
        if (10..=23).contains(&h) && rnd(5) == 0 {
            v.push(e(at_h + rnd(3600), ["示例聊天", "示例笔记"][rnd(2) as usize], Kind::Clipboard, ["示例浏览器", "示例笔记"][rnd(2) as usize], 1));
        }
        if h == 15 && rnd(2) == 0 {
            v.push(e(at_h + rnd(3600), "示例会议", [Kind::Microphone, Kind::Camera][rnd(2) as usize], "", 1));
        }
    }
    // the last hour, minute by minute
    for m in 0..60 {
        for _ in 0..rnd(6) {
            let (app, sites) = SAMPLE_SITES[[0, 0, 0, 1, 2, 4][rnd(6) as usize]];
            v.push(e(now - m * 60 - rnd(60), app, Kind::Lookup, sites[rnd(sites.len() as u64) as usize], 1 + rnd(2) as u32));
        }
        if rnd(9) == 0 {
            v.push(e(now - m * 60 - rnd(60), "示例网盘", Kind::Open, &pg_core::file_target("照片", "IMG_2041.jpg"), 1));
        }
    }
    v.push(e(now - 600, "示例聊天", Kind::Clipboard, "示例浏览器", 1));
    v.push(e(now - 1500, "示例会议", Kind::Microphone, "", 1));
    v
}

/// Made up for the picker in screenshots
pub(crate) fn sample_programs() -> Vec<pg_win::pick::Program> {
    [("示例网盘", r"C:\Program Files\示例网盘\示例网盘.exe"), ("示例聊天", r"C:\Program Files\示例聊天\示例聊天.exe"), ("示例下载器", r"C:\Program Files\示例下载器\下载器.exe"), ("示例笔记", r"C:\Users\example\AppData\Local\Programs\示例笔记\笔记.exe"), ("示例游戏启动器", r"D:\Games\示例启动器\launcher.exe")]
        .into_iter()
        .map(|(n, e)| pg_win::pick::Program { name: n.into(), exe: e.into() })
        .collect()
}

/// Made-up programs that start by themselves, for the demo
pub(crate) fn sample_autostart() -> Vec<pg_win::Autostart> {
    use pg_win::{Autostart, Source};
    let a = |source, name: &str, exe: &str, enabled, when: &str, key: &str| Autostart { source, name: name.into(), command: format!("\"{exe}\" --background"), exe: exe.into(), enabled, when: when.into(), key: key.into() };
    vec![
        a(Source::RunUser, "示例聊天", r"C:\Program Files\示例聊天\示例聊天.exe", true, "", "Run"),
        a(Source::RunUser, "示例网盘", r"C:\Program Files\示例网盘\示例网盘.exe", true, "", "Run"),
        a(Source::RunMachine, "示例显卡助手", r"C:\Program Files\示例显卡\助手.exe", true, "", "Run"),
        a(Source::StartupUser, "示例笔记.lnk", r"C:\Program Files\示例笔记\示例笔记.exe", false, "", "StartupFolder"),
        a(Source::Task, r"\示例浏览器更新", r"C:\Program Files\示例浏览器\更新.exe", true, "登录时、定时或其他条件\tat sign-in, on a schedule or other condition", ""),
        a(Source::Service, "示例游戏平台服务", r"C:\Program Files\示例游戏平台\服务.exe", true, "", "ExampleGameService"),
        a(Source::RunUser, "示例会议", r"C:\Program Files\示例会议\示例会议.exe", true, "", "Run"),
        a(Source::Task, r"\示例备份\每日备份", r"C:\Program Files\示例备份\示例备份.exe", false, "定时或其他条件\ton a schedule or other condition", ""),
        a(Source::RunMachine, "示例输入法", r"C:\Program Files\示例输入法\输入法.exe", true, "", "Run32"),
    ]
}
