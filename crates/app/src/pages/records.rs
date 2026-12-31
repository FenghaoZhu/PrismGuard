//! One program's page: where its records went (a flow from it to the sites, folders, devices and the rest), and a
//! page of every record of it, by time, under a time line to choose a stretch of the 7 days on

use crate::data::stats::{CATS, Cat};
use crate::data::sums::AppSum;
use crate::data::is_key;
use crate::home::Home;
use crate::nav::{Page, Sub};
use crate::ui::brush::Bins;
use crate::ui::charts::num;
use crate::ui::flow::{End, Flow};
use crate::ui::kit::tone;
use crate::ui::look::{FLARE, NET, c, icon};
use gpui::*;
use gpui::prelude::FluentBuilder;
use pg_core::{Event, Kind, Line, Outcome, group, sentence};
use std::collections::BTreeMap;
use std::rc::Rc;

/// The kinds the records page can show alone: the five of Flare, then what was stopped
const STOPPED: usize = 5;

/// Which kind of record `e` is on the records page (see STOPPED); None: PrismGuard's own
fn rec_kind(e: &Event) -> Option<usize> {
    if e.outcome == Outcome::Blocked {
        return Some(STOPPED);
    }
    Cat::of(e.kind).map(Cat::i)
}

/// The records of program `key` in the 7 days, oldest first
fn events_of(events: &[Event], key: &str) -> Vec<Event> {
    let from = crate::ui::brush::week_start();
    let mut ev: Vec<Event> = events.iter().filter(|e| e.at >= from && is_key(&e.app, &e.exe, key)).cloned().collect();
    ev.sort_by_key(|e| e.at);
    ev
}

/// The lines of `events` in `span`, of `kind`, latest first
fn lines_of(events: &[Event], span: Option<(u64, u64)>, kind: Option<usize>) -> Vec<Line> {
    group(events.iter().filter(|e| span.is_none_or(|(a, z)| e.at >= a && e.at < z) && rec_kind(e).is_some() && kind.is_none_or(|k| rec_kind(e) == Some(k))), 60)
}

/// What the open program's page needs from all the records: worked out beside the window each time the records
/// change, so that the page is ready when it is drawn again (with many records it takes a few hundredths of a second)
pub(crate) struct AppJob {
    key: String,
    lines: Option<(Option<(u64, u64)>, Option<usize>)>,
    events: std::sync::Arc<Vec<Event>>,
    today: i64,
}

pub(crate) struct AppDone {
    key: String,
    lines: Option<(Option<(u64, u64)>, Option<usize>, Vec<Line>)>,
    stats: crate::data::stats::AppStats,
    events: Vec<Event>,
}

impl AppJob {
    pub(crate) fn run(self) -> AppDone {
        let events = events_of(&self.events, &self.key);
        let stats = crate::data::stats::app_stats(&self.events, &self.key, self.today);
        let lines = self.lines.map(|(span, kind)| (span, kind, lines_of(&events, span, kind)));
        AppDone { key: self.key, lines, stats, events }
    }
}

impl Home {
    /// The work for the open program's page (its page or its records page), if one is open
    pub(crate) fn app_job(&self) -> Option<AppJob> {
        let (key, lines) = match &self.page {
            Page::App(k) => (k.clone(), None),
            Page::Sub(Sub::AppRecords(k)) => (k.clone(), Some((self.span(&format!("app {k}")), self.rec_pick))),
            _ => return None,
        };
        Some(AppJob { key, lines, events: self.data.events.clone(), today: self.data.today })
    }

    /// Keeps what AppJob worked out, for the records it was worked out from (call right after Data::apply)
    pub(crate) fn app_done(&self, d: AppDone) {
        let at = self.data.rebuilt;
        *self.app_cache.borrow_mut() = Some((d.key.clone(), at, Rc::new(d.stats)));
        if let Some((span, kind, lines)) = d.lines {
            *self.rec_lines.borrow_mut() = Some((d.key.clone(), span, kind, at, Rc::new(lines)));
        }
        *self.rec_events.borrow_mut() = Some((d.key, at, Rc::new(d.events)));
    }

    /// The program's records of the 7 days, oldest first; kept until the records change
    fn app_events(&self, key: &str) -> Rc<Vec<Event>> {
        if let Some((k, at, ev)) = self.rec_events.borrow().as_ref()
            && k == key
            && *at == self.data.rebuilt
        {
            return ev.clone();
        }
        let t0 = std::time::Instant::now();
        let ev = Rc::new(events_of(&self.data.events, key));
        *self.rec_events.borrow_mut() = Some((key.to_string(), self.data.rebuilt, ev.clone()));
        crate::perf::took("app events", t0);
        ev
    }

    /// The lines of the program's records in the stretch chosen on its time line, of the kind chosen, latest first
    fn app_lines(&self, key: &str) -> Rc<Vec<Line>> {
        let span = self.span(&format!("app {key}"));
        let kind = self.rec_pick;
        if let Some((k, s, p, at, lines)) = self.rec_lines.borrow().as_ref()
            && k == key
            && *s == span
            && *p == kind
            && *at == self.data.rebuilt
        {
            return lines.clone();
        }
        let ev = self.app_events(key);
        let t0 = std::time::Instant::now();
        let lines = Rc::new(lines_of(&ev, span, kind));
        *self.rec_lines.borrow_mut() = Some((key.to_string(), span, kind, self.data.rebuilt, lines.clone()));
        crate::perf::took("app lines", t0);
        lines
    }

    /// Where the program's records went: it on the left; on the right the sites, the protected folders, the
    /// clipboard, the devices, starting with Windows and what was stopped, each in the colour of its kind
    pub(crate) fn app_flow(&self, a: &AppSum, cx: &mut Context<Self>) -> Option<Div> {
        let tr = |z: &str, e: &str| self.tr(z, e);
        let mut right: Vec<End> = vec![];
        let end = |label: String, n: u32, ic: &'static str, color: Hsla, page: Option<Page>| End { label, n, exe: None, ic: Some(ic), color, page };
        // the sites: by name where it looked them up, else by server
        let sites = if a.domains.is_empty() { &a.connects } else { &a.domains };
        let mut top: Vec<(&pg_core::Text, &u32)> = sites.iter().collect();
        top.sort_by(|x, y| y.1.cmp(x.1).then(x.0.cmp(y.0)));
        let net = Cat::Net.color();
        for (s, n) in top.iter().take(3) {
            right.push(end(pg_core::shown_target(s, self.data.settings.lang), **n, "globe", net, Some(Page::Sub(Sub::Sites(a.key.clone())))));
        }
        if top.len() > 3 {
            let more = top.len() - 3;
            right.push(end(tr(&format!("其他 {more} 个网站"), &format!("{more} other sites")), top[3..].iter().map(|x| *x.1).sum(), "globe", net, Some(Page::Sub(Sub::Sites(a.key.clone())))));
        }
        // the protected folders
        let mut places: BTreeMap<&str, u32> = BTreeMap::new();
        for ((_, p), f) in &a.files {
            *places.entry(p.as_str()).or_default() += f.count;
        }
        let mut places: Vec<(&str, u32)> = places.into_iter().collect();
        places.sort_by(|x, y| y.1.cmp(&x.1).then(x.0.cmp(y.0)));
        let files = Cat::Files.color();
        for (p, n) in places.iter().take(3) {
            right.push(end(p.to_string(), *n, "folder", files, Some(Page::Sub(Sub::Files(a.key.clone(), p.to_string())))));
        }
        if places.len() > 3 {
            let more = places.len() - 3;
            right.push(end(tr(&format!("其他 {more} 处"), &format!("{more} other places")), places[3..].iter().map(|x| x.1).sum(), "folder", files, Some(Page::Sub(Sub::Places))));
        }
        if a.own > 0 {
            right.push(end(tr("自己的聊天记录", "Its own chats"), a.own, "folder", files, None));
        }
        if a.clip > 0 {
            right.push(end(tr("剪贴板", "Clipboard"), a.clip, "clipboard", Cat::Clip.color(), Some(Page::Sub(Sub::Clipboard))));
        }
        let dev = Cat::Device.color();
        for (k, n) in &a.devices {
            let (label, ic) = match k {
                Kind::Camera => (tr("摄像头", "Camera"), "camera"),
                Kind::Microphone => (tr("麦克风", "Microphone"), "mic"),
                _ => (tr("定位", "Location"), "globe"),
            };
            right.push(end(label, *n, ic, dev, Some(Page::Sub(Sub::Devices))));
        }
        if a.keyboard > 0 {
            right.push(end(tr("全部按键", "Every key"), a.keyboard, "lock", dev, None));
        }
        if !a.autostart.is_empty() {
            right.push(end(tr("开机自启动", "Starts with Windows"), a.autostart.len() as u32, "bolt", Cat::Start.color(), Some(Page::Sub(Sub::Startup))));
        }
        let stopped: u32 = a.blocked.values().sum();
        if stopped > 0 {
            right.push(end(tr("被拦下的", "Stopped"), stopped, "shield", c(NET), Some(Page::Sub(Sub::Refused(a.key.clone())))));
        }
        if right.is_empty() {
            return None;
        }
        let total: u32 = right.iter().map(|r| r.n).sum();
        let bands = (0..right.len()).map(|i| (0, i, right[i].n)).collect();
        let left = vec![End { label: a.name.clone(), n: total, exe: (!a.exe.is_empty()).then(|| a.exe.clone()), ic: None, color: c(FLARE), page: None }];
        let chart = self.flow(Flow { id: format!("app-{}", a.key), left, right, bands, by_right: true, keep_order: true }, self.inner_w(), cx);
        Some(
            self.card()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(tr("它的记录去了哪里（最近 7 天）", "Where its records went (last 7 days)")))
                .child(chart)
                .child(self.dimtext(tr("点右边一项查看那部分记录。", "Click an item on the right for those records."))),
        )
    }

    /// The way to the page of every record of the program
    pub(crate) fn app_records_row(&self, a: &AppSum, cx: &mut Context<Self>) -> Div {
        let tr = |z: &str, e: &str| self.tr(z, e);
        let n: u32 = self.app_events(&a.key).iter().filter(|e| rec_kind(e).is_some()).map(|e| e.count.max(1)).sum();
        let what = if n == 0 { tr("最近 7 天没有记录", "No records in the last 7 days") } else { tr("按时间列出；可在时间轴上拖动选一段时间", "Listed by time; drag on the time line to choose a stretch") };
        self.table().child(self.menu_row("m-records", "task", c(FLARE), tr("全部记录", "All records"), what, Some(self.count(num(n))), Page::Sub(Sub::AppRecords(a.key.clone())), cx))
    }

    /// Every record of the program in the 7 days, or in the stretch chosen on the time line, latest first
    pub(crate) fn app_records_page(&self, key: &str, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let lang = self.lang();
        let line = format!("app {key}");
        let ev = self.app_events(key);
        let name = self.data.app(key).map(|a| a.name.clone()).unwrap_or_else(|| key.to_string());
        let mut body = div().flex().flex_col().gap(px(12.));
        body = body.child(self.dimtext(tr(&format!("{name} 最近 7 天的记录，最新的在上面。以前几天里重复的按小时合并。"), &format!("Records of {name} in the last 7 days, latest first. Repeats on earlier days are put together by the hour."))));
        let shown_kind = |e: &&Event| rec_kind(e).is_some() && self.rec_pick.is_none_or(|k| rec_kind(e) == Some(k));
        let bins = Bins::of(ev.iter().filter(shown_kind).map(|e| (e.at, e.count)));
        // the kinds it has, to show one alone
        let mut per = [0u32; 6];
        for e in ev.iter() {
            if let Some(k) = rec_kind(e) {
                per[k] += e.count.max(1);
            }
        }
        let chip = |id: String, label: String, color: Hsla, pick: Option<usize>| {
            let on = self.rec_pick == pick;
            div()
                .id(SharedString::from(id))
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(10.))
                .py(px(4.))
                .rounded_full()
                .border_1()
                .border_color(if on { color } else { t.line })
                .when(on, |d| d.bg(color.opacity(0.14)))
                .cursor_pointer()
                .hover(|d| d.bg(t.hover))
                .text_size(px(12.))
                .child(div().size(px(8.)).rounded_full().bg(color))
                .child(label)
                .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                    s.rec_pick = pick;
                    s.shown.clear();
                    cx.notify();
                }))
        };
        let all: u32 = per.iter().sum();
        let mut chips = div().flex().flex_wrap().gap(px(8.)).child(chip("rk-all".into(), tr(&format!("全部 {}", num(all)), &format!("All {}", num(all))), t.dim, None));
        for k in CATS.iter().filter(|k| per[k.i()] > 0) {
            chips = chips.child(chip(format!("rk-{}", k.i()), format!("{} {}", k.name(), num(per[k.i()])), k.color(), Some(k.i())));
        }
        if per[STOPPED] > 0 {
            chips = chips.child(chip("rk-stop".into(), tr(&format!("被拦下 {}", num(per[STOPPED])), &format!("Stopped {}", num(per[STOPPED]))), c(NET), Some(STOPPED)));
        }
        body = body.child(self.card().child(chips).child(self.brush(&line, bins, c(FLARE), cx)));
        let lines = self.app_lines(key);
        let lines: Vec<&Line> = lines.iter().filter(|l| self.q.is_empty() || self.hit(&[&sentence(l, lang)])).collect();
        if lines.is_empty() {
            let why = if !self.q.is_empty() {
                tr("没有找到。", "Nothing found.")
            } else if self.span(&line).is_some() {
                tr("所选时间里没有记录。", "No records in the chosen time.")
            } else {
                tr("最近 7 天没有记录。", "No records in the last 7 days.")
            };
            return body.child(self.card().child(self.dimtext(why)));
        }
        let (n, more) = self.more_rows(&format!("recs {key}"), lines.len(), 200, cx);
        body = body.children(self.rec_days(&lines[..n], false, cx));
        body.children(more.map(|m| div().flex().justify_center().child(m)))
    }

    /// The lines under the name of their day, each day in a table of its own; `open`: a row opens its program
    pub(crate) fn rec_days(&self, lines: &[&Line], open: bool, cx: &mut Context<Self>) -> Vec<Div> {
        let t = self.t;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let mut out = vec![];
        let mut day = i64::MIN;
        let mut table: Option<Div> = None;
        for (i, l) in lines.iter().enumerate() {
            let d = pg_store::local_day(l.last);
            if d != day {
                out.extend(table.take());
                day = d;
                let n: u32 = lines.iter().filter(|x| pg_store::local_day(x.last) == d).map(|x| x.count).sum();
                out.push(div().mt(px(6.)).flex().items_center().gap(px(10.)).child(div().font_weight(FontWeight::SEMIBOLD).child(crate::ui::charts::day_name(d, self.data.today))).child(div().text_size(px(12.)).text_color(t.faint).child(tr(&format!("{} 次", num(n)), &format!("{}×", num(n))))));
                table = Some(self.table());
            }
            table = table.map(|tb| tb.child(self.rec_row(i, l, open, cx)));
        }
        out.extend(table);
        out
    }

    /// One line: its time, its kind, what it did, and whether it was stopped
    fn rec_row(&self, i: usize, l: &Line, open: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = self.t;
        let (hh, mm) = pg_store::local_hm(l.last);
        let s = sentence(l, self.lang());
        let (ic, color) = if l.outcome == Outcome::Blocked { ("shield", c(NET)) } else { Cat::of(l.kind).map(|k| (k.icon(), k.color())).unwrap_or(("shield", c(NET))) };
        div()
            .id(ElementId::NamedInteger("rec".into(), i as u64))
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
            .child(div().size(px(22.)).flex_none().rounded(px(6.)).bg(color.opacity(0.14)).flex().items_center().justify_center().child(icon(ic, 12., color)))
            .child(div().flex_1().min_w(px(0.)).child(s))
            .child(div().size(px(7.)).flex_none().rounded_full().bg(tone(l.outcome)))
            .when(open, |d| {
                let key = crate::data::key_of(&l.app, &l.exe);
                d.cursor_pointer().hover(|d| d.bg(t.hover)).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                    s.open(Page::App(key.clone()));
                    cx.notify();
                }))
            })
    }
}
