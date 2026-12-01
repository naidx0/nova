//! A small meter ring: a track circle and filled arcs over it. The sidebar's usage ring and a thread's context ring
//! draw through it. Painted once; nothing in it moves.

use gpui::{canvas, div, point, px, Div, Hsla, ParentElement, Pixels, Point, Styled};

use crate::units::u;

/// An annulus sector centred on (`cx`,`cy`) sweeping `a0`..`a1` radians clockwise from 12 o'clock, as one polygon
/// (outer arc out, inner arc back).
fn sector(cx: f32, cy: f32, ro: f32, ri: f32, a0: f32, a1: f32) -> Vec<Point<Pixels>> {
    let pt = |r: f32, a: f32| point(px(cx + r * a.sin()), px(cy - r * a.cos()));
    let n = ((a1 - a0) / 0.1).ceil().max(1.0) as usize;
    let arc = |r: f32| (0..=n).map(move |i| pt(r, a0 + (a1 - a0) * i as f32 / n as f32));
    arc(ro).chain(arc(ri).rev()).collect()
}

/// What a ring paints, in order: `track` all the way round, then each arc over it. The track is there at every fill,
/// so a meter never reads as a spinner's lone arc.
pub fn bands(track: Hsla, arcs: Vec<(f32, f32, Hsla)>) -> Vec<(f32, f32, Hsla)> {
    std::iter::once((0.0, std::f32::consts::TAU, track)).chain(arcs).collect()
}

/// A ring `size` across with a band `stroke` wide: `track` all the way round, then each `(start, end, colour)` arc
/// (radians clockwise from 12 o'clock) over it.
pub fn ring(size: f32, stroke: f32, track: Hsla, arcs: Vec<(f32, f32, Hsla)>) -> Div {
    div().size(u(size)).flex_none().child(
        canvas(
            move |_, _, _| bands(track, arcs.clone()),
            move |bounds, arcs, window, _| {
                let (cx, cy) = (f32::from(bounds.center().x), f32::from(bounds.center().y));
                let ro = f32::from(bounds.size.width) / 2.0;
                let ri = ro - f32::from(u(stroke));
                for (a0, a1, colour) in arcs {
                    if a1 - a0 > 0.001 {
                        let mut b = gpui::PathBuilder::fill();
                        b.add_polygon(&sector(cx, cy, ro, ri, a0, a1), true);
                        if let Ok(path) = b.build() {
                            window.paint_path(path, colour);
                        }
                    }
                }
            },
        )
        .size_full(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sector_runs_the_outer_arc_out_and_the_inner_arc_back() {
        let s = sector(8.0, 8.0, 8.0, 6.0, 0.0, std::f32::consts::FRAC_PI_2);
        let (first, last) = (s[0], s[s.len() - 1]);
        assert!((f32::from(first.x) - 8.0).abs() < 0.01 && f32::from(first.y).abs() < 0.01, "starts at 12 o'clock on the outer edge: {first:?}");
        assert!((f32::from(last.x) - 8.0).abs() < 0.01 && (f32::from(last.y) - 2.0).abs() < 0.01, "ends at 12 o'clock on the inner edge: {last:?}");
        let mid = s[s.len() / 2 - 1];
        assert!((f32::from(mid.x) - 16.0).abs() < 0.01 && (f32::from(mid.y) - 8.0).abs() < 0.01, "a quarter turn clockwise is 3 o'clock: {mid:?}");
    }
}
