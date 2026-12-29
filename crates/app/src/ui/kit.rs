//! The window's building blocks: buttons, switches, cards, lists, labels, status lights, numbers that move.

use crate::home::Home;
use crate::nav::Page;
use crate::ui::look::{FLARE, MASK, NET, c, icon, w};
use gpui::*;
use gpui::prelude::FluentBuilder;
use pg_core::Outcome;
use std::time::{Duration, Instant};

/// Colour of each of the three tools; a record takes the colour of what came of it
pub(crate) fn tone(o: Outcome) -> Hsla {
    match o {
        Outcome::Seen => c(FLARE),
        Outcome::Blocked => c(NET),
        Outcome::Masked => c(MASK),
    }
}

/// A value on its way from one number to another
#[derive(Clone, Copy, Debug)]
pub struct Tween {
    from: f32,
    to: f32,
    start: Instant,
}

const TWEEN: f32 = 0.75;

/// A small box of words shown under the pointer
pub struct Tip(SharedString, &'static str);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().font_family(self.1).px(px(10.)).py(px(6.)).rounded(px(8.)).bg(c(0x1C1D27)).border_1().border_color(w(0.12)).text_size(px(12.)).text_color(c(0xF4F4F6)).child(self.0.clone())
    }
}

impl Home {
    /// A status light: while something is live (recording, running, a device in use) it breathes, glowing up and
    /// down with a soft ring going out from it; otherwise it is a plain dot. Both moves are the graphics card's
    /// (timed transformations): the window isn't drawn again for them.
    pub(crate) fn live_dot(&self, color: Hsla, px_size: f32, live: bool) -> Div {
        let d = div().relative().flex_none().size(px(px_size));
        if !live || self.still() {
            return d.child(div().absolute().inset_0().rounded_full().bg(color));
        }
        // a slow breath is smooth at 30 frames a second: with nothing else moving on the page the window then presents
        // fewer frames than the screen shows (anything else that moves still gets the screen's full rate)
        let ring = TimedTransformation::new(Duration::from_millis(2400)).from(Transformation::scale(size(1., 1.)).with_alpha(0.55)).to(Transformation::scale(size(2.6, 2.6)).with_alpha(0.)).with_easing(Easing::EaseOutQuint).with_max_fps(30.);
        let breath = TimedTransformation::new(Duration::from_millis(1200)).from(Transformation::alpha(0.45)).to(Transformation::alpha(1.)).with_easing(Easing::EaseInOut).alternate().with_max_fps(30.);
        d.child(div().absolute().inset_0().child(icon("ball", px_size, color).with_timed_transformation(ring))).child(div().absolute().inset_0().child(icon("ball", px_size, color).with_timed_transformation(breath)))
    }

    /// The frosted surface of cards: a faint white sheen from the top, a hairline border, a soft shadow and a line of
    /// light along the top edge
    pub(crate) fn glass_box(&self, d: Div) -> Div {
        let t = self.t;
        let half = |from: Hsla, to: Hsla| div().flex_1().h_full().bg(linear_gradient(90., linear_color_stop(from, 0.), linear_color_stop(to, 1.)));
        d.relative()
            .bg(linear_gradient(180., linear_color_stop(t.card.0, 0.), linear_color_stop(t.card.1, 1.)))
            .border_1()
            .border_color(t.line)
            .shadow(vec![BoxShadow { color: hsla(0., 0., 0., 0.22), offset: point(px(0.), px(8.)), blur_radius: px(24.), spread_radius: px(-6.), inset: false }])
            .child(div().absolute().top_0().left(px(18.)).right(px(18.)).h(px(1.)).flex().child(half(crate::ui::look::w(0.), t.shine)).child(half(t.shine, crate::ui::look::w(0.))))
    }

    pub(crate) fn btn(&self, id: impl Into<SharedString>, label: String, strong: bool) -> Stateful<Div> {
        let t = self.t;
        let accent2 = c(0x7AA7FF);
        div()
            .id(ElementId::Name(id.into()))
            .role(Role::Button)
            .aria_label(label.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .px(px(14.))
            .py(px(7.))
            .rounded(px(9.))
            .cursor_pointer()
            .text_size(px(13.))
            .when(strong, |d| {
                d.bg(linear_gradient(135., linear_color_stop(t.accent, 0.), linear_color_stop(accent2, 1.)))
                    .text_color(c(0x08131C))
                    .font_weight(FontWeight::SEMIBOLD)
                    .shadow(vec![BoxShadow { color: t.accent.opacity(0.35), offset: point(px(0.), px(4.)), blur_radius: px(14.), spread_radius: px(-4.), inset: false }])
                    .hover(|s| s.opacity(0.9))
                    .active(|s| s.opacity(0.75))
            })
            .when(!strong, |d| d.bg(crate::ui::look::w(0.06)).border_1().border_color(crate::ui::look::w(0.1)).hover(|s| s.bg(crate::ui::look::w(0.1)).border_color(crate::ui::look::w(0.16))).active(|s| s.bg(crate::ui::look::w(0.04))))
            .child(label)
    }

    /// A button with an icon before its label
    pub(crate) fn icon_btn(&self, id: impl Into<SharedString>, name: &str, label: String, strong: bool) -> Stateful<Div> {
        let color = if strong { c(0x08131C) } else { self.t.text };
        // named for screen readers too (btn names it by its text, empty here)
        let b = self.btn(id, String::new(), strong).aria_label(label.clone());
        b.child(icon(name, 15., color)).child(label)
    }

    /// The switch itself, as drawn. Its knob is moved by a spring (GPUI keeps it by the id of the element the switch
    /// sits in), so turning it slides the knob and blends the colour instead of jumping.
    pub(crate) fn switch(&self, on: bool, color: Hsla) -> impl IntoElement + use<> {
        let off = crate::ui::look::w(0.16);
        let spring = SpringAnimation::new(SpringConfig::new(520., 34., 1.)).to(on).with_epsilon(0.002);
        div().w(px(40.)).h(px(22.)).flex_none().rounded_full().p(px(3.)).with_spring("knob", spring, move |d, p| {
            let k = p.0.clamp(-0.1, 1.1);
            let tint = AnimationPhase(k).interpolate_clamped(Rgba::from(off), Rgba::from(color));
            let face = AnimationPhase(k).interpolate_clamped(Rgba::from(c(0xC8C8D0)), Rgba::from(c(0xFFFFFF)));
            d.bg(Hsla::from(tint)).child(div().size(px(16.)).ml(px(18. * k)).rounded_full().bg(Hsla::from(face)).shadow(vec![BoxShadow { color: hsla(0., 0., 0., 0.3), offset: point(px(0.), px(1.)), blur_radius: px(3.), spread_radius: px(0.), inset: false }]))
        })
    }

    /// A setting: its words on the left, the switch on the right
    pub(crate) fn toggle(&self, id: impl Into<SharedString>, label: String, on: bool) -> Stateful<Div> {
        div()
            .id(ElementId::Name(id.into()))
            .role(Role::CheckBox)
            .aria_label(label.clone())
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .flex()
            .items_center()
            .gap(px(16.))
            .py(px(6.))
            .cursor_pointer()
            .child(div().flex_1().min_w(px(0.)).child(label))
            .child(self.switch(on, self.t.accent))
    }

    /// A small labelled switch for rows of a table
    pub(crate) fn mini_switch(&self, id: impl Into<SharedString>, label: String, on: bool, color: Hsla) -> Stateful<Div> {
        div()
            .id(ElementId::Name(id.into()))
            .role(Role::CheckBox)
            .aria_label(label.clone())
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .px(px(8.))
            .py(px(4.))
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|s| s.bg(self.t.hover))
            .child(div().text_size(px(12.)).text_color(if on { self.t.text } else { self.t.dim }).child(label))
            .child(self.switch(on, color))
    }

    pub(crate) fn card(&self) -> Div {
        self.glass_box(div()).p(px(18.)).rounded(px(14.)).flex().flex_col().gap(px(10.))
    }

    /// A card for rows: no padding, rows draw their own lines
    pub(crate) fn table(&self) -> Div {
        self.glass_box(div()).rounded(px(14.)).overflow_hidden().flex().flex_col()
    }

    /// A section title with something on its right (a button)
    pub(crate) fn section(&self, s: String, right: impl IntoElement) -> Div {
        div().mt(px(10.)).flex().items_center().gap(px(12.)).child(div().flex_1().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(s)).child(right)
    }

    pub(crate) fn dimtext(&self, s: String) -> Div {
        div().text_color(self.t.dim).text_size(px(12.)).child(s)
    }

    pub(crate) fn banner(&self, s: String, color: Hsla) -> Div {
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(14.))
            .py(px(10.))
            .rounded(px(12.))
            .bg(linear_gradient(90., linear_color_stop(color.opacity(0.14), 0.), linear_color_stop(color.opacity(0.05), 1.)))
            .border_1()
            .border_color(color.opacity(0.28))
            .child(div().size(px(7.)).flex_none().rounded_full().bg(color).shadow(vec![BoxShadow { color: color.opacity(0.7), offset: point(px(0.), px(0.)), blur_radius: px(6.), spread_radius: px(0.), inset: false }]))
            // min_w_0: long text wraps instead of running past the banner's edge
            .child(div().flex_1().min_w_0().text_color(color.opacity(0.95)).child(s))
    }

    /// A message that just appeared: slides and fades in (each new text starts it again)
    pub(crate) fn notice(&self, s: String, color: Hsla) -> AnyElement {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        s.hash(&mut h);
        self.banner(s, color).with_animation(ElementId::NamedInteger("notice".into(), h.finish()), Animation::new(Duration::from_millis(320)).with_easing(ease_out_quint()), |d, t| d.opacity(t).mt(px(-8. * (1. - t)))).into_any_element()
    }

    /// A small coloured label
    pub(crate) fn chip(&self, s: String, color: Hsla) -> Div {
        div().flex_none().px(px(8.)).py(px(1.)).rounded_full().bg(color.opacity(0.14)).border_1().border_color(color.opacity(0.22)).text_color(color).text_size(px(12.)).child(s)
    }

    /// The program's own icon, or its first letter in a square
    pub(crate) fn badge(&self, exe: &str, name: &str, size: f32) -> AnyElement {
        match self.icons.get(exe) {
            Some(i) => img(i).size(px(size)).flex_none().into_any_element(),
            None => {
                let letter: String = name.trim_start_matches('#').chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                div().size(px(size)).flex_none().rounded(px(size * 0.28)).bg(crate::ui::look::w(0.07)).border_1().border_color(self.t.line).flex().items_center().justify_center().text_size(px(size * 0.5)).text_color(self.t.dim).child(letter).into_any_element()
            }
        }
    }

    /// "Nothing found" for a search on this page
    pub(crate) fn not_found(&self) -> Div {
        self.card().items_center().py(px(26.)).child(icon("search", 22., self.t.faint)).child(div().text_color(self.t.dim).child(self.tr(&format!("本页没有找到“{}”。", self.q), &format!("Nothing on this page matches \"{}\".", self.q))))
    }

    /// The soft coloured light behind the page: two large blurred glows, which shift to the page's colour when the
    /// page changes. They are drawn once per change (no animation runs while nothing changes).
    pub(crate) fn glow(&self) -> AnyElement {
        let (from, to) = (Rgba::from(self.glow_from), Rgba::from(self.page_color()));
        let second = Rgba::from(c(0x7A5CFF));
        let blob = |x: f32, y: f32, s: f32, color: Hsla| div().absolute().left(px(x)).top(px(y)).size(px(s)).rounded_full().shadow(vec![BoxShadow { color, offset: point(px(0.), px(0.)), blur_radius: px(s * 0.5), spread_radius: px(0.), inset: false }]);
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .overflow_hidden()
            .with_animation(ElementId::NamedInteger("glow".into(), self.page_n), Animation::new(Duration::from_millis(700)).with_easing(ease_in_out), move |d, k| {
                let col = Hsla::from(AnimationPhase(k).interpolate_clamped(from, to));
                d.child(blob(-140., -180., 520., col.opacity(0.17))).child(blob(0., 0., 560., Hsla::from(second).opacity(0.09)).left_auto().top_auto().right(px(-180.)).bottom(px(-220.)))
            })
            .into_any_element()
    }

    /// A row that opens another page: an icon, the name, a line about what is there, something on the right, and
    /// the arrow
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn menu_row(&self, id: impl Into<SharedString>, ic: &str, color: Hsla, name: String, what: String, right: Option<AnyElement>, to: Page, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = self.t;
        div()
            .id(ElementId::Name(id.into()))
            .role(Role::Link)
            .aria_label(format!("{name}：{what}"))
            .flex()
            .items_center()
            .gap(px(14.))
            .px(px(16.))
            .py(px(12.))
            .border_b_1()
            .border_color(t.rule)
            .cursor_pointer()
            .hover(|d| d.bg(t.hover))
            .child(div().size(px(34.)).flex_none().rounded(px(10.)).bg(color.opacity(0.13)).border_1().border_color(color.opacity(0.26)).flex().items_center().justify_center().child(icon(ic, 18., color)))
            .child(div().flex_1().min_w(px(0.)).flex().flex_col().gap(px(2.)).child(div().font_weight(FontWeight::MEDIUM).child(name)).child(div().text_size(px(12.)).text_color(t.dim).child(what)))
            .children(right)
            .child(icon("chevron", 16., t.faint))
            .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                s.open(to.clone());
                cx.notify();
            }))
    }

    /// The last row of a short list: opens the whole list on its own page
    pub(crate) fn more_row(&self, id: &'static str, label: String, to: Page, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = self.t;
        div()
            .id(id)
            .role(Role::Link)
            .aria_label(label.clone())
            .flex()
            .items_center()
            .justify_center()
            .gap(px(4.))
            .py(px(10.))
            .text_size(px(13.))
            .text_color(t.accent)
            .cursor_pointer()
            .hover(|s| s.bg(t.hover))
            .child(label)
            .child(icon("chevron", 14., t.accent))
            .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                s.open(to.clone());
                cx.notify();
            }))
    }

    /// A count on the right of a row
    pub(crate) fn count(&self, s: String) -> AnyElement {
        div().flex_none().text_size(px(13.)).text_color(self.t.dim).child(s).into_any_element()
    }

    /// What 🛡 means, under the switches and buttons that have it
    pub(crate) fn shield_note(&self) -> Div {
        self.dimtext(self.tr("带 🛡 的要管理员同意：Windows 会弹窗确认。", "Marked 🛡: needs an administrator; Windows asks to confirm."))
    }

    /// A path as people know it: in Documents as 文档\…, elsewhere in your user folder as 用户文件夹\…
    pub(crate) fn nice(&self, p: &str) -> String {
        if p == pg_core::PROXY {
            return pg_core::shown_target(p, self.data.settings.lang);
        }
        let docs = self.docs.to_string_lossy();
        let under = |base: &str| -> Option<String> {
            if base.is_empty() || p.len() < base.len() || !p.is_char_boundary(base.len()) {
                return None;
            }
            let (head, rest) = p.split_at(base.len());
            (head.eq_ignore_ascii_case(base) && (rest.is_empty() || rest.starts_with('\\'))).then(|| rest.to_string())
        };
        if let Some(rest) = under(&docs) {
            format!("{}{rest}", self.tr("文档", "Documents"))
        } else if let Some(rest) = under(&self.home) {
            format!("{}{rest}", self.tr("用户文件夹", "your user folder"))
        } else {
            p.to_string()
        }
    }

    /// `target`, reached smoothly: the value to draw now for `key`. A value seen for the first time starts at 0 when
    /// `grow` (a chart drawn in once), else at the target; coming back to a page, a value moves only if it changed
    /// meanwhile. While a value moves, the window asks for frames.
    pub(crate) fn tw(&self, key: String, target: f32, grow: bool) -> f32 {
        if self.still() {
            return target;
        }
        let now = Instant::now();
        let mut m = self.tweens.borrow_mut();
        // values at rest of pages left long ago: a window open for days visits many programs' pages
        if m.len() > 2048 {
            m.retain(|_, e| now.duration_since(e.start).as_secs_f32() < TWEEN);
        }
        let e = m.entry(key).or_insert(Tween { from: if grow { 0. } else { target }, to: target, start: now });
        let at = |e: &Tween| {
            let k = (now.duration_since(e.start).as_secs_f32() / TWEEN).min(1.);
            let k = 1. - (1. - k).powi(3);
            e.from + (e.to - e.from) * k
        };
        if (e.to - target).abs() > 1e-4 {
            let v = at(e);
            // a nudge (a record or two more, every few seconds) is taken at once: animating each would keep the
            // window drawing most of the time; what changes by more glides
            let nudge = (target - v).abs() <= 0.03 * v.abs().max(target.abs());
            let start = if nudge { now - std::time::Duration::from_secs_f32(TWEEN) } else { now };
            *e = Tween { from: if nudge { target } else { v }, to: target, start };
        }
        let v = at(e);
        if now.duration_since(e.start).as_secs_f32() < TWEEN {
            self.animating.set(true);
        }
        v
    }

    pub(crate) fn tip(&self, text: String) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        let font = self.lang().font();
        move |_, cx| cx.new(|_| Tip(text.clone().into(), font)).into()
    }

    /// "head: body" in the language now in use (a full-width colon in Chinese)
    pub(crate) fn labeled(&self, head: &str, body: &str) -> String {
        if self.zh() { format!("{head}：{body}") } else { pg_core::tf("{head}: {body}", &[("head", head), ("body", body)]) }
    }

    /// The width inside a card on this page
    pub(crate) fn inner_w(&self) -> f32 {
        (self.vw - 48. - 38.).max(520.)
    }
}
