//! The Pilot shapes: twelve solid, soft silhouettes (no creatures), each about as tall as it is wide in the 0..100 box,
//! scaled to the same footprint and centred, so a row of them reads even. Even the polygons are playful: their corners
//! round and their sides puff out a little. The state engine poses a shape as it poses any body
//! ([`super::body::frame`]), a short pill eye pair its only feature, and a busy state wears a corner badge.

use super::body::{Body, Eyes, View};
use super::states::State;
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

type P = (f32, f32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shape {
    Circle,
    Squircle,
    Octagon,
    Leaf,
    Cloud,
    Blob,
    Hexagon,
    Heart,
    Diamond,
    Burst,
    Star,
    Flower,
}

/// The solid area every shape carries in the 0..100 box: a circle 86 across.
const SOLID: f32 = PI * 43.0 * 43.0;
/// The extent every shape is drawn toward, and none reaches past the most.
const EXTENT: f32 = 90.0;
const MAX_EXTENT: f32 = 96.0;
/// After the grid fit an outline keeps only the points it needs to stay within this many pixels of its curve.
const KEEP_PX: f32 = 0.04;
/// A curve this close to its extreme is drawn as the straight side there.
const FLAT_PX: f32 = 0.03;
/// The eye pair's spacing (centre to centre) and the resting eye, a short pill, in the box: two pixels wide or more at
/// 20 px ([`super::body`] hints it to whole pixels).
const SPACING: f32 = 26.0;
pub const EYE: P = (11.0, 17.0);

/// A shape before it is fitted: a sampled curve, or a polygon whose corners are rounded to radii (its own units).
enum Raw {
    Curve(Vec<P>),
    Poly(Vec<P>, Vec<f32>),
}

impl Shape {
    pub const ALL: [Shape; 12] = [
        Shape::Circle,
        Shape::Squircle,
        Shape::Octagon,
        Shape::Leaf,
        Shape::Cloud,
        Shape::Blob,
        Shape::Hexagon,
        Shape::Heart,
        Shape::Diamond,
        Shape::Burst,
        Shape::Star,
        Shape::Flower,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Shape::Circle => "circle",
            Shape::Squircle => "squircle",
            Shape::Octagon => "octagon",
            Shape::Leaf => "leaf",
            Shape::Cloud => "cloud",
            Shape::Blob => "blob",
            Shape::Hexagon => "hexagon",
            Shape::Heart => "heart",
            Shape::Diamond => "diamond",
            Shape::Burst => "burst",
            Shape::Star => "star",
            Shape::Flower => "flower",
        }
    }

    pub fn index(self) -> usize {
        Shape::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }

    fn raw(self) -> Raw {
        match self {
            Shape::Circle => Raw::Curve(polar(|_| 1.0)),
            // A continuous corner: the superellipse, sampled by angle so its flat runs are as smooth as its corners.
            Shape::Squircle => Raw::Curve(polar(|t| squircle(t, 4.5))),
            // The polygons are soft: round corners, sides puffed out at their middles.
            Shape::Octagon => Raw::Curve(polar(|t| soft_poly(t, 8, 0.0, 40.0, 0.03))),
            // A square with two opposite corners round: the square itself, softened.
            Shape::Leaf => Raw::Poly(vec![(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)], vec![46.0, 10.0, 46.0, 10.0]),
            // Taller and puffier than a weather cloud, so it fills the square as the hexagon does.
            Shape::Cloud => Raw::Curve(union(&[Prim::Disc((50.0, 32.0), 28.0), Prim::Disc((26.0, 60.0), 22.0), Prim::Disc((74.0, 60.0), 22.0), Prim::Rect((26.0, 60.0), (74.0, 82.0))], (50.0, 56.0))),
            // A pebble that fills the square: a soft square, gently uneven.
            Shape::Blob => Raw::Curve(polar(|t| squircle(t, 2.6) * (1.0 + 0.05 * (2.0 * t + 0.9).sin() + 0.03 * (3.0 * t).cos()))),
            Shape::Hexagon => Raw::Curve(polar(|t| soft_poly(t, 6, 0.0, 24.0, 0.04))),
            // Two round lobes over a soft point, the notch between them filleted so it stays clean at 20 px.
            Shape::Heart => Raw::Curve(outline_of(heart, (50.0, 58.0))),
            Shape::Diamond => Raw::Curve(polar(|t| soft_poly(t, 4, PI / 4.0, 5.0, 0.06)).into_iter().map(|(x, y)| (0.92 * x, y)).collect()),
            // A round seal of ten soft scallops.
            Shape::Burst => Raw::Curve(polar(|t| 1.0 + 0.075 * (10.0 * t + PI).cos())),
            // A chubby star: short, round points.
            Shape::Star => Raw::Poly(
                (0..10)
                    .map(|i| {
                        let r = if i % 2 == 0 { 1.0 } else { 0.62 };
                        let a = -PI / 2.0 + i as f32 * PI / 5.0;
                        (r * a.cos(), r * a.sin())
                    })
                    .collect(),
                (0..10).map(|i| if i % 2 == 0 { 0.22 } else { 0.16 }).collect(),
            ),
            // Five round petals: few enough to read at 20 px.
            Shape::Flower => {
                let mut prims: Vec<Prim> = (0..5)
                    .map(|i| {
                        let a = -PI / 2.0 + i as f32 * TAU / 5.0;
                        Prim::Disc((50.0 + 26.0 * a.cos(), 50.0 + 26.0 * a.sin()), 22.0)
                    })
                    .collect();
                prims.push(Prim::Disc((50.0, 50.0), 26.0));
                Raw::Curve(union(&prims, (50.0, 50.0)))
            }
        }
    }

    /// The outline in the 0..100 box: the same solid area as every other shape (no more than [`MAX_EXTENT`] across),
    /// its bounds centred.
    pub fn outline(self) -> Vec<P> {
        let pts = match self.raw() {
            Raw::Curve(p) => p,
            Raw::Poly(v, r) => rounded(&v, &r),
        };
        let fit = fit_of(&pts);
        pts.into_iter().map(|q| fit.apply(q)).collect()
    }

    /// [`Self::outline`] drawn at `size` px: a polygon's straight sides moved onto whole pixels before its corners are
    /// rounded (so a corner meets its sides without a step), a curve's exactly straight runs (the cloud's base) one side.
    fn outline_at(self, size: f32) -> Vec<P> {
        let px = size / 100.0;
        match self.raw() {
            Raw::Curve(p) => {
                let fit = fit_of(&p);
                let mut pts: Vec<P> = p.into_iter().map(|q| fit.apply(q)).map(|(x, y)| (x * px, y * px)).collect();
                // Whole pixels across and down, and each extreme drawn as the straight side it nearly is: moved onto the
                // grid together, all four sides land on whole pixels, and no near-flat chord is left to step.
                let (x0, y0, x1, y1) = bounds(&pts);
                let (w, h, c) = (x1 - x0, y1 - y0, 50.0 * px);
                let (sx, sy) = (w.round().max(1.0) / w, h.round().max(1.0) / h);
                pts.iter_mut().for_each(|q| *q = (c + (q.0 - c) * sx, c + (q.1 - c) * sy));
                let (x0, y0, x1, y1) = bounds(&pts);
                for q in &mut pts {
                    q.0 = if q.0 - x0 < FLAT_PX { x0 } else if x1 - q.0 < FLAT_PX { x1 } else { q.0 };
                    q.1 = if q.1 - y0 < FLAT_PX { y0 } else if y1 - q.1 < FLAT_PX { y1 } else { q.1 };
                }
                let n = pts.len();
                let flat = |a: P, b: P| (a.1 - b.1).abs() < 1e-4 || (a.0 - b.0).abs() < 1e-4;
                (0..n).filter(|&i| !(flat(pts[(i + n - 1) % n], pts[i]) && flat(pts[i], pts[(i + 1) % n]))).map(|i| (pts[i].0 / px, pts[i].1 / px)).collect()
            }
            Raw::Poly(v, r) => {
                let fit = fit_of(&rounded(&v, &r));
                let at: Vec<P> = v.iter().map(|&q| fit.apply(q)).map(|(x, y)| (x * px, y * px)).collect();
                let mut on = at.clone();
                let n = at.len();
                for i in 0..n {
                    let (j, a, b) = ((i + 1) % n, at[i], at[(i + 1) % n]);
                    let (dx, dy) = ((b.0 - a.0).abs(), (b.1 - a.1).abs());
                    if dy <= 0.02 * dx {
                        let y = ((a.1 + b.1) / 2.0).round();
                        (on[i].1, on[j].1) = (y, y);
                    } else if dx <= 0.02 * dy {
                        let x = ((a.0 + b.0) / 2.0).round();
                        (on[i].0, on[j].0) = (x, x);
                    }
                }
                let radii: Vec<f32> = r.iter().map(|r| r * fit.k * px).collect();
                rounded(&on, &radii).into_iter().map(|(x, y)| (x / px, y / px)).collect()
            }
        }
    }
}

/// How a raw outline lands in the box.
struct Fit {
    k: f32,
    c: P,
}

impl Fit {
    fn apply(&self, (x, y): P) -> P {
        (50.0 + (x - self.c.0) * self.k, 50.0 + (y - self.c.1) * self.k)
    }
}

/// Every shape fills the same square footprint, so a Pilot reads the same wherever it is placed. The scale is halfway (geometric mean) between the same solid area and the same extent ([`EXTENT`] across),
/// so the squares a row of them fill are near the same while a circle and a star still weigh the same as a square.
fn fit_of(pts: &[P]) -> Fit {
    let (x0, y0, x1, y1) = bounds(pts);
    let across = (x1 - x0).max(y1 - y0);
    let k = ((SOLID / area(pts)).sqrt() * (EXTENT / across)).sqrt().min(MAX_EXTENT / across);
    Fit { k, c: ((x0 + x1) / 2.0, (y0 + y1) / 2.0) }
}

const ID: &str = "shape-";

/// Whether `body` is a Pilot shape (posed by [`view`]), not a worn object body.
pub fn is_shape(body: &Body) -> bool {
    body.id.starts_with(ID)
}

/// `shape` as a body the state engine poses, drawn in its own box at `size` px with its straight sides on the pixel
/// grid (as [`super::bot_marks::as_body`]). Built once per shape and size.
pub fn as_body(shape: Shape, size: f32) -> Arc<Body> {
    type Cache = std::collections::HashMap<(usize, u32), Arc<Body>>;
    static CACHE: std::sync::Mutex<Option<Cache>> = std::sync::Mutex::new(None);
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let map = c.get_or_insert_with(Default::default);
    if map.len() >= 256 {
        map.clear();
    }
    map.entry((shape.index(), size.to_bits())).or_insert_with(|| Arc::new(body_of(shape, size))).clone()
}

fn body_of(shape: Shape, size: f32) -> Body {
    let k = size / 100.0;
    let mut px = vec![shape.outline_at(size).into_iter().map(|(x, y)| (x * k, y * k)).collect::<Vec<P>>()];
    let (dx, dy) = super::body::snap(&mut px);
    // Cheap to draw: a few dozen points a frame, not hundreds.
    let polys: Vec<Vec<P>> = px.into_iter().map(|p| simplify(&p, KEEP_PX).into_iter().map(|(x, y)| (x / k, y / k)).collect()).collect();
    // The eyes on the solid's centroid, which keeps a heart's below its notch.
    let (cx, cy) = centroid(&shape.outline());
    let eyes = Eyes { x: cx + dx / k, y: cy + dy / k, spacing: SPACING, scale: 1.0 };
    Body { id: format!("{ID}{}", shape.name()), name: shape.name().to_string(), path: format!("shape:{}@{size}", shape.name()), eyes, polys, own_box: true, eye: Some(EYE) }
}

/// Whether a shape in `state` moves: only while it is busy (a badge's dot, or the eyes reading, writing or searching).
/// Idle, done, waiting, asleep, an error and handing off hold still and ask for no frames.
pub fn animates(state: State) -> bool {
    matches!(state, State::Thinking | State::Working | State::Searching | State::Reading | State::Writing)
}

/// A shape's view of `state` at `t_ms` (as [`super::body::view`]), the body whole and the same size in every state: the
/// state's eyes, and its mark as a corner badge ([`super::notes::badge`]): the thinking dots, the loading dot, the Z, the
/// exclamation mark, the arrow. One thing moves at most (the badge's dot while thinking or loading, else the eyes); a
/// state that does not move is the same at every moment.
pub fn view(state: State, t_ms: f32, phase_ms: f32, reduced: bool) -> View {
    use super::notes::Badge;
    let still = !animates(state);
    let mut v = super::body::view(state, if still { 0.0 } else { t_ms }, phase_ms, reduced || still, None);
    (v.dots, v.bang, v.zz, v.pass, v.ribbons, v.cage, v.sweep) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    v.badge = match state {
        State::Thinking => Some(Badge::Dots),
        State::Working => Some(Badge::Orbit),
        State::Asleep => Some(Badge::Z),
        State::Error => Some(Badge::Bang),
        State::HandingOff => Some(Badge::Arrow),
        _ => None,
    };
    // With a badge the eyes hold a glance up at it, so only the badge moves.
    if v.badge.is_some() && state != State::Asleep {
        (v.yaw, v.pitch, v.look) = (super::body::REST_YAW, super::body::REST_PITCH, (0.55, -0.6));
    }
    v
}

/// [`view`] blending from `from` into `to` since `since_ms`, as [`super::body::view_blended`].
pub fn view_blended(from: State, to: State, since_ms: f32, t_ms: f32, phase_ms: f32, reduced: bool) -> View {
    use super::states::{smoothstep, BLEND_MS};
    let target = view(to, t_ms, phase_ms, reduced);
    let k = (t_ms - since_ms) / BLEND_MS;
    if reduced || from == to || k >= 1.0 {
        return target;
    }
    view(from, t_ms, phase_ms, reduced).lerp(&target, smoothstep(k))
}

/// What a live shape asks the window for: nothing, every frame while a state change blends in, or a decorative frame
/// while its state moves. Cheap at rest: an idle or done Pilot costs no frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frames {
    None,
    Blend,
    Decorative,
}

pub fn frames(state: State, reduced: bool, blending: bool) -> Frames {
    if reduced {
        Frames::None
    } else if blending {
        Frames::Blend
    } else if animates(state) {
        Frames::Decorative
    } else {
        Frames::None
    }
}

/// Points sampled round a whole turn: dense enough that no chord of a curve is 0.4 px long at 46 px, so the grid fit
/// ([`super::body::snap`]) moves only the true straight sides.
const N: usize = 720;

fn polar(r: impl Fn(f32) -> f32) -> Vec<P> {
    (0..N)
        .map(|i| {
            let t = i as f32 / N as f32 * TAU;
            (r(t) * t.cos(), r(t) * t.sin())
        })
        .collect()
}

/// The radius of the superellipse |x|^n + |y|^n = 1 at angle `t`.
fn squircle(t: f32, n: f32) -> f32 {
    (t.cos().abs().powf(n) + t.sin().abs().powf(n)).powf(-1.0 / n)
}

/// The radius at angle `t` of a soft regular polygon of `n` sides, one side's normal at `face`: its corners round (the
/// `p`-norm of the distances to its sides; a lower `p` is rounder) and each side puffed out by `puff` at its middle.
fn soft_poly(t: f32, n: usize, face: f32, p: f32, puff: f32) -> f32 {
    let reach: f32 = (0..n).map(|k| (t - face - k as f32 * TAU / n as f32).cos().max(0.0).powf(p)).sum();
    reach.powf(-1.0 / p) * (1.0 + puff * (1.0 + (n as f32 * (t - face)).cos()) / 2.0)
}

/// The heart's signed distance at `q`: a square turned on its corner with a round lobe on each upper side, its lower
/// point rounded and the lobes blended into the square, so the notch is a soft dip, not a crease.
fn heart(q: P) -> f32 {
    const C: P = (50.0, 60.0);
    const HALF: f32 = 25.0;
    const POINT: f32 = 7.0;
    const BLEND: f32 = 9.0;
    let (x, y) = (q.0 - C.0, q.1 - C.1);
    let (u, v) = ((x + y) * std::f32::consts::FRAC_1_SQRT_2, (y - x) * std::f32::consts::FRAC_1_SQRT_2);
    let (du, dv) = (u.abs() - (HALF - POINT), v.abs() - (HALF - POINT));
    let square = du.max(0.0).hypot(dv.max(0.0)) + du.max(dv).min(0.0) - POINT;
    let lobe = |cx: f32| (q.0 - cx).hypot(q.1 - (C.1 - HALF * std::f32::consts::FRAC_1_SQRT_2)) - HALF;
    let off = HALF * std::f32::consts::FRAC_1_SQRT_2;
    let lobes = lobe(C.0 - off).min(lobe(C.0 + off));
    let k = (BLEND - (square - lobes).abs()).max(0.0) / BLEND;
    square.min(lobes) - k * k * BLEND / 4.0
}

/// The outline of the solid where `inside` is negative, round every ray from `c` (each leaves it once): the ray's far
/// crossing, found by stepping in from outside and then halving.
fn outline_of(inside: impl Fn(P) -> f32, c: P) -> Vec<P> {
    let n = N * 2;
    (0..n)
        .map(|i| {
            let t = i as f32 / n as f32 * TAU;
            let at = |r: f32| (c.0 + r * t.cos(), c.1 + r * t.sin());
            let mut r = 80.0;
            while r > 0.0 && inside(at(r)) > 0.0 {
                r -= 0.5;
            }
            let (mut lo, mut hi) = (r.max(0.0), r + 0.5);
            for _ in 0..24 {
                let mid = (lo + hi) / 2.0;
                if inside(at(mid)) > 0.0 { hi = mid } else { lo = mid }
            }
            at(lo)
        })
        .collect()
}

/// A polygon with each corner `i` rounded to radius `radii[i]` (no more than its sides allow), convex or not, its arcs
/// as finely stepped as a whole turn of [`N`].
fn rounded(pts: &[P], radii: &[f32]) -> Vec<P> {
    let n = pts.len();
    let mut out = Vec::new();
    for i in 0..n {
        let (a, v, b) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
        let (la, lb) = ((a.0 - v.0).hypot(a.1 - v.1), (b.0 - v.0).hypot(b.1 - v.1));
        let (u1, u2) = (((a.0 - v.0) / la, (a.1 - v.1) / la), ((b.0 - v.0) / lb, (b.1 - v.1) / lb));
        let half = (u1.0 * u2.0 + u1.1 * u2.1).clamp(-1.0, 1.0).acos() / 2.0;
        let d = (radii[i] / half.tan()).min(la / 2.0).min(lb / 2.0);
        let r = d * half.tan();
        let (t1, t2) = ((v.0 + u1.0 * d, v.1 + u1.1 * d), (v.0 + u2.0 * d, v.1 + u2.1 * d));
        let bis = (u1.0 + u2.0, u1.1 + u2.1);
        let bl = bis.0.hypot(bis.1);
        let c = (v.0 + bis.0 / bl * r / half.sin(), v.1 + bis.1 / bl * r / half.sin());
        let (a1, a2) = ((t1.1 - c.1).atan2(t1.0 - c.0), (t2.1 - c.1).atan2(t2.0 - c.0));
        let mut sweep = a2 - a1;
        while sweep > PI {
            sweep -= TAU;
        }
        while sweep < -PI {
            sweep += TAU;
        }
        let steps = ((sweep.abs() * N as f32 / TAU).ceil() as usize).max(2);
        for s in 0..=steps {
            let a = a1 + sweep * s as f32 / steps as f32;
            let q = (c.0 + r * a.cos(), c.1 + r * a.sin());
            if out.last().is_none_or(|l: &P| (l.0 - q.0).hypot(l.1 - q.1) > 1e-4) {
                out.push(q);
            }
        }
    }
    out
}

enum Prim {
    Disc(P, f32),
    /// An axis-aligned rectangle, its corners.
    Rect(P, P),
}

/// The far edge of `prim` along the ray from `c` at angle `t`, if the ray meets it.
fn reach(prim: &Prim, c: P, t: f32) -> Option<f32> {
    let d = (t.cos(), t.sin());
    match *prim {
        Prim::Disc(q, r) => {
            let (ox, oy) = (q.0 - c.0, q.1 - c.1);
            let along = ox * d.0 + oy * d.1;
            let disc = r * r - (ox * ox + oy * oy) + along * along;
            (disc >= 0.0).then(|| along + disc.sqrt()).filter(|f| *f > 0.0)
        }
        Prim::Rect(a, b) => {
            let (mut lo, mut hi) = (f32::NEG_INFINITY, f32::INFINITY);
            for (o, dd, mn, mx) in [(c.0, d.0, a.0, b.0), (c.1, d.1, a.1, b.1)] {
                if dd.abs() < 1e-6 {
                    if o < mn || o > mx {
                        return None;
                    }
                } else {
                    let (t0, t1) = ((mn - o) / dd, (mx - o) / dd);
                    lo = lo.max(t0.min(t1));
                    hi = hi.min(t0.max(t1));
                }
            }
            (hi >= lo.max(0.0)).then_some(hi)
        }
    }
}

/// The outline of a union of discs and rectangles that every ray from `c` leaves once.
fn union(prims: &[Prim], c: P) -> Vec<P> {
    let n = N * 2;
    (0..n)
        .filter_map(|i| {
            let t = i as f32 / n as f32 * TAU;
            let r = prims.iter().filter_map(|p| reach(p, c, t)).fold(0.0, f32::max);
            (r > 0.0).then(|| (c.0 + r * t.cos(), c.1 + r * t.sin()))
        })
        .collect()
}

/// A closed outline with only the points it needs to stay within `tol` of the original (Ramer, Douglas, Peucker), split
/// at its first point and the point farthest from it.
fn simplify(pts: &[P], tol: f32) -> Vec<P> {
    fn off(p: P, a: P, b: P) -> f32 {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = dx.hypot(dy);
        if len < 1e-6 {
            return (p.0 - a.0).hypot(p.1 - a.1);
        }
        ((p.0 - a.0) * dy - (p.1 - a.1) * dx).abs() / len
    }
    fn run(pts: &[P], tol: f32, keep: &mut Vec<bool>, from: usize, to: usize) {
        let (mut far, mut at) = (0.0, from);
        for i in from + 1..to {
            let d = off(pts[i], pts[from], pts[to]);
            if d > far {
                (far, at) = (d, i);
            }
        }
        if far > tol {
            keep[at] = true;
            run(pts, tol, keep, from, at);
            run(pts, tol, keep, at, to);
        }
    }
    if pts.len() < 4 {
        return pts.to_vec();
    }
    let split = (1..pts.len()).max_by(|&a, &b| (pts[a].0 - pts[0].0).hypot(pts[a].1 - pts[0].1).total_cmp(&(pts[b].0 - pts[0].0).hypot(pts[b].1 - pts[0].1))).unwrap_or(1);
    let mut ring = pts.to_vec();
    ring.push(pts[0]);
    let mut keep = vec![false; ring.len()];
    (keep[0], keep[split]) = (true, true);
    run(&ring, tol, &mut keep, 0, split);
    run(&ring, tol, &mut keep, split, ring.len() - 1);
    // A chord across a curve's flattest run would read as a straight side to the grid fit and be moved onto a pixel,
    // leaving a step: that run keeps every point.
    let kept: Vec<usize> = (0..ring.len()).filter(|&i| keep[i]).collect();
    for w in kept.windows(2) {
        let (a, b) = (ring[w[0]], ring[w[1]]);
        let (dx, dy) = ((b.0 - a.0).abs(), (b.1 - a.1).abs());
        let straight = (dx >= 0.4 && dy <= super::body::STRAIGHT * dx) || (dy >= 0.4 && dx <= super::body::STRAIGHT * dy);
        if straight && (w[0] + 1..w[1]).any(|i| off(ring[i], a, b) > 1e-3) {
            keep[w[0]..w[1]].iter_mut().for_each(|k| *k = true);
        }
    }
    pts.iter().zip(&keep).filter(|(_, k)| **k).map(|(p, _)| *p).collect()
}

fn bounds(pts: &[P]) -> (f32, f32, f32, f32) {
    pts.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |(a, b, c, d), p| (a.min(p.0), b.min(p.1), c.max(p.0), d.max(p.1)))
}

fn area(pts: &[P]) -> f32 {
    let n = pts.len();
    (0..n).map(|i| pts[i].0 * pts[(i + 1) % n].1 - pts[(i + 1) % n].0 * pts[i].1).sum::<f32>().abs() / 2.0
}

fn centroid(pts: &[P]) -> P {
    let n = pts.len();
    let (mut a, mut cx, mut cy) = (0.0, 0.0, 0.0);
    for i in 0..n {
        let (p, q) = (pts[i], pts[(i + 1) % n]);
        let cross = p.0 * q.1 - q.0 * p.1;
        a += cross;
        cx += (p.0 + q.0) * cross;
        cy += (p.1 + q.1) * cross;
    }
    (cx / (3.0 * a), cy / (3.0 * a))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every shape fills the same square footprint (r1's capsule, pebble and cloud were wider than tall and read smaller
    /// in a row). Every shape is centred in
    /// the box, about as tall as it is wide, its square within a few units of every other's, and its solid within a
    /// quarter of the others'. The planted controls: r1's capsule (100 by 64) and a circle drawn half the size.
    #[test]
    fn every_shape_fills_the_same_square_footprint() {
        let fills = |o: &[P]| {
            let (x0, y0, x1, y1) = bounds(o);
            let (w, h) = (x1 - x0, y1 - y0);
            w.min(h) / w.max(h) >= 0.8 && (EXTENT - 8.0..=MAX_EXTENT + 0.01).contains(&w.max(h)) && (area(o) / SOLID - 1.0).abs() <= 0.25
        };
        for s in Shape::ALL {
            let o = s.outline();
            let (x0, y0, x1, y1) = bounds(&o);
            assert!(x0 >= 1.0 && y0 >= 1.0 && x1 <= 99.0 && y1 <= 99.0, "{s:?} leaves the box: {x0} {y0} {x1} {y1}");
            assert!(((x0 + x1) / 2.0 - 50.0).abs() < 0.01 && ((y0 + y1) / 2.0 - 50.0).abs() < 0.01, "{s:?} off centre");
            assert!(fills(&o), "{s:?} does not fill the square: {} by {}, solid {:.2} of the others'", x1 - x0, y1 - y0, area(&o) / SOLID);
        }
        let raw = rounded(&[(0.0, 0.0), (100.0, 0.0), (100.0, 64.0), (0.0, 64.0)], &[32.0; 4]);
        let fit = fit_of(&raw);
        let capsule: Vec<P> = raw.into_iter().map(|q| fit.apply(q)).collect();
        assert!(!fills(&capsule), "control: r1's capsule is caught");
        let small: Vec<P> = Shape::Circle.outline().into_iter().map(|(x, y)| (50.0 + (x - 50.0) / 2.0, 50.0 + (y - 50.0) / 2.0)).collect();
        assert!(!fills(&small), "control: a circle half the size is caught");
    }

    /// Cheap to draw: an outline a frame submits is a few dozen points at every size. The planted control: the outline before it is simplified.
    #[test]
    fn a_shapes_outline_is_a_few_dozen_points() {
        const MOST: usize = 160;
        for s in Shape::ALL {
            for size in [16.0, 20.0, 28.0, 46.0, 56.0] {
                let n = as_body(s, size).polys.iter().map(Vec::len).sum::<usize>();
                assert!(n <= MOST, "{s:?} at {size} px draws {n} points");
            }
        }
        assert!(Shape::Circle.outline_at(28.0).len() > MOST, "control: the unsimplified circle is caught");
    }

    /// The eyes stay at least two pixels wide at 20 px, the size the coordinator's r1 verdict found them gone at.
    #[test]
    fn a_shapes_resting_eyes_are_two_pixels_wide_or_more_at_20_px() {
        for s in Shape::ALL {
            let b = as_body(s, 20.0);
            let still = super::super::body::frame(&super::super::body::volume(&b, 20.0), &View::REST);
            for (_, _, w, h) in still.eyes {
                assert!(w >= 2.0 - 1e-3 && h >= w, "{s:?} at 20 px: an eye {w} by {h}");
            }
        }
    }

    fn runtime_states() -> Vec<State> {
        State::ALL.iter().chain(State::OWN.iter()).copied().collect()
    }

    fn layer_bounds(st: &super::super::body::Still) -> (f32, f32, f32, f32) {
        bounds(&st.layers.iter().flat_map(|l| l.0.iter().flatten().copied()).collect::<Vec<P>>())
    }

    /// A Pilot never changes size when its state changes: the shape's bounds are the same in every runtime state, at
    /// every moment, at 20, 28 and 40 px. The planted control: the engine's own asleep, where the body draws back.
    #[test]
    fn a_shape_is_the_same_size_in_every_state() {
        use super::super::body::{frame, volume};
        for s in Shape::ALL {
            for size in [20.0, 28.0, 40.0] {
                let vol = volume(&as_body(s, size), size);
                let rest = layer_bounds(&frame(&vol, &View::REST));
                for state in runtime_states() {
                    for t in [0.0, 250.0, 900.0, 2170.0, 4100.0] {
                        let b = layer_bounds(&frame(&vol, &view(state, t, 0.0, false)));
                        let same = [(b.0, rest.0), (b.1, rest.1), (b.2, rest.2), (b.3, rest.3)].iter().all(|(x, y)| (x - y).abs() < 1e-3);
                        assert!(same, "{s:?} at {size} px {} at {t} ms: {b:?}, at rest {rest:?}", state.name());
                    }
                }
            }
        }
        let vol = volume(&as_body(Shape::Circle, 28.0), 28.0);
        let asleep = layer_bounds(&frame(&vol, &super::super::body::view(State::Asleep, 0.0, 0.0, false, None)));
        assert_ne!(asleep, layer_bounds(&frame(&vol, &View::REST)), "control: the engine's own asleep is caught");
    }

    /// A state's mark is a corner badge: the thinking dots, the loading dot, a Z, an exclamation mark, an arrow, on a
    /// disc of the surface that overhangs the frame by two pixels at most. A state that does not move is the same at
    /// every moment. The planted control: the loading dot does move.
    #[test]
    fn each_state_wears_its_badge_in_the_corner() {
        use super::super::body::{frame, volume};
        let want = [(State::Thinking, 3), (State::Working, 1), (State::Asleep, 1), (State::Error, 2), (State::HandingOff, 1), (State::Idle, 0), (State::Done, 0)];
        for s in Shape::ALL {
            for size in [20.0, 28.0, 40.0] {
                let vol = volume(&as_body(s, size), size);
                for (state, marks) in want {
                    let st = frame(&vol, &view(state, 300.0, 0.0, false));
                    assert_eq!(st.marks.len(), marks, "{s:?} at {size} px {}", state.name());
                    assert_eq!(st.ground.len(), usize::from(marks > 0), "{s:?} at {size} px {}: the badge's ground", state.name());
                    let near = |p: &P| p.0 >= -1e-3 && p.1 >= -2.0 - 1e-3 && p.0 <= size + 2.0 + 1e-3 && p.1 <= size;
                    assert!(st.ground.iter().chain(&st.marks).flatten().all(near), "{s:?} at {size} px {}: the badge overhangs more than 2 px", state.name());
                }
                for state in runtime_states().into_iter().filter(|s| !animates(*s)) {
                    let (a, b) = (frame(&vol, &view(state, 0.0, 0.0, false)), frame(&vol, &view(state, 5000.0, 0.0, false)));
                    assert!(a.marks == b.marks && a.eyes == b.eyes, "{s:?} at {size} px {} moves", state.name());
                }
            }
        }
        let vol = volume(&as_body(Shape::Circle, 28.0), 28.0);
        let (a, b) = (frame(&vol, &view(State::Working, 0.0, 0.0, false)), frame(&vol, &view(State::Working, 500.0, 0.0, false)));
        assert_ne!(a.marks, b.marks, "control: the loading dot moves");
    }

    /// Cheap at rest, calm when busy: an idle or done mark asks for no frames, nor does any state that holds still, nor any under reduced motion; a state
    /// change asks for frames only while it blends. The planted control: thinking asks for decorative frames.
    #[test]
    fn an_idle_or_done_mark_asks_for_no_frames() {
        for state in [State::Idle, State::Done, State::Waiting, State::Asleep, State::Error, State::HandingOff] {
            assert_eq!(frames(state, false, false), Frames::None, "{} asks for frames", state.name());
        }
        for state in runtime_states() {
            assert_eq!(frames(state, true, false), Frames::None, "{} under reduced motion", state.name());
            assert_eq!(frames(state, true, true), Frames::None, "{} blending under reduced motion", state.name());
        }
        assert_eq!(frames(State::Done, false, true), Frames::Blend, "a change into done blends");
        assert_eq!(frames(State::Thinking, false, false), Frames::Decorative, "control: thinking moves");
    }
}
