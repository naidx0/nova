//! Owner, Nov 29 2026 13:59 (walk r5, 01): "our pilots just don't look crisp ... a lot of the edges look rough ... we
//! want consistency and something that will carry over and not break on us and not look ugly on us"; 14:09: "our pilot
//! icons were really abstract ... we had to size them down and it looked really weird." Every cast Pilot is rasterised
//! at rest at every size the app draws it (20 to 28 px first, the sidebar's faces), at @1x and @2x, the way the GPU
//! fills it: each layer anti-aliased on its own and painted in order. Walk r6 (16:22): every Pilot wears its own shape
//! again, flat in one colour, its straight sides on the pixel grid, its anti-aliased edge one pixel wide, its resting
//! eyes on whole pixels.

use super::body::{self, still, Still, CAST};
use super::palette;

const SIZES: [f32; 8] = [20.0, 24.0, 26.0, 28.0, 16.0, 32.0, 40.0, 46.0];
const SCALES: [f32; 2] = [1.0, 2.0];
/// Samples per pixel side.
const SS: usize = 16;
const FULL: f32 = 0.97;
const EMPTY: f32 = 0.03;
/// Coverage a tenth or less from empty or full reads as ground or ink in the anti-aliased band.
const FAINT: f32 = 0.1;

type P = (f32, f32);

/// The coverage of the nonzero union of `polys` on an `n` by `n` pixel grid.
fn coverage(polys: &[Vec<P>], n: usize) -> Vec<f32> {
    let mut hits = vec![0u32; n * n];
    let mut xs: Vec<(f32, i32)> = Vec::new();
    for r in 0..n * SS {
        let y = (r as f32 + 0.5) / SS as f32;
        xs.clear();
        for p in polys {
            for i in 0..p.len() {
                let (a, b) = (p[i], p[(i + 1) % p.len()]);
                if (a.1 <= y) != (b.1 <= y) {
                    xs.push((a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0), if b.1 > a.1 { 1 } else { -1 }));
                }
            }
        }
        xs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut wind = 0;
        for k in 0..xs.len().saturating_sub(1) {
            wind += xs[k].1;
            if wind == 0 {
                continue;
            }
            let lim = (n * SS) as f32;
            let c0 = (xs[k].0 * SS as f32 - 0.5).ceil().clamp(0.0, lim) as usize;
            let c1 = (xs[k + 1].0 * SS as f32 - 0.5).ceil().clamp(0.0, lim) as usize;
            for c in c0..c1 {
                hits[(r / SS) * n + c / SS] += 1;
            }
        }
    }
    hits.into_iter().map(|h| h as f32 / (SS * SS) as f32).collect()
}

/// A rendered mark: each pixel's colour (0..1 per channel), the silhouette's coverage, and where the eyes are.
pub(super) struct Shot {
    n: usize,
    rgb: Vec<[f32; 3]>,
    shape: Vec<f32>,
    eyes: Vec<f32>,
}

fn rgb(c: u32) -> [f32; 3] {
    [(c >> 16 & 0xff) as f32 / 255.0, (c >> 8 & 0xff) as f32 / 255.0, (c & 0xff) as f32 / 255.0]
}

/// Paints `layers` (polygons in px, face or side) then the eye boxes, at `scale` device pixels a px, over `ground`.
pub(super) fn shoot(layers: &[(Vec<Vec<P>>, bool)], eyes: &[(f32, f32, f32, f32)], size: f32, scale: f32, ink: u32, ground: u32) -> Shot {
    let n = (size * scale).round() as usize;
    let side = palette::shade(ink, body::SIDE_SHADE);
    let up = |polys: &Vec<Vec<P>>| -> Vec<Vec<P>> { polys.iter().map(|p| p.iter().map(|q| (q.0 * scale, q.1 * scale)).collect()).collect() };
    let mut px = vec![rgb(ground); n * n];
    let mut all = Vec::new();
    for (polys, face) in layers {
        let c = coverage(&up(polys), n);
        let col = rgb(if *face { ink } else { side });
        for (p, a) in px.iter_mut().zip(&c) {
            for k in 0..3 {
                p[k] = p[k] * (1.0 - a) + col[k] * a;
            }
        }
        all.extend(up(polys));
    }
    // An eye's box, grown by its larger side so a tilted or stretched eye is covered whatever its form.
    let boxes: Vec<Vec<P>> = eyes
        .iter()
        .filter(|e| e.2 > 0.0)
        .map(|&(x, y, w, h)| {
            let r = w.max(h) / 2.0 + 1.0;
            vec![((x - r) * scale, (y - r) * scale), ((x + r) * scale, (y - r) * scale), ((x + r) * scale, (y + r) * scale), ((x - r) * scale, (y + r) * scale)]
        })
        .collect();
    Shot { n, rgb: px, shape: coverage(&all, n), eyes: coverage(&boxes, n) }
}

/// What is rough about a shot of `ink` on `ground`; empty when it is crisp. `straight` also asks for straight sides on
/// the pixel grid (the house tile has them).
pub(super) fn rough(s: &Shot, ink: u32, ground: u32, straight: bool) -> Vec<String> {
    let n = s.n as i32;
    let at = |x: i32, y: i32| if x < 0 || y < 0 || x >= n || y >= n { 0.0 } else { s.shape[(y * n + x) as usize] };
    let mut out = Vec::new();
    let (ink, ground) = (rgb(ink), rgb(ground));
    for y in 0..n {
        for x in 0..n {
            let a = at(x, y);
            let near = |f: &dyn Fn(f32) -> bool| (-1..=1).any(|dy| (-1..=1).any(|dx| f(at(x + dx, y + dy))));
            // The anti-aliased band: a part-covered pixel touches a full one and an empty one, or it is a fringe. A curve
            // (walk r6: the cast's own shapes) grazes pixels a tint the eye takes for ground or ink: under FAINT either
            // way a pixel counts as resolved.
            if a > FAINT && a < 1.0 - FAINT && !(near(&|v| v >= 1.0 - FAINT) && near(&|v| v <= FAINT)) {
                out.push(format!("a fringe pixel at ({x}, {y}), coverage {a:.2}"));
            }
            // Flat: away from the eyes every pixel is the ground and the ink mixed by its coverage, never a shade.
            if s.eyes[(y * n + x) as usize] == 0.0 {
                let want: Vec<f32> = (0..3).map(|k| ground[k] * (1.0 - a) + ink[k] * a).collect();
                let got = s.rgb[(y * n + x) as usize];
                if (0..3).any(|k| (got[k] - want[k]).abs() > 0.02) {
                    out.push(format!("a shaded pixel at ({x}, {y}): {got:?} where flat ink gives {want:?}"));
                }
            }
        }
    }
    if straight {
        let (mut x0, mut y0, mut x1, mut y1) = (n, n, -1, -1);
        for y in 0..n {
            for x in 0..n {
                if at(x, y) > EMPTY {
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                }
            }
        }
        // The middle eighth of every side (a continuous corner starts to curve soon after): the edge pixel full and
        // the one past it empty.
        let (cx, cy, qx, qy) = ((x0 + x1) / 2, (y0 + y1) / 2, ((x1 - x0) / 16).max(1), ((y1 - y0) / 16).max(1));
        for t in cx - qx..=cx + qx {
            for (edge, past, side) in [((t, y0), (t, y0 - 1), "top"), ((t, y1), (t, y1 + 1), "bottom")] {
                if at(edge.0, edge.1) < FULL || at(past.0, past.1) > EMPTY {
                    out.push(format!("a soft {side} edge at x {t}: {:.2} then {:.2}", at(edge.0, edge.1), at(past.0, past.1)));
                }
            }
        }
        for t in cy - qy..=cy + qy {
            for (edge, past, side) in [((x0, t), (x0 - 1, t), "left"), ((x1, t), (x1 + 1, t), "right")] {
                if at(edge.0, edge.1) < FULL || at(past.0, past.1) > EMPTY {
                    out.push(format!("a soft {side} edge at y {t}: {:.2} then {:.2}", at(edge.0, edge.1), at(past.0, past.1)));
                }
            }
        }
    }
    out
}

fn ink_of(id: &str, dark: bool) -> (u32, u32) {
    let ground = if dark { 0x1c1c1e } else { 0xffffff };
    let graphite = palette::swatch(palette::GRAPHITE);
    (body::hue(if dark { graphite.ink_dark } else { graphite.ink_light }, ground, 7, id), ground)
}

/// The straight sides of a drawn outline that are off the pixel grid at `scale`: every horizontal or vertical edge a
/// device pixel long or more must lie on a whole device pixel.
pub(super) fn off_grid(layers: &[(Vec<Vec<P>>, bool)], scale: f32) -> Vec<String> {
    let mut out = Vec::new();
    for (polys, _) in layers {
        for p in polys {
            for i in 0..p.len() {
                let (a, b) = ((p[i].0 * scale, p[i].1 * scale), (p[(i + 1) % p.len()].0 * scale, p[(i + 1) % p.len()].1 * scale));
                let (dx, dy) = ((b.0 - a.0).abs(), (b.1 - a.1).abs());
                if dy < 1e-3 && dx >= 1.0 && (a.1 - a.1.round()).abs() > 1e-2 {
                    out.push(format!("a level side at y {:.2}", a.1));
                }
                if dx < 1e-3 && dy >= 1.0 && (a.0 - a.0.round()).abs() > 1e-2 {
                    out.push(format!("an upright side at x {:.2}", a.0));
                }
            }
        }
    }
    out
}

/// Owner, Nov 29 2026 16:22 (walk r6, 06, 07, 15): "I don't like how the pilots are square... these square [Pilots],
/// it's not cool enough... I just hate these little eyes, not really cool. We should go back to the original one."
/// This rewrites walk r5's one-family check (every cast Pilot one silhouette, pixel for pixel): the cast wears its own
/// shapes again (briefcase, magnifier, rocket and the rest), and what stays from r5 is the crispness: every original,
/// at every size the app draws it and at @1x and @2x, is flat in one colour, its anti-aliased edge one pixel wide, its
/// straight sides and its resting eyes on whole pixels.
#[test]
fn every_pilot_of_the_cast_is_its_own_crisp_flat_silhouette_at_every_size() {
    for size in SIZES {
        for scale in SCALES {
            let mut seen: Vec<(&str, Vec<f32>)> = Vec::new();
            for (id, _) in CAST {
                let s: Still = still(&body::gallery(id).unwrap(), size);
                for dark in [false, true] {
                    let (ink, ground) = ink_of(id, dark);
                    let shot = shoot(&s.layers, &s.eyes, size, scale, ink, ground);
                    let bad = rough(&shot, ink, ground, false);
                    assert!(bad.is_empty(), "{id} at {size} px @{scale}x on {ground:06x}: {} problems, first {:?}", bad.len(), &bad[..bad.len().min(3)]);
                    if !dark {
                        // Its own shape: no two Pilots of the cast share a silhouette.
                        for (was, mask) in &seen {
                            let off = mask.iter().zip(&shot.shape).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
                            assert!(off > 0.5, "{id} at {size} px @{scale}x wears {was}'s silhouette");
                        }
                        seen.push((id, shot.shape));
                    }
                }
                let bad = off_grid(&s.layers, scale);
                assert!(bad.is_empty(), "{id} at {size} px @{scale}x: {} sides off the grid, first {:?}", bad.len(), &bad[..bad.len().min(3)]);
                // The resting eyes stand on whole pixels.
                for (x, y, w, h) in s.eyes {
                    for edge in [x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0] {
                        assert!((edge * scale - (edge * scale).round()).abs() < 1e-3, "{id} at {size} px: an eye edge at {edge}");
                    }
                }
            }
        }
    }
}

/// Walk r6 follow-up: the sidebar, DM header and Details draw the nine looks on the state engine
/// ([`super::bot_marks::as_body`]), so the outline the engine draws at rest is as crisp as the cast's: flat, its edge one
/// pixel wide, its straight sides and its resting eyes on whole pixels, at every size and at @1x and @2x.
#[test]
fn every_look_on_the_state_engine_is_crisp_at_every_size() {
    for d in super::bot_marks::BotDesign::ALL {
        let sw = palette::swatch(super::bot_alloc::OFFERED_COLOURS[d.index() % super::bot_alloc::OFFERED_COLOURS.len()]);
        for size in SIZES {
            for scale in SCALES {
                let s: Still = still(&super::bot_marks::as_body(d, size), size);
                for (ink, ground) in [(sw.ink_light, 0xffffff), (sw.ink_dark, 0x1c1c1e)] {
                    let bad = rough(&shoot(&s.layers, &s.eyes, size, scale, ink, ground), ink, ground, false);
                    assert!(bad.is_empty(), "{d:?} at {size} px @{scale}x on {ground:06x}: {} problems, first {:?}", bad.len(), &bad[..bad.len().min(3)]);
                }
                let bad = off_grid(&s.layers, scale);
                assert!(bad.is_empty(), "{d:?} at {size} px @{scale}x: {} sides off the grid, first {:?}", bad.len(), &bad[..bad.len().min(3)]);
                for (x, y, w, h) in s.eyes {
                    for edge in [x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0] {
                        assert!((edge * scale - (edge * scale).round()).abs() < 1e-3, "{d:?} at {size} px: an eye edge at {edge}");
                    }
                }
            }
        }
    }
}

/// The Pilot shapes render crisp: flat, the edge one pixel wide, the straight sides and the resting eyes on whole pixels, at every size and at @1x and @2x, light and dark.
#[test]
fn every_pilot_shape_is_crisp_at_every_size() {
    for s in super::shapes::Shape::ALL {
        let sw = palette::swatch(super::bot_alloc::OFFERED_COLOURS[s.index() % super::bot_alloc::OFFERED_COLOURS.len()]);
        for size in SIZES {
            for scale in SCALES {
                let st: Still = still(&super::shapes::as_body(s, size), size);
                for (ink, ground) in [(sw.ink_light, 0xffffff), (sw.ink_dark, 0x1c1c1e)] {
                    let bad = rough(&shoot(&st.layers, &st.eyes, size, scale, ink, ground), ink, ground, false);
                    assert!(bad.is_empty(), "{s:?} at {size} px @{scale}x on {ground:06x}: {} problems, first {:?}", bad.len(), &bad[..bad.len().min(3)]);
                }
                let bad = off_grid(&st.layers, scale);
                assert!(bad.is_empty(), "{s:?} at {size} px @{scale}x: {} sides off the grid, first {:?}", bad.len(), &bad[..bad.len().min(3)]);
                for (x, y, w, h) in st.eyes {
                    for edge in [x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0] {
                        assert!((edge * scale - (edge * scale).round()).abs() < 1e-3, "{s:?} at {size} px: an eye edge at {edge}");
                    }
                }
            }
        }
    }
}

/// Positive and negative controls for [`rough`] and [`off_grid`]: the briefcase passes; the same outline half a pixel
/// off the grid, with a shaded rim under it (the old extruded look), or a hairline sliver (a part too thin to draw
/// clean) fails.
#[test]
fn a_planted_rough_mark_fails_the_crisp_check() {
    let size = 24.0;
    let s = still(&body::gallery("briefcase").unwrap(), size);
    let (ink, ground) = ink_of("briefcase", false);
    let shot = |layers: &[(Vec<Vec<P>>, bool)]| shoot(layers, &s.eyes, size, 1.0, ink, ground);
    assert!(rough(&shot(&s.layers), ink, ground, false).is_empty(), "control: the briefcase is crisp");
    assert!(off_grid(&s.layers, 1.0).is_empty(), "control: the briefcase's sides are on the grid");
    let moved: Vec<(Vec<Vec<P>>, bool)> = s.layers.iter().map(|(p, f)| (p.iter().map(|q| q.iter().map(|v| (v.0 + 0.37, v.1 + 0.41)).collect()).collect(), *f)).collect();
    assert!(!off_grid(&moved, 1.0).is_empty(), "off the grid: soft straight sides");
    let mut rim: Vec<(Vec<Vec<P>>, bool)> = s.layers.iter().map(|(p, _)| (p.iter().map(|q| q.iter().map(|v| (v.0 + 0.6, v.1 + 0.6)).collect()).collect(), false)).collect();
    rim.extend(s.layers.iter().cloned());
    assert!(!rough(&shot(&rim), ink, ground, false).is_empty(), "a shaded rim: not flat");
    let sliver = vec![(vec![vec![(4.0, 4.3), (20.0, 4.3), (20.0, 4.9), (4.0, 4.9)]], true)];
    assert!(!rough(&shoot(&sliver, &[], size, 1.0, ink, ground), ink, ground, false).is_empty(), "a hairline: a fringe");
}

/// The house tile stays in the kit for whatever needs one, but no Pilot wears it by default (owner, walk r6: "We
/// should go back to the original one").
#[test]
fn no_pilot_of_the_cast_wears_the_house_tile() {
    for (id, _) in CAST {
        let s = still(&body::gallery(id).unwrap(), 28.0);
        let mine = shoot(&s.layers, &[], 28.0, 1.0, 0, 0xffffff).shape;
        let house = shoot(&[(vec![super::house::tile(28.0)], true)], &[], 28.0, 1.0, 0, 0xffffff).shape;
        let off = mine.iter().zip(&house).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(off > 0.5, "{id} draws as the house tile");
    }
}

/// Every Pilot's own colour reads on both grounds: 3:1 or more off white and the light grey, and off every dark ground.
#[test]
fn every_pilot_colour_reads_on_light_and_dark() {
    let contrast = |a: u32, b: u32| {
        let (x, y) = (palette::luminance(a) as f64, palette::luminance(b) as f64);
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    };
    let graphite = palette::swatch(palette::GRAPHITE);
    for (id, _) in CAST {
        for ground in [0xffffffu32, 0xf5f5f5] {
            let c = body::hue(graphite.ink_light, ground, 7, id);
            assert!(contrast(c, ground) >= 3.0, "{id}: {c:06x} on {ground:06x} is {:.2}", contrast(c, ground));
        }
        for ground in [0x121212u32, 0x141414, 0x1c1c1e, 0x262629] {
            let c = body::hue(graphite.ink_dark, ground, 7, id);
            assert!(contrast(c, ground) >= 3.0, "{id}: {c:06x} on {ground:06x} is {:.2}", contrast(c, ground));
        }
    }
}

/// One family, every Pilot its own face: the cast is exactly the house faces, no two alike in their eyes, and two
/// upright pills never stand close (that reads as a pause sign).
#[test]
fn every_pilot_wears_its_own_face() {
    use super::house::{Eye, FACES};
    assert_eq!(FACES.map(|f| f.0), CAST.map(|c| c.0), "a face for every Pilot of the cast, in its order");
    for (i, (a, fa)) in FACES.iter().enumerate() {
        assert!(fa.eye != Eye::Pill || fa.spacing >= 0.36, "{a}: upright pills set close");
        for (b, fb) in &FACES[i + 1..] {
            assert!((fa.eye, fa.spacing, fa.scale) != (fb.eye, fb.spacing, fb.scale), "{a} and {b} wear one face");
        }
    }
}

/// Owner, Nov 29 2026 17:13 (walk r6, 01, the onboarding look picker: robot, bot, bat, mushroom, acorn, bell, cat, fox,
/// hood): "the best pilots we had". They are the cast now, so they meet the same bar as the bodies: every design at
/// rest, at 16 to 46 px, @1x and @2x, in every offered colour's ink, draws its silhouette with a one pixel anti-aliased
/// edge and its straight sides on the grid.
#[test]
fn every_bot_design_is_crisp_at_every_size() {
    use super::bot_marks::{bot_px, BotDesign};
    for design in BotDesign::ALL {
        for size in SIZES {
            for scale in SCALES {
                for dark in [false, true] {
                    let sw = palette::swatch(super::bot_alloc::OFFERED_COLOURS[design.index() % super::bot_alloc::OFFERED_COLOURS.len()]);
                    let ink = sw.ink(if dark { crate::theme::Mode::Dark } else { crate::theme::Mode::Light });
                    let ground = if dark { 0x1c1c1e } else { 0xffffff };
                    let polys = bot_px(design, size, dark, sw);
                    let body: Vec<Vec<P>> = polys.iter().filter(|(_, c)| *c == ink).map(|(p, _)| p.clone()).collect();
                    assert!(!body.is_empty(), "{design:?}: the body draws in the swatch's ink");
                    let layers = vec![(body, true)];
                    let shot = shoot(&layers, &[], size, scale, ink, ground);
                    let bad = rough(&shot, ink, ground, false);
                    assert!(bad.is_empty(), "{design:?} at {size} px @{scale}x on {ground:06x}: {} problems, first {:?}", bad.len(), &bad[..bad.len().min(3)]);
                    let all: Vec<(Vec<Vec<P>>, bool)> = vec![(polys.into_iter().map(|(p, _)| p).collect(), true)];
                    let og = off_grid(&all, scale);
                    assert!(og.is_empty(), "{design:?} at {size} px @{scale}x: {} sides off the grid, first {:?}", og.len(), &og[..og.len().min(3)]);
                }
            }
        }
    }
}
