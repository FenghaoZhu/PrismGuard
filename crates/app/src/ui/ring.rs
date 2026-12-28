//! A ring of shares (who or what has how much of a whole), drawn in when it first shows and moving to new shares
//! when they change (another stretch of time chosen, new records), with its legend beside it. A program keeps its
//! colour on a page however the shares change: colours follow the program, not its place in this ring.

use crate::ui::charts::num;
use crate::ui::look::{NEUTRAL, c, series, w};
use crate::{Home, Page};
use gpui::prelude::FluentBuilder;
use gpui::*;
use std::collections::HashMap;

/// One share: its name, how many, its colour, the program it is (for its icon), the page it opens
pub struct Slice {
    pub label: String,
    pub n: u32,
    pub color: Hsla,
    pub exe: Option<String>,
    pub page: Option<Page>,
}

/// Colours for programs that stay the same across a page: the first eight of `order` (most first, over the whole
/// 7 days) get the eight colours in order; the rest are grey, as "the rest" is everywhere
pub fn entity_colors<'a>(order: impl Iterator<Item = &'a str>) -> HashMap<String, Hsla> {
    order.take(crate::ui::look::SERIES.len()).enumerate().map(|(i, k)| (k.to_string(), series(i))).collect()
}

/// The colour of program `key` in `colors`, grey when it has none
pub fn color_in(colors: &HashMap<String, Hsla>, key: &str) -> Hsla {
    colors.get(key).copied().unwrap_or(c(NEUTRAL))
}

impl Home {
    /// The ring `id` of `slices` (the five most, the rest as one grey share named by `rest`), with the whole in
    /// its middle over `unit`, and the legend beside it
    pub(crate) fn ring(&self, id: &str, mut slices: Vec<Slice>, unit: String, rest: impl Fn(usize) -> String, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        slices.retain(|s| s.n > 0);
        slices.sort_by(|a, b| b.n.cmp(&a.n).then(a.label.cmp(&b.label)));
        if slices.len() > 6 {
            let more = slices.split_off(5);
            slices.push(Slice { label: rest(more.len()), n: more.iter().map(|s| s.n).sum(), color: c(NEUTRAL), exe: None, page: None });
        }
        let total: u32 = slices.iter().map(|s| s.n).sum();
        let sweep = self.tw(format!("{id}-sweep"), 1., true);
        let shares: Vec<(f32, Hsla)> = slices.iter().map(|s| (self.tw(format!("{id}-v-{}", s.label), s.n as f32, true), s.color)).collect();
        let ring = canvas(|_, _, _| {}, move |b, _, window, _| crate::ui::charts::donut(window, b.center(), 60., 42., &shares, sweep, 3.)).size_full();
        let ring_box = div()
            .w(px(128.))
            .h(px(128.))
            .flex_none()
            .relative()
            .child(ring)
            .child(div().absolute().inset_0().flex().flex_col().items_center().justify_center().child(self.odometer(&format!("{id}-whole"), total, crate::ui::odometer::Digits { size: 20., line: 26., weight: FontWeight::SEMIBOLD, family: None }, t.text)).child(div().text_size(px(11.)).text_color(t.dim).child(unit)));
        let legend = div().flex_1().min_w(px(0.)).flex().flex_col().gap(px(2.)).children(slices.into_iter().enumerate().map(|(i, s)| {
            let pct = if total == 0 { 0 } else { (s.n as f32 * 100. / total as f32).round() as u32 };
            let row = div()
                .id(SharedString::from(format!("{id}-row-{i}")))
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(6.))
                .py(px(3.))
                .rounded(px(6.))
                .child(div().size(px(10.)).flex_none().rounded(px(3.)).bg(s.color))
                .when_some(s.exe.as_ref(), |d, exe| d.child(self.badge(exe, &s.label, 18.)))
                .child(div().flex_1().min_w(px(0.)).truncate().child(s.label.clone()))
                .child(div().text_color(t.dim).child(num(s.n)))
                .child(div().w(px(38.)).flex_none().text_right().text_size(px(12.)).text_color(t.faint).child(format!("{pct}%")));
            match s.page {
                Some(p) => row.cursor_pointer().hover(|d| d.bg(w(0.05))).on_click(cx.listener(move |h, _: &ClickEvent, _, cx| {
                    h.open(p.clone());
                    cx.notify();
                })),
                None => row,
            }
        }));
        div().flex().items_center().gap(px(16.)).child(ring_box).child(legend)
    }
}
