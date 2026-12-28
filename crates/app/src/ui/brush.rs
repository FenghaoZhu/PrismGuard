//! A time line of the last 7 days: how many records each hour, as bars. Dragging across it chooses a stretch of
//! time, and what is under it (pictures, lists) shows only that stretch; a click chooses one hour; the buttons
//! choose the last hour, the last 24 hours or all 7 days again. The pointer is followed by the window itself
//! (not only over the bars), so a drag can run past either end.

use crate::ui::look::w;
use crate::home::Home;
use gpui::*;

/// One bar: an hour
pub const BIN: u64 = 3600;
/// 7 days of hours
pub const BINS: usize = 7 * 24;

/// The hours of a time line: where the first one starts, and how many records each one holds
pub struct Bins {
    pub t0: u64,
    pub n: Vec<u32>,
}

/// Where the 7 days of the time lines begin: the start of the day six days ago, as the rest of the window counts days
pub fn week_start() -> u64 {
    let day = pg_store::local_day(pg_store::now()) - 6;
    let local = (day * 86_400) as u64;
    (local as i64 - pg_store::utc_offset(local)).max(0) as u64
}

/// The end of this hour: where "the last hour" and "the last 24 hours" end
fn hour_end() -> u64 {
    (pg_store::now() / BIN + 1) * BIN
}

impl Bins {
    /// The hours of today and the six days before, from (when, how many) pairs
    pub fn of(items: impl Iterator<Item = (u64, u32)>) -> Bins {
        let t0 = week_start();
        let end = t0 + BINS as u64 * BIN;
        let mut n = vec![0u32; BINS];
        for (at, c) in items {
            if at >= t0 && at < end {
                n[((at - t0) / BIN) as usize] += c.max(1);
            }
        }
        Bins { t0, n }
    }
}

/// "12-26 14:00"
pub fn stamp(at: u64) -> String {
    let (h, m) = pg_store::local_hm(at);
    let day = pg_store::local_day(at);
    let (_, mo, d) = civil(day);
    format!("{mo:02}-{d:02} {h:02}:{m:02}")
}

/// Year, month, day of a day counted from 1970-01-01 (Howard Hinnant's days_from_civil, backwards)
fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (era * 400 + yoe + if m <= 2 { 1 } else { 0 }, m, d)
}

impl Home {
    /// The stretch chosen on time line `id`: from, to (seconds since 1970, `to` not included); None: all 7 days
    pub(crate) fn span(&self, id: &str) -> Option<(u64, u64)> {
        self.spans.get(id).copied()
    }

    /// Whether `at` is in the stretch chosen on `id`
    pub(crate) fn in_span(&self, id: &str, at: u64) -> bool {
        self.span(id).is_none_or(|(a, z)| at >= a && at < z)
    }

    /// The time line `id` over `bins`, in `color`
    pub(crate) fn brush(&self, id: &str, bins: Bins, color: Hsla, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let span = self.span(id);
        let Bins { t0, n } = bins;
        let total: u32 = n.iter().sum();
        let in_span: u32 = n.iter().enumerate().filter(|(i, _)| self.in_span(id, t0 + *i as u64 * BIN)).map(|(_, c)| *c).sum();
        let hover = self.hover_bin.as_ref().filter(|h| h.0 == id).map(|h| h.1);
        let words = match (hover, span) {
            (Some(b), _) => format!("{} · {}", stamp(t0 + b as u64 * BIN), self.times(n[b.min(BINS - 1)])),
            (None, Some((a, z))) => tr(&format!("{} – {} · {}", stamp(a), stamp(z), self.times(in_span)), &format!("{} – {} · {}", stamp(a), stamp(z), self.times(in_span))),
            (None, None) => tr(&format!("最近 7 天 · {}", self.times(total)), &format!("Last 7 days · {}", self.times(total))),
        };
        let now_end = hour_end();
        // the last hour, the last 24 hours, all 7 days; a stretch dragged out marks none of them
        let stretches = [Some(BIN), Some(24 * BIN), None];
        let on = stretches.iter().position(|s| match s {
            None => span.is_none(),
            Some(s) => span == Some((now_end - s, now_end)),
        });
        let line = id.to_string();
        let quick = self.choices(&format!("{id}-quick"), vec![tr("1 小时", "1 hour"), tr("24 小时", "24 hours"), tr("7 天", "7 days")], on, move |s, i, _, _| {
            match stretches[i] {
                None => s.spans.remove(&line),
                Some(secs) => s.spans.insert(line.clone(), (now_end - secs, now_end)),
            };
            s.shown.clear();
        }, cx)
        .text_size(px(12.));
        let head = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().flex_1().min_w(px(0.)).truncate().text_size(px(12.)).text_color(if hover.is_some() || span.is_some() { t.text } else { t.dim }).child(words))
            .child(quick);
        // the bars; the stretch chosen stays bright, the rest dims; the hour under the pointer lights up
        let max = n.iter().copied().max().unwrap_or(0).max(1) as f32;
        let sel = span.map(|(a, z)| ((a.saturating_sub(t0)) / BIN, (z.saturating_sub(t0)).div_ceil(BIN)));
        let weak = cx.entity().downgrade();
        let key = id.to_string();
        let faint = t.faint;
        // where each day starts, for the lines between days and their names
        let first_day = pg_store::local_day(t0 + BIN / 2);
        let midnights: Vec<(f32, i64)> = (first_day..first_day + 7)
            .filter_map(|d| {
                // the first hour of the day
                let at = (0..BINS).map(|i| t0 + i as u64 * BIN).find(|&at| pg_store::local_day(at + BIN / 2) == d)?;
                Some((((at - t0) / BIN) as f32 / BINS as f32, d))
            })
            .collect();
        let lines: Vec<f32> = midnights.iter().map(|m| m.0).filter(|f| *f > 0.).collect();
        let bars = canvas(
            |_, _, _| (),
            move |b: Bounds<Pixels>, _, window: &mut Window, _| {
                let bw = b.size.width / BINS as f32;
                for &f in &lines {
                    window.paint_quad(fill(Bounds::new(point(b.origin.x + b.size.width * f, b.origin.y), size(px(1.), b.size.height)), faint.opacity(0.35)));
                }
                for (i, c) in n.iter().enumerate() {
                    let on = sel.is_none_or(|(a, z)| (i as u64) >= a && (i as u64) < z);
                    let lit = hover == Some(i);
                    let h = if *c == 0 { 1. } else { (*c as f32 / max).sqrt() * (b.size.height / px(1.) - 4.) + 2. };
                    let x = b.origin.x + bw * i as f32;
                    let col = if lit { color } else if on { color.opacity(if sel.is_some() { 0.85 } else { 0.6 }) } else { color.opacity(0.18) };
                    window.paint_quad(fill(Bounds::new(point(x + px(0.5), b.origin.y + b.size.height - px(h)), size((bw - px(1.)).max(px(1.)), px(h))), col).corner_radii(px(1.)));
                }
                if let Some((a, z)) = sel {
                    let (xa, xz) = (b.origin.x + bw * a as f32, b.origin.x + bw * z.min(BINS as u64) as f32);
                    window.paint_quad(fill(Bounds::new(point(xa, b.origin.y), size((xz - xa).max(px(2.)), b.size.height)), color.opacity(0.08)));
                    for x in [xa, xz - px(2.)] {
                        window.paint_quad(fill(Bounds::new(point(x, b.origin.y - px(2.)), size(px(2.), b.size.height + px(4.))), color).corner_radii(px(1.)));
                    }
                }
                // the pointer, anywhere in the window: a drag may run past the ends
                let at = move |x: Pixels| (((x - b.origin.x) / b.size.width).clamp(0., 0.9999) * BINS as f32) as u64;
                let (wd, kd) = (weak.clone(), key.clone());
                window.on_mouse_event(move |e: &MouseDownEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble && e.button == MouseButton::Left && b.contains(&e.position) {
                        let i = at(e.position.x);
                        let _ = wd.update(cx, |s, cx| {
                            s.drag = Some((kd.clone(), i));
                            s.spans.insert(kd.clone(), (t0 + i * BIN, t0 + (i + 1) * BIN));
                            s.shown.clear();
                            cx.notify();
                        });
                    }
                });
                let (wm, km) = (weak.clone(), key.clone());
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    let _ = wm.update(cx, |s, cx| {
                        let dragging = s.drag.as_ref().filter(|d| d.0 == km).map(|d| d.1);
                        if let Some(anchor) = dragging {
                            if e.pressed_button == Some(MouseButton::Left) {
                                let i = at(e.position.x);
                                let span = (t0 + anchor.min(i) * BIN, t0 + (anchor.max(i) + 1) * BIN);
                                if s.spans.get(&km) != Some(&span) {
                                    s.spans.insert(km.clone(), span);
                                    cx.notify();
                                }
                            } else {
                                s.drag = None;
                            }
                        }
                        let over = b.contains(&e.position).then(|| at(e.position.x) as usize);
                        let was = s.hover_bin.as_ref().filter(|h| h.0 == km).map(|h| h.1);
                        if over != was {
                            s.hover_bin = over.map(|i| (km.clone(), i));
                            cx.notify();
                        }
                    });
                });
                let (wu, ku) = (weak.clone(), key.clone());
                window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble && e.button == MouseButton::Left {
                        let _ = wu.update(cx, |s, cx| {
                            if s.drag.as_ref().is_some_and(|d| d.0 == ku) {
                                s.drag = None;
                                cx.notify();
                            }
                        });
                    }
                });
            },
        )
        .size_full();
        let days = div().relative().h(px(16.)).children(midnights.iter().map(|&(f, d)| div().absolute().left(relative(f)).pl(px(4.)).text_size(px(11.)).text_color(t.faint).child(crate::ui::charts::day_name(d, self.data.today))));
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(head)
            .child(div().id(SharedString::from(format!("{id}-bars"))).h(px(56.)).rounded(px(6.)).bg(w(0.025)).cursor(CursorStyle::Crosshair).child(bars))
            .child(days)
            .child(div().text_size(px(11.)).text_color(t.faint).child(tr("在上面拖动可选一段时间，点一下选那一小时", "Drag across the bars to choose a stretch of time; click for one hour")))
    }

    /// The first rows of a long list, `step` more at a time: (how many to show now, the button for more if any)
    pub(crate) fn more_rows(&self, id: &str, len: usize, step: usize, cx: &mut Context<Self>) -> (usize, Option<Stateful<Div>>) {
        let now = self.shown.get(id).copied().unwrap_or(step).min(len);
        if now >= len {
            return (now, None);
        }
        let key = id.to_string();
        let left = len - now;
        let next = left.min(step);
        let label = self.tr(&format!("再显示 {next} 条（还有 {left} 条）"), &format!("Show {next} more ({left} left)"));
        let btn = self.btn(format!("{id}-more"), label, false).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
            let n = s.shown.get(&key).copied().unwrap_or(step);
            s.shown.insert(key.clone(), n + step);
            cx.notify();
        }));
        (now, Some(btn))
    }
}

#[cfg(test)]
mod tests {
    // not `super::*`: gpui's own `test` would stand in for the standard one
    use super::civil;

    #[test]
    fn days_as_dates() {
        // 2026-12-27 is day 20814 since 1970-01-01; 2000-02-29 is 11016
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20_814), (2026, 12, 27));
        assert_eq!(civil(11_016), (2000, 2, 29));
    }
}
