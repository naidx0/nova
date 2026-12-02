//! Draw your own Pilot (docs/pilot-states-plan.md slice 6): the strokes a person draws on a 100 by 100 pad become a
//! body definition (open-bot-avatar's v1 contract, [`super::body::validate`]).
//!
//! The strokes are read as one line round the shape, in the order drawn (lifting the pen and going on continues it),
//! closed back to its start. The line is resampled to even steps and smoothed, so a shaky hand still gives a clean
//! outline, then fitted into the middle of the box. The eyes go where the shape is widest and flat enough to hold them,
//! nearest the upper middle. Every definition this makes passes the validator, or the person is told in one line what
//! to change.

use super::body::{self, Eyes, EYE_W, P};

/// The pad's side in body units: a point is drawn at (0..100, 0..100).
pub const PAD: f32 = 100.0;
/// The outline's points after resampling, and the smoothing passes over them (a 1-2-1 kernel each).
const STEPS: usize = 64;
const SMOOTH_PASSES: usize = 3;
/// The square the outline is fitted into, inside the validator's 6..94 safe area with room for the curves.
const FIT: (f32, f32) = (12.0, 88.0);
/// The shortest line read as a shape, in pad units, and the narrowest fitted side that can still hold eyes.
const MIN_LENGTH: f32 = 40.0;
const MIN_SIDE: f32 = 20.0;
/// The eyes' preferred height in the shape (egg's 0.56), their spacing as a share of the span they sit on, and the
/// scales tried, largest first.
const EYE_HEIGHT: f32 = 0.55;
const EYE_SPREAD: f32 = 0.3;
const EYE_SPACING_MAX: f32 = 22.0;
const EYE_SCALES: [f32; 5] = [1.4, 1.2, 1.0, 0.8, 0.6];
/// The id a drawn body carries before its hash, so it never takes a gallery id.
pub const ID_PREFIX: &str = "drawn-";

/// What the person is told when the drawing cannot be a body yet.
pub const DRAW_MORE: &str = "Draw one line round the shape";
pub const TOO_THIN: &str = "Too thin to hold eyes: draw a fuller shape";
pub const NO_EYES: &str = "No room for the eyes: draw a fuller shape";

fn dist(a: P, b: P) -> f32 {
    ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt()
}

fn round1(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}

/// The strokes as one line: pad points in order, each at least half a unit from the last, clamped to the pad.
fn line(strokes: &[Vec<P>]) -> Vec<P> {
    let mut out: Vec<P> = Vec::new();
    for &(x, y) in strokes.iter().flatten() {
        if !(x.is_finite() && y.is_finite()) {
            continue;
        }
        let p = (x.clamp(0.0, PAD), y.clamp(0.0, PAD));
        if out.last().is_none_or(|&q| dist(q, p) >= 0.5) {
            out.push(p);
        }
    }
    out
}

/// The closed line through `pts` (back to the first point) at `n` even steps.
fn resample(pts: &[P], n: usize) -> Vec<P> {
    let m = pts.len();
    let seg = |k: usize| (pts[k % m], pts[(k + 1) % m]);
    let total: f32 = (0..m).map(|k| dist(seg(k).0, seg(k).1)).sum();
    let step = total / n as f32;
    let (mut k, mut start) = (0usize, 0.0f32);
    (0..n)
        .map(|i| {
            let at = i as f32 * step;
            while k + 1 < m && start + dist(seg(k).0, seg(k).1) < at {
                start += dist(seg(k).0, seg(k).1);
                k += 1;
            }
            let (a, b) = seg(k);
            let d = dist(a, b);
            let t = if d > 0.0 {
                ((at - start) / d).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
        })
        .collect()
}

/// One pass of the closed 1-2-1 kernel.
fn smooth(pts: &[P]) -> Vec<P> {
    let n = pts.len();
    (0..n)
        .map(|i| {
            let (a, b, c) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
            ((a.0 + 2.0 * b.0 + c.0) / 4.0, (a.1 + 2.0 * b.1 + c.1) / 4.0)
        })
        .collect()
}

/// The outline scaled (keeping its shape) so its longer side spans [`FIT`], centred in the box.
fn fit(pts: &[P]) -> Vec<P> {
    let (x0, y0, x1, y1) = body::bounds(&[pts.to_vec()]);
    let k = (FIT.1 - FIT.0) / (x1 - x0).max(y1 - y0).max(f32::EPSILON);
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    pts.iter()
        .map(|&(x, y)| (PAD / 2.0 + (x - cx) * k, PAD / 2.0 + (y - cy) * k))
        .collect()
}

/// The closed outline as a path of cubic curves through its points (Catmull-Rom), to a tenth of a unit.
fn path(pts: &[P]) -> String {
    let n = pts.len();
    let f = |v: f32| format!("{:.1}", round1(v));
    let at = |i: usize| pts[i % n];
    let mut d = format!("M{} {}", f(pts[0].0), f(pts[0].1));
    for i in 0..n {
        let (p0, p1, p2, p3) = (at(i + n - 1), at(i), at(i + 1), at(i + 2));
        let c1 = (p1.0 + (p2.0 - p0.0) / 6.0, p1.1 + (p2.1 - p0.1) / 6.0);
        let c2 = (p2.0 - (p3.0 - p1.0) / 6.0, p2.1 - (p3.1 - p1.1) / 6.0);
        d.push_str(&format!(
            "C{} {} {} {} {} {}",
            f(c1.0),
            f(c1.1),
            f(c2.0),
            f(c2.1),
            f(p2.0),
            f(p2.1)
        ));
    }
    d.push('Z');
    d
}

/// The widest stretch of fill on the line `y` (nonzero rule), as (left, right).
fn widest_span(polys: &[Vec<P>], y: f32) -> Option<(f32, f32)> {
    let mut xs: Vec<(f32, i32)> = polys
        .iter()
        .flat_map(|p| (0..p.len()).map(move |k| (p[(k + p.len() - 1) % p.len()], p[k])))
        .filter(|(a, b)| (a.1 <= y) != (b.1 <= y))
        .map(|(a, b)| {
            (
                a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0),
                if b.1 > a.1 { 1 } else { -1 },
            )
        })
        .collect();
    xs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut w, mut open, mut best) = (0, None::<f32>, None::<(f32, f32)>);
    for (x, d) in xs {
        let was = w != 0;
        w += d;
        match (was, w != 0) {
            (false, true) => open = Some(x),
            (true, false) => {
                if let Some(a) = open.take() {
                    if best.is_none_or(|(l, r)| x - a > r - l) {
                        best = Some((a, x));
                    }
                }
            }
            _ => {}
        }
    }
    best
}

/// Where the eyes go: on each line of the shape, the widest stretch of fill holds the largest pair it can; the place
/// with the largest pair wins, then the wider stretch, then the one nearer [`EYE_HEIGHT`] down the shape.
pub fn place_eyes(polys: &[Vec<P>]) -> Option<Eyes> {
    let (_, y0, _, y1) = body::bounds(polys);
    let target = y0 + EYE_HEIGHT * (y1 - y0);
    let mut best: Option<(f32, Eyes)> = None;
    let mut y = y0.ceil();
    while y <= y1 {
        if let Some((a, b)) = widest_span(polys, y) {
            let w = b - a;
            for scale in EYE_SCALES {
                let spacing =
                    round1((w * EYE_SPREAD).clamp(EYE_W * scale * 1.75 + 0.5, EYE_SPACING_MAX));
                let e = Eyes {
                    x: round1((a + b) / 2.0),
                    y,
                    spacing,
                    scale,
                };
                if body::eyes_inside(polys, &e) {
                    let score = scale * 100.0 + w * 0.5 - (y - target).abs() * 0.6;
                    if best.as_ref().is_none_or(|(s, _)| score > *s) {
                        best = Some((score, e));
                    }
                    break;
                }
            }
        }
        y += 1.0;
    }
    best.map(|(_, e)| e)
}

/// FNV-1a over the path, for the drawn body's id.
fn hash(s: &str) -> u32 {
    s.bytes().fold(0x811c_9dc5u32, |h, b| {
        (h ^ b as u32).wrapping_mul(0x0100_0193)
    })
}

/// The definition the strokes make, named `name` (trimmed to what the validator takes; "Drawn" when nothing is left),
/// or what to change, in one line.
pub fn definition(strokes: &[Vec<P>], name: &str) -> Result<String, String> {
    let pts = line(strokes);
    let length: f32 = pts.windows(2).map(|w| dist(w[0], w[1])).sum();
    if pts.len() < 3 || length < MIN_LENGTH {
        return Err(DRAW_MORE.into());
    }
    let mut outline = resample(&pts, STEPS);
    for _ in 0..SMOOTH_PASSES {
        outline = smooth(&outline);
    }
    let outline = fit(&outline);
    let (x0, y0, x1, y1) = body::bounds(std::slice::from_ref(&outline));
    if (x1 - x0).min(y1 - y0) < MIN_SIDE {
        return Err(TOO_THIN.into());
    }
    let d = path(&outline);
    let polys = body::parse(&d).map_err(|_| DRAW_MORE.to_string())?;
    if body::area(&polys) < 600.0 {
        return Err(TOO_THIN.into());
    }
    let eyes = place_eyes(&polys).ok_or_else(|| NO_EYES.to_string())?;
    let name: String = name
        .chars()
        .filter(|c| !c.is_control() && *c != '<' && *c != '>')
        .take(40)
        .collect();
    let name = if name.trim().is_empty() {
        "Drawn".to_string()
    } else {
        name.trim().to_string()
    };
    let def = serde_json::json!({
        "version": 1,
        "id": format!("{ID_PREFIX}{:08x}", hash(&d)),
        "name": name,
        "body": { "path": d },
        "eyes": { "x": eyes.x, "y": eyes.y, "spacing": eyes.spacing, "scale": eyes.scale },
    })
    .to_string();
    // The validator has the last word: a drawing it refuses is told as its first error.
    body::import(&def).map(|_| def)
}

/// The body the strokes make, for the live preview; `None` while the drawing cannot be one.
pub fn preview(strokes: &[Vec<P>]) -> Option<body::Body> {
    definition(strokes, "Drawn")
        .ok()
        .and_then(|d| body::validate(&d).ok())
}
