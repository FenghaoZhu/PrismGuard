//! Lists of records: today's time line, first times, Windows' own programs.

use crate::data::key_of;
use crate::home::Home;
use crate::nav::Page;
use crate::ui::kit::tone;
use gpui::*;
use gpui::prelude::FluentBuilder;
use pg_core::{Line, folded, sentence};

impl Home {
    pub(crate) fn row(&self, l: &Line, i: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = self.t;
        let s = sentence(l, self.lang());
        // the sentence already says how many times
        let when = self.when(l.last);
        let key = key_of(&l.app, &l.exe);
        div()
            .id(ElementId::NamedInteger("line".into(), i as u64))
            .role(Role::ListItem)
            .aria_label(format!("{s} · {when}"))
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(16.))
            .py(px(10.))
            .border_b_1()
            .border_color(t.rule)
            .cursor_pointer()
            .hover(|d| d.bg(t.hover))
            .child(div().min_w(px(44.)).flex_none().text_color(t.faint).text_size(px(12.)).child(when))
            .child(self.badge(&l.exe, &l.app, 22.))
            .child(div().flex_1().min_w(px(0.)).child(s))
            .when(l.new, |d| d.child(self.chip(self.tr("第一次", "first time"), t.accent)))
            .child(div().size(px(7.)).flex_none().rounded_full().bg(tone(l.outcome)))
            .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                s.open(Page::App(key.clone()));
                cx.notify();
            }))
    }

    pub(crate) fn lines_page(&self, which: u8, cx: &mut Context<Self>) -> Div {
        let tr = |z: &str, e: &str| self.tr(z, e);
        let lang = self.lang();
        let mut body = div().flex().flex_col().gap(px(12.));
        let what = match which {
            0 => tr("今天程序第一次做的事，例如第一次读剪贴板、用摄像头、碰某个文件夹。", "What programs did for the first time today, such as reading the clipboard, using the camera or touching a folder."),
            1 => tr("今天的记录，最新的在上面。", "Today's records, newest first."),
            _ => tr("Windows 自带的程序，和退出前没认出的程序。", "Windows' own programs, and programs that ended before being identified."),
        };
        body = body.child(self.dimtext(what));
        let picked: Vec<(usize, &Line)> = self
            .data
            .lines_today
            .iter()
            .enumerate()
            .filter(|(_, l)| {
                let f = folded(&l.app, &l.exe);
                (match which {
                    0 => l.new && !f,
                    1 => !f,
                    _ => f,
                }) && self.hit(&[&l.app, &l.exe, &sentence(l, lang)])
            })
            .collect();
        if picked.is_empty() {
            return body.child(if self.q.is_empty() { self.card().child(self.dimtext(tr("没有。", "Nothing."))) } else { self.not_found() });
        }
        let shown = picked.len().min(500);
        body = body.child(self.table().id("lines").role(Role::List).children(picked.iter().take(shown).map(|(i, l)| self.row(l, *i + 100_000 * which as usize, cx))));
        if picked.len() > shown {
            body = body.child(self.dimtext(tr(&format!("另有 {} 条较早的未显示，可用搜索框查找。", picked.len() - shown), &format!("{} earlier lines not shown; use the search box.", picked.len() - shown))));
        }
        body
    }
}
