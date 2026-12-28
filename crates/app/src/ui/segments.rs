//! A row of choices with one soft, glowing pill behind the chosen one. Picking another sends the pill there on a damped
//! spring: it overshoots a little and settles, drags harder the faster it goes (so a long jump doesn't swing wide),
//! and stretches along its way while it moves, rounding back as it comes to rest.
//!
//! The pill needs to know where each choice is drawn: every choice measures itself while it is painted, and the pill
//! follows those measures from the next frame on (the first frame of a row shows it in place, without moving).

use crate::home::Home;
use gpui::*;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

/// Where things were last painted, by name (a row's box, each of its choices)
pub(crate) type Geometry = Rc<std::cell::RefCell<HashMap<String, Bounds<Pixels>>>>;

/// One pill's place and size, their speeds, and when it was last moved
#[derive(Clone, Copy)]
pub(crate) struct Spring {
    x: f32,
    w: f32,
    vx: f32,
    vw: f32,
    at: Instant,
}

/// Stiffness, damping, and the drag that grows with speed
const K: f32 = 420.;
const C: f32 = 25.;
const DRAG: f32 = 0.0035;

impl Spring {
    /// Moves the pill toward `x`, `w` for the time since it was last moved; whether it still moves
    fn step(&mut self, x: f32, w: f32, now: Instant) -> bool {
        let mut left = now.duration_since(self.at).as_secs_f32().min(0.1);
        self.at = now;
        let force = |p: f32, v: f32, to: f32| -K * (p - to) - C * v - DRAG * v * v.abs();
        while left > 0. {
            let dt = left.min(1. / 240.);
            self.vx += force(self.x, self.vx, x) * dt;
            self.x += self.vx * dt;
            self.vw += force(self.w, self.vw, w) * dt;
            self.w += self.vw * dt;
            left -= dt;
        }
        let rest = (self.x - x).abs() < 0.3 && self.vx.abs() < 4. && (self.w - w).abs() < 0.3 && self.vw.abs() < 4.;
        if rest {
            (self.x, self.w, self.vx, self.vw) = (x, w, 0., 0.);
        }
        !rest
    }
}

impl Home {
    /// The row `id` of `items`, the pill behind item `selected` (none when nothing is chosen)
    pub(crate) fn segmented(&self, id: &str, items: Vec<AnyElement>, selected: Option<usize>) -> Div {
        let t = self.t;
        let geo = self.geometry.clone();
        let boxed = format!("{id}/box");
        let measure = |key: String| {
            let geo = geo.clone();
            canvas(|_, _, _| (), move |b, _, _, _| {
                geo.borrow_mut().insert(key.clone(), b);
            })
            .absolute()
            .inset_0()
        };
        let mut row = div().relative().flex().items_center().child(measure(boxed.clone()));
        // the pill, under the choices
        let (frame, chosen) = {
            let g = self.geometry.borrow();
            (g.get(&boxed).copied(), selected.and_then(|i| g.get(&format!("{id}/{i}")).copied()))
        };
        if let (Some(frame), Some(chosen)) = (frame, chosen) {
            let (x, w) = ((chosen.origin.x - frame.origin.x) / px(1.), chosen.size.width / px(1.));
            let (y, h) = ((chosen.origin.y - frame.origin.y) / px(1.), chosen.size.height / px(1.));
            let now = Instant::now();
            let mut springs = self.springs.borrow_mut();
            let s = springs.entry(id.to_string()).or_insert(Spring { x, w, vx: 0., vw: 0., at: now });
            if !self.still() && s.step(x, w, now) {
                self.animating.set(true);
            } else if self.still() {
                *s = Spring { x, w, vx: 0., vw: 0., at: now };
            }
            // stretched along the way it moves, a little flatter while it does
            let speed = s.vx.abs();
            let stretch = (speed * 0.012).min(14.);
            let squash = (speed * 0.0035).min(3.5);
            let (pw, ph) = (s.w + stretch, h - squash);
            let left = s.x - stretch / 2.;
            let top = y + squash / 2.;
            let glow = t.accent;
            row = row.child(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(pw.max(4.)))
                    .h(px(ph.max(4.)))
                    .rounded(px(ph.max(4.) / 2.))
                    // a faint tint of the accent, a thin edge, a small soft shadow: the colour shows, the white doesn't
                    .bg(linear_gradient(180., linear_color_stop(glow.opacity(0.14), 0.), linear_color_stop(glow.opacity(0.08), 1.)))
                    .border_1()
                    .border_color(glow.opacity(0.22))
                    .shadow(vec![BoxShadow { color: hsla(0., 0., 0., 0.18), offset: point(px(0.), px(1.)), blur_radius: px(6.), spread_radius: px(-1.), inset: false }]),
            );
        }
        for (i, item) in items.into_iter().enumerate() {
            row = row.child(div().relative().child(item).child(measure(format!("{id}/{i}"))));
        }
        row
    }

    /// A row of choices on a soft track, the pill behind `selected`; `pick` is told which was clicked
    pub(crate) fn choices(&self, id: &str, labels: Vec<String>, selected: Option<usize>, pick: impl Fn(&mut Home, usize, &mut Window, &mut Context<Home>) + 'static, cx: &mut Context<Home>) -> Div {
        let t = self.t;
        let pick = Rc::new(pick);
        let items: Vec<AnyElement> = labels
            .into_iter()
            .enumerate()
            .map(|(i, label)| {
                let on = selected == Some(i);
                let pick = pick.clone();
                div()
                    .id(SharedString::from(format!("{id}-{i}")))
                    .px(px(14.))
                    .py(px(5.))
                    .rounded_full()
                    .cursor_pointer()
                    .text_color(if on { t.text } else { t.dim })
                    .hover(|d| d.text_color(t.text))
                    .child(label)
                    .on_click(cx.listener(move |s, _: &ClickEvent, window, cx| {
                        pick(s, i, window, cx);
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        div().flex_none().p(px(3.)).rounded_full().bg(crate::ui::look::w(0.045)).border_1().border_color(t.rule).child(self.segmented(id, items, selected))
    }
}
