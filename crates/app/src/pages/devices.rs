//! Camera, microphone and location: who used them, when.

use crate::data::stats::Cat;
use crate::data::key_of;
use crate::home::Home;
use crate::nav::Page;
use crate::ui::charts::day_name;
use crate::ui::kit::tone;
use crate::ui::look::{icon, w};
use gpui::*;
use gpui::prelude::FluentBuilder;
use pg_core::Outcome;
use std::collections::HashMap;

impl Home {
    fn device_name(&self, d: pg_win::Device) -> String {
        match d {
            pg_win::Device::Camera => self.tr("摄像头", "Camera"),
            pg_win::Device::Microphone => self.tr("麦克风", "Microphone"),
            pg_win::Device::Location => self.tr("定位", "Location"),
        }
    }

    /// Each program's latest use of each device: Windows' own record and what the agent recorded, the later of
    /// the two; newest first
    pub(crate) fn device_uses(&self) -> Vec<pg_win::DeviceUse> {
        let mut m: HashMap<(pg_win::Device, String), pg_win::DeviceUse> = HashMap::new();
        for u in self.devices.iter().chain(&self.data.device_uses) {
            let k = (u.device, if u.exe.is_empty() { u.name.to_lowercase() } else { u.exe.to_lowercase() });
            match m.get(&k) {
                // Windows' record says when it stopped, or that it is in use; at the same start it is kept
                Some(had) if had.start >= u.start => {}
                _ => {
                    m.insert(k, u.clone());
                }
            }
        }
        let mut v: Vec<pg_win::DeviceUse> = m.into_values().collect();
        v.sort_by(|a, b| b.start.cmp(&a.start).then(a.name.cmp(&b.name)));
        v
    }

    pub(crate) fn device_line(&self, u: &pg_win::DeviceUse) -> String {
        let span = if u.in_use() {
            self.tr(&format!("{} 起正在使用", self.when(u.start)), &format!("in use since {}", self.when(u.start)))
        } else if u.stop <= u.start {
            self.tr(&format!("{} 开始使用", self.when(u.start)), &format!("started {}", self.when(u.start)))
        } else {
            format!("{} – {}", self.when(u.start), self.when(u.stop))
        };
        format!("{} · {} · {span}", self.device_name(u.device), u.name)
    }

    pub(crate) fn recent_devices(&self) -> Vec<pg_win::DeviceUse> {
        self.device_uses().into_iter().filter(|u| u.in_use() || pg_store::now().saturating_sub(u.start) < 86_400 * 30).collect()
    }

    pub(crate) fn device_row(&self, i: usize, u: &pg_win::DeviceUse, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = self.t;
        let s = self.device_line(u);
        let key = key_of(&u.name, &u.exe);
        let known = self.data.app(&key).is_some();
        div()
            .id(ElementId::NamedInteger("dev".into(), i as u64))
            .role(Role::ListItem)
            .aria_label(s.clone())
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(16.))
            .py(px(10.))
            .border_b_1()
            .border_color(t.rule)
            .child(self.live_dot(if u.in_use() { tone(Outcome::Blocked) } else { tone(Outcome::Seen) }, 8., u.in_use()))
            .child(self.badge(&u.exe, &u.name, 22.))
            .child(div().flex_1().min_w(px(0.)).truncate().child(s))
            .when(u.in_use(), |d| d.child(self.chip(self.tr("正在用", "in use"), tone(Outcome::Blocked))))
            .when(known, |d| {
                d.cursor_pointer().hover(|d| d.bg(t.hover)).child(icon("chevron", 16., t.faint)).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                    s.open(Page::App(key.clone()));
                    cx.notify();
                }))
            })
    }

    pub(crate) fn devices_page(&self, cx: &mut Context<Self>) -> Div {
        let mut body = div().flex().flex_col().gap(px(12.));
        body = body.child(self.dimtext(self.tr("最近 30 天，红色表示正在用。", "Last 30 days; red means in use now.")));
        if self.q.is_empty() {
            body = body.children(self.device_timeline(cx));
        }
        let list: Vec<pg_win::DeviceUse> = self.recent_devices().into_iter().filter(|u| self.hit(&[&u.name, &u.exe])).collect();
        if list.is_empty() {
            body = body.child(if self.q.is_empty() { self.card().child(self.dimtext(self.tr("最近 30 天没有程序用过。", "No program used them in the last 30 days."))) } else { self.not_found() });
        } else {
            body = body.child(self.table().id("devices").role(Role::List).children(list.iter().enumerate().map(|(i, u)| self.device_row(i, u, cx))));
        }
        body
    }

    /// When each device was used in the last 7 days: a dot for each use, on a line for each device
    fn device_timeline(&self, cx: &mut Context<Self>) -> Option<Div> {
        let t = self.t;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let ev = &self.data.device_events;
        if ev.is_empty() {
            return None;
        }
        let now = pg_store::now();
        let start = now - 7 * 86_400;
        let span = (now - start) as f32;
        let col = Cat::Device.color();
        let rows = pg_win::Device::ALL.iter().map(|&dev| {
            let mine: Vec<&(pg_win::Device, u64, String, String)> = ev.iter().filter(|e| e.0 == dev).collect();
            // a dot for each use; very many are thinned to one for every few minutes
            let mut shown: Vec<&(pg_win::Device, u64, String, String)> = vec![];
            for e in &mine {
                if shown.last().is_none_or(|l| e.1.abs_diff(l.1) >= 600 || l.3 != e.3) {
                    shown.push(e);
                }
            }
            shown.truncate(400);
            let dots = shown.iter().enumerate().map(|(i, e)| {
                let x = ((e.1.saturating_sub(start)) as f32 / span).clamp(0., 1.);
                let key = e.3.clone();
                div()
                    .id(ElementId::NamedInteger(format!("dev-dot-{dev:?}").into(), i as u64))
                    .absolute()
                    .top(px(4.))
                    .left(relative(x))
                    .ml(px(-5.))
                    .size(px(10.))
                    .rounded(px(5.))
                    .bg(col)
                    .border_1()
                    .border_color(t.solid)
                    .cursor_pointer()
                    .tooltip(self.tip(format!("{} · {} · {}", self.device_name(dev), e.2, self.when(e.1))))
                    .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                        s.open(Page::App(key.clone()));
                        cx.notify();
                    }))
            });
            let progs: std::collections::BTreeSet<&str> = mine.iter().map(|e| e.2.as_str()).collect();
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(div().w(px(64.)).flex_none().flex().items_center().gap(px(6.)).child(icon(if dev == pg_win::Device::Location { "globe" } else { "camera" }, 14., t.dim)).child(self.device_name(dev)))
                .child(div().flex_1().relative().h(px(18.)).child(div().absolute().left_0().right_0().top(px(8.)).h(px(2.)).bg(w(0.08))).children(dots))
                .child(div().w(px(110.)).flex_none().text_size(px(12.)).text_color(t.dim).child(if mine.is_empty() { tr("没有", "none") } else { tr(&format!("{} 次 · {} 个程序", mine.len(), progs.len()), &format!("{}× · {} programs", mine.len(), progs.len())) }))
        });
        let ticks = div().flex().gap(px(12.)).child(div().w(px(64.)).flex_none()).child(div().flex_1().relative().h(px(14.)).children((0..7).map(|d| {
            let day = self.data.today - 6 + d as i64;
            let at = (day * 86_400 - pg_store::utc_offset(now)) as u64;
            let x = ((at.max(start) - start) as f32 / span).clamp(0., 1.);
            div().absolute().left(relative(x)).text_size(px(10.)).text_color(t.faint).child(day_name(day, self.data.today))
        }))).child(div().w(px(110.)).flex_none());
        Some(
            self.card()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(tr("最近 7 天的设备使用", "Device use, last 7 days")))
                .children(rows)
                .child(ticks)
                .child(self.dimtext(tr("每个点是一次使用（同一程序几分钟内算一次）。指向点查看程序，点击打开。", "Each dot is one use (one program within a few minutes counts once). Point at a dot for the program; click to open it."))),
        )
    }
}
