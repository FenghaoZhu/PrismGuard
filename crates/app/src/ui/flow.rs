//! Bands from things on the left to things on the right, as thick as how often: Flare's programs and the sites
//! they reached or the folders whose files they used, Net's programs and what they were stopped from, one
//! program and everything it touched. Each end has a colour; the bands carry the colour of their left end (each
//! program its own), or of their right end when there is one thing on the left (each kind its own). Dots run
//! along the bands from left to right: SVG sprites with timed transformations, which the graphics card moves at
//! the screen's own rate without the window being drawn again. They fade in where they leave and out where they
//! arrive, so that nothing pops.

use crate::ui::look::icon;
use crate::{Home, Page};
use gpui::prelude::FluentBuilder;
use gpui::*;
use std::time::Duration;

/// One end of the bands
pub struct End {
    pub label: String,
    pub n: u32,
    /// A program's icon
    pub exe: Option<String>,
    /// Otherwise a picture
    pub ic: Option<&'static str>,
    pub color: Hsla,
    /// Where a click on it leads
    pub page: Option<Page>,
}

/// What to draw: the two sides and the bands between them (left, right, how often)
pub struct Flow {
    pub id: String,
    pub left: Vec<End>,
    pub right: Vec<End>,
    pub bands: Vec<(usize, usize, u32)>,
    /// The bands in the colour of their right end
    pub by_right: bool,
    /// Keeps the right side as given (it is in an order of its own), instead of across from where its bands come from
    pub keep_order: bool,
}

const PIECES: usize = 8;

impl Home {
    /// "12×" / "12 次"
    pub(crate) fn times(&self, n: u32) -> String {
        let n = crate::ui::charts::num(n);
        self.tr(&format!("{n} 次"), &format!("{n}×"))
    }

    /// The bands of `f`, `width` wide
    pub(crate) fn flow(&self, f: Flow, width: f32, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        let Flow { id, left, right, mut bands, by_right, keep_order } = f;
        if left.is_empty() || right.is_empty() {
            return div();
        }
        let (nl, nr) = (left.len(), right.len());
        bands.retain(|b| b.0 < nl && b.1 < nr && b.2 > 0);
        // each thing on the right across from what reached it most, so that few bands cross
        let mut order: Vec<usize> = (0..nr).collect();
        if !keep_order {
            let across = |r: usize| {
                let (mut sum, mut n) = (0f32, 0f32);
                for b in bands.iter().filter(|b| b.1 == r) {
                    sum += b.0 as f32 * b.2 as f32;
                    n += b.2 as f32;
                }
                sum / n.max(1.)
            };
            order.sort_by(|a, b| across(*a).total_cmp(&across(*b)).then(a.cmp(b)));
        }
        let at: Vec<usize> = (0..nr).map(|i| order.iter().position(|o| *o == i).unwrap_or(i)).collect();
        let right: Vec<End> = {
            let mut v: Vec<Option<End>> = right.into_iter().map(Some).collect();
            order.iter().map(|i| v[*i].take().unwrap()).collect()
        };
        for b in bands.iter_mut() {
            b.1 = at[b.1];
        }
        let rows = nl.max(nr);
        // the ends at least `gap` apart, so that their two-line names never meet; room above and below for the
        // names of the first and last ends
        let height = (rows as f32 * 58.).max(if rows == 1 { 90. } else { 170. });
        let gap = 34.;
        let pad = 16.;
        let left_w = 210.;
        let right_w = 220.;
        let mid_w = (width - left_w - right_w).max(160.);
        let node = 6.;
        let total: u32 = bands.iter().map(|b| b.2).sum::<u32>().max(1);
        let tot_l: Vec<u32> = (0..nl).map(|i| bands.iter().filter(|b| b.0 == i).map(|b| b.2).sum()).collect();
        let tot_r: Vec<u32> = (0..nr).map(|i| bands.iter().filter(|b| b.1 == i).map(|b| b.2).sum()).collect();
        // one scale on both sides, so that a band is as thick where it leaves as where it arrives; the side with more
        // ends sets it, the other side's ends lie further apart
        let avail = (height - gap * (rows - 1) as f32 - 3. * rows as f32).max(20.);
        let spread = |tots: &[u32]| {
            // small ones stay visible: 3 pixels more than their share
            let hs: Vec<f32> = tots.iter().map(|v| 3. + *v as f32 / total as f32 * avail).collect();
            let free = height - hs.iter().sum::<f32>();
            // the side with fewer ends keeps them together, in the middle
            let between = if hs.len() > 1 { (free / (hs.len() - 1) as f32).min(gap * 2.) } else { 0. };
            let mut y = (free - between * hs.len().saturating_sub(1) as f32) / 2.;
            hs.iter()
                .map(|h| {
                    let top = y;
                    y += h + between;
                    (top + pad, *h)
                })
                .collect::<Vec<(f32, f32)>>()
        };
        let (lnodes, rnodes) = (spread(&tot_l), spread(&tot_r));
        // each band's place in its two ends, as thick there as its share of what went through that end
        let mut sorted = bands.clone();
        sorted.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut by_r = sorted.clone();
        by_r.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
        let mut rcur: Vec<f32> = rnodes.iter().map(|n| n.0).collect();
        let mut rpos: std::collections::HashMap<(usize, usize), (f32, f32)> = std::collections::HashMap::new();
        for b in &by_r {
            let h = rnodes[b.1].1 * b.2 as f32 / tot_r[b.1].max(1) as f32;
            rpos.insert((b.0, b.1), (rcur[b.1], h));
            rcur[b.1] += h;
        }
        let mut lcur: Vec<f32> = lnodes.iter().map(|n| n.0).collect();
        // left top, left thickness, right top, right thickness
        let mut geo: Vec<(f32, f32, f32, f32)> = vec![];
        for b in &sorted {
            let hl = lnodes[b.0].1 * b.2 as f32 / tot_l[b.0].max(1) as f32;
            let (rt, hr) = rpos[&(b.0, b.1)];
            geo.push((lcur[b.0], hl, rt, hr));
            lcur[b.0] += hl;
        }
        let bcol: Vec<Hsla> = sorted.iter().map(|b| if by_right { right[b.1].color } else { left[b.0].color }).collect();
        let lc: Vec<Hsla> = left.iter().map(|e| e.color).collect();
        let rc: Vec<Hsla> = right.iter().map(|e| e.color).collect();
        let grow = self.tw(format!("{id}-grow"), 1., true);
        let (paint, ln, rn, pcol) = (geo.clone(), lnodes.clone(), rnodes.clone(), bcol.clone());
        let chart = canvas(
            |_, _, _| (),
            move |b: Bounds<Pixels>, _, window: &mut Window, _| {
                let x0 = b.origin.x + px(node);
                let x1 = b.origin.x + px(node) + (b.size.width - px(2. * node)) * grow;
                let xm = (x0 + x1) / 2.;
                for (j, &(lt, hl, rt, hr)) in paint.iter().enumerate() {
                    let (ly0, ly1) = (b.origin.y + px(lt), b.origin.y + px(lt + hl));
                    let (ry0, ry1) = (b.origin.y + px(rt), b.origin.y + px(rt + hr));
                    let mut p = PathBuilder::fill();
                    p.move_to(point(x0, ly0));
                    p.cubic_bezier_to(point(x1, ry0), point(xm, ly0), point(xm, ry0));
                    p.line_to(point(x1, ry1));
                    p.cubic_bezier_to(point(x0, ly1), point(xm, ry1), point(xm, ly1));
                    p.close();
                    if let Ok(path) = p.build() {
                        window.paint_path(path, pcol[j].opacity(0.3));
                    }
                }
                for (i, &(top, h)) in ln.iter().enumerate() {
                    window.paint_quad(fill(Bounds::new(point(b.origin.x, b.origin.y + px(top)), size(px(node), px(h))), lc[i]).corner_radii(px(2.)));
                }
                for (i, &(top, h)) in rn.iter().enumerate() {
                    window.paint_quad(fill(Bounds::new(point(b.origin.x + b.size.width - px(node), b.origin.y + px(top)), size(px(node), px(h))), rc[i]).corner_radii(px(2.)));
                }
            },
        )
        .size_full();
        // dots along each band's middle, a piece each, all in step, so that they look like one stream; the first
        // piece fades in, the last fades out
        let mut dots = vec![];
        if !self.still() {
            for (j, &(lt, hl, rt, hr)) in geo.iter().enumerate() {
                if hl.max(hr) < 3. {
                    continue;
                }
                let a = point(node, lt + hl / 2.);
                let e = point(mid_w - node, rt + hr / 2.);
                let d = if hl.max(hr) > 10. { 5. } else { 4. };
                for i in 0..PIECES {
                    let p0 = crate::ui::charts::level_curve(a, e, i as f32 / PIECES as f32);
                    let p1 = crate::ui::charts::level_curve(a, e, (i + 1) as f32 / PIECES as f32);
                    let (al0, al1) = match i {
                        0 => (0., 0.85),
                        x if x == PIECES - 1 => (0.85, 0.),
                        _ => (0.85, 0.85),
                    };
                    dots.push(
                        div().absolute().left(px(p0.x - d / 2.)).top(px(p0.y - d / 2.)).size(px(d)).child(
                            icon("ball", d, crate::ui::look::lighter(bcol[j]))
                                .with_timed_transformation(TimedTransformation::new(Duration::from_millis(1500)).from(Transformation::translate(point(px(0.), px(0.))).with_alpha(al0)).to(Transformation::translate(point(px(p1.x - p0.x), px(p1.y - p0.y))).with_alpha(al1))),
                        ),
                    );
                }
            }
        }
        let full = height + 2. * pad;
        let open = |page: Option<Page>| {
            cx.listener(move |s: &mut Home, _: &ClickEvent, _, cx: &mut Context<Home>| {
                if let Some(p) = &page {
                    s.open(p.clone());
                    cx.notify();
                }
            })
        };
        let left_col = div().w(px(left_w)).flex_none().relative().h(px(full)).children(left.into_iter().enumerate().map(|(i, e)| {
            let center = lnodes[i].0 + lnodes[i].1 / 2.;
            let pic = match &e.exe {
                Some(exe) => self.badge(exe, &e.label, 20.),
                None => icon(e.ic.unwrap_or("program"), 16., t.dim).into_any_element(),
            };
            let link = e.page.is_some();
            div()
                .id(SharedString::from(format!("{id}-l{i}")))
                .absolute()
                .top(px(center - 14.))
                .left_0()
                .right(px(10.))
                .h(px(28.))
                .flex()
                .items_center()
                .justify_end()
                .gap(px(8.))
                .px(px(4.))
                .rounded(px(8.))
                .when(link, |d| d.cursor_pointer().hover(|d| d.bg(t.hover)))
                .child(div().flex().flex_col().items_end().min_w(px(0.)).child(div().max_w(px(160.)).truncate().child(e.label.clone())).child(div().text_size(px(11.)).line_height(px(12.)).text_color(t.faint).child(self.times(e.n))))
                .child(pic)
                .on_click(open(e.page))
        }));
        let right_col = div().w(px(right_w)).flex_none().relative().h(px(full)).children(right.into_iter().enumerate().map(|(i, e)| {
            let center = rnodes[i].0 + rnodes[i].1 / 2.;
            let k = e.color;
            let pic = match &e.exe {
                Some(exe) => self.badge(exe, &e.label, 20.),
                None => div().size(px(24.)).flex_none().rounded(px(7.)).bg(k.opacity(0.13)).border_1().border_color(k.opacity(0.28)).flex().items_center().justify_center().child(icon(e.ic.unwrap_or("dot"), 13., k)).into_any_element(),
            };
            let link = e.page.is_some();
            div()
                .id(SharedString::from(format!("{id}-r{i}")))
                .absolute()
                .top(px(center - 14.))
                .left(px(8.))
                .right_0()
                .h(px(28.))
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(4.))
                .rounded(px(8.))
                .when(link, |d| d.cursor_pointer().hover(|d| d.bg(t.hover)))
                .child(pic)
                .child(div().flex().flex_col().min_w(px(0.)).child(div().truncate().child(e.label.clone())).child(div().text_size(px(11.)).line_height(px(12.)).text_color(t.faint).child(self.times(e.n))))
                .on_click(open(e.page))
        }));
        div().flex().child(left_col).child(div().w(px(mid_w)).flex_none().relative().h(px(full)).child(chart).children(dots)).child(right_col)
    }
}

/// The `keep` most and the rest as one: indices into `list` (sorted most first) of what is shown by itself, and
/// how many are left over
pub fn top(n: usize, keep: usize) -> (usize, usize) {
    if n > keep { (keep - 1, n - (keep - 1)) } else { (n, 0) }
}

