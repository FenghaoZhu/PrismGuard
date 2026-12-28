//! The frame around the pages: the title bar, the tabs, the search box.

use crate::home::Home;
use crate::nav::NAV;
use crate::ui::look::{GOOD, c, icon};
use gpui::*;
use gpui::prelude::FluentBuilder;
use std::time::Duration;

impl Home {
    /// The title bar, drawn here: the prism and the name (where the window is dragged), whether it records, and the
    /// window's buttons
    pub(crate) fn titlebar(&self) -> Div {
        let t = self.t;
        let live = self.data.demo || self.data.agent && self.data.settings.flare;
        let (state, color) = if self.data.demo {
            (self.tr("示例数据", "Made-up data"), t.accent)
        } else if self.data.agent && self.data.settings.flare {
            (self.tr("正在记录", "Recording"), c(GOOD))
        } else if self.data.agent {
            (self.tr("照明弹已关", "Flare off"), t.dim)
        } else {
            (self.tr("未在记录", "Not recording"), t.faint)
        };
        let ctl = |id: &'static str, name: &'static str, area: WindowControlArea, hover: Hsla| div().id(id).w(px(46.)).h_full().flex().items_center().justify_center().window_control_area(area).hover(move |s| s.bg(hover)).child(icon(name, 16., t.dim));
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(46.))
            .child(div().id("drag").flex_1().h_full().flex().items_center().gap(px(10.)).pl(px(18.)).window_control_area(WindowControlArea::Drag).child(img(crate::ui::look::logo()).size(px(24.))).child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child("PrismGuard")))
            .child(div().flex().items_center().gap(px(7.)).mr(px(14.)).px(px(10.)).py(px(3.)).rounded_full().bg(color.opacity(0.12)).child(self.live_dot(color, 7., live)).child(div().text_size(px(12.)).text_color(color).child(state)))
            .child(ctl("min", "min", WindowControlArea::Min, t.hover))
            .child(ctl("max", "max", WindowControlArea::Max, t.hover))
            .child(ctl("close", "close", WindowControlArea::Close, c(0xC42B1C)))
    }

    pub(crate) fn tabs(&self, focused: bool, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        let open = NAV.iter().position(|(p, ..)| self.root() == *p);
        let items: Vec<AnyElement> = NAV.iter().enumerate().map(|(i, (p, ic, zh, en))| {
            let on = self.root() == *p;
            let name = self.tr(zh, en);
            let p = p.clone();
            let color = if on { t.text } else { t.dim };
            // the open tab is marked by the pill behind it (ui::segments), which slides from tab to tab
            div()
                .id(i)
                .role(Role::Tab)
                .aria_label(name.clone())
                .flex()
                .items_center()
                .gap(px(7.))
                .px(px(14.))
                .py(px(7.))
                .rounded_full()
                .cursor_pointer()
                .hover(|s| s.bg(crate::ui::look::w(0.04)))
                .text_color(color)
                .child(icon(ic, 16., if on { t.accent } else { t.dim }))
                .child(name)
                .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                    // another tab starts with an empty search; the same tab goes back to its top
                    if s.root() != p {
                        s.search.update(cx, |f, cx| f.clear(cx));
                    }
                    s.go(p.clone());
                    cx.notify();
                }))
                .into_any_element()
        }).collect();
        let searchable = self.searchable();
        div().flex().flex_none().items_center().px(px(12.)).pb(px(6.)).child(self.segmented("nav", items, open)).child(div().flex_1()).when(searchable, |d| d.child(div().mr(px(12.)).mb(px(6.)).child(self.search_box("search-main", &self.search.clone(), focused, 280., cx))))
    }

    /// A search box: the magnifier, the field, and × to clear it
    pub(crate) fn search_box(&self, id: &'static str, field: &Entity<crate::ui::input::TextField>, focused: bool, width: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = self.t;
        let has = !field.read(cx).text.is_empty();
        let f2 = field.clone();
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(8.))
            .w(px(width))
            .h(px(34.))
            .px(px(11.))
            .rounded(px(10.))
            .bg(if focused { crate::ui::look::w(0.085) } else { crate::ui::look::w(0.055) })
            .border_1()
            .border_color(if focused { t.accent.opacity(0.65) } else { crate::ui::look::w(0.1) })
            .when(focused, |d| d.shadow(vec![BoxShadow { color: t.accent.opacity(0.25), offset: point(px(0.), px(0.)), blur_radius: px(10.), spread_radius: px(0.), inset: false }]))
            .text_size(px(13.))
            .child(icon("search", 15., if focused { t.accent } else { t.dim }))
            .child(field.clone())
            .when(has, |d| {
                d.child(
                    div()
                        .id(SharedString::from(format!("{id}-clear")))
                        .role(Role::Button)
                        .aria_label(self.tr("清除搜索", "Clear search"))
                        .size(px(20.))
                        .flex_none()
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(crate::ui::look::w(0.1)))
                        .child(icon("close", 13., t.dim))
                        .on_click(cx.listener(move |_, _: &ClickEvent, w, cx| {
                            cx.stop_propagation();
                            f2.update(cx, |f, cx| f.clear(cx));
                            let h = f2.read(cx).focus.clone();
                            w.focus(&h, cx);
                        }))
                        .with_animation(SharedString::from(format!("{id}-clear-in")), Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()), |d, k| d.opacity(k)),
                )
            })
    }
}
