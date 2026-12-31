//! 拦截网 (Net): what was stopped, the protected programs, network cut-offs.

use crate::data::sums::{Stop, Stops};
use crate::home::Home;
use crate::nav::{Page, Sub};
use crate::ui::charts::num;
use crate::ui::kit::tone;
use crate::ui::look::{NET, c, icon, w};
use gpui::*;
use gpui::prelude::FluentBuilder;
use pg_core::{Outcome, sentence};

const MAX_LEFT: usize = 5;

const MAX_RIGHT: usize = 6;

/// The name of Net's time line
const LINE: &str = "stops";

impl Home {
    /// Net off: protected starts run as usual (always-protected programs excepted); the service sets its network
    /// cut-offs aside after an administrator says yes. On: back at once.
    pub(crate) fn net_switch(&self, id: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.data.settings.net;
        let label = self.tr("拦截网", "Net");
        div().id(id).role(Role::Switch).aria_label(label).aria_toggled(if on { Toggled::True } else { Toggled::False }).cursor_pointer().child(self.switch(on, c(NET))).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            s.data.settings.net = !on;
            s.data.save();
            let svc_up = s.data.svc == crate::service::State::Running;
            let net_off = s.data.svc_status["net_off"] == true;
            if on && svc_up && !net_off && !s.data.svc_blocks.is_empty() {
                let done = s.tr("拦截网已关：断网已暂停，列表保留。始终受保护的程序仍受保护。", "Net is off: cut-offs are paused; the list is kept. Always-protected programs stay protected.");
                let not = s.tr("拦截网已关，但断网仍生效", "Net is off, but cut-offs still apply");
                s.elevated_change(vec!["net-off".into()], done, not, cx);
            } else if !on && net_off {
                s.note = Some(if crate::service::net_on() { s.tr("拦截网已打开。", "Net is on.") } else { s.tr("拦截网已打开，但服务没有响应。", "Net is on, but the service didn't answer.") });
                crate::service::refresh_blocks();
            }
            cx.notify();
        }))
    }

    pub(crate) fn block(&self, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        let mut body = div().flex().flex_col().gap(px(14.));
        let on = self.data.settings.net;
        body = body.child(self.hero(
            "net",
            NET,
            self.tr("拦截网", "Net"),
            self.tr("把程序关进容器，只给它允许的文件夹；也可设为始终受保护或断网", "Puts programs in a container with only the folders you allow; can also keep them always protected or offline"),
            if on { self.tr("已打开", "On") } else { self.tr("已关闭", "Off") },
            self.net_switch("hero-net", cx),
        ));
        if !on {
            body = body.child(self.banner(self.tr("拦截网已关：受保护的程序照常启动，不进容器。", "Net is off: protected programs start as usual, not in a container."), t.dim));
        }
        if self.data.svc_status["net_off"] == true {
            body = body.child(self.banner(self.tr("拦截网已关：断网和始终受保护暂停中。", "Net is off: cut-offs and always-protected are paused."), tone(Outcome::Seen)));
        }
        if let Some(n) = &self.note {
            body = body.child(self.notice(n.clone(), t.accent));
        }
        // what was stopped: the overview's number, where from and what for
        body = body.child(self.stops_card(cx)).children(self.shared_card(None, cx)).child(self.table().child(self.stops_row(cx)));
        // programs
        let mut progs: Vec<pg_core::AppRule> = self.data.settings.apps.iter().filter(|r| r.contained || r.always || !r.grants.is_empty() || self.data.is_guarded(&r.exe)).cloned().collect();
        // set in Windows but not (or no longer) in this copy's settings: shown too, so it can be let go
        let missing: Vec<String> = self.data.guarded.iter().filter(|g| !progs.iter().any(|r| r.exe.eq_ignore_ascii_case(g))).cloned().collect();
        for g in missing {
            progs.push(pg_core::AppRule { exe: g, always: true, contained: true, ..Default::default() });
        }
        progs.retain(|r| self.hit(&[&r.name, &r.exe]));
        let add = self.icon_btn("add-protected", "plus", self.tr("添加程序", "Add a program"), true).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
            s.pick_program(
                |s, exe| {
                    let name = pg_win::describe(&exe);
                    let said = s.contain(&exe, &name);
                    s.note = Some(s.tr(&format!("{said} 要让它无论怎样启动都受保护，打开“始终受保护”。"), &format!("{said} To protect it however it starts, turn on \"Always protected\".")));
                },
                cx,
            );
        }));
        body = body.child(self.section(self.tr(&format!("受保护的程序（{} 个）", progs.len()), &format!("Protected programs ({})", progs.len())), add));
        if progs.is_empty() && !self.q.is_empty() {
            body = body.child(self.not_found());
        } else if progs.is_empty() {
            body = body.child(self.card().child(self.dimtext(self.tr("还没有。点“添加程序”。", "None yet. Click \"Add a program\"."))));
        } else {
            let mut table = self.table().id("protected").role(Role::List).aria_label(self.tr("受保护的程序", "Protected programs"));
            for (i, r) in progs.iter().enumerate() {
                let name = if r.name.is_empty() { pg_win::describe(&r.exe) } else { r.name.clone() };
                let (e1, n1, e2, n2, key) = (r.exe.clone(), name.clone(), r.exe.clone(), name.clone(), r.exe.clone());
                let always_on = self.data.is_guarded(&r.exe);
                let path = if r.always && !always_on && !self.data.demo {
                    self.tr(&format!("{} · Windows 中的“始终受保护”设置已丢失，打开开关重设", r.exe), &format!("{} · its always-protected entry is gone from Windows; turn the switch on to set it again", r.exe))
                } else {
                    self.nice(&r.exe)
                };
                table = table.child(
                    div()
                        .id(ElementId::NamedInteger("prot".into(), i as u64))
                        .role(Role::ListItem)
                        .aria_label(name.clone())
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .px(px(16.))
                        .py(px(10.))
                        .border_b_1()
                        .border_color(t.rule)
                        .cursor_pointer()
                        .hover(|d| d.bg(t.hover))
                        .child(self.badge(&r.exe, &name, 28.))
                        .child(div().flex_1().min_w(px(0.)).child(div().truncate().child(name.clone())).child(div().text_color(t.faint).text_size(px(12.)).truncate().child(path)))
                        .when((r.contained || always_on) && !self.chat_missing(&r.exe).is_empty(), |d| d.child(self.chip(self.tr("聊天记录未允许", "chats not allowed"), tone(Outcome::Blocked))))
                        .children(self.start_btn(format!("start-{i}"), &r.exe, &name, cx))
                        .child(self.mini_switch(format!("contain-{}", r.exe), self.tr("关进容器", "Container"), r.contained, c(NET)).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            s.toggle_contained(&e1, &n1);
                            cx.notify();
                        })))
                        .child(self.mini_switch(format!("always-{}", r.exe), self.tr("始终受保护", "Always"), always_on, c(NET)).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            s.set_always(e2.clone(), n2.clone(), !always_on, cx);
                            cx.notify();
                        })))
                        .child(icon("chevron", 16., t.faint))
                        .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                            s.open(Page::App(key.clone()));
                            cx.notify();
                        })),
                );
            }
            body = body.child(table);
        }
        if self.data.run_outdated && !self.data.demo {
            let b = self.btn("update-run", self.tr("更新 🛡", "Update 🛡"), true).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                let (done, not) = (s.tr("已更新：始终受保护的程序将以新版启动。", "Updated: always-protected programs now start with the new version."), s.tr("未更新", "Not updated"));
                s.elevated_change(vec!["update-run".into()], done, not, cx);
                cx.notify();
            }));
            body = body.child(div().flex().items_center().gap(px(12.)).child(self.banner(self.tr("始终受保护的程序所用的 PrismGuardRun 与这一版不一致。", "The PrismGuardRun that always-protected programs start through doesn't match this version."), tone(Outcome::Seen)).flex_1()).child(b));
        }
        body = body.child(self.table().child(self.places_row(cx)).child(self.menu_row(
            "m-net-about",
            "info",
            self.t.dim,
            self.tr("几种保护有什么不同", "How the protections differ"),
            self.tr("“始终受保护”不管从哪里启动都有效", "\"Always protected\" works however it is started"),
            None,
            Page::Sub(Sub::AboutProtection),
            cx,
        )));
        body.child(self.shield_note())
    }

    pub(crate) fn cutoff_row(&self, i: usize, b: &crate::service::Block, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = self.t;
        let name = pg_win::describe(&b.path);
        let mut title = vec![name.clone()];
        if b.once {
            title.push(self.tr("这次运行允许联网", "allowed online for this run"));
        } else if b.error.is_some() {
            title.push(self.tr("Windows 没有接受", "refused by Windows"));
        }
        let p = b.path.clone();
        div()
            .id(ElementId::NamedInteger("cut".into(), i as u64))
            .role(Role::ListItem)
            .aria_label(name.clone())
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(16.))
            .py(px(10.))
            .border_b_1()
            .border_color(t.rule)
            .child(div().size(px(9.)).flex_none().rounded_full().bg(tone(Outcome::Blocked)))
            .child(self.badge(&b.path, &name, 26.))
            .child(div().flex_1().min_w(px(0.)).child(div().truncate().child(title.join(" · "))).child(div().text_size(px(12.)).text_color(t.dim).truncate().child(self.nice(&b.path))))
            .child(self.btn(format!("unblock-{i}"), self.tr("允许联网 🛡", "Allow online 🛡"), false).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                let (done, not) = (s.tr("已允许它联网。", "It may use the network again."), s.tr("没有改：未确认，或服务没有接受。", "Nothing changed: not confirmed, or the service didn't take it."));
                s.elevated_change(vec!["unblock".into(), p.clone()], done, not, cx);
                cx.notify();
            })))
    }

    pub(crate) fn about_protection(&self, cx: &mut Context<Self>) -> Div {
        let tr = |z: &str, e: &str| self.tr(z, e);
        let card = |ic: &str, color: Hsla, title: String, text: String| self.card().child(div().flex().items_center().gap(px(10.)).child(icon(ic, 18., color)).child(div().font_weight(FontWeight::SEMIBOLD).child(title))).child(div().child(text));
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(card("net", c(NET), tr("全系统断网", "Cut off the network everywhere"), tr(
                "不管怎么启动，它都连不上网络。需要照明弹服务。",
                "However it is started, it can't reach the network. Needs the Flare service.",
            )))
            .child(card("folder", c(NET), tr("关进容器", "In a container"), tr(
                "从 PrismGuard 启动时，它只能用你允许的文件夹，也可以不让它联网、读剪贴板。它默认还戴着隐匿面具，看到的是一台假电脑。",
                "Started from PrismGuard, it can use only the folders you allow, and can be kept offline and off the clipboard. It wears the mask from the start: the computer it sees is a made-up one.",
            )))
            .child(card("shield", c(NET), tr("始终受保护", "Always protected"), tr(
                "不管从哪里启动，都会先经过 PrismGuard。关掉 PrismGuard 也有效。",
                "However it is started, it goes through PrismGuard first. Works even with PrismGuard closed.",
            )))
            .child(card("info", self.t.dim, tr("管不到的", "What it can't cover"), tr(
                "程序被复制或改名后就认不出了。",
                "A copied or renamed program isn't recognised.",
            )))
            .child(self.table().child(self.menu_row(
                "m-about-foot",
                "folder",
                self.t.accent,
                tr("要删掉 PrismGuard 时", "Before deleting PrismGuard"),
                if crate::sys::installed() {
                    tr("在 Windows 设置里卸载 PrismGuard 即可全部撤掉", "Uninstall PrismGuard in Windows Settings to remove all of it")
                } else {
                    tr("先在这里点“全部移除”", "First click \"Remove all\" here")
                },
                None,
                Page::Sub(Sub::Footprint),
                cx,
            )))
    }

    pub(crate) fn cutoffs(&self, cx: &mut Context<Self>) -> Div {
        let tr = |z: &str, e: &str| self.tr(z, e);
        let mut body = div().flex().flex_col().gap(px(12.)).child(self.dimtext(tr("不管怎么启动都连不上网络。恢复联网要管理员同意。", "Offline however they are started. Letting one back online needs an administrator.")));
        let list: Vec<(usize, &crate::service::Block)> = self.data.svc_blocks.iter().enumerate().filter(|(_, b)| self.hit(&[&b.path, &pg_win::describe(&b.path)])).collect();
        if list.is_empty() {
            body = body.child(if self.q.is_empty() { self.card().child(self.dimtext(tr("没有。在一个程序的页面里打开“全系统断网”。", "None. Turn on \"Cut off the network everywhere\" on a program's page."))) } else { self.not_found() });
        } else {
            body = body.child(self.table().id("cutoffs").role(Role::List).children(list.iter().map(|(i, b)| self.cutoff_row(*i, b, cx))));
        }
        if self.data.svc_blocks.len() > 1 {
            let all: Vec<String> = self.data.svc_blocks.iter().map(|b| b.path.clone()).collect();
            body = body.child(div().flex().child(self.btn("unblock-all", tr("全部允许联网 🛡", "Allow all online 🛡"), false).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                let mut w = vec!["unblock".to_string()];
                w.extend(all.clone());
                let (done, not) = (s.tr("都已允许联网。", "All may use the network again."), s.tr("没有改：未确认，或服务没有接受。", "Nothing changed: not confirmed, or the service didn't take it."));
                s.elevated_change(w, done, not, cx);
                cx.notify();
            }))));
        }
        if self.data.svc_other_blocks > 0 {
            body = body.child(self.dimtext(tr(&format!("这台电脑上的其他账户还让 {} 个程序断了网（不显示是哪些）。", self.data.svc_other_blocks), &format!("Other accounts on this computer cut off {} more program(s) (not shown which).", self.data.svc_other_blocks))));
        }
        if !self.data.svc_blocks.is_empty() {
            body = body.child(self.shield_note());
        }
        body
    }

    /// What was stopped in the stretch chosen on Net's time line (all 7 days when none is chosen)
    fn stops_shown(&self) -> std::rc::Rc<Stops> {
        let span = self.span(LINE);
        if let Some((s, at, st)) = self.stops_cache.borrow().as_ref()
            && *s == span
            && *at == self.data.rebuilt
        {
            return st.clone();
        }
        let week: Vec<pg_core::Event> = self.data.blocked.iter().filter(|e| self.in_span(LINE, e.at)).cloned().collect();
        let st = std::rc::Rc::new(crate::data::summary::stops_of(&week, self.data.today, self.lang()));
        *self.stops_cache.borrow_mut() = Some((span, self.data.rebuilt, st.clone()));
        st
    }

    /// The colours of programs on Net's page: by their stops over the 7 days, so they stay when a time is chosen
    fn stop_colors(&self) -> std::collections::HashMap<String, Hsla> {
        crate::ui::ring::entity_colors(self.data.stops.progs.iter().map(|p| p.0.as_str()))
    }

    /// Net's time line: the stops of each hour of the 7 days
    fn stops_line(&self, cx: &mut Context<Self>) -> Div {
        let bins = crate::ui::brush::Bins::of(self.data.blocked.iter().map(|e| (e.at, e.count)));
        self.brush(LINE, bins, c(NET), cx)
    }

    fn stop_name(&self, s: &Stop) -> String {
        match s {
            Stop::Place(p) => p.clone(),
            Stop::Elsewhere => self.tr("别的文件夹", "Other folders"),
            Stop::Clipboard => self.tr("剪贴板", "Clipboard"),
            Stop::Microphone => self.tr("麦克风", "Microphone"),
            Stop::Camera => self.tr("摄像头", "Camera"),
            Stop::Network => self.tr("联网", "Going online"),
            Stop::Unprotected => self.tr("没经过保护的启动", "Starts without protection"),
        }
    }

    fn stop_icon(s: &Stop) -> &'static str {
        match s {
            Stop::Place(_) | Stop::Elsewhere => "folder",
            Stop::Clipboard => "clipboard",
            Stop::Microphone => "mic",
            Stop::Camera => "camera",
            Stop::Network => "globe",
            Stop::Unprotected => "shield",
        }
    }

    /// The top of Net's page: how many times it stopped something (as on the overview) and where from
    fn stops_card(&self, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let k = c(NET);
        let all = &self.data.stops;
        let shown = self.stops_shown();
        let st: &Stops = &shown;
        let span = self.span(LINE);
        let (day, curve) = self.hourly(Outcome::Blocked);
        // the number: the last 24 hours as on the overview, or the stretch chosen on the time line
        let big = if span.is_some() { st.total } else { day };
        let head = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(icon("shield", 16., k))
            .child(div().flex_1().text_color(t.dim).child(tr("拦下了什么", "What was stopped")))
            .child(div().text_size(px(12.)).text_color(t.faint).child(if span.is_some() { tr("图：所选时间", "Picture: the chosen time") } else { tr("图：最近 7 天", "Picture: last 7 days") }));
        // the number, as on the overview (or of the chosen time), with the 7 days' sum
        let number = div()
            .w(px(220.))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(div().flex().items_end().gap(px(6.)).child(self.odometer("stops-day", big, crate::ui::odometer::Digits { size: 44., line: 48., weight: FontWeight::LIGHT, family: Some("Segoe UI Variable Display") }, t.text)).child(div().pb(px(7.)).text_color(t.dim).text_size(px(13.)).child(tr("次", "times"))))
            .child(div().text_color(t.faint).text_size(px(12.)).child(if span.is_some() { tr("所选时间里", "In the chosen time") } else { tr("最近 24 小时", "In the last 24 hours") }))
            .child(div().mt(px(8.)).text_size(px(12.)).text_color(t.dim).child(tr(&format!("7 天共 {}", num(all.total)), &format!("{} in 7 days", num(all.total)))));
        // what was stopped, most first
        let chips = div().flex_1().min_w(px(0.)).flex().flex_wrap().content_start().gap(px(8.)).children(st.whats.iter().take(8).map(|(s, n)| {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(10.))
                .py(px(5.))
                .rounded(px(10.))
                .bg(w(0.04))
                .border_1()
                .border_color(t.line)
                .child(icon(Self::stop_icon(s), 14., k))
                .child(div().text_size(px(13.)).child(self.stop_name(s)))
                .child(div().text_size(px(12.)).text_color(t.dim).child(num(*n)))
        }));
        let mut card = self
            .glass_box(div())
            .bg(linear_gradient(160., linear_color_stop(k.opacity(0.10), 0.), linear_color_stop(w(0.03), 0.6)))
            .rounded(px(16.))
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(div().px(px(18.)).pt(px(16.)).flex().flex_col().gap(px(10.)).child(head).child(div().flex().gap(px(18.)).child(number).child(chips)));
        if all.total > 0 {
            card = card.child(div().px(px(18.)).pt(px(12.)).child(self.stops_line(cx)));
        }
        if st.total == 0 && all.total > 0 {
            return card.child(div().px(px(18.)).py(px(16.)).child(self.dimtext(tr("所选时间里没有拦截。", "Nothing was stopped in the chosen time."))));
        }
        if st.total == 0 {
            let protected = self.data.settings.apps.iter().any(|r| r.contained || r.always) || !self.data.guarded.is_empty();
            let why = if protected {
                tr("最近 7 天没有拦下任何东西。", "Nothing stopped in the last 7 days.")
            } else {
                tr("程序关进容器或设为“始终受保护”后，拦截会显示在这里。", "Stops show here once a program is in a container or always protected.")
            };
            return card.child(div().px(px(18.)).pb(px(16.)).pt(px(4.)).child(self.dimtext(why))).child(crate::ui::look::curve(curve, k).w_full().h(px(36.)));
        }
        // who was stopped how much, as a ring (it moves to the new shares when another time is chosen), then the flow
        let colors = self.stop_colors();
        let slices = st.progs.iter().map(|(k, name, exe, n)| crate::ui::ring::Slice { label: name.clone(), n: *n, color: crate::ui::ring::color_in(&colors, k), exe: Some(exe.clone()), page: Some(Page::App(k.clone())) }).collect();
        let ring = self.ring("stops-ring", slices, tr("次", "times"), |n| self.tr(&format!("其他 {n} 个程序"), &format!("{n} other programs")), cx);
        card = card.child(div().px(px(18.)).pt(px(14.)).flex().flex_col().gap(px(8.)).child(div().text_size(px(13.)).text_color(t.dim).child(tr("各程序被拦下的份额", "Each program's share of the stops"))).child(div().max_w(px(560.)).child(ring)));
        card = card.child(div().px(px(18.)).pt(px(14.)).pb(px(6.)).child(self.stops_flow(st, cx)));
        card.child(
            div().px(px(18.)).pb(px(14.)).child(self.dimtext(tr("左：被拦下的程序；右：它想要的东西。带子越粗，次数越多。", "Left: programs stopped. Right: what they wanted. Thicker means more often."))),
        )
    }

    /// The bands from the programs to what they were stopped from
    fn stops_flow(&self, st: &Stops, cx: &mut Context<Self>) -> Div {
        use crate::ui::flow::{End, Flow, top};
        let colors = self.stop_colors();
        let (ln, lrest) = top(st.progs.len(), MAX_LEFT);
        let (rn, rrest) = top(st.whats.len(), MAX_RIGHT);
        let grey = c(crate::ui::look::NEUTRAL);
        let mut left: Vec<End> = st.progs.iter().take(ln).map(|(k, name, exe, n)| End { label: name.clone(), n: *n, exe: Some(exe.clone()), ic: None, color: crate::ui::ring::color_in(&colors, k), page: Some(Page::App(k.clone())) }).collect();
        if lrest > 0 {
            left.push(End { label: self.tr(&format!("其他 {lrest} 个程序"), &format!("{lrest} other programs")), n: st.progs[ln..].iter().map(|p| p.3).sum(), exe: None, ic: Some("program"), color: grey, page: Some(Page::Sub(Sub::Stops)) });
        }
        let mut right: Vec<End> = st.whats.iter().take(rn).map(|(w, n)| End { label: self.stop_name(w), n: *n, exe: None, ic: Some(Self::stop_icon(w)), color: grey, page: Some(Page::Sub(Sub::Stops)) }).collect();
        if rrest > 0 {
            right.push(End { label: self.tr(&format!("其他 {rrest} 样"), &format!("{rrest} other things")), n: st.whats[rn..].iter().map(|x| x.1).sum(), exe: None, ic: Some("dot"), color: grey, page: Some(Page::Sub(Sub::Stops)) });
        }
        let bands = st.bands.iter().map(|&(l, r, n)| (l.min(left.len() - 1), r.min(right.len() - 1), n)).collect();
        let width = (self.vw - 48. - 38.).max(560.);
        self.flow(Flow { id: "stops".into(), left, right, bands, by_right: false, keep_order: false }, width, cx)
    }

    /// Every stop of the last 7 days, by day, latest first; each opens its program's page
    /// Stops by day, each with its time. On a program's own page (`own`: its path and name) a row offers to allow
    /// the folder; in the list of all programs a row opens its program.
    pub(crate) fn stop_days(&self, lines: &[&pg_core::Line], own: Option<(&str, &str)>, cx: &mut Context<Self>) -> Vec<Div> {
        let t = self.t;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let mut out = vec![];
        let mut day = i64::MIN;
        let mut table: Option<Div> = None;
        for (i, l) in lines.iter().enumerate() {
            let d = pg_store::local_day(l.last);
            if d != day {
                if let Some(tb) = table.take() {
                    out.push(tb);
                }
                day = d;
                let n: u32 = lines.iter().filter(|x| pg_store::local_day(x.last) == d).map(|x| x.count).sum();
                out.push(div().mt(px(6.)).flex().items_center().gap(px(10.)).child(div().font_weight(FontWeight::SEMIBOLD).child(crate::ui::charts::day_name(d, self.data.today))).child(div().text_size(px(12.)).text_color(t.faint).child(tr(&format!("{n} 次", n = num(n)), &format!("{n}×", n = num(n))))));
                table = Some(self.table());
            }
            table = table.map(|tb| tb.child(self.stop_row(i, l, own, cx)));
        }
        out.extend(table);
        out
    }

    /// One stop: its time, the program (in the list of all), what it wanted
    fn stop_row(&self, i: usize, l: &pg_core::Line, own: Option<(&str, &str)>, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = self.t;
        let (hh, mm) = pg_store::local_hm(l.last);
        let s = sentence(l, self.lang());
        let row = div()
            .id(ElementId::NamedInteger("stop".into(), i as u64))
            .role(Role::ListItem)
            .aria_label(s.clone())
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(16.))
            .py(px(10.))
            .border_b_1()
            .border_color(t.rule)
            .child(div().w(px(40.)).flex_none().text_size(px(12.)).text_color(t.faint).child(format!("{hh:02}:{mm:02}")))
            .when(own.is_none(), |d| d.child(self.badge(&l.exe, &l.app, 24.)))
            .child(div().size(px(22.)).flex_none().rounded(px(6.)).bg(c(NET).opacity(0.12)).flex().items_center().justify_center().child(icon(Self::stop_icon(&Stop::of(l.kind, &l.target)), 12., c(NET))))
            .child(div().flex_1().min_w(px(0.)).child(s));
        match own {
            Some((exe, name)) => {
                let offer = self.offer(exe, &l.target);
                let (e, nm) = (exe.to_string(), name.to_string());
                row.children(offer.map(|f| {
                    let label = self.tr(&format!("允许它用「{}」", self.nice(&f)), &format!("Allow {}", self.nice(&f)));
                    self.btn(format!("offer-{i}"), label, false).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                        s.allow(&e, &nm, std::slice::from_ref(&f));
                        cx.notify();
                    }))
                }))
            }
            None => {
                let key = crate::data::key_of(&l.app, &l.exe);
                row.cursor_pointer().hover(|d| d.bg(t.hover)).child(icon("chevron", 16., t.faint)).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                    s.open(Page::App(key.clone()));
                    cx.notify();
                }))
            }
        }
    }

    /// A program's stops of the last 7 days, latest first
    pub(crate) fn stops_of_app(&self, key: &str) -> Vec<&pg_core::Line> {
        self.data.stops.lines.iter().filter(|l| crate::data::key_of(&l.app, &l.exe) == key).collect()
    }

    /// At the top of a program's page: the latest of what it was stopped from, with times
    pub(crate) fn app_stops_card(&self, key: &str, exe: &str, name: &str, cx: &mut Context<Self>) -> Option<Div> {
        let mine = self.stops_of_app(key);
        if mine.is_empty() {
            return None;
        }
        let n: u32 = mine.iter().map(|l| l.count).sum();
        let shown: Vec<&pg_core::Line> = mine.iter().take(5).copied().collect();
        let k = key.to_string();
        let mut card = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(icon("net", 16., c(NET)))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(self.tr("被拦下的", "Stopped")))
                    .child(div().text_color(self.t.dim).child(self.tr(&format!("最近 7 天 {} 次", num(n)), &format!("{}× in 7 days", num(n)))))
                    .child(div().flex_1())
                    .when(mine.len() > shown.len(), |d| {
                        d.child(self.btn("all-stops", self.tr(&format!("全部 {} 条", mine.len()), &format!("All {}", mine.len())), false).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                            s.open(Page::Sub(Sub::Refused(k.clone())));
                            cx.notify();
                        })))
                    }),
            );
        card = card.children(self.stop_days(&shown, Some((exe, name)), cx));
        Some(card)
    }

    /// Every stop of the 7 days, or of the stretch chosen on the time line above them, latest first
    pub(crate) fn stops_page(&self, cx: &mut Context<Self>) -> Div {
        let tr = |z: &str, e: &str| self.tr(z, e);
        let lang = self.lang();
        let mut body = div().flex().flex_col().gap(px(12.));
        body = body.child(self.dimtext(tr(
            "每一次拦截。程序因此不能正常用时，在它的页面里允许它用那个文件夹。",
            "Every stop. If a program doesn't work because of one, allow it that folder on its page.",
        )));
        if self.data.stops.total > 0 {
            body = body.child(self.card().child(self.stops_line(cx)));
        }
        let shown = self.stops_shown();
        let lines: Vec<&pg_core::Line> = shown.lines.iter().filter(|l| self.q.is_empty() || self.hit(&[&l.app, &l.exe, &sentence(l, lang)])).collect();
        if lines.is_empty() {
            let why = if !self.q.is_empty() {
                tr("没有找到。", "Nothing found.")
            } else if self.span(LINE).is_some() {
                tr("所选时间里没有拦截。", "Nothing was stopped in the chosen time.")
            } else {
                tr("最近 7 天没有拦下任何东西。", "Nothing was stopped in the last 7 days.")
            };
            return body.child(self.card().child(self.dimtext(why)));
        }
        let (n, more) = self.more_rows("stops-list", lines.len(), 200, cx);
        body = body.children(self.stop_days(&lines[..n], None, cx));
        body.children(more.map(|m| div().flex().justify_center().child(m)))
    }

    /// The row on Net's page that opens every stop
    fn stops_row(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let n = self.data.stops.lines.len();
        let what = if n == 0 { self.tr("最近 7 天没有", "None in the last 7 days") } else { self.tr(&format!("最近 7 天 {n} 条"), &format!("{n} in the last 7 days")) };
        self.menu_row("m-stops", "shield", c(NET), self.tr("每一次拦截", "Every stop"), what, None, Page::Sub(Sub::Stops), cx)
    }
}
