//! 照明弹 (Flare): what programs did, as pictures; its network, clipboard and programs pages.

use crate::data::stats::{CATS, Cat, ClipPair, Rank, Site};
use crate::data::sums::AppSum;
use crate::home::Home;
use crate::nav::{Page, Sub};
use crate::ui::charts::{day_name, num, round_dot, wave};
use crate::ui::kit::tone;
use crate::ui::look::{FLARE, MASK, NET, c, icon, w};
use gpui::*;
use gpui::prelude::FluentBuilder;
use pg_core::{Outcome, Place, is_system};
use std::collections::HashMap;
use std::time::Duration;

impl Home {
    /// Flare's switch, on its card and its page
    pub(crate) fn flare_switch(&self, id: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.data.demo || self.data.settings.flare;
        let label = self.tr("照明弹", "Flare");
        div().id(id).role(Role::Switch).aria_label(label).aria_toggled(if on { Toggled::True } else { Toggled::False }).cursor_pointer().child(self.switch(on, c(FLARE))).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            s.set_flare(!on, cx);
        }))
    }

    /// Flare on: recording (the tray program picks the switch up within two seconds; the service resumes if it was
    /// paused). Off: the tray program stays and records nothing; the service only pauses after an administrator says yes.
    fn set_flare(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.data.demo {
            return;
        }
        let paused = self.data.svc_status["paused"] == true;
        let svc_up = self.data.svc == crate::service::State::Running && self.data.svc_status["registered"] == true;
        self.data.settings.flare = on;
        self.data.save();
        if !on {
            if svc_up && !paused {
                self.note = Some(self.tr("照明弹已关，不再记录。", "Flare is off; nothing is recorded."));
                cx.spawn(async move |this: WeakEntity<Home>, cx: &mut AsyncApp| {
                    let ok = cx.background_executor().spawn(async move { crate::service::apply(&["pause".to_string()]) }).await;
                    let _ = this.update(cx, |s, cx| {
                        s.note = Some(if matches!(ok, Ok(true)) { s.tr("照明弹已关，服务已暂停记录。", "Flare is off; the service paused recording.") } else { s.tr("照明弹已关，但服务仍在记录（没有确认）。", "Flare is off, but the service still records (not confirmed).") });
                        cx.notify();
                    });
                })
                .detach();
            } else {
                self.note = Some(self.tr("照明弹已关：PrismGuard 留在托盘，不再记录。", "Flare is off: PrismGuard stays in the tray and records nothing."));
            }
        } else {
            self.note = None;
            if !self.data.agent
                && let Err(e) = crate::sys::start_agent()
            {
                self.note = Some(e.to_string());
            }
            if paused {
                let _ = pg_win::pipe::ask(&serde_json::json!({"op": "resume"}));
            }
        }
        cx.notify();
    }

    fn app_row(&self, a: &AppSum, i: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = self.t;
        let mut parts = vec![];
        if a.clip > 0 {
            parts.push(self.tr(&format!("剪贴板 {} 次", a.clip), &format!("clipboard {}×", a.clip)));
        }
        if !a.domains.is_empty() {
            parts.push(self.tr(&format!("{} 个网址", a.domains.len()), &format!("{} server names", a.domains.len())));
        }
        let dev: u32 = a.devices.values().sum();
        if dev > 0 {
            parts.push(self.tr(&format!("设备 {dev} 次"), &format!("devices {dev}×")));
        }
        if !a.autostart.is_empty() {
            parts.push(self.tr("加入了开机自启动", "now starts with Windows"));
        }
        if !a.files.is_empty() {
            let places = a.files.keys().map(|(_, p)| p.as_str()).collect::<std::collections::BTreeSet<_>>().len();
            // files by name where they are known; older records only say how many times
            let named: std::collections::BTreeSet<(&str, &String)> = a.files.iter().flat_map(|((_, p), s)| s.files.iter().map(move |f| (p.as_str(), f))).collect();
            let older: u32 = a.files.values().filter(|s| s.files.is_empty()).map(|s| s.count).sum();
            let more = a.files.values().any(|s| s.more);
            let n = named.len();
            parts.push(if older == 0 && more {
                self.tr(&format!("受保护文件夹 {places} 个、超过 {n} 个文件"), &format!("{places} protected folders, more than {n} files"))
            } else if older == 0 {
                self.tr(&format!("受保护文件夹 {places} 个、{n} 个文件"), &format!("{places} protected folders, {n} files"))
            } else {
                self.tr(&format!("受保护文件夹 {places} 个、{n} 个文件、{older} 次（较早的记录）"), &format!("{places} protected folders, {n} files, {older}× (older records)"))
            });
        }
        if !a.connects.is_empty() {
            parts.push(self.tr(&format!("连接 {} 个服务器", a.connects.len()), &format!("{} servers", a.connects.len())));
        }
        if a.keyboard > 0 {
            parts.push(self.tr("监听键盘", "watches the keyboard"));
        }
        let blocked: u32 = a.blocked.values().sum();
        if blocked > 0 {
            parts.push(self.tr(&format!("被拦下 {blocked} 次"), &format!("stopped {blocked}×")));
        }
        let rule = self.data.settings.app(&a.exe);
        let summary = if parts.is_empty() { self.tr("没有记录", "no records") } else { parts.join(" · ") };
        let key = a.key.clone();
        div()
            .id(ElementId::NamedInteger("app".into(), i as u64))
            .role(Role::ListItem)
            .aria_label(format!("{} · {summary}", a.name))
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(16.))
            .py(px(10.))
            .border_b_1()
            .border_color(t.rule)
            .cursor_pointer()
            .hover(|d| d.bg(t.hover))
            .child(self.badge(&a.exe, &a.name, 28.))
            .child(div().flex_1().min_w(px(0.)).child(div().truncate().child(a.name.clone())).child(div().text_color(t.dim).text_size(px(12.)).truncate().child(summary)))
            .when(rule.is_some_and(|r| r.contained), |d| d.child(self.chip(self.tr("容器", "container"), c(NET))))
            .when(rule.is_some_and(|r| r.always), |d| d.child(self.chip(self.tr("始终受保护", "always"), c(NET))))
            .when(rule.is_some_and(|r| r.masked()), |d| d.child(self.chip(self.tr("面具", "mask"), c(MASK))))
            .when(!a.exe.is_empty(), |d| d.children(self.start_btn(format!("start-app-{i}"), &a.exe, &a.name, cx)))
            .when(a.days.iter().any(|d| *d > 0), |d| d.child(self.spark(format!("spark-{i}"), a.days)))
            .when(a.last > 0, |d| d.child(div().min_w(px(44.)).text_color(t.faint).text_size(px(12.)).child(self.when(a.last))))
            .child(icon("chevron", 16., t.faint))
            .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                s.open(Page::App(key.clone()));
                cx.notify();
            }))
    }

    /// 照明弹: whether it records, the service, then a row for each kind of record (the lists open from them)
    pub(crate) fn checkup(&self, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let mut body = div().flex().flex_col().gap(px(14.));
        let on = self.data.demo || (self.data.settings.flare && self.data.agent);
        body = body.child(self.hero(
            "flare",
            FLARE,
            tr("照明弹", "Flare"),
            tr("记录程序对剪贴板、网络、摄像头、麦克风、定位和受保护文件夹的使用，以及开机自启动", "Records programs' use of the clipboard, network, camera, microphone, location and protected folders, and what starts with Windows"),
            if on { tr("正在记录", "Recording") } else { tr("已关闭", "Off") },
            self.flare_switch("hero-flare", cx),
        ));
        if let Some(n) = self.agent_note(cx) {
            body = body.child(n);
        }
        if let Some(n) = self.service_note(cx) {
            body = body.child(n);
        }
        if let Some(n) = &self.note {
            body = body.child(self.notice(n.clone(), t.accent));
        }
        body = body.child(self.service_strip(cx));
        if !self.q.is_empty() {
            return body.child(self.flare_found(cx));
        }
        body = body.child(self.flare_board(cx));
        let apps: Vec<&AppSum> = self.data.apps.iter().filter(|a| !a.system).collect();
        let pics = div().flex().gap(px(4.)).children(apps.iter().take(5).map(|a| self.badge(&a.exe, &a.name, 22.)));
        let names: Vec<&str> = apps.iter().take(3).map(|a| a.name.as_str()).collect();
        let prog_what = if apps.is_empty() { tr("最近 7 天还没有记录", "Nothing recorded in the last 7 days") } else { tr(&format!("最近 7 天 {} 个程序有记录，最近的：{}", apps.len(), names.join("、")), &format!("{} programs in the last 7 days, latest: {}", apps.len(), names.join(", "))) };
        let auto: Vec<&pg_win::Autostart> = self.autostart.iter().filter(|a| !is_system(&a.exe)).collect();
        let off = auto.iter().filter(|a| !a.enabled).count();
        let auto_what = if auto.is_empty() { tr("没有（或还没读到）", "None (or not read yet)") } else if off > 0 { tr(&format!("{} 个，{off} 个已关掉", auto.len()), &format!("{}, {off} switched off", auto.len())) } else { tr(&format!("{} 个", auto.len()), &format!("{} programs", auto.len())) };
        let devs = self.recent_devices();
        // a whole sentence per device (a device's name lowercased into an English sentence wouldn't translate)
        let using: Vec<String> = devs
            .iter()
            .filter(|u| u.in_use())
            .map(|u| {
                let n = &u.name;
                match u.device {
                    pg_win::Device::Camera => tr(&format!("{n} 正在用摄像头"), &format!("{n} is using the camera")),
                    pg_win::Device::Microphone => tr(&format!("{n} 正在用麦克风"), &format!("{n} is using the microphone")),
                    pg_win::Device::Location => tr(&format!("{n} 正在用定位"), &format!("{n} is using location")),
                }
            })
            .collect();
        let dev_what = if !using.is_empty() { using.join(tr("；", "; ").as_str()) } else if let Some(u) = devs.first() { tr(&format!("最近 30 天 {} 次，最近一次：{}", devs.len(), self.device_line(u)), &format!("{} in the last 30 days, latest: {}", devs.len(), self.device_line(u))) } else { tr("最近 30 天没有程序用过", "No program used them in the last 30 days") };
        let places = &self.data.settings.places;
        let pnames: Vec<&str> = places.iter().take(4).map(|p| p.name.as_str()).collect();
        let etc = if places.len() > 4 { "…" } else { "" };
        let (n, zh_names, en_names) = (places.len(), format!("{}{etc}", pnames.join("、")), format!("{}{etc}", pnames.join(pg_core::i18n::sep())));
        let place_what = if places.is_empty() {
            tr("还没有。照明弹只记这些文件夹里的文件，拦截网对它们关着", "None yet. Flare records files only in these folders; Net keeps them closed")
        } else {
            tr(&format!("{n} 个：{zh_names} · 照明弹只记这些文件夹里的文件"), &format!("{n}: {en_names} · Flare records files only in these folders"))
        };
        let svc_on = self.data.svc == crate::service::State::Running;
        let place_chip = if svc_on { None } else { Some(self.chip(tr("服务没运行，不记文件", "service off: files not recorded"), tone(Outcome::Seen)).into_any_element()) };
        let dev_chip = (!using.is_empty()).then(|| self.chip(tr("正在用", "in use"), tone(Outcome::Blocked)).into_any_element());
        body.child(self.section(tr("全部记录", "All records"), div())).child(
            self.table()
                .id("flare-menu")
                .role(Role::List)
                .aria_label(tr("照明弹的记录", "Flare's records"))
                .child(self.menu_row("m-programs", "program", c(FLARE), tr("程序", "Programs"), prog_what, Some(pics.into_any_element()), Page::Sub(Sub::Programs), cx))
                .child(self.menu_row("m-startup", "bolt", c(FLARE), tr("自动启动的程序", "Programs that start by themselves"), auto_what, Some(self.count(auto.len().to_string())), Page::Sub(Sub::Startup), cx))
                .child(self.menu_row("m-devices", "camera", c(FLARE), tr("摄像头、麦克风、定位", "Camera, microphone, location"), dev_what, dev_chip, Page::Sub(Sub::Devices), cx))
                .child(self.menu_row("m-places", "folder", c(FLARE), tr("受保护的文件夹", "Protected folders"), place_what, place_chip, Page::Sub(Sub::Places), cx)),
        )
    }

    /// 照明弹 while something is searched for: what is found in each list, at once
    fn flare_found(&self, cx: &mut Context<Self>) -> Div {
        let tr = |z: &str, e: &str| self.tr(z, e);
        let mut body = div().flex().flex_col().gap(px(14.));
        let apps: Vec<&AppSum> = self.data.apps.iter().filter(|a| self.hit(&[&a.name, &a.exe])).take(300).collect();
        let auto: Vec<&pg_win::Autostart> = self.autostart.iter().filter(|a| !is_system(&a.exe) && self.hit(&[&a.name, &a.exe, &a.command])).collect();
        let devs: Vec<pg_win::DeviceUse> = self.recent_devices().into_iter().filter(|u| self.hit(&[&u.name, &u.exe])).collect();
        let places: Vec<&Place> = self.data.settings.places.iter().filter(|p| self.hit(&[&p.name, &p.path])).collect();
        if !apps.is_empty() {
            body = body.child(self.section(tr(&format!("程序（{} 个）", apps.len()), &format!("Programs ({})", apps.len())), div())).child(self.table().children(apps.iter().enumerate().map(|(i, a)| self.app_row(a, i, cx))));
        }
        if !auto.is_empty() {
            body = body.child(self.section(tr(&format!("自动启动的程序（{} 个）", auto.len()), &format!("Programs that start by themselves ({})", auto.len())), div())).child(self.table().children(auto.iter().map(|a| self.startup_row(a, cx))));
        }
        if !devs.is_empty() {
            body = body.child(self.section(tr("摄像头、麦克风、定位", "Camera, microphone, location"), div())).child(self.table().children(devs.iter().enumerate().map(|(i, u)| self.device_row(i, u, cx))));
        }
        if !places.is_empty() {
            body = body.child(self.section(tr("受保护的文件夹", "Protected folders"), div())).child(self.table().children(places.iter().enumerate().map(|(i, p)| self.place_row(i, p, cx))));
        }
        if apps.is_empty() && auto.is_empty() && devs.is_empty() && places.is_empty() {
            body = body.child(self.not_found());
        }
        body
    }

    pub(crate) fn programs(&self, system: bool, cx: &mut Context<Self>) -> Div {
        let tr = |z: &str, e: &str| self.tr(z, e);
        let mut body = div().flex().flex_col().gap(px(12.));
        let list: Vec<&AppSum> = self.data.apps.iter().filter(|a| a.system == system && self.hit(&[&a.name, &a.exe])).take(500).collect();
        let add = self.icon_btn("add-app", "plus", tr("添加程序", "Add a program"), false).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
            s.pick_program(
                |s, exe| {
                    let name = pg_win::describe(&exe);
                    s.data.settings.app_mut(&exe, &name);
                    s.data.save();
                    s.open(Page::App(exe.to_lowercase()));
                },
                cx,
            );
        }));
        let what = if system {
            tr("Windows 自带的程序，和退出前没认出的程序（只有进程编号）。", "Windows' own programs, and programs that ended before being identified (only a process number).")
        } else {
            tr("最近 7 天有记录的程序，最新的在上面。点开可查看记录、设置保护。", "Programs recorded in the last 7 days, latest first. Open one to see what it did or to protect it.")
        };
        body = body.child(div().flex().items_center().gap(px(12.)).child(self.dimtext(what).flex_1()).when(!system, |d| d.child(add)));
        if list.is_empty() {
            body = body.child(if self.q.is_empty() { self.card().child(self.dimtext(tr("最近 7 天还没有记录。", "Nothing recorded in the last 7 days."))) } else { self.not_found() });
        } else {
            body = body.child(self.table().id("apps").role(Role::List).aria_label(tr("程序", "Programs")).children(list.iter().enumerate().map(|(i, a)| self.app_row(a, i, cx))));
        }
        let hidden = self.data.apps.iter().filter(|a| a.system).count();
        if !system && hidden > 0 && self.q.is_empty() {
            body = body.child(self.table().child(self.menu_row(
                "m-sys-apps",
                "program",
                self.t.dim,
                tr("系统组件和认不出的程序", "Windows components and unidentified programs"),
                tr("Windows 自带的，和退出前没认出的", "Windows' own, and those that ended before being identified"),
                Some(self.count(hidden.to_string())),
                Page::Sub(Sub::SysPrograms),
                cx,
            )));
        }
        body
    }

    /// The page's pictures: today by kind, the last hour, who did most, where programs went online, the busy hours
    fn flare_board(&self, cx: &mut Context<Self>) -> Div {
        let tr = |z: &str, e: &str| self.tr(z, e);
        let st = &self.data.stats;
        let week: u32 = st.heat.iter().flatten().flatten().sum();
        let mut body = div().flex().flex_col().gap(px(14.));
        // today's sum first, then what moves: where programs went online, whose files they used
        body = body.child(self.section(tr("今天", "Today"), self.dimtext(tr("点一块查看这一类的全部记录", "Click a tile for all records of its kind")))).child(self.cat_tiles(cx));
        if week == 0 {
            return body.child(self.card().child(self.dimtext(tr("最近 7 天没有记录。照明弹开着时，这里会画出程序做了什么。", "Nothing recorded in the last 7 days. While Flare is on, this page shows what programs do."))));
        }
        body = body.child(self.section(tr("程序连去了哪里", "Where programs went online"), div())).child(self.sites_flow_card(cx));
        body = body.child(self.section(tr("程序用了哪些文件", "Whose files programs used"), div())).child(self.files_flow_card(cx));
        // each program's share as a ring, beside the ranking: the same programs in the same colours as above
        body.child(self.pulse_card()).child(self.section(tr("最活跃的程序", "Most active programs"), self.cat_chips(cx))).child(div().flex().gap(px(14.)).items_start().child(self.share_card(cx)).child(self.race_card(cx).flex_1().min_w(px(0.)))).child(self.trust_row(cx))
    }

    fn cat_tiles(&self, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        let zh = self.zh();
        let tr = |z: &str, e: &str| self.tr(z, e);
        let st = &self.data.stats;
        let svc_on = self.data.svc == crate::service::State::Running;
        let auto = self.autostart.iter().filter(|a| !pg_core::is_system(&a.exe)).count();
        div().flex().gap(px(12.)).children(CATS.iter().map(|&k| {
            let i = k.i();
            let col = k.color();
            let (big, unit, line) = match k {
                Cat::Net => (
                    st.today_sites as f32,
                    tr("个网站", "sites"),
                    if st.today[i] == 0 { tr("今天还没有程序上网", "No program went online today") } else { tr(&format!("{} 个程序上网，联网 {} 次", st.today_apps[i], num(st.today[i])), &format!("{} programs, {} times online", st.today_apps[i], num(st.today[i]))) },
                ),
                Cat::Files => (
                    st.today[i] as f32,
                    tr("次", "times"),
                    if !svc_on && !self.data.demo {
                        tr("照明弹服务没运行，不记录文件", "Flare service not running: files aren't recorded")
                    } else {
                        let base = if st.today[i] == 0 { tr("今天没有程序动你保护的文件夹里的文件", "No program touched files in your protected folders today") } else { tr(&format!("{} 个程序动了你保护的文件夹里的文件", st.today_apps[i]), &format!("{} programs touched files in your protected folders", st.today_apps[i])) };
                        if st.own_today > 0 {
                            let who = st.own_names.iter().take(2).cloned().collect::<Vec<_>>().join(tr("、", ", ").as_str());
                            tr(&format!("{base}（未计入 {who} 读写自己聊天记录的 {} 次）", num(st.own_today)), &format!("{base} (not counted: {who} using own chat records, {}×)", num(st.own_today)))
                        } else {
                            base
                        }
                    },
                ),
                Cat::Clip => (
                    st.today[i] as f32,
                    tr("次", "times"),
                    if st.today[i] == 0 { tr("今天没有程序读剪贴板", "No program read the clipboard today") } else { tr(&format!("{} 个程序读了剪贴板", st.today_apps[i]), &format!("{} programs read the clipboard", st.today_apps[i])) },
                ),
                Cat::Device => (
                    st.today[i] as f32,
                    tr("次", "times"),
                    if st.today[i] == 0 { tr("今天没有程序用摄像头、麦克风、定位", "No camera, microphone or location today") } else { tr(&format!("{} 个程序用了摄像头、麦克风、定位或监听键盘", st.today_apps[i]), &format!("{} programs used the camera, microphone, location or keyboard", st.today_apps[i])) },
                ),
                Cat::Start => (
                    auto as f32,
                    tr("个", "programs"),
                    if st.new_autostart == 0 { tr("开机自启的程序，今天没有新增", "Start with Windows; none new today") } else { tr(&format!("开机自启的程序，今天新增 {} 个", st.new_autostart), &format!("Start with Windows; {} new today", st.new_autostart)) },
                ),
            };
            let shown = self.tw(format!("tile-{i}"), big, true).round() as u32;
            let days: Vec<u32> = (0..7).map(|d| st.heat[i][d].iter().sum()).collect();
            let max = days.iter().copied().max().unwrap_or(0).max(1);
            let bars = div().flex().items_end().gap(px(3.)).h(px(28.)).children(days.iter().enumerate().map(|(d, &v)| {
                let h = self.tw(format!("tile-{i}-{d}"), v as f32 / max as f32, true);
                let (dn, n) = (day_name(st.day0 + d as i64, self.data.today), num(v));
                let label = tr(&format!("{dn}：{n} 次"), &format!("{dn}: {n} times"));
                div()
                    .id(ElementId::NamedInteger(format!("tile-bar-{i}").into(), d as u64))
                    .flex_1()
                    .h_full()
                    .flex()
                    .flex_col()
                    .justify_end()
                    .child(div().w_full().h(relative(h.max(0.06))).rounded_t(px(2.)).bg(if d == 6 { col } else { col.opacity(if v == 0 { 0.16 } else { 0.42 }) }))
                    .tooltip(self.tip(label))
            }));
            let to = k.page();
            let aria = if zh { format!("{}：{shown}{unit}，{line}", k.name()) } else { pg_core::tf("{kind}: {n} {unit}, {line}", &[("kind", &k.name()), ("n", &num(shown)), ("unit", &unit), ("line", &line)]) };
            div()
                .id(("flare-tile", i))
                .role(Role::Link)
                .aria_label(aria)
                .flex_1()
                .min_w(px(0.))
                .child(
                    self.glass_box(div())
                        .h_full()
                        .rounded(px(14.))
                        .p(px(14.))
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .cursor_pointer()
                        .hover(|d| d.bg(t.hover))
                        .child(div().flex().items_center().gap(px(8.)).child(div().size(px(28.)).flex_none().rounded(px(9.)).bg(col.opacity(0.16)).border_1().border_color(col.opacity(0.32)).flex().items_center().justify_center().child(icon(k.icon(), 16., col))).child(div().text_color(t.dim).child(k.name())))
                        .child(div().flex().items_end().gap(px(4.)).child(self.odometer(&format!("tile-n-{i}"), big as u32, crate::ui::odometer::Digits { size: 28., line: 32., weight: FontWeight::SEMIBOLD, family: None }, t.text)).child(div().pb(px(4.)).text_size(px(12.)).text_color(t.dim).child(unit)))
                        .child(div().flex_1().text_size(px(12.)).text_color(t.dim).child(line))
                        .child(bars)
                        .child(div().flex().justify_between().text_size(px(10.)).text_color(t.faint).child(tr("7 天前", "7 days ago")).child(tr("今天", "today"))),
                )
                .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                    s.open(to.clone());
                    cx.notify();
                }))
        }))
    }

    /// The last hour, a lane for each kind: a waveform for what happens often, a dot for each minute of what is rare.
    /// Lanes with something in the last two minutes have a pulsing dot at "now".
    fn pulse_card(&self) -> Div {
        let t = self.t;
        let still = self.still();
        let tr = |z: &str, e: &str| self.tr(z, e);
        let st = &self.data.stats;
        let now = pg_store::now();
        let shift = (now / 60).saturating_sub(st.live_end).min(60) as usize;
        let lanes: Vec<[u32; 60]> = (0..5).map(|k| std::array::from_fn(|j| if j + shift < 60 { st.live[k][j + shift] } else { 0 })).collect();
        let total: u32 = lanes.iter().flatten().sum();
        const LANE: f32 = 34.;
        let colors: [Hsla; 5] = CATS.map(|k| k.color());
        // the newest minutes as they are: records come every few seconds, and growing each in would keep the window
        // drawing all the time (the pulsing dots at "now" show that it is live)
        let grown: Vec<[f32; 60]> = (0..5).map(|k| std::array::from_fn(|j| lanes[k][j] as f32)).collect();
        let chart = canvas(
            |_, _, _| (),
            move |b: Bounds<Pixels>, _, window: &mut Window, _| {
                let lane_h = b.size.height / 5.;
                // a faint line every quarter of an hour
                for q in 1..4 {
                    let x = b.origin.x + b.size.width * (q as f32 / 4.);
                    window.paint_quad(fill(Bounds::new(point(x, b.origin.y), size(px(1.), b.size.height)), w(0.045)));
                }
                for (li, vals) in grown.iter().enumerate() {
                    let mid = b.origin.y + lane_h * (li as f32 + 0.5);
                    window.paint_quad(fill(Bounds::new(point(b.origin.x, mid), size(b.size.width, px(1.))), w(0.06)));
                    let col = colors[li];
                    let max = vals.iter().copied().fold(0f32, f32::max);
                    if max <= 0. {
                        continue;
                    }
                    let x_at = |j: usize| b.origin.x + b.size.width * ((j as f32 + 0.5) / 60.);
                    let sum: f32 = vals.iter().sum();
                    if sum > 60. {
                        let xs: Vec<Pixels> = (0..60).map(x_at).collect();
                        let hs: Vec<Pixels> = vals.iter().map(|v| (lane_h * 0.42) * (v / max).sqrt() + px(0.5)).collect();
                        wave(window, &xs, &hs, mid, col.opacity(0.75));
                    } else {
                        for (j, &v) in vals.iter().enumerate() {
                            if v <= 0. {
                                continue;
                            }
                            let r = (3. + v.ln_1p() * 1.4).min(7.);
                            round_dot(window, point(x_at(j), mid), r * 2., col.opacity(0.16));
                            round_dot(window, point(x_at(j), mid), r, col);
                        }
                    }
                }
            },
        )
        .size_full();
        // the pulsing dots at "now"
        let pulses = (0..5).filter(|&k| lanes[k][58] + lanes[k][59] > 0).map(|k| {
            let col = colors[k];
            let top = LANE * (k as f32 + 0.5) - 6.;
            div()
                .absolute()
                .right(px(-6.))
                .top(px(top))
                .size(px(12.))
                .when(!still, |d| d.child(icon("ball", 12., col).with_timed_transformation(TimedTransformation::new(Duration::from_millis(1600)).from(Transformation::scale(size(0.5, 0.5)).with_alpha(0.9)).to(Transformation::scale(size(2.2, 2.2)).with_alpha(0.)).with_easing(Easing::EaseOutQuint))))
        });
        // the minutes under the pointer
        let cols = div().absolute().inset_0().flex().children((0..60).map(|j| {
            let at = (now / 60 - (59 - j) as u64) * 60;
            let (h, m) = pg_store::local_hm(at);
            let parts: Vec<String> = CATS.iter().filter(|k| lanes[k.i()][j] > 0).map(|k| format!("{} {}", k.name(), num(lanes[k.i()][j]))).collect();
            let text = if parts.is_empty() { format!("{h:02}:{m:02} · {}", tr("没有记录", "nothing")) } else { format!("{h:02}:{m:02} · {}", parts.join(" · ")) };
            div().id(("live-min", j)).flex_1().h_full().tooltip(self.tip(text))
        }));
        let live = div().flex().items_center().gap(px(6.)).px(px(8.)).py(px(2.)).rounded_full().bg(c(0x00A888).opacity(0.12)).child(self.live_dot(c(0x2BD9A8), 8., !still)).child(div().text_size(px(12.)).text_color(c(0x2BD9A8)).child(if crate::ui::look::muted() { tr("已关", "Off") } else { tr("实时", "Live") }));
        let labels = div().w(px(76.)).flex_none().flex().flex_col().children(CATS.iter().map(|k| div().h(px(LANE)).flex().items_center().gap(px(6.)).child(div().size(px(8.)).rounded_full().bg(k.color())).child(div().text_size(px(12.)).text_color(t.dim).child(k.name()))));
        self.card()
            .child(div().flex().items_center().gap(px(10.)).child(div().font_weight(FontWeight::SEMIBOLD).child(tr("最近一小时", "Last hour"))).child(live).child(div().flex_1()).child(self.dimtext(if total == 0 { tr("没有记录", "No records") } else { tr(&format!("{} 条记录 · 指向图上查看每分钟", num(total)), &format!("{} records · point at the chart for each minute", num(total))) })))
            .child(div().flex().child(labels).child(div().flex_1().relative().h(px(LANE * 5.)).child(chart).children(pulses).child(cols)))
            .child(div().flex().child(div().w(px(76.)).flex_none()).child(div().flex_1().flex().justify_between().text_size(px(11.)).text_color(t.faint).child(tr("60 分钟前", "60 min ago")).child(tr("45", "45")).child(tr("30", "30")).child(tr("15", "15")).child(tr("现在", "now"))))
            .child(self.dimtext(tr("波形越宽、点越大，次数越多。", "Wider waves and bigger dots mean more.")))
    }

    /// Which kind the ranking and the busy hours show, and over which days
    fn cat_chips(&self, cx: &mut Context<Self>) -> Div {
        // one kind or all of them; today or the 7 days
        let mut kinds = vec![self.tr("全部", "All")];
        kinds.extend(CATS.iter().map(|k| k.name()));
        let kind = self.choices("flare-kind", kinds, Some(self.flare_cat.map_or(0, |k| k.i() + 1)), |s, i, _, _| {
            s.flare_cat = if i == 0 { None } else { Some(CATS[i - 1]) };
        }, cx)
        .text_size(px(12.));
        let range = self.choices("flare-range", vec![self.tr("今天", "Today"), self.tr("7 天", "7 days")], Some(self.flare_week as usize), |s, i, _, _| {
            s.flare_week = i == 1;
        }, cx)
        .text_size(px(12.));
        div().flex().items_center().gap(px(10.)).child(kind).child(range)
    }

    /// The programs that did most, as bars that grow and change places when records come in
    fn race_card(&self, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let st = &self.data.stats;
        let cat = self.flare_cat;
        let list = if self.flare_week { &st.rank_week } else { &st.rank_today };
        let val = |r: &Rank| cat.map_or(r.total(), |k| r.per[k.i()]);
        let mut rows: Vec<&Rank> = list.iter().filter(|r| val(r) > 0).collect();
        rows.sort_by(|a, b| val(b).cmp(&val(a)).then(a.name.cmp(&b.name)));
        rows.truncate(7);
        if rows.is_empty() {
            let none = match (cat.map(|k| k.name()), self.flare_week) {
                (None, false) => tr("今天没有记录。", "Nothing recorded today."),
                (None, true) => tr("最近 7 天没有记录。", "Nothing recorded in the last 7 days."),
                (Some(what), false) => tr(&format!("今天没有{what}记录。"), &format!("{what}: nothing recorded today.")),
                (Some(what), true) => tr(&format!("最近 7 天没有{what}记录。"), &format!("{what}: nothing recorded in the last 7 days.")),
            };
            return self.card().child(self.dimtext(none));
        }
        let max = rows.first().map(|r| val(r)).unwrap_or(1).max(1);
        const ROW: f32 = 44.;
        let mut board = div().relative().h(px(ROW * rows.len() as f32));
        for (pos, r) in rows.iter().enumerate() {
            let y = self.tw(format!("race-y-{}", r.key), pos as f32 * ROW, false);
            let wv = self.tw(format!("race-w-{}", r.key), val(r) as f32 / max as f32, true);
            let shown: Vec<(Cat, u32)> = CATS.iter().filter(|k| cat.is_none_or(|c| c == **k)).map(|k| (*k, r.per[k.i()])).filter(|(_, n)| *n > 0).collect();
            let sum: u32 = shown.iter().map(|x| x.1).sum::<u32>().max(1);
            let words: Vec<String> = shown.iter().map(|(k, n)| format!("{} {}", k.name(), num(*n))).collect();
            let list = words.join(" · ");
            let what = if r.sites > 0 && cat.is_none_or(|c| c == Cat::Net) { tr(&format!("{list}，去过 {} 个网站", r.sites), &format!("{list}; {} sites", r.sites)) } else { list };
            let tip = self.labeled(&r.name, &what);
            let key = r.key.clone();
            let last = shown.len().saturating_sub(1);
            let bar = div().flex_1().h(px(12.)).child(div().h_full().w(relative(wv.max(0.004))).flex().gap(px(2.)).children(shown.iter().enumerate().map(|(j, (k, n))| div().h_full().w(relative(*n as f32 / sum as f32)).flex_shrink(1.).bg(k.color()).when(j == 0, |d| d.rounded_l(px(4.))).when(j == last, |d| d.rounded_r(px(4.))))));
            board = board.child(
                div()
                    .id(("race", pos))
                    .absolute()
                    .top(px(y))
                    .left_0()
                    .right_0()
                    .h(px(ROW - 6.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(8.))
                    .rounded(px(10.))
                    .cursor_pointer()
                    .hover(|d| d.bg(t.hover))
                    .child(div().w(px(16.)).text_size(px(12.)).text_color(t.faint).child((pos + 1).to_string()))
                    .child(self.badge(&r.exe, &r.name, 24.))
                    .child(div().w(px(150.)).flex_none().truncate().child(r.name.clone()))
                    .child(bar)
                    .child(div().w(px(84.)).flex_none().text_right().text_size(px(12.)).text_color(t.dim).child(num(val(r))))
                    .tooltip(self.tip(tip))
                    .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                        s.open(Page::App(key.clone()));
                        cx.notify();
                    })),
            );
        }
        let legend = div().flex().flex_wrap().gap(px(12.)).children(CATS.iter().filter(|k| cat.is_none_or(|c| c == **k)).map(|k| div().flex().items_center().gap(px(5.)).text_size(px(11.)).text_color(t.dim).child(div().size(px(8.)).rounded(px(2.)).bg(k.color())).child(k.name())));
        self.card().child(board).child(div().flex().items_center().child(legend).child(div().flex_1()).child(self.dimtext(tr("点一行查看该程序的记录；数字为记录条数", "Click a row for its records. Numbers are record counts."))))
    }

    /// The colours of programs on Flare's page: by their records over the 7 days, so a program keeps its colour
    /// whichever day, kind or chart is shown
    pub(crate) fn prog_colors(&self) -> HashMap<String, Hsla> {
        let mut r: Vec<&Rank> = self.data.stats.rank_week.iter().collect();
        r.sort_by(|a, b| b.total().cmp(&a.total()).then(a.name.cmp(&b.name)));
        crate::ui::ring::entity_colors(r.iter().map(|r| r.key.as_str()))
    }

    /// Each program's share of the records (today or the 7 days, of the kind chosen), as a ring
    fn share_card(&self, cx: &mut Context<Self>) -> Div {
        use crate::ui::ring::{Slice, color_in};
        let tr = |z: &str, e: &str| self.tr(z, e);
        let st = &self.data.stats;
        let cat = self.flare_cat;
        let list = if self.flare_week { &st.rank_week } else { &st.rank_today };
        let colors = self.prog_colors();
        let val = |r: &Rank| cat.map_or(r.total(), |k| r.per[k.i()]);
        let slices = list.iter().map(|r| Slice { label: r.name.clone(), n: val(r), color: color_in(&colors, &r.key), exe: Some(r.exe.clone()), page: Some(Page::App(r.key.clone())) }).collect();
        let unit = if self.flare_week { tr("条 · 7 天", "records · 7 days") } else { tr("条 · 今天", "records · today") };
        self.card().w(px(430.)).flex_none().child(div().font_weight(FontWeight::SEMIBOLD).child(tr("各程序的份额", "Each program's share"))).child(self.ring("share", slices, unit, |n| self.tr(&format!("其他 {n} 个程序"), &format!("{n} other programs")), cx))
    }

    /// The five programs with most of `pairs` (program key, thing, how often) on the left, the things on the right
    /// (the five most, the rest as one), joined by bands as thick as how often; dots flow from the program to the thing
    #[allow(clippy::too_many_arguments)]
    fn pairs_flow(&self, id: &str, pairs: &[(String, String, u32)], ranks: &[Rank], ic: &'static str, page_of: impl Fn(&str) -> Option<Page>, rest_label: impl Fn(usize) -> String, cx: &mut Context<Self>) -> Option<Div> {
        use crate::ui::flow::{End, Flow, top};
        let mut per_prog: HashMap<&str, u32> = HashMap::new();
        for p in pairs {
            *per_prog.entry(p.0.as_str()).or_default() += p.2;
        }
        let mut progs: Vec<(&Rank, u32)> = ranks.iter().filter_map(|r| per_prog.get(r.key.as_str()).map(|n| (r, *n))).collect();
        progs.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.name.cmp(&b.0.name)));
        progs.truncate(5);
        if progs.is_empty() {
            return None;
        }
        let mut by_thing: HashMap<&str, u32> = HashMap::new();
        for p in pairs.iter().filter(|p| progs.iter().any(|(r, _)| r.key == p.0)) {
            *by_thing.entry(p.1.as_str()).or_default() += p.2;
        }
        let mut things: Vec<(&str, u32)> = by_thing.into_iter().collect();
        things.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        let (shown, rest) = top(things.len(), 6);
        let grey = c(crate::ui::look::NEUTRAL);
        let mut right: Vec<End> = things[..shown].iter().map(|(name, n)| End { label: name.to_string(), n: *n, exe: None, ic: Some(ic), color: grey, page: page_of(name) }).collect();
        if rest > 0 {
            right.push(End { label: rest_label(rest), n: things[shown..].iter().map(|t| t.1).sum(), exe: None, ic: Some("dot"), color: grey, page: page_of("") });
        }
        let mut bands: Vec<(usize, usize, u32)> = vec![];
        for p in pairs {
            let Some(li) = progs.iter().position(|(r, _)| r.key == p.0) else { continue };
            let ri = things[..shown].iter().position(|t| t.0 == p.1).unwrap_or(shown);
            match bands.iter_mut().find(|b| b.0 == li && b.1 == ri) {
                Some(b) => b.2 += p.2,
                None => bands.push((li, ri, p.2)),
            }
        }
        let colors = self.prog_colors();
        let left: Vec<End> = progs.iter().map(|(r, n)| End { label: r.name.clone(), n: *n, exe: Some(r.exe.clone()), ic: None, color: crate::ui::ring::color_in(&colors, &r.key), page: Some(Page::App(r.key.clone())) }).collect();
        Some(self.flow(Flow { id: id.into(), left, right, bands, by_right: false, keep_order: false }, self.inner_w(), cx))
    }

    /// Where programs went online: the sites they reached
    fn sites_flow_card(&self, cx: &mut Context<Self>) -> Div {
        let tr = |z: &str, e: &str| self.tr(z, e);
        let st = &self.data.stats;
        let week = self.flare_week || st.flows_today.is_empty();
        let (flows, ranks) = if week { (&st.flows_week, &st.rank_week) } else { (&st.flows_today, &st.rank_today) };
        let Some(chart) = self.pairs_flow("sites", flows, ranks, "globe", |_| Some(Page::Sub(Sub::Network)), |n| self.tr(&format!("其他 {n} 个网站"), &format!("{n} other sites")), cx) else {
            return self.card().child(self.dimtext(tr("还没有程序上网的记录。", "No program went online yet.")));
        };
        let about = if week { tr("最近 7 天上网最多的 5 个程序和它们常去的网站。同一域名算一个网站。", "Last 7 days: the 5 programs online most and their top sites. One domain counts as one site.") } else { tr("今天上网最多的 5 个程序和它们常去的网站。同一域名算一个网站。", "Today: the 5 programs online most and their top sites. One domain counts as one site.") };
        self.card().child(chart).child(self.dimtext(about))
    }

    /// Which programs used the files of which protected folders (what they were stopped from is on Net's page)
    fn files_flow_card(&self, cx: &mut Context<Self>) -> Div {
        let tr = |z: &str, e: &str| self.tr(z, e);
        let st = &self.data.stats;
        let week = self.flare_week || st.files_today.is_empty();
        let (files, ranks) = if week { (&st.files_week, &st.rank_week) } else { (&st.files_today, &st.rank_today) };
        let places = self.data.settings.places.clone();
        let page_of = move |name: &str| Some(Page::Sub(places.iter().find(|p| p.name == name).map(|p| Sub::Place(p.path.clone())).unwrap_or(Sub::Places)));
        let Some(chart) = self.pairs_flow("files", files, ranks, "folder", page_of, |n| self.tr(&format!("其他 {n} 处"), &format!("{n} other places")), cx) else {
            return self.card().child(self.dimtext(tr("最近 7 天没有程序用过受保护文件夹里的文件。", "No program used files in the protected folders in the last 7 days.")));
        };
        let about = if week { tr("最近 7 天：哪些程序打开、修改或删除了受保护文件夹里的文件。", "Last 7 days: which programs opened, changed or deleted files in the protected folders.") } else { tr("今天：哪些程序打开、修改或删除了受保护文件夹里的文件。", "Today: which programs opened, changed or deleted files in the protected folders.") };
        self.card().child(chart).child(self.dimtext(about))
    }

    pub(crate) fn network_page(&self, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let st = &self.data.stats;
        let i = Cat::Net.i();
        // up to this hour: the rest of today hasn't come yet
        let (hour, _) = pg_store::local_hm(pg_store::now());
        let hours = 6 * 24 + hour as usize + 1;
        let values: Vec<f32> = (0..7).flat_map(|d| (0..24).map(move |h| (d, h))).take(hours).map(|(d, h)| st.heat[i][d][h] as f32).collect();
        let week: u32 = st.heat[i].iter().flatten().sum();
        let mut body = div().flex().flex_col().gap(px(14.)).child(self.dimtext(tr(
            "每个程序去了哪些网站。同一网站的不同网址算一个。",
            "Which sites each program reached. Addresses of one site count as one.",
        )));
        let days = div().flex().text_size(px(11.)).text_color(t.faint).children((0..7).map(|d| {
            let n = if d == 6 { hour as usize + 1 } else { 24 };
            div().w(relative(n as f32 / hours as f32)).flex_none().text_center().border_l_1().border_color(w(0.06)).child(day_name(st.day0 + d as i64, self.data.today))
        }));
        body = body.child(self.card().child(div().flex().items_center().child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child(tr("最近 7 天每小时上网的次数", "Times online each hour, last 7 days"))).child(self.dimtext(num(week)))).child(div().h(px(110.)).child(crate::ui::look::curve(values, Cat::Net.color()).size_full())).child(days));
        let q = &self.q;
        let sites: Vec<&Site> = st.sites_week.iter().filter(|s| q.is_empty() || s.name.contains(q.as_str()) || s.apps.iter().any(|a| a.1.to_lowercase().contains(q.as_str()))).take(40).collect();
        let smax = sites.first().map_or(1, |s| s.count).max(1);
        body = body.child(self.section(tr(&format!("最常去的网站（7 天，共 {} 个）", st.sites_week.len()), &format!("Sites reached most (7 days, {} in all)", st.sites_week.len())), div()));
        if sites.is_empty() {
            body = body.child(if q.is_empty() { self.card().child(self.dimtext(tr("还没有。", "None yet."))) } else { self.not_found() });
        } else {
            body = body.child(self.table().children(sites.iter().enumerate().map(|(n, s)| {
                let wv = self.tw(format!("site-w-{}", s.name), s.count as f32 / smax as f32, true);
                let who: Vec<String> = s.apps.iter().map(|a| format!("{} {}", a.1, num(a.3))).collect();
                div()
                    .id(("site", n))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(9.))
                    .border_b_1()
                    .border_color(t.rule)
                    .child(div().w(px(220.)).flex_none().truncate().child(s.name.clone()))
                    .child(div().flex_1().h(px(8.)).child(div().h_full().w(relative(wv.max(0.01))).rounded(px(4.)).bg(Cat::Net.color())))
                    .child(div().w(px(70.)).flex_none().text_right().text_size(px(12.)).text_color(t.dim).child(num(s.count)))
                    .child(div().w(px(104.)).flex_none().flex().gap(px(4.)).justify_end().children(s.apps.iter().take(4).map(|a| self.badge(&a.2, &a.1, 18.))))
                    .tooltip(self.tip(who.join(" · ")))
            })));
        }
        let mut progs: Vec<&Rank> = st.rank_week.iter().filter(|r| r.sites > 0 && self.hit(&[&r.name, &r.exe])).collect();
        progs.sort_by(|a, b| b.sites.cmp(&a.sites).then(b.per[i].cmp(&a.per[i])));
        if !progs.is_empty() {
            body = body.child(self.section(tr("上网最多的程序", "Programs online most"), div())).child(self.table().children(progs.iter().take(30).map(|r| {
                let key = r.key.clone();
                self.menu_row(format!("net-app-{}", r.key), "globe", Cat::Net.color(), r.name.clone(), tr(&format!("去过 {} 个网站，联网 {} 次", r.sites, num(r.per[i])), &format!("{} sites, {} times online", r.sites, num(r.per[i]))), Some(self.badge(&r.exe, &r.name, 22.)), Page::Sub(Sub::Sites(key)), cx)
            })));
        }
        body
    }

    /// 剪贴板: who read it, and from which program the content came
    pub(crate) fn clipboard_page(&self, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let st = &self.data.stats;
        let i = Cat::Clip.i();
        let mut body = div().flex().flex_col().gap(px(14.)).child(self.dimtext(tr(
            "哪个程序读了剪贴板，内容从哪复制来。",
            "Which program read the clipboard, and where the content came from.",
        )));
        let days: Vec<u32> = (0..7).map(|d| st.heat[i][d].iter().sum()).collect();
        let max = days.iter().copied().max().unwrap_or(0).max(1);
        let bars = div().flex().items_end().gap(px(10.)).h(px(90.)).children(days.iter().enumerate().map(|(d, &v)| {
            let h = self.tw(format!("clip-day-{d}"), v as f32 / max as f32, true);
            div().flex_1().h_full().flex().flex_col().justify_end().items_center().gap(px(4.)).child(div().text_size(px(11.)).text_color(t.dim).child(num(v))).child(div().w_full().h(relative((h * 0.8).max(0.03))).rounded_t(px(4.)).bg(if d == 6 { Cat::Clip.color() } else { Cat::Clip.color().opacity(0.45) }))
        }));
        let labels = div().flex().gap(px(10.)).children((0..7).map(|d| div().flex_1().text_center().text_size(px(11.)).text_color(t.faint).child(day_name(st.day0 + d as i64, self.data.today))));
        body = body.child(self.card().child(div().font_weight(FontWeight::SEMIBOLD).child(tr("每天读剪贴板的次数", "Clipboard reads each day"))).child(bars).child(labels));
        let pairs: Vec<&ClipPair> = st.clips.iter().filter(|p| self.hit(&[&p.name, &p.exe, &p.from])).collect();
        body = body.child(self.section(tr("复制来源 → 读取程序（7 天）", "Copied from → read by (7 days)"), div()));
        if pairs.is_empty() {
            return body.child(if self.q.is_empty() { self.card().child(self.dimtext(tr("最近 7 天没有程序读剪贴板。", "No program read the clipboard in the last 7 days."))) } else { self.not_found() });
        }
        body.child(self.table().children(pairs.iter().take(60).enumerate().map(|(n, p)| {
            let key = p.key.clone();
            div()
                .id(("clip", n))
                .role(Role::Link)
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(16.))
                .py(px(10.))
                .border_b_1()
                .border_color(t.rule)
                .cursor_pointer()
                .hover(|d| d.bg(t.hover))
                .child(div().w(px(200.)).flex_none().flex().items_center().gap(px(8.)).child(self.badge("", &p.from, 20.)).child(div().min_w(px(0.)).truncate().text_color(t.dim).child(p.from.clone())))
                .child(div().w(px(70.)).flex_none().flex().items_center().child(div().flex_1().h(px(2.)).bg(Cat::Clip.color().opacity(0.6))).child(icon("chevron", 14., Cat::Clip.color())))
                .child(div().flex_1().min_w(px(0.)).flex().items_center().gap(px(8.)).child(self.badge(&p.exe, &p.name, 20.)).child(div().min_w(px(0.)).truncate().child(p.name.clone())).when(p.from == p.name, |d| d.child(div().flex_none().text_size(px(11.)).text_color(t.faint).child(tr("自己复制、自己粘贴", "copied from itself")))))
                .child(div().flex_none().text_size(px(12.)).text_color(t.dim).child(tr(&format!("{} 次 · 最近 {}", num(p.count), self.when(p.last)), &format!("{} times · last {}", num(p.count), self.when(p.last)))))
                .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                    s.open(Page::App(key.clone()));
                    cx.notify();
                }))
        })))
    }
}

/// How each kind of record is shown: its colour, icon, name and page
impl Cat {
    pub fn color(self) -> Hsla {
        c([0x338CED, 0xE76624, 0x00A888, 0xD28E05, 0xE24D8B][self.i()])
    }

    pub fn icon(self) -> &'static str {
        ["globe", "folder", "clipboard", "camera", "bolt"][self.i()]
    }

    pub fn name(self) -> String {
        let (z, e) = [("网络", "Network"), ("文件", "Files"), ("剪贴板", "Clipboard"), ("设备", "Devices"), ("自启动", "Start-up")][self.i()];
        pg_core::tr(z, e)
    }

    /// The page with all of this kind
    pub(crate) fn page(self) -> Page {
        Page::Sub(match self {
            Cat::Net => Sub::Network,
            Cat::Files => Sub::Kind(Cat::Files.i()),
            Cat::Clip => Sub::Kind(Cat::Clip.i()),
            Cat::Device => Sub::Devices,
            Cat::Start => Sub::Startup,
        })
    }
}
