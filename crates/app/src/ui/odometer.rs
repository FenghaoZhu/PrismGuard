//! Numbers on mechanical wheels: each digit is a wheel of 0–9 behind a window one line high. When the number changes
//! the wheels roll to it; a wheel turns only while the one to its right carries over (as on a car's odometer), and
//! every change rolls, small ones too.

use crate::home::Home;
use gpui::*;
use std::time::Instant;

/// How long the wheels take to roll to a new number, in seconds: a step of a few (a record or two more, which
/// comes every few seconds) rolls in half the time
const ROLL: f32 = 0.9;
const STEP: f32 = 0.45;

/// The style of the digits
#[derive(Clone, Copy)]
pub(crate) struct Digits {
    pub size: f32,
    pub line: f32,
    pub weight: FontWeight,
    pub family: Option<&'static str>,
}

impl Home {
    /// The number to draw now for `key`, rolling to `target` (always, however small the change)
    fn roll(&self, key: &str, target: f32) -> f32 {
        if self.still() {
            return target;
        }
        let now = Instant::now();
        let mut m = self.rolls.borrow_mut();
        // a number seen for the first time stands still; coming back to a page, it rolls only if it changed meanwhile
        let e = m.entry(key.to_string()).or_insert((target, target, now));
        let dur = |e: &(f32, f32, Instant)| if (e.1 - e.0).abs() <= 3. { STEP } else { ROLL };
        let at = |e: &(f32, f32, Instant)| {
            let k = (now.duration_since(e.2).as_secs_f32() / dur(e)).min(1.);
            // eases out like a wheel coming to rest
            let k = 1. - (1. - k).powi(4);
            e.0 + (e.1 - e.0) * k
        };
        if (e.1 - target).abs() > 1e-4 {
            let v = at(e);
            *e = (v, target, now);
        }
        if now.duration_since(e.2).as_secs_f32() < dur(e) {
            self.animating.set(true);
        }
        at(e)
    }

    /// `value` on wheels, with thousands set apart as `num` writes them
    pub(crate) fn odometer(&self, key: &str, value: u32, d: Digits, color: Hsla) -> Div {
        let v = self.roll(key, value as f32).max(0.);
        // as many wheels as the larger of the number shown and the one it rolls to
        let wheels = (value.max(v.ceil() as u32)).max(1).to_string().len();
        let mut row = div().flex().items_end().text_color(color).text_size(px(d.size)).line_height(px(d.line)).font_weight(d.weight);
        if let Some(f) = d.family {
            row = row.font_family(f);
        }
        for k in (0..wheels).rev() {
            let unit = 10f32.powi(k as i32);
            let base = (v / unit).floor();
            let low = v - base * unit;
            // turning only while every wheel to the right rolls over from 9 to 0
            let carry = (low - (unit - 1.)).clamp(0., 1.);
            let pos = base.rem_euclid(10.) + carry;
            // a wheel left of the number's first digit shows nothing at 0 (no leading zeros); the ones always show
            let leading = k > 0 && v < unit;
            let face = |n: usize| if leading && n % 10 == 0 { String::new() } else { (n % 10).to_string() };
            let column = div().flex().flex_col().items_center().mt(px(-pos * d.line)).children((0..11).map(|n| div().h(px(d.line)).child(face(n))));
            row = row.child(div().h(px(d.line)).overflow_hidden().child(column));
            if k > 0 && k % 3 == 0 && v >= unit {
                row = row.child(div().h(px(d.line)).child(","));
            }
        }
        row
    }
}
