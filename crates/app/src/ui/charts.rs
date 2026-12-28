//! Small charts and how numbers and days are written.

use crate::home::Home;
use crate::ui::look::{c, w};
use gpui::*;

/// Monday … Sunday of a local day, or today / yesterday
pub(crate) fn day_name(day: i64, today: i64) -> String {
    if day == today {
        return pg_core::tr("今天", "Today");
    }
    if day == today - 1 {
        return pg_core::tr("昨天", "Yesterday");
    }
    // 1970-01-01 was a Thursday
    let wd = (day + 4).rem_euclid(7) as usize;
    let (z, e) = [("周日", "Sun"), ("周一", "Mon"), ("周二", "Tue"), ("周三", "Wed"), ("周四", "Thu"), ("周五", "Fri"), ("周六", "Sat")][wd];
    pg_core::tr(z, e)
}

/// 12345 as 12,345
pub(crate) fn num(n: u32) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// A smooth band through `pts`, mirrored around `mid` (a waveform), filled
pub(crate) fn wave(window: &mut Window, xs: &[Pixels], hs: &[Pixels], mid: Pixels, color: Hsla) {
    let n = xs.len();
    if n < 2 {
        return;
    }
    let top: Vec<Point<Pixels>> = (0..n).map(|i| point(xs[i], mid - hs[i])).collect();
    let bottom: Vec<Point<Pixels>> = (0..n).rev().map(|i| point(xs[i], mid + hs[i])).collect();
    let mut p = PathBuilder::fill();
    p.move_to(top[0]);
    for i in 1..n {
        let m = point((top[i - 1].x + top[i].x) / 2., (top[i - 1].y + top[i].y) / 2.);
        p.curve_to(m, top[i - 1]);
    }
    p.line_to(top[n - 1]);
    p.line_to(bottom[0]);
    for i in 1..n {
        let m = point((bottom[i - 1].x + bottom[i].x) / 2., (bottom[i - 1].y + bottom[i].y) / 2.);
        p.curve_to(m, bottom[i - 1]);
    }
    p.line_to(bottom[n - 1]);
    p.close();
    if let Ok(path) = p.build() {
        window.paint_path(path, color);
    }
}

pub(crate) fn round_dot(window: &mut Window, at: Point<Pixels>, r: f32, color: Hsla) {
    window.paint_quad(fill(Bounds::new(point(at.x - px(r), at.y - px(r)), size(px(2. * r), px(2. * r))), color).corner_radii(px(r)));
}

/// A point of the cubic curve from `a` to `b` that leaves and arrives level
pub(crate) fn level_curve(a: Point<f32>, b: Point<f32>, t: f32) -> Point<f32> {
    let m = (a.x + b.x) / 2.;
    let (p1, p2) = (point(m, a.y), point(m, b.y));
    let u = 1. - t;
    let f = |p0: f32, p1: f32, p2: f32, p3: f32| u * u * u * p0 + 3. * u * u * t * p1 + 3. * u * t * t * p2 + t * t * t * p3;
    point(f(a.x, p1.x, p2.x, b.x), f(a.y, p1.y, p2.y, b.y))
}

/// A ring cut in slices, clockwise from the top; `sweep` (0–1) draws only that much of it, `gap` pixels between slices
pub(crate) fn donut(window: &mut Window, center: Point<Pixels>, outer: f32, inner: f32, slices: &[(f32, Hsla)], sweep: f32, gap: f32) {
    let total: f32 = slices.iter().map(|s| s.0).sum();
    if total <= 0. || sweep <= 0. {
        return;
    }
    let several = slices.iter().filter(|s| s.0 > 0.).count() > 1;
    let tau = std::f32::consts::TAU;
    let mut a = -tau / 4.;
    for &(v, color) in slices {
        if v <= 0. {
            continue;
        }
        let span = v / total * tau * sweep;
        let cut = if several { gap / outer / 2. } else { 0. };
        let (a0, a1) = (a + cut, a + span - cut);
        a += span;
        if a1 <= a0 {
            continue;
        }
        let steps = ((a1 - a0) / 0.05).ceil().max(2.) as usize;
        let at = |r: f32, ang: f32| point(center.x + px(r * ang.cos()), center.y + px(r * ang.sin()));
        let mut p = PathBuilder::fill();
        p.move_to(at(outer, a0));
        for k in 1..=steps {
            p.line_to(at(outer, a0 + (a1 - a0) * k as f32 / steps as f32));
        }
        for k in (0..=steps).rev() {
            p.line_to(at(inner, a0 + (a1 - a0) * k as f32 / steps as f32));
        }
        p.close();
        if let Ok(path) = p.build() {
            window.paint_path(path, color);
        }
    }
}

/// Opened, changed, deleted: the files' hue, brighter for the graver thing done (on the dark window)
pub(crate) const ACTION: [u32; 3] = [0x7A4124, 0xC9581C, 0xFF9356];

impl Home {
    /// Seven thin bars: a program's records on each of the last 7 days (its row in a list)
    pub(crate) fn spark(&self, id: String, days: [u32; 7]) -> Stateful<Div> {
        let t = self.t;
        let max = days.iter().copied().max().unwrap_or(0).max(1);
        let words: Vec<String> = (0..7).map(|d| format!("{} {}", day_name(self.data.today - 6 + d as i64, self.data.today), num(days[d]))).collect();
        div()
            .id(SharedString::from(id))
            .flex()
            .flex_none()
            .items_end()
            .gap(px(2.))
            .h(px(22.))
            .children((0..7).map(|d| {
                let v = days[d];
                let color = if v == 0 { w(0.1) } else { c(crate::ui::look::FLARE).opacity(if d == 6 { 1. } else { 0.55 }) };
                div().w(px(4.)).h(relative(if v == 0 { 0.08 } else { (v as f32 / max as f32).max(0.14) })).rounded_t(px(1.)).bg(color)
            }))
            .tooltip(self.tip({
                let list = words.join(" · ");
                self.tr(&format!("最近 7 天每天的记录：{list}"), &format!("Records each day, last 7 days: {list}"))
            }))
            .text_color(t.dim)
    }
}
