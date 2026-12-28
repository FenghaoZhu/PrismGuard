//! One kind of record for every program, by time: every file in your protected folders a program opened, changed
//! or deleted; every time a program read the clipboard. What Flare's tiles count, written out.

use crate::data::stats::Cat;
use crate::home::Home;
use crate::nav::{Page, Sub};
use crate::ui::brush::Bins;
use crate::ui::charts::num;
use crate::ui::ring::{Slice, color_in};
use gpui::*;
use pg_core::{Event, Line, Outcome, group, sentence};
use std::rc::Rc;

impl Home {
    /// The records of `cat` of the 7 days (none stopped, a chat program's own chats left out), oldest first; kept
    /// until the records change
    fn kind_events(&self, cat: Cat) -> Rc<Vec<Event>> {
        let key = format!("kind {}", cat.i());
        if let Some((at, ev)) = self.kind_cache.borrow().get(&key)
            && *at == self.data.rebuilt
        {
            return ev.clone();
        }
        let from = crate::ui::brush::week_start();
        let ev: Vec<Event> = self
            .data
            .events
            .iter()
            .filter(|e| e.at >= from && e.outcome != Outcome::Blocked && Cat::of(e.kind) == Some(cat) && !(cat == Cat::Files && pg_core::own_data(&e.exe, &e.target)))
            .cloned()
            .collect();
        let ev = Rc::new(ev);
        self.kind_cache.borrow_mut().insert(key, (self.data.rebuilt, ev.clone()));
        ev
    }

    /// The page of `cat`'s records
    pub(crate) fn kind_page(&self, cat: Cat, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let lang = self.lang();
        let line = format!("kind {}", cat.i());
        let ev = self.kind_events(cat);
        let total: u32 = ev.iter().map(|e| e.count.max(1)).sum();
        let mut per: Vec<(String, String, String, u32)> = vec![];
        for e in ev.iter() {
            let k = crate::data::key_of(&e.app, &e.exe);
            match per.iter_mut().find(|p| p.0 == k) {
                Some(p) => p.3 += e.count.max(1),
                None => per.push((k, pg_core::shown_name(&e.app, &e.exe, lang), e.exe.clone(), e.count.max(1))),
            }
        }
        let progs = per.len();
        // what the number on Flare's page counts (today), and the 7 days, in one sentence
        let today: u32 = ev.iter().filter(|e| pg_store::local_day(e.at) == self.data.today).map(|e| e.count.max(1)).sum();
        let (today, total_n) = (num(today), num(total));
        let what = match cat {
            Cat::Files => tr(&format!("今天 {today} 次，最近 7 天 {total_n} 次：{progs} 个程序打开、修改或删除了你保护的文件夹里的文件。"), &format!("{today} today, {total_n} in the last 7 days: {progs} programs opened, changed or deleted files in your protected folders.")),
            _ => tr(&format!("今天 {today} 次，最近 7 天 {total_n} 次：{progs} 个程序读了剪贴板。"), &format!("{today} today, {total_n} in the last 7 days: {progs} programs read the clipboard.")),
        };
        let mut body = div().flex().flex_col().gap(px(12.)).child(div().text_color(t.text).child(what));
        if cat == Cat::Files {
            let names: Vec<&str> = self.data.settings.places.iter().map(|p| p.name.as_str()).collect();
            let places = if names.is_empty() { tr("还没有保护的文件夹", "No protected folders yet") } else { names.join(tr("、", ", ").as_str()) };
            body = body.child(div().flex().items_center().gap(px(12.)).child(div().flex_1().min_w(px(0.)).child(self.dimtext(tr(&format!("你保护的文件夹：{places}"), &format!("Your protected folders: {places}"))))).child(self.btn("kind-places", tr("管理", "Manage"), false).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                s.open(Page::Sub(Sub::Places));
                cx.notify();
            }))));
        }
        if total == 0 {
            return body.child(self.card().child(self.dimtext(tr("最近 7 天没有记录。", "No records in the last 7 days."))));
        }
        // when, and who
        let bins = Bins::of(ev.iter().map(|e| (e.at, e.count)));
        let colors = self.prog_colors();
        let slices = per.iter().map(|(k, name, exe, n)| Slice { label: name.clone(), n: *n, color: color_in(&colors, k), exe: Some(exe.clone()), page: Some(Page::App(k.clone())) }).collect();
        let ring = self.ring(&format!("kind-ring-{}", cat.i()), slices, tr("次", "times"), |n| self.tr(&format!("其他 {n} 个程序"), &format!("{n} other programs")), cx);
        body = body.child(self.card().child(self.brush(&line, bins, cat.color(), cx)).child(div().max_w(px(560.)).child(ring)));
        // every record in the stretch chosen, latest first
        let span = self.span(&line);
        let lines = self.kind_lines(cat, &ev, span);
        let lines: Vec<&Line> = lines.iter().filter(|l| self.q.is_empty() || self.hit(&[&l.app, &l.exe, &sentence(l, lang)])).collect();
        if lines.is_empty() {
            let why = if self.q.is_empty() { tr("所选时间里没有记录。", "No records in the chosen time.") } else { tr("没有找到。", "Nothing found.") };
            return body.child(self.card().child(self.dimtext(why)));
        }
        let (n, more) = self.more_rows(&line, lines.len(), 200, cx);
        body = body.children(self.rec_days(&lines[..n], true, cx));
        body.children(more.map(|m| div().flex().justify_center().child(m)))
    }

    /// The lines of `ev` in `span`, latest first; kept until the records or the stretch change
    fn kind_lines(&self, cat: Cat, ev: &[Event], span: Option<(u64, u64)>) -> Rc<Vec<Line>> {
        let key = format!("kind-lines {} {span:?}", cat.i());
        if let Some((at, lines)) = self.kind_lines_cache.borrow().get(&key)
            && *at == self.data.rebuilt
        {
            return lines.clone();
        }
        let lines = Rc::new(group(ev.iter().filter(|e| span.is_none_or(|(a, z)| e.at >= a && e.at < z)), 60));
        let mut c = self.kind_lines_cache.borrow_mut();
        // one entry per kind and stretch: a few at most
        if c.len() > 16 {
            c.clear();
        }
        c.insert(key, (self.data.rebuilt, lines.clone()));
        lines
    }
}
