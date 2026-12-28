//! 概览: what happened today, the three tools, quick starts.

use crate::home::Home;
use crate::nav::{Page, Sub};
use crate::ui::kit::tone;
use crate::ui::look::{FLARE, MASK, NET, c, icon};
use gpui::*;
use gpui::prelude::FluentBuilder;
use pg_core::{Line, Outcome, folded, sentence};

impl Home {
    /// The top of a tool's page: its icon, name, what it does, and its switch
    pub(crate) fn hero(&self, name: &str, color: u32, title: String, what: String, state: String, switch: Stateful<Div>) -> Div {
        let t = self.t;
        let k = c(color);
        self.glass_box(div())
            .flex()
            .items_center()
            .gap(px(16.))
            .p(px(20.))
            .rounded(px(16.))
            .bg(linear_gradient(100., linear_color_stop(k.opacity(0.16), 0.), linear_color_stop(self.t.card.1, 0.7)))
            .child(div().size(px(50.)).flex_none().rounded(px(14.)).bg(linear_gradient(145., linear_color_stop(k.opacity(0.32), 0.), linear_color_stop(k.opacity(0.1), 1.))).border_1().border_color(k.opacity(0.35)).shadow(vec![BoxShadow { color: k.opacity(0.35), offset: point(px(0.), px(6.)), blur_radius: px(20.), spread_radius: px(-6.), inset: false }]).flex().items_center().justify_center().child(icon(name, 26., k)))
            .child(div().flex_1().min_w(px(0.)).flex().flex_col().gap(px(3.)).child(div().text_size(px(19.)).font_weight(FontWeight::SEMIBOLD).child(title)).child(div().text_color(t.dim).text_size(px(13.)).child(what)))
            .child(div().flex_none().flex().items_center().gap(px(12.)).child(div().text_size(px(13.)).text_color(t.dim).child(state)).child(switch))
    }

    /// One of the three tools on the overview: its switch, how much it did in 24 hours, and when
    #[allow(clippy::too_many_arguments)]
    fn feature(&self, id: &'static str, name: &str, color: u32, title: String, unit: String, sub: String, o: Outcome, switch: Stateful<Div>, page: Page, cx: &mut Context<Self>) -> Stateful<Div> {
        let (n, series) = self.hourly(o);
        let off = match o {
            Outcome::Seen => !(self.data.demo && !self.demo_off || self.data.settings.flare),
            Outcome::Blocked => !self.data.settings.net,
            _ => !self.data.settings.mask,
        };
        let was = crate::ui::look::mute(off);
        let card = self.feature_card(id, name, color, title, unit, sub, n, series, switch, page, cx);
        crate::ui::look::mute(was);
        card
    }

    #[allow(clippy::too_many_arguments)]
    fn feature_card(&self, id: &'static str, name: &str, color: u32, title: String, unit: String, sub: String, n: u32, series: Vec<f32>, switch: Stateful<Div>, page: Page, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = self.t;
        let k = c(color);
        self.glass_box(div())
            .bg(linear_gradient(160., linear_color_stop(k.opacity(0.11), 0.), linear_color_stop(self.t.card.1, 0.65)))
            .id(id)
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .rounded(px(16.))
            .overflow_hidden()
            .cursor_pointer()
            .hover(move |s| s.border_color(k.opacity(0.5)))
            .active(|s| s.opacity(0.92))
            .child(
                div()
                    .px(px(18.))
                    .pt(px(16.))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(div().flex().items_center().gap(px(8.)).child(icon(name, 16., c(color))).child(div().flex_1().text_color(t.dim).child(title)).child(switch))
                    .child(div().flex().items_end().gap(px(6.)).mt(px(6.)).child(self.odometer(id, n, crate::ui::odometer::Digits { size: 38., line: 42., weight: FontWeight::LIGHT, family: Some("Segoe UI Variable Display") }, t.text)).child(div().pb(px(6.)).text_color(t.dim).text_size(px(13.)).child(unit)))
                    .child(div().text_color(t.faint).text_size(px(12.)).child(sub)),
            )
            .child(crate::ui::look::curve(series, c(color)).w_full().h(px(52.)).mt(px(6.)))
            .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                s.go(page.clone());
                cx.notify();
            }))
    }

    /// 概览: the three tools, then the first times and today's newest lines; the whole lists open from there
    pub(crate) fn overview(&self, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let lines = &self.data.lines_today;
        let lang = self.lang();
        let searching = !self.q.is_empty();
        let found = |l: &Line| self.hit(&[&l.app, &l.exe, &sentence(l, lang)]);
        let firsts: Vec<(usize, &Line)> = lines.iter().enumerate().filter(|(_, l)| l.new && !folded(&l.app, &l.exe) && found(l)).collect();
        let (sys_lines, user_lines): (Vec<(usize, &Line)>, Vec<(usize, &Line)>) = lines.iter().enumerate().filter(|(_, l)| found(l)).partition(|(_, l)| folded(&l.app, &l.exe));
        let mut body = div().flex().flex_col().gap(px(14.));
        if !searching {
            let (fs, ns, ms) = (self.flare_switch("sw-flare", cx), self.net_switch("sw-net", cx), self.mask_switch("sw-mask", cx));
            body = body.child(
                div()
                    .flex()
                    .gap(px(14.))
                    .child(self.feature("card-flare", "flare", FLARE, tr("照明弹", "Flare"), tr("次", "things"), tr("最近 24 小时看见的行为", "seen in the last 24 hours"), Outcome::Seen, fs, Page::Checkup, cx))
                    .child(self.feature("card-net", "net", NET, tr("拦截网", "Net"), tr("次", "times"), tr("最近 24 小时拦下的", "stopped in the last 24 hours"), Outcome::Blocked, ns, Page::Block, cx))
                    .child(self.feature("card-mask", "mask", MASK, tr("隐匿面具", "Mask"), tr("次", "times"), tr("最近 24 小时戴着面具启动", "started masked in the last 24 hours"), Outcome::Masked, ms, Page::Mask, cx)),
            );
            if let Some(n) = self.new_version_note(cx) {
                body = body.child(n);
            }
            if let Some(n) = self.agent_note(cx) {
                body = body.child(n);
            }
            if let Some(n) = self.service_note(cx) {
                body = body.child(n);
            }
            if let Some(n) = self.update_note(cx) {
                body = body.child(n);
            }
            if let Some(n) = self.quick_starts(cx) {
                body = body.child(n);
            }
        }
        if let Some(n) = &self.note {
            body = body.child(self.notice(n.clone(), t.accent));
        }
        // summed up with the rest of the records (Data::today_net), not counted while drawing
        let [(apps, names), (capps, servers)] = self.data.today_net;
        let mut facts = vec![];
        if apps > 0 {
            facts.push(tr(&format!("今天 {apps} 个程序查询了 {names} 个网址。"), &format!("Today {apps} programs looked up {names} server names.")));
        }
        if capps > 0 {
            let apps = capps;
            facts.push(tr(&format!("今天 {apps} 个程序连接了 {servers} 个服务器。"), &format!("Today {apps} programs connected to {servers} servers.")));
        }
        if !facts.is_empty() && !searching {
            let link = div()
                .id("facts-more")
                .role(Role::Link)
                .flex()
                .items_center()
                .text_color(t.accent)
                .cursor_pointer()
                .hover(|s| s.opacity(0.8))
                .child(tr("每个程序的详情", "Each program's details"))
                .child(icon("chevron", 13., t.accent))
                .on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                    s.go(Page::Checkup);
                    s.open(Page::Sub(Sub::Programs));
                    cx.notify();
                }));
            // a sentence each: nothing glued
            body = body.child(div().flex().flex_wrap().items_center().gap(px(8.)).text_size(px(12.)).children(facts.into_iter().map(|f| div().text_color(t.dim).child(f))).child(link));
        }
        // a few rows of each list here; the whole list on its own page (everything found while searching)
        let (n_first, n_line) = if searching { (usize::MAX, 300) } else { (3, 6) };
        if !firsts.is_empty() {
            body = body.child(self.section(tr("第一次", "First times"), self.chip(firsts.len().to_string(), t.accent)));
            let more = (firsts.len() > n_first).then(|| self.more_row("more-firsts", tr(&format!("查看全部 {} 个第一次", firsts.len()), &format!("All {} first times", firsts.len())), Page::Sub(Sub::Firsts), cx));
            body = body.child(self.table().id("firsts").role(Role::List).aria_label(tr("第一次", "First times")).children(firsts.iter().take(n_first).map(|(i, l)| self.row(l, 10_000 + i, cx))).children(more));
        }
        body = body.child(self.section(tr("今天的时间线", "Today"), self.dimtext(tr(&format!("{} 条", user_lines.len()), &format!("{} lines", user_lines.len())))));
        if user_lines.is_empty() && sys_lines.is_empty() {
            body = body.child(if searching { self.not_found() } else { self.card().child(self.dimtext(tr("今天还没有记录。", "Nothing recorded today yet."))) });
        } else if !user_lines.is_empty() {
            let more = (user_lines.len() > n_line && !searching).then(|| self.more_row("more-lines", tr(&format!("查看今天全部 {} 条", user_lines.len()), &format!("All {} lines today", user_lines.len())), Page::Sub(Sub::Timeline), cx));
            body = body.child(self.table().id("timeline").role(Role::List).aria_label(tr("今天的时间线", "Today's timeline")).children(user_lines.iter().take(n_line).map(|(i, l)| self.row(l, *i, cx))).children(more));
        }
        if !sys_lines.is_empty() {
            if searching {
                body = body.child(self.table().children(sys_lines.iter().take(100).map(|(i, l)| self.row(l, *i, cx))));
            } else {
                body = body.child(self.table().child(self.menu_row(
                    "m-sys-lines",
                    "program",
                    t.dim,
                    tr("系统组件和认不出的程序", "Windows components and unidentified programs"),
                    tr(&format!("今天 {} 条", sys_lines.len()), &format!("{} lines today", sys_lines.len())),
                    None,
                    Page::Sub(Sub::SysLines),
                    cx,
                )));
            }
        }
        body
    }

    /// The programs that are protected only when started from PrismGuard, each a button that starts it so (Overview)
    fn quick_starts(&self, cx: &mut Context<Self>) -> Option<Div> {
        let t = self.t;
        let apps: Vec<(String, String, String)> = self
            .data
            .settings
            .apps
            .iter()
            .filter_map(|r| {
                let name = if r.name.is_empty() { pg_win::describe(&r.exe) } else { r.name.clone() };
                self.start_label(&r.exe).map(|l| (r.exe.clone(), name, l))
            })
            .collect();
        if apps.is_empty() {
            return None;
        }
        const SHOWN: usize = 8;
        let mut row = div().flex().flex_wrap().gap(px(8.));
        for (i, (exe, name, label)) in apps.iter().take(SHOWN).enumerate() {
            let (e, n) = (exe.clone(), name.clone());
            let on = self.running.contains_key(&exe.to_lowercase());
            let label = if on { self.tr("关闭", "Stop") } else { label.clone() };
            row = row.child(
                div()
                    .id(ElementId::NamedInteger("quick".into(), i as u64))
                    .role(Role::Button)
                    .aria_label(format!("{label}：{name}"))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .pl(px(8.))
                    .pr(px(12.))
                    .py(px(6.))
                    .rounded(px(9.))
                    .cursor_pointer()
                    .text_size(px(13.))
                    .bg(crate::ui::look::w(0.06))
                    .border_1()
                    .border_color(crate::ui::look::w(0.1))
                    .hover(|d| d.bg(crate::ui::look::w(0.1)).border_color(crate::ui::look::w(0.16)))
                    .active(|d| d.bg(crate::ui::look::w(0.04)))
                    .child(self.badge(exe, name, 20.))
                    .child(name.clone())
                    .when(on, |d| d.child(self.live_dot(c(crate::ui::look::GOOD), 7., true)))
                    .child(icon(if on { "pause" } else { "play" }, 13., t.accent))
                    .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                        s.start_or_stop(&e, &n);
                        cx.notify();
                    })),
            );
        }
        if apps.len() > SHOWN {
            row = row.child(self.btn("quick-all", self.tr(&format!("全部 {} 个", apps.len()), &format!("All {}", apps.len())), false).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                s.go(Page::Block);
                cx.notify();
            })));
        }
        Some(
            self.card()
                .child(div().flex().items_baseline().gap(px(10.)).child(div().font_weight(FontWeight::SEMIBOLD).child(self.tr("受保护启动", "Start protected"))).child(self.dimtext(self.tr("从这里或受保护快捷方式启动才受保护", "Protected only when started here or from a protected shortcut"))))
                .child(row),
        )
    }

    /// After a new PrismGuard: the parts in Program Files are the old ones until updated, said where it is seen first
    /// A new PrismGuard: found by the daily check or by hand (update.rs), on its way, or what went wrong with it
    fn new_version_note(&self, cx: &mut Context<Self>) -> Option<Div> {
        use crate::update::State;
        if self.data.demo {
            return None;
        }
        let (text, button) = match crate::update::state() {
            State::Found(r) => (self.tr(&format!("PrismGuard 有新版本 {}。", r.version), &format!("PrismGuard {} is out.", r.version)), Some((self.tr("更新", "Update"), r))),
            State::Downloading(p) => (self.tr(&format!("正在下载新版本… {p}%"), &format!("Downloading the new version… {p}%")), None),
            State::Starting => (self.tr("正在安装新版本，PrismGuard 会自动重新打开。", "Installing the new version; PrismGuard opens again by itself."), None),
            State::InstallFailed(w, r) => (self.tr(&format!("更新没成功：{w}"), &format!("The update didn't work: {w}")), Some((self.tr("重试", "Try again"), r))),
            _ => return None,
        };
        let mut row = div().flex().items_center().gap(px(12.)).child(self.banner(text, self.t.accent).flex_1());
        if let Some((label, r)) = button {
            row = row.child(self.btn("note-new-version", label, true).on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                crate::update::install(r.clone());
                cx.notify();
            })));
        }
        Some(row)
    }

    fn update_note(&self, cx: &mut Context<Self>) -> Option<Div> {
        if self.data.demo || !(self.data.svc_outdated || self.data.run_outdated) {
            return None;
        }
        let what = match (self.data.svc_outdated, self.data.run_outdated) {
            (true, true) => self.tr("照明弹服务和始终受保护还要更新一次。", "The Flare service and always-protected need updating once."),
            (true, false) => self.tr("PrismGuard 已更新，但照明弹服务还是旧版，需更新一次。", "PrismGuard was updated, but the Flare service is still old; update it once."),
            _ => self.tr("始终受保护还要更新一次。", "Always-protected needs updating once."),
        };
        let mut row = div().flex().items_center().gap(px(12.)).child(self.banner(what, tone(Outcome::Seen)).flex_1());
        if self.data.svc_outdated {
            row = row.child(self.btn("note-svc-update", self.tr("更新服务 🛡", "Update the service 🛡"), true).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                let (doing, done, not) = (s.tr("正在更新服务…", "Updating the service…"), s.tr("照明弹服务已更新并重新启动。", "The Flare service was updated and restarted."), s.tr("服务没有更新", "The service wasn't updated"));
                s.svc_action(&["install-service"], doing, done, not, cx);
                cx.notify();
            })));
        }
        if self.data.run_outdated {
            row = row.child(self.btn("note-run-update", self.tr("更新启动器 🛡", "Update the starter 🛡"), !self.data.svc_outdated).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                let (done, not) = (s.tr("启动器已更新。", "The starter was updated."), s.tr("没有更新", "Not updated"));
                s.elevated_change(vec!["update-run".into()], done, not, cx);
                cx.notify();
            })));
        }
        Some(row)
    }
}
