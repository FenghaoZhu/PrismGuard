//! Build scripts only: draws assets/prismguard.svg into pixels (resvg, the renderer GPUI itself uses for SVG).

const SVG: &str = include_str!("assets/prismguard.svg");

/// RGBA, not premultiplied, `n` by `n`
pub fn pixels(n: u32) -> Vec<u8> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_str(SVG, &usvg::Options::default()).expect("the icon's SVG");
    let mut map = tiny_skia::Pixmap::new(n, n).expect("a pixmap");
    let s = tree.size();
    resvg::render(&tree, tiny_skia::Transform::from_scale(n as f32 / s.width(), n as f32 / s.height()), &mut map.as_mut());
    map.pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect()
}
