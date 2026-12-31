//! One program's page: starting it protected, what it did, its protection.

use crate::data::stats::{AppStats, CATS, Cat, app_stats};
use crate::data::sums::AppSum;
use crate::home::Home;
use crate::nav::{Page, Sub};
use crate::ui::charts::{day_name, donut, num};
use crate::ui::kit::tone;
use crate::ui::look::{FLARE, MASK, NET, c, icon, w};
use gpui::*;
use gpui::prelude::FluentBuilder;
use pg_core::{Kind, Outcome, sentence};
use std::time::Instant;

impl Home {
    fn kind_word(&self, k: Kind) -> String {
        match k {
            Kind::Read => self.tr("读取", "read"),
            Kind::Write => self.tr("修改", "changed"),
            Kind::Delete => self.tr("删除", "deleted"),
            _ => self.tr("打开", "opened"),
        }
    }

    /// What a program did to the files of one place, in a few words ("打开 12 个文件 · 修改 3 个")
    pub(crate) fn files_words(&self, a: &AppSum, place: &str) -> String {
        let mut parts = vec![];
        for k in [Kind::Open, Kind::Read, Kind::Write, Kind::Delete] {
            if let Some(s) = a.files.get(&(k, place.to_string())) {
                let w = self.kind_word(k);
                let n = s.files.len();
                parts.push(if s.files.is_empty() {
                    self.tr(&format!("{w} {} 次", s.count), &format!("{w} {}×", s.count))
                } else if s.more {
                    self.tr(&format!("{w} 超过 {n} 个文件"), &format!("{w} more than {n} files"))
                } else {
                    self.tr(&format!("{w} {n} 个文件"), &format!("{w} {n} files"))
                });
            }
        }
        parts.join(" · ")
    }

    pub(crate) fn files_page(&self, key: &str, place: &str) -> Div {
        let t = self.t;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let mut body = div().flex().flex_col().gap(px(12.));
        let Some(a) = self.data.app(key) else {
            return body.child(self.dimtext(tr("没有这个程序的记录。", "No records of this program.")));
        };
        let inside = self.data.settings.places.iter().any(|p| p.name == place);
        body = body.child(self.dimtext(if inside {
            tr(&format!("{} 最近 7 天，路径从「{place}」算起。", a.name), &format!("{}, last 7 days; paths start inside {place}.", a.name))
        } else {
            tr(&format!("{} 最近 7 天，在你保护的文件夹以外。", a.name), &format!("{}, last 7 days, outside your protected folders.", a.name))
        }));
        let mut any = false;
        for k in [Kind::Open, Kind::Read, Kind::Write, Kind::Delete] {
            let Some(s) = a.files.get(&(k, place.to_string())) else { continue };
            let files: Vec<&str> = s.files.iter().filter_map(|f| pg_core::split_target(f).1).filter(|f| self.hit(&[f])).collect();
            let w = self.kind_word(k);
            body = body.child(self.section(tr(&format!("{w}的文件（{} 个）", s.files.len()), &format!("Files {w} ({})", s.files.len())), div()));
            if s.files.is_empty() {
                body = body.child(self.card().child(self.dimtext(tr(&format!("较早的记录没有文件名：{} 次。", s.count), &format!("Older records have no file names: {} times.", s.count)))));
                continue;
            }
            any |= !files.is_empty();
            body = body.child(self.table().children(files.iter().enumerate().map(|(i, f)| div().id(ElementId::Name(format!("file-{}-{i}", k as u8).into())).flex().items_center().gap(px(10.)).px(px(16.)).py(px(8.)).border_b_1().border_color(t.rule).child(icon("file", 15., t.dim)).child(div().flex_1().min_w(px(0.)).truncate().child(f.to_string())))));
            if s.more {
                body = body.child(self.dimtext(tr("还有更多文件，没有一一记下名字。", "More files, not all kept by name.")));
            }
        }
        if !any && !self.q.is_empty() {
            body = body.child(self.not_found());
        }
        body
    }

    pub(crate) fn sites_page(&self, key: &str) -> Div {
        let t = self.t;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let mut body = div().flex().flex_col().gap(px(12.));
        let Some(a) = self.data.app(key) else {
            return body.child(self.dimtext(tr("没有这个程序的记录。", "No records of this program.")));
        };
        let rows = |v: &std::collections::BTreeMap<pg_core::Text, u32>, id: &'static str| {
            let mut top: Vec<(&pg_core::Text, &u32)> = v.iter().filter(|(n, _)| self.hit(&[n.as_str()])).collect();
            top.sort_by(|x, y| y.1.cmp(x.1));
            self.table().children(top.into_iter().take(1000).enumerate().map(move |(i, (n, c))| {
                div().id(ElementId::NamedInteger(id.into(), i as u64)).flex().items_center().gap(px(10.)).px(px(16.)).py(px(8.)).border_b_1().border_color(t.rule).child(icon("globe", 15., t.dim)).child(div().flex_1().min_w(px(0.)).truncate().child(pg_core::shown_target(n, self.data.settings.lang))).child(div().text_size(px(12.)).text_color(t.faint).child(format!("×{c}")))
            }))
        };
        body = body.child(self.section(tr(&format!("查过的网址（{} 个）", a.domains.len()), &format!("Server names looked up ({})", a.domains.len())), div()));
        body = body.child(self.dimtext(tr("最近 7 天，次数多的在上面。查过不等于连上了。", "Last 7 days, most often first. Looked up doesn't mean connected.")));
        body = body.child(if a.domains.is_empty() { self.card().child(self.dimtext(tr("没有（或没有在记录）。", "None (or not recorded)."))) } else { rows(&a.domains, "dom") });
        if !a.connects.is_empty() {
            body = body.child(self.section(tr(&format!("连上的服务器（{} 个）", a.connects.len()), &format!("Servers connected to ({})", a.connects.len())), div()));
            body = body.child(self.dimtext(tr("照明弹服务记下的，最近 7 天。", "Recorded by the Flare service, last 7 days.")));
            body = body.child(rows(&a.connects, "conn"));
        }
        body
    }

    pub(crate) fn refused_page(&self, key: &str, cx: &mut Context<Self>) -> Div {
        let tr = |z: &str, e: &str| self.tr(z, e);
        let mut body = div().flex().flex_col().gap(px(12.));
        let Some(a) = self.data.app(key).cloned() else {
            return body.child(self.dimtext(tr("没有这个程序的记录。", "No records of this program.")));
        };
        body = body.child(self.dimtext(tr(
            "最近 7 天被挡住的。它因此不能正常用的话，在这里允许。",
            "What was refused in the last 7 days. Allow it here if the program needs it.",
        )));
        let mine: Vec<&pg_core::Line> = self.stops_of_app(&a.key).into_iter().filter(|l| self.hit(&[&sentence(l, self.lang())])).collect();
        if mine.is_empty() {
            return body.child(self.card().child(self.dimtext(tr("没有。", "Nothing."))));
        }
        body.children(self.stop_days(&mine, Some((&a.exe, &a.name)), cx))
    }

    /// A program: what it did (the long lists open from here), and its protection
    /// What starting it from PrismGuard does now, as a button label; None when it would start unprotected (no
    /// container or mask, or Net or Mask switched off)
    pub(crate) fn start_label(&self, exe: &str) -> Option<String> {
        let rule = self.data.settings.app(exe);
        let contained = self.data.settings.net && (self.data.is_guarded(exe) || rule.is_some_and(|r| r.contained));
        let masked = rule.is_some_and(|r| r.masked() && self.data.settings.mask);
        if contained {
            Some(self.tr("受保护启动", "Start protected"))
        } else if masked {
            Some(self.tr("戴着面具启动", "Start with the mask"))
        } else {
            None
        }
    }

    /// Starts a program as its settings say, as its protected shortcut would; what happened, as a note
    fn start_protected(&mut self, exe: &str, name: &str) {
        use pg_win::single::{Already, Shown};
        let contained = self.data.settings.net && (self.data.is_guarded(exe) || self.data.settings.app(exe).is_some_and(|r| r.contained));
        // running already: its window comes forward, not a second copy in a second container (pg_win::single)
        let already = if self.data.demo || !contained { Already::No } else { pg_win::single::already(exe) };
        self.note = Some(if self.data.demo {
            self.tr(&format!("示例数据：{name} 是虚构的，没有启动。"), &format!("Made-up data: {name} is made up and wasn't started."))
        } else if let Already::Protected(shown) = already {
            match shown {
                Shown::Front | Shown::Unhidden => self.tr(&format!("{name} 已在受保护运行，窗口已调到前面。"), &format!("{name} is already running protected; its window is in front now.")),
                Shown::NoWindow => self.tr(&format!("{name} 已在受保护运行。它的窗口可能收在右下角的托盘里，点它的图标打开。"), &format!("{name} is already running protected. Its window may be in the notification area at the bottom right: click its icon there.")),
            }
        } else if already == Already::Unprotected {
            self.tr(&format!("{name} 已在无保护地运行（可能在右下角的托盘里）。先退出它，再受保护启动。"), &format!("{name} is already running unprotected (maybe in the notification area at the bottom right). Quit it first, then start it protected."))
        } else {
            match crate::sys::run_protected(exe) {
                Ok(()) => self.tr(&format!("正在受保护启动 {name}，窗口可能要几秒才出现。"), &format!("Starting {name} protected; its window may take a few seconds.")),
                Err(e) => self.tr(&format!("没能启动 {name}：{e}"), &format!("{name} couldn't be started: {e}")),
            }
        });
    }

    /// A protected program that runs now: how much it holds, its window back (it may be closed to the notification
    /// area), and ending it
    fn running_card(&self, exe: &str, name: &str, cx: &mut Context<Self>) -> Option<Div> {
        let r = self.running.get(&exe.to_lowercase())?;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let mb = (r.memory + (1 << 19)) >> 20;
        let n = r.pids.len();
        let confirm = self.confirm_end.as_deref() == Some(&exe.to_lowercase());
        let (e1, n1, e2, n2) = (exe.to_string(), name.to_string(), exe.to_string(), name.to_string());
        let what = tr(&format!("正在受保护运行（{n} 个部分，约 {mb} MB）"), &format!("Running protected ({n} parts, about {mb} MB)"));
        let mut card = self.card().child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(self.live_dot(c(crate::ui::look::GOOD), 8., true))
                .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child(what))
                .child(self.btn("show-win", tr("显示窗口", "Show its window"), true).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                    s.show_running(&e1, &n1);
                    cx.notify();
                })))
                .child(self.btn("end-it", if confirm { tr("确定结束？再点一次", "End it? Click again") } else { tr("结束它", "End it") }, false).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                    s.end_running(&e2, &n2);
                    cx.notify();
                }))),
        );
        card = card.child(self.dimtext(if confirm {
            tr("会立刻关闭它，没保存的内容会丢失。", "Closes it at once; unsaved work is lost.")
        } else {
            tr("关掉窗口后它可能还在后台（例如右下角的托盘里），“显示窗口”可以找回。", "Closing its window may leave it running (e.g. in the notification area): \"Show its window\" brings it back.")
        }));
        Some(card)
    }

    fn show_running(&mut self, exe: &str, name: &str) {
        use pg_win::single::Shown;
        self.confirm_end = None;
        let Some(r) = self.running.get(&exe.to_lowercase()).cloned() else { return };
        if self.data.demo {
            self.note = Some(self.tr(&format!("示例数据：{name} 是虚构的，没有窗口。"), &format!("Made-up data: {name} is made up and has no window.")));
            return;
        }
        let procs = if r.main.is_empty() { r.pids.iter().map(|&pid| pg_win::single::Proc { pid, parent: 0, contained: true }).collect() } else { r.main.clone() };
        self.note = Some(match pg_win::single::bring_forward(&procs) {
            Shown::Front | Shown::Unhidden => self.tr(&format!("{name} 的窗口已经调到前面。"), &format!("{name}'s window is in front now.")),
            Shown::NoWindow => self.tr(&format!("没找到 {name} 的窗口：它可能还在启动，或者没有窗口。"), &format!("No window of {name} was found: it may still be starting, or have none.")),
        });
    }

    fn end_running(&mut self, exe: &str, name: &str) {
        let key = exe.to_lowercase();
        if self.confirm_end.as_deref() != Some(&key) {
            self.confirm_end = Some(key);
            return;
        }
        self.confirm_end = None;
        let Some(r) = self.running.get(&key).cloned() else { return };
        if self.data.demo {
            self.note = Some(self.tr(&format!("示例数据：{name} 是虚构的，没有关闭任何程序。"), &format!("Made-up data: {name} isn't real; nothing was closed.")));
            return;
        }
        let n = pg_win::single::end(&r.pids);
        self.check_running();
        self.note = Some(if n == r.pids.len() {
            self.tr(&format!("已关闭 {name}（{n} 个部分）。"), &format!("Closed {name} ({n} parts)."))
        } else {
            self.tr(&format!("结束了 {name} 的 {n} 个进程，另外 {} 个没能结束（可能已自行退出）。", r.pids.len() - n), &format!("Ended {n} of {name}'s processes; {} couldn't be (they may have ended by themselves).", r.pids.len() - n))
        });
    }

    /// The start button of a list row: only where starting from PrismGuard protects the program. While the program
    /// runs protected it is a stop button.
    pub(crate) fn start_btn(&self, id: String, exe: &str, name: &str, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let label = self.start_label(exe)?;
        let on = self.running.contains_key(&exe.to_lowercase());
        let (e, n) = (exe.to_string(), name.to_string());
        Some(self.icon_btn(id, if on { "pause" } else { "play" }, if on { self.tr("关闭", "Stop") } else { label }, false).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            s.start_or_stop(&e, &n);
            cx.notify();
        })))
    }

    /// Starts it protected, or, while it runs protected, ends it (all its processes, as Task Manager's "End task")
    pub(crate) fn start_or_stop(&mut self, exe: &str, name: &str) {
        let Some(r) = self.running.get(&exe.to_lowercase()).cloned() else {
            self.start_protected(exe, name);
            return;
        };
        if self.data.demo {
            self.running.remove(&exe.to_lowercase());
            return;
        }
        let n = pg_win::single::end(&r.pids);
        self.check_running();
        if n < r.pids.len() && self.running.contains_key(&exe.to_lowercase()) {
            self.note = Some(self.tr(&format!("{name} 有 {} 个进程没能关闭。", r.pids.len() - n), &format!("{} of {name}'s processes couldn't be stopped.", r.pids.len() - n)));
        }
    }

    pub(crate) fn app_page(&self, key: &str, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let Some(a) = self.data.app(key).cloned() else {
            return div().child(self.dimtext(tr("没有这个程序的记录。", "No records of this program.")));
        };
        let mut body = div().flex().flex_col().gap(px(14.));
        // what is done most, at the top: starting it protected, and a protected shortcut for next time
        let start = (!a.exe.is_empty()).then(|| self.start_label(&a.exe)).flatten().map(|label| {
            let (e6, n6, e7, n7) = (a.exe.clone(), a.name.clone(), a.exe.clone(), a.name.clone());
            div()
                .flex()
                .flex_none()
                .gap(px(10.))
                .child(self.icon_btn("run", "play", label, true).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                    s.start_protected(&e6, &n6);
                    cx.notify();
                })))
                .child(self.btn("shortcut", tr("桌面快捷方式", "Desktop shortcut"), false).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                    let zh = s.zh();
                    s.note = Some(if s.data.demo {
                        s.tr("示例数据：没有创建快捷方式。", "Made-up data: no shortcut was made.")
                    } else {
                        match crate::sys::make_shortcut(&e7, &n7, &crate::sys::desktop(), zh) {
                            Ok(p) => {
                                let f = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                                s.tr(&format!("已在桌面放了“{f}”，双击即可受保护启动 {n7}。"), &format!("Put \"{f}\" on the desktop: double-click it to start {n7} protected."))
                            }
                            Err(e) => e.to_string(),
                        }
                    });
                    cx.notify();
                })))
        });
        body = body.child(
            div()
                .flex()
                .items_center()
                .gap(px(14.))
                .child(self.badge(&a.exe, &a.name, 40.))
                .child(div().flex_1().min_w(px(0.)).child(div().id("page-title").role(Role::Heading).aria_label(a.name.clone()).text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).child(a.name.clone())).when(!a.exe.is_empty(), |d| d.child(self.dimtext(self.nice(&a.exe)))))
                .children(start),
        );
        if let Some(n) = &self.note {
            body = body.child(self.notice(n.clone(), t.accent));
        }
        body = body.children(self.running_card(&a.exe, &a.name, cx));
        // what it was stopped from, with times: what people open a program on Net's page for
        if let Some(card) = self.app_stops_card(&a.key, &a.exe, &a.name, cx) {
            body = body.child(self.card().child(card));
        }
        body = body.children(self.shared_card(Some(&a.exe), cx));
        let rule = self.data.settings.app(&a.exe).cloned().unwrap_or_default();
        let guarded = !a.exe.is_empty() && self.data.is_guarded(&a.exe);
        if (rule.contained || guarded)
            && !self.chat_missing(&a.exe).is_empty()
            && let Some(card) = self.chat_card(&a.exe, &a.name, cx)
        {
            body = body.child(card);
        }
        // a newer version it downloaded and can't install while protected (pg_win::waiting_update)
        if (rule.contained || guarded)
            && let Some((have, got)) = self.memo(&format!("upd {}", a.exe), 10, || pg_win::waiting_update(&a.exe))
        {
            let n = &a.name;
            body = body.child(self.banner(
                tr(
                    &format!("{n} 有新版本 {got}（现在 {have}），受保护时装不上，请从官网下载安装。"),
                    &format!("{n} has a new version {got} (now {have}) that can't install while protected: install it from its website."),
                ),
                tone(Outcome::Seen),
            ));
        }
        // what it did, in a line each
        let mut did = self.card().child(div().font_weight(FontWeight::SEMIBOLD).child(tr("它做过什么（最近 7 天）", "What it did (last 7 days)")));
        let from: Vec<&str> = a.clip_from.iter().map(pg_core::Text::as_str).take(6).collect();
        did = did.child(if a.clip > 0 { tr(&format!("剪贴板：读取 {} 次，内容来自 {}", a.clip, from.join("、")), &format!("Clipboard: read {} times, content from {}", a.clip, from.join(", "))) } else { tr("剪贴板：没有读取", "Clipboard: not read") });
        did = did.child(match (a.domains.len(), a.connects.len()) {
            (0, 0) => tr("网络：没有查网址（或没有在记录）", "Network: no server names looked up (or not recorded)"),
            (d, 0) => tr(&format!("网络：查过 {d} 个网址"), &format!("Network: looked up {d} server names")),
            (d, s) => tr(&format!("网络：查过 {d} 个网址，连上 {s} 个服务器"), &format!("Network: looked up {d} server names, connected to {s} servers")),
        });
        let devs: Vec<pg_win::DeviceUse> = self.device_uses().into_iter().filter(|u| !a.exe.is_empty() && u.exe.eq_ignore_ascii_case(&a.exe) || a.exe.is_empty() && u.name == a.name).collect();
        let dev_lines: Vec<String> = devs.iter().map(|u| self.device_line(u)).collect();
        did = did.child(if devs.is_empty() { tr("设备：没有用过摄像头、麦克风或定位", "Devices: no camera, microphone or location use") } else { tr(&format!("设备：{}", dev_lines.join("；")), &format!("Devices: {}", dev_lines.join("; "))) });
        // where it starts with Windows from
        let source = |s: pg_win::Source| s.label();
        let auto: Vec<String> = self.autostart.iter().filter(|x| !a.exe.is_empty() && x.exe.eq_ignore_ascii_case(&a.exe)).map(|x| source(x.source)).collect();
        if !auto.is_empty() {
            did = did.child(tr(&format!("开机自启动：{}", auto.join("、")), &format!("Starts with Windows: {}", auto.join(", "))));
        }
        if a.own > 0 {
            let folders = pg_core::chat_folders(&a.exe).join(tr("、", ", ").as_str());
            did = did.child(tr(&format!("自己的聊天记录：读写 {} 次（文档\\{folders}，单独计数）", a.own), &format!("Its own chats: used {} times (Documents\\{folders}, counted separately)", a.own)));
        }
        if a.keyboard > 0 {
            did = did.child(div().text_color(tone(Outcome::Blocked)).child(tr(&format!("键盘：监听了全部按键（开始 {} 次；Windows 不显示它记下了什么）", a.keyboard), &format!("Keyboard: watched every key pressed (started {} times; Windows doesn't show what it kept)", a.keyboard))));
        }
        // the long lists, each on its own page
        let places: std::collections::BTreeSet<&String> = a.files.keys().map(|(_, p)| p).collect();
        let mut lists = None;
        if !a.domains.is_empty() || !a.connects.is_empty() || !places.is_empty() {
            let mut menu = self.table();
            if !a.domains.is_empty() || !a.connects.is_empty() {
                let mut top: Vec<(&pg_core::Text, &u32)> = a.domains.iter().chain(a.connects.iter()).collect();
                top.sort_by(|x, y| y.1.cmp(x.1));
                let names: Vec<String> = top.iter().take(3).map(|(n, _)| pg_core::shown_target(n, self.data.settings.lang)).collect();
                menu = menu.child(self.menu_row("m-sites", "globe", c(FLARE), tr("网址和服务器", "Server names and servers"), tr(&format!("最多的：{}", names.join("、")), &format!("Most: {}", names.join(", "))), Some(self.count((a.domains.len() + a.connects.len()).to_string())), Page::Sub(Sub::Sites(a.key.clone())), cx));
            }
            for (i, p) in places.iter().enumerate() {
                menu = menu.child(self.menu_row(format!("m-files-{i}"), "folder", c(FLARE), tr(&format!("「{p}」里的文件"), &format!("Files in {p}")), self.files_words(&a, p), None, Page::Sub(Sub::Files(a.key.clone(), (*p).clone())), cx));
            }
            lists = Some(menu);
        }
        // its protection
        if a.exe.is_empty() {
            let (charts, records, flow) = (self.app_charts(&a, cx), self.app_records_row(&a, cx), self.app_flow(&a, cx));
            return body.child(records).children(flow).children(charts).child(did).children(lists).child(self.card().child(self.dimtext(tr("认不出这个程序的文件（它已经退出），不能为它设置保护。", "Its program file is unknown (it had ended), so it can't be protected."))));
        }
        let exe = a.exe.clone();
        let name = a.name.clone();
        let mut set = self.card().child(div().font_weight(FontWeight::SEMIBOLD).child(tr("保护", "Protection")));
        set = set.child(self.trust_toggle(&exe, cx));
        if !self.data.settings.is_trusted(&exe) {
            let on = self.data.settings.follows(&exe);
            let e = exe.clone();
            set = set.child(self.toggle("follow", tr("照明弹记下它在任何位置动过的文件", "Flare records the files it touches anywhere"), on).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                s.data.settings.set_follow(&e, !on);
                s.data.save();
                cx.notify();
            })));
        }
        let cut = self.data.blocked_net(&exe).cloned();
        let svc_up = self.data.svc == crate::service::State::Running;
        let (ec, nc) = (exe.clone(), name.clone());
        set = set.child(self.toggle("netcut", tr("全系统断网：不管怎么启动都连不上网络", "Cut off the network everywhere: offline however it is started"), cut.is_some()).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
            if s.data.blocked_net(&ec).is_some() {
                let (done, not) = (s.tr(&format!("{nc} 又可以联网了。"), &format!("{nc} may use the network again.")), s.tr("没有改：未确认，或服务没有接受。它仍然断网。", "Nothing changed: not confirmed, or the service didn't take it. It is still cut off."));
                s.elevated_change(vec!["unblock".into(), ec.clone()], done, not, cx);
            } else {
                s.cut_off(ec.clone(), nc.clone(), cx);
            }
            cx.notify();
        })));
        if !svc_up && cut.is_none() && !self.data.demo {
            set = set.child(div().flex().items_center().gap(px(12.)).child(self.dimtext(tr("断网需要先安装照明弹服务：", "Needs the Flare service installed:")).flex_1()).child(self.svc_buttons(cx)));
        } else if let Some(b) = &cut {
            if let Some(code) = b.error {
                set = set.child(self.banner(tr(&format!("Windows 没有接受（错误 {code:#x}，程序文件可能已不存在）。"), &format!("Windows refused it (error {code:#x}; the program file may be gone).")), tone(Outcome::Blocked)));
            } else if b.once {
                set = set.child(self.dimtext(tr("这次运行允许联网，全部退出后自动恢复断网。", "Allowed online for this run: cut off again once its last copy ends.")));
            } else {
                let (eo, no) = (exe.clone(), name.clone());
                set = set.child(div().flex().child(self.btn("once", tr("这次允许联网 🛡", "Allow online this time 🛡"), false).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                    let (done, not) = (s.tr(&format!("{no} 这次可以联网，全部退出后自动恢复断网。"), &format!("{no} may go online this time; cut off again once all its copies end.")), s.tr("没有改：未确认，或服务没有接受。", "Nothing changed: not confirmed, or the service didn't take it."));
                    s.elevated_change(vec!["allow-once".into(), eo.clone()], done, not, cx);
                    cx.notify();
                }))));
            }
        }
        let (e1, n1) = (exe.clone(), name.clone());
        set = set.child(self.toggle("contain", tr("关进容器：从 PrismGuard 启动时，只能用你允许的文件夹", "In a container: started from PrismGuard, it may only use the folders you allow"), rule.contained).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
            s.toggle_contained(&e1, &n1);
            cx.notify();
        })));
        if rule.contained && !self.data.settings.net {
            set = set.child(div().flex().items_center().gap(px(12.)).child(self.banner(tr("拦截网已整体关闭：它现在照常启动，不进容器。", "Net is off: it starts as usual now, not in a container."), tone(Outcome::Seen)).flex_1()).child(self.net_switch("net-here", cx)));
        }
        if rule.contained
            && let Some(ac) = self.memo(&format!("ac {exe}"), 10, || crate::sys::anti_cheat_near(&exe))
        {
            set = set.child(self.banner(tr(&format!("这个程序旁边有 {ac}：反作弊软件可能把在容器里运行当成作弊并封号。"), &format!("{ac} sits beside this program: anti-cheat software may treat running in a container as cheating and ban the account.")), tone(Outcome::Blocked)));
        }
        let (e3, n3) = (exe.clone(), name.clone());
        set = set.child(self.toggle("always", tr("始终受保护 🛡：不管从哪里启动，都先经过 PrismGuard", "Always protected 🛡: however it is started, it goes through PrismGuard"), guarded).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
            s.set_always(e3.clone(), n3.clone(), !guarded, cx);
            cx.notify();
        })));
        if rule.contained || guarded {
            let (e2, n2, e4, n4, e5, n5) = (exe.clone(), name.clone(), exe.clone(), name.clone(), exe.clone(), name.clone());
            let (e6, n6, e7, n7) = (exe.clone(), name.clone(), exe.clone(), name.clone());
            let fake_ok = self.can_fake(&exe);
            let fake_on = self.wears(&rule, &exe).is_some();
            set = set.child(div().mt(px(4.)).pt(px(8.)).border_t_1().border_color(t.line).flex().flex_col().gap(px(4.)).child(self.dimtext(tr("在容器里：", "In its container:"))).child(self.toggle("net", tr("可以联网", "May use the network"), rule.net).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                let r = s.data.settings.app_mut(&e2, &n2);
                r.net = !r.net;
                s.data.save();
                cx.notify();
            }))).child(self.toggle("clip", tr("可以读剪贴板（在它里面粘贴需要；复制出来总是可以）", "May read the clipboard (needed to paste into it; copying out always works)"), rule.clipboard).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                let r = s.data.settings.app_mut(&e4, &n4);
                r.clipboard = !r.clipboard;
                s.data.save();
                cx.notify();
            }))).child(self.toggle("devices", tr("可以用麦克风（通话需要；关着时它一用会先问你）", "May use the microphone (for calls; while off, you're asked first)"), rule.devices).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                let r = s.data.settings.app_mut(&e5, &n5);
                r.devices = !r.devices;
                s.data.save();
                cx.notify();
            }))).child(self.toggle("fake-pc", if fake_ok { tr("戴上隐匿面具：它看到的是一台假电脑，也看不到你装了哪些软件", "Wear the mask: it sees a made-up computer, and no list of your software") } else { tr("戴不上隐匿面具（32 位或 .NET 程序）：它看到的是真的电脑", "Can't wear the mask (a 32-bit or .NET program): it sees the real computer") }, fake_on).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                if fake_ok {
                    // off: the real computer; on: the one for all programs, or another one for each when that is the real one
                    let all_real = s.data.settings.fake == pg_core::fakepc::REAL;
                    s.data.settings.app_mut(&e7, &n7).fake = if fake_on { pg_core::fakepc::REAL.into() } else if all_real { pg_core::fakepc::AUTO.into() } else { String::new() };
                    // it wears nothing while the whole mask is off
                    s.data.settings.mask |= !fake_on;
                    s.data.save();
                    cx.notify();
                }
            }))).child(self.toggle("tray", tr("显示它的托盘图标（它打不开时关掉）", "Show its tray icon (turn off if it won't start)"), !rule.tray_off).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                let r = s.data.settings.app_mut(&e6, &n6);
                r.tray_off = !r.tray_off;
                s.data.save();
                cx.notify();
            }))));
        }
        set = set.child(self.shield_note());
        let applies = rule.contained || guarded;
        let grants_what = if rule.grants.is_empty() {
            if applies { tr("没有：只能用它自己的文件夹", "None: only its own folders") } else { tr("没有（关进容器后才起作用）", "None (applies only in a container)") }
        } else {
            let shown: Vec<String> = rule.grants.iter().take(3).map(|g| self.nice(g)).collect();
            let list = format!("{}{}", shown.join(tr("、", ", ").as_str()), if rule.grants.len() > 3 { "…" } else { "" });
            if applies { list } else { tr(&format!("{list}（关进容器后才起作用）"), &format!("{list} (applies only in a container)")) }
        };
        let mask_what = {
            let fake = self.wears(&rule, &exe).map(|c| tr(&format!("假电脑：{}", self.fake_name(&c)), &format!("Made-up computer: {}", self.fake_name(&c))));
            let what: Vec<String> = fake.into_iter().chain([(rule.mask_folders, tr("替身文件夹", "stand-in folders")), (rule.mask_inject, tr("在程序内部替换", "replaced inside")), (rule.mask_windows, tr("看不到别的窗口", "no other windows"))].into_iter().filter(|(on, _)| *on).map(|(_, s)| s)).collect();
            if what.is_empty() { tr("没戴：可以让它看到替身文件夹、假的设备标识", "Off: it can be shown stand-in folders and made-up device ids") } else { what.join(" · ") }
        };
        let missing = !self.chat_missing(&exe).is_empty() && (rule.contained || guarded);
        let more = self.table()
                .child(self.menu_row("m-grants", "folder", c(NET), tr("允许它用的文件夹", "Folders it may use"), grants_what, missing.then(|| self.chip(tr("聊天记录没允许", "chats not allowed"), tone(Outcome::Blocked)).into_any_element()).or_else(|| Some(self.count(rule.grants.len().to_string()))), Page::Sub(Sub::Grants(a.key.clone())), cx))
                .child(self.menu_row("m-mask", "mask", c(MASK), tr("隐匿面具", "Mask"), mask_what, None, Page::Sub(Sub::AppMask(a.key.clone())), cx))
                .child(self.menu_row("m-about", "info", t.dim, tr("这几种保护有什么不同", "How these protections differ"), tr("全系统断网、关进容器、始终受保护各管什么，管不到什么", "What cut-off, container and always-protected each do, and don't"), None, Page::Sub(Sub::AboutProtection), cx));
        // opened from Net, Mask or Rules, its protection is what you came for; from Flare or Overview, what it did
        // what it did: the kinds and days, every record by time, where its records went
        let charts = self.app_charts(&a, cx);
        let records = self.app_records_row(&a, cx);
        let flow = self.app_flow(&a, cx);
        if matches!(self.root(), Page::Block | Page::Mask | Page::Rules) {
            body.child(set).child(more).child(records).children(flow).children(charts).child(did).children(lists)
        } else {
            body.child(records).children(flow).children(charts).child(did).children(lists).child(set).child(more)
        }
    }

    fn app_stats_of(&self, key: &str) -> std::rc::Rc<AppStats> {
        let mut cache = self.app_cache.borrow_mut();
        if let Some((k, at, s)) = cache.as_ref()
            && k == key
            && *at == self.data.rebuilt
        {
            return s.clone();
        }
        let t0 = Instant::now();
        let s = std::rc::Rc::new(app_stats(&self.data.events, key, self.data.today));
        crate::perf::took("app stats", t0);
        *cache = Some((key.to_string(), self.data.rebuilt, s.clone()));
        s
    }

    /// A program's last 7 days as pictures: what kind of thing it did (a ring), each day, the hours of the day, and
    /// where it went; None when nothing was recorded
    fn app_charts(&self, a: &crate::data::sums::AppSum, cx: &mut Context<Self>) -> Option<Div> {
        let t = self.t;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let st = self.app_stats_of(&a.key);
        if st.total == 0 {
            return None;
        }
        let k = &a.key;
        // the ring, the number in it, and the kinds beside it
        let sweep = self.tw(format!("app-sweep-{k}"), 1., true);
        let shares: Vec<(f32, Hsla)> = CATS.iter().map(|c| (self.tw(format!("app-cat-{k}-{}", c.i()), st.cats[c.i()] as f32, true), c.color())).collect();
        let ring = canvas(|_, _, _| {}, move |b, _, window, _| donut(window, b.center(), 62., 44., &shares, sweep, 3.)).size_full();
        let mut kinds: Vec<Cat> = CATS.iter().copied().filter(|c| st.cats[c.i()] > 0).collect();
        kinds.sort_by_key(|c| std::cmp::Reverse(st.cats[c.i()]));
        let tip_all = kinds.iter().map(|c| format!("{} {}", c.name(), num(st.cats[c.i()]))).collect::<Vec<_>>().join(" · ");
        let ring_box = div()
            .id(SharedString::from(format!("app-ring-{k}")))
            .w(px(132.))
            .h(px(132.))
            .flex_none()
            .relative()
            .child(ring)
            .child(div().absolute().inset_0().flex().flex_col().items_center().justify_center().child(self.odometer(&format!("app-total-{k}"), st.total, crate::ui::odometer::Digits { size: 22., line: 28., weight: FontWeight::SEMIBOLD, family: None }, t.text)).child(div().text_size(px(11.)).text_color(t.dim).child(tr("次 · 7 天", "times · 7 days"))))
            .tooltip(self.tip(tip_all));
        let legend = div().flex().flex_col().gap(px(8.)).w(px(190.)).flex_none().children(kinds.iter().map(|&c| {
            let v = st.cats[c.i()];
            let pct = (v as f32 * 100. / st.total as f32).round() as u32;
            let row = div().id(SharedString::from(format!("app-kind-{}", c.i()))).flex().items_center().gap(px(8.)).rounded(px(6.)).px(px(6.)).py(px(3.))
                .child(div().size(px(10.)).rounded(px(5.)).bg(c.color()))
                .child(div().flex_1().child(c.name()))
                .child(div().text_color(t.dim).child(num(v)))
                .child(div().w(px(38.)).text_right().text_size(px(12.)).text_color(t.faint).child(format!("{pct}%")));
            // the kinds that have a list of their own for this program open it
            match c {
                Cat::Net if !a.domains.is_empty() || !a.connects.is_empty() => {
                    let key = a.key.clone();
                    row.cursor_pointer().hover(|s| s.bg(w(0.05))).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                        s.open(Page::Sub(Sub::Sites(key.clone())));
                        cx.notify();
                    }))
                }
                _ => row,
            }
        }));
        // each day, its kinds stacked
        let dmax = st.days.iter().map(|d| d.iter().sum::<u32>()).max().unwrap_or(0).max(1);
        let days = div().flex_1().min_w(px(0.)).flex().flex_col().gap(px(6.)).child(div().text_size(px(12.)).text_color(t.dim).child(tr("每天", "Each day"))).child(
            div().h(px(104.)).flex().items_end().gap(px(8.)).children((0..7).map(|d| {
                let day = st.days[d];
                let sum: u32 = day.iter().sum();
                let h = self.tw(format!("app-day-{k}-{d}"), sum as f32 / dmax as f32, true);
                let name = day_name(st.day0 + d as i64, self.data.today);
                let parts: Vec<String> = CATS.iter().filter(|c| day[c.i()] > 0).map(|c| format!("{} {}", c.name(), num(day[c.i()]))).collect();
                let label = self.labeled(&name, &if sum == 0 { tr("没有记录", "nothing") } else { parts.join(" · ") });
                // the first kind at the bottom; the top piece has the rounded corners
                let stacked: Vec<Cat> = CATS.iter().rev().copied().filter(|c| day[c.i()] > 0).collect();
                let col = div().w_full().h(relative(if sum == 0 { 0. } else { h.max(0.03) })).flex().flex_col().gap(px(2.)).children(stacked.iter().enumerate().map(|(j, c)| {
                    let mut piece = div().w_full().bg(c.color()).flex_basis(px(0.));
                    piece.style().flex_grow = Some(day[c.i()] as f32);
                    piece.style().min_size.height = Some(px(2.).into());
                    if j == 0 { piece.rounded_t(px(3.)) } else { piece }
                }));
                div().id(ElementId::NamedInteger(format!("app-day-{k}").into(), d as u64)).flex_1().h_full().flex().justify_center().child(div().w(relative(0.56)).h_full().flex().flex_col().justify_end().child(if sum == 0 { div().w_full().h(px(2.)).bg(w(0.08)) } else { col })).tooltip(self.tip(label))
            })),
        ).child(div().flex().gap(px(8.)).text_size(px(11.)).text_color(t.faint).children((0..7).map(|d| div().flex_1().text_center().child(day_name(st.day0 + d as i64, self.data.today)))));
        let what = self.card()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(tr("最近 7 天的活动", "Activity, last 7 days")))
            .child(div().flex().items_center().gap(px(22.)).child(ring_box).child(legend).child(days));
        // the hours of the day, in the colour of what it did most
        let main = kinds.first().copied().unwrap_or(Cat::Net);
        let hmax = st.hours.iter().copied().max().unwrap_or(0).max(1);
        let peak = (0..24).max_by_key(|&h| (st.hours[h], std::cmp::Reverse(h))).unwrap_or(0);
        let quiet = (0..24).filter(|&h| st.hours[h] == 0).count();
        let hours = div().flex().flex_col().gap(px(6.)).child(
            div().h(px(64.)).flex().items_end().gap(px(3.)).children((0..24).map(|h| {
                let v = st.hours[h];
                let hh = self.tw(format!("app-hour-{k}-{h}"), v as f32 / hmax as f32, true);
                let bar = if v == 0 { div().w_full().h(px(2.)).bg(w(0.08)) } else { div().w_full().h(relative(hh.max(0.04))).rounded_t(px(2.)).bg(main.color().opacity(if h == peak { 1. } else { 0.55 })) };
                div().id(ElementId::NamedInteger(format!("app-hour-{k}").into(), h as u64)).flex_1().h_full().flex().flex_col().justify_end().child(bar).tooltip(self.tip(format!("{h:02}:00–{:02}:00 · {}", (h + 1) % 24, tr(&format!("{n} 次（7 天合计）", n = num(v)), &format!("{n} times (7 days)", n = num(v))))))
            })),
        ).child(div().flex().justify_between().text_size(px(10.)).text_color(t.faint).children([0, 6, 12, 18, 24].map(|h| div().child(format!("{h}:00")))));
        let hour_words = if quiet >= 20 { tr(&format!("只在少数钟点活动，最多在 {peak} 点前后。"), &format!("Active only at a few hours, most around {peak}:00.")) } else { tr(&format!("最活跃在 {peak} 点前后；{quiet} 个钟点没有活动。"), &format!("Most active around {peak}:00; idle in {quiet} hours.")) };
        let when = self.card()
            .child(div().flex().items_center().child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child(tr("活动时段", "Hours of activity"))).child(self.dimtext(hour_words)))
            .child(hours);
        // where it went: sites, and protected folders
        let bars = |id: &str, items: &[(String, u32)], color: Hsla, open: &dyn Fn(&str) -> Page, cx: &mut Context<Self>| -> Div {
            let max = items.first().map_or(1, |x| x.1).max(1);
            div().flex().flex_col().gap(px(4.)).children(items.iter().enumerate().map(|(n, (name, v))| {
                let wv = self.tw(format!("app-{id}-{k}-{name}"), *v as f32 / max as f32, true);
                let page = open(name);
                div()
                    .id(ElementId::NamedInteger(format!("app-{id}").into(), n as u64))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(6.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(w(0.05)))
                    .child(div().w(px(150.)).flex_none().truncate().child(self.nice(name)))
                    .child(div().flex_1().h(px(10.)).child(div().h_full().w(relative(wv.max(0.02))).rounded(px(3.)).bg(color)))
                    .child(div().w(px(56.)).flex_none().text_right().text_color(t.dim).child(num(*v)))
                    .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                        s.open(page.clone());
                        cx.notify();
                    }))
            }))
        };
        let mut wheres = vec![];
        if !st.sites.is_empty() {
            let key = a.key.clone();
            let head = if st.site_count > st.sites.len() { tr(&format!("最常连的网站（共 {} 个）", st.site_count), &format!("Sites reached most ({} in all)", st.site_count)) } else { tr("连过的网站", "Sites reached") };
            wheres.push(div().flex_1().min_w(px(0.)).flex().flex_col().gap(px(6.)).child(div().text_size(px(12.)).text_color(t.dim).child(head)).child(bars("site", &st.sites, Cat::Net.color(), &move |_| Page::Sub(Sub::Sites(key.clone())), cx)));
        }
        if !st.places.is_empty() {
            let key = a.key.clone();
            wheres.push(div().flex_1().min_w(px(0.)).flex().flex_col().gap(px(6.)).child(div().text_size(px(12.)).text_color(t.dim).child(tr("动过的受保护文件夹", "Protected folders it touched"))).child(bars("place", &st.places, Cat::Files.color(), &move |p| Page::Sub(Sub::Files(key.clone(), p.to_string())), cx)));
        }
        let mut out = div().flex().flex_col().gap(px(14.)).child(what).child(when);
        if !wheres.is_empty() {
            out = out.child(self.card().child(div().font_weight(FontWeight::SEMIBOLD).child(tr("网站和文件夹", "Sites and folders"))).child(div().flex().gap(px(24.)).children(wheres)));
        }
        Some(out)
    }
}
