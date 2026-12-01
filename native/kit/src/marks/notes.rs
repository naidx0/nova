//! Notes a Pilot makes beside itself in the states of our own (docs/pilot-states-plan.md slice 7): the Zz of a Pilot
//! asleep until its routine's time, and the arrow of a Pilot handing work to another. Open-bot-avatar has neither; they
//! follow its marks (flat shapes in the face's ink, at rest at clock 0, which is what reduced motion holds).
//!
//! The body makes room for them: asleep it draws down toward the bottom left and the Zs rise out of the top right;
//! handing off it draws toward the left and the arrow slides out on the right. Everything stays inside the frame.

use super::body::P;
use std::f32::consts::PI;

/// How far the body draws back to make room for a note, as a share of its size.
pub const ROOM: f32 = 0.74;
/// Where it draws back toward (shares of the frame): asleep the bottom left, handing off the middle of the left side.
pub const ASLEEP_ANCHOR: P = (0.06, 0.96);
pub const PASS_ANCHOR: P = (0.04, 0.55);

/// The Zs: one rises every ASLEEP_S / 3, from low beside the body's shoulder up to the frame's top right corner,
/// growing in and then shrinking away, so two or three show at once, the higher the larger.
pub const ASLEEP_S: f32 = 3.0;
const Z_FROM: P = (0.6, 0.6);
const Z_TO: P = (0.92, 0.08);
const Z_SIZE: (f32, f32) = (0.08, 0.17);
/// A Z's stroke as a share of its height, never under this many frame units (a sidebar face is ~26).
const Z_STROKE: f32 = 0.22;
const MIN_STROKE: f32 = 1.4;

/// The arrow: slides out from beside the body to the right edge every PASS_S, growing in and shrinking away.
pub const PASS_S: f32 = 1.6;
const ARROW_FROM: f32 = 0.7;
const ARROW_TO: f32 = 0.86;
const ARROW_Y: f32 = 0.55;
const ARROW_LEN: f32 = 0.24;

/// Held in a list row ([`super::body::frame_held`]) the body keeps its square and a note is a badge off its top right
/// corner: the Zs rise from the corner up and out of the frame, smaller; the arrow slides out past the right side at the
/// corner's height, its tip held this far out (shares of the frame).
const Z_HELD: (P, P) = ((1.02, 0.1), (1.1, -0.12));
const Z_HELD_SIZE: (f32, f32) = (0.12, 0.2);
const ARROW_HELD: (f32, f32, f32, f32) = (1.08, 1.16, 0.08, 0.16);
const ARROW_HELD_TIP: f32 = 1.2;

/// Below this many units a note grows by up to this share (all of it from 24 down) so it reads in a sidebar row.
const SMALL: (f32, f32) = (40.0, 0.35);

fn boost(size: f32) -> f32 {
    1.0 + SMALL.1 * ((SMALL.0 - size) / 16.0).clamp(0.0, 1.0)
}

/// A Z `h` tall about `c`, its stroke `t`: one outline, top bar, diagonal, bottom bar.
pub fn z(c: P, h: f32, t: f32) -> Vec<P> {
    let w = 0.82 * h;
    let (x0, y0) = (c.0 - w / 2.0, c.1 - h / 2.0);
    // The diagonal meets the bars a stroke in from their ends, along its own slope.
    let d = t * (w.hypot(h - 2.0 * t)) / (h - 2.0 * t);
    [(0.0, 0.0), (w, 0.0), (w, t), (d, h - t), (w, h - t), (w, h), (0.0, h), (0.0, h - t), (w - d, t), (0.0, t)]
        .into_iter()
        .map(|(x, y)| (x0 + x, y0 + y))
        .collect()
}

/// An arrow pointing right, `len` long about `c`, its shaft `t` thick and its head twice the shaft's width each way.
pub fn arrow(c: P, len: f32, t: f32) -> Vec<P> {
    let head = (len * 0.42).max(2.2 * t);
    let (x0, x1, y) = (c.0 - len / 2.0, c.0 + len / 2.0, c.1);
    let (hw, sw) = (1.15 * t, t / 2.0);
    vec![(x0, y - sw), (x1 - head, y - sw), (x1 - head, y - hw - sw), (x1, y), (x1 - head, y + hw + sw), (x1 - head, y + sw), (x0, y + sw)]
}

/// How far a note has grown over its life `p` (0..1): in over the first quarter, held, then quickly out at the end, so
/// the Zs read small to large as they rise.
fn life(p: f32) -> f32 {
    let e = super::states::smoothstep;
    e(p / 0.25) * e((1.0 - p) / 0.12)
}

/// The Zs of a Pilot asleep `weight` (0..1) at `clock` seconds, in a `size` unit frame.
pub fn zs(size: f32, weight: f32, clock: f32) -> Vec<Vec<P>> {
    rising(size, weight, clock, (Z_FROM, Z_TO), Z_SIZE)
}

/// [`zs`] held in a list row: a badge rising off the frame's top right corner.
pub fn zs_held(size: f32, weight: f32, clock: f32) -> Vec<Vec<P>> {
    rising(size, weight, clock, Z_HELD, Z_HELD_SIZE)
}

/// Zs rising `from` `to` (shares of the frame), growing between `grow` (shares of the frame).
fn rising(size: f32, weight: f32, clock: f32, (from, to): (P, P), grow: (f32, f32)) -> Vec<Vec<P>> {
    let w = super::states::smoothstep(weight);
    if w <= 0.0 {
        return Vec::new();
    }
    let b = boost(size);
    (0..3)
        .filter_map(|i| {
            // At clock 0 the three are a third of a life apart: the rest shows two.
            let p = (clock / ASLEEP_S + i as f32 / 3.0 + 0.15).rem_euclid(1.0);
            let k = life(p) * w;
            if k <= 0.01 {
                return None;
            }
            let at = (from.0 + (to.0 - from.0) * p, from.1 + (to.1 - from.1) * p);
            // A little sway as it rises.
            let x = at.0 + 0.025 * (PI * 2.0 * p).sin();
            let h = (grow.0 + (grow.1 - grow.0) * p) * size * b.min(1.2) * k;
            let t = (Z_STROKE * h).max(MIN_STROKE * k);
            Some(z((x * size, at.1 * size), h, t.min(h / 3.0)))
        })
        .collect()
}

/// The arrow of a Pilot handing off `weight` (0..1) at `clock` seconds, in a `size` unit frame.
pub fn pass(size: f32, weight: f32, clock: f32) -> Vec<Vec<P>> {
    leaving(size, weight, clock, (ARROW_FROM, ARROW_TO, ARROW_Y, ARROW_LEN), 1.0)
}

/// [`pass`] held in a list row: a badge sliding out past the frame's top right corner.
pub fn pass_held(size: f32, weight: f32, clock: f32) -> Vec<Vec<P>> {
    leaving(size, weight, clock, ARROW_HELD, ARROW_HELD_TIP)
}

/// An arrow sliding from `from` to `to` at `y`, `len` long (shares of the frame), its tip held inside `tip`.
fn leaving(size: f32, weight: f32, clock: f32, (from, to, y, len): (f32, f32, f32, f32), tip: f32) -> Vec<Vec<P>> {
    let w = super::states::smoothstep(weight);
    if w <= 0.0 {
        return Vec::new();
    }
    // At clock 0 the arrow is half way out, which is what reduced motion holds.
    let p = (clock / PASS_S + 0.5).rem_euclid(1.0);
    let k = life(p) * w;
    if k <= 0.01 {
        return Vec::new();
    }
    let b = boost(size).min(1.2);
    let long = len * size * b * k;
    let x = (from + (to - from) * super::states::smoothstep(p)) * size;
    let x = x.min(tip * size - long / 2.0);
    vec![arrow((x, y * size), long, (0.075 * size * b * k).max(MIN_STROKE * k))]
}

/// The breath of a Pilot asleep at `clock`: -1..1, slow.
pub fn breath(clock: f32) -> f32 {
    (2.0 * PI * clock / ASLEEP_S).sin()
}

/// The nudge of a Pilot handing off at `clock`: 0..1, a lean toward the arrow as it leaves.
pub fn nudge(clock: f32) -> f32 {
    let p = (clock / PASS_S + 0.5).rem_euclid(1.0);
    (PI * p).sin()
}


/// A Pilot shape's state badge: the thinking dots, the loading dot, the Z of asleep, an error's exclamation mark, the
/// arrow of handing off. It sits on a disc of the surface in the frame's top right corner, overhanging it a little, so the
/// shape stays whole and the same size in every state and is still what reads first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    Dots,
    Orbit,
    Z,
    Bang,
    Arrow,
}

/// The badge's disc as a share of the frame, never under this many px.
const BADGE: f32 = 0.3;
const BADGE_MIN: f32 = 6.0;
/// The surface ring round the badge's marks, px.
const RING: f32 = 1.0;
/// How far the badge, its ring and all, may overhang the frame, px.
const OVERHANG: f32 = 2.0;
/// One hop of the thinking dots and one turn of the loading dot, seconds.
pub const HOP_S: f32 = 1.2;
pub const ORBIT_S: f32 = 1.6;

fn disc(c: P, r: f32) -> Vec<P> {
    (0..24).map(|i| (i as f32 / 24.0 * 2.0 * PI).sin_cos()).map(|(s, k)| (c.0 + r * k, c.1 + r * s)).collect()
}

/// Where a badge sits in a `size` px frame: its centre and its width.
pub fn badge_at(size: f32) -> (P, f32) {
    let b = (BADGE * size).max(BADGE_MIN);
    let o = (OVERHANG - RING).min(0.08 * size);
    ((size - b / 2.0 + o, b / 2.0 - o), b)
}

/// The `badge` of a `size` px frame at `clock` seconds: the disc of surface under it, and its marks in the ink. Only one
/// part moves (a thinking dot at a time, the loading dot); at clock 0, which reduced motion holds, nothing is mid-move.
pub fn badge(size: f32, badge: Badge, clock: f32) -> (Vec<Vec<P>>, Vec<Vec<P>>) {
    let (c, b) = badge_at(size);
    let ground = vec![disc(c, b / 2.0 + RING)];
    let glyph = match badge {
        Badge::Dots => (0..3)
            .map(|i| {
                let p = (clock / HOP_S - i as f32 / 3.0).rem_euclid(1.0);
                let hop = if p < 0.3 { (PI * p / 0.3).sin() } else { 0.0 };
                disc((c.0 + (i as f32 - 1.0) * b * 0.34, c.1 - hop * b * 0.16), (b * 0.13).max(0.9))
            })
            .collect(),
        Badge::Orbit => {
            let a = -PI / 2.0 + 2.0 * PI * clock / ORBIT_S;
            vec![disc((c.0 + b * 0.24 * a.cos(), c.1 + b * 0.24 * a.sin()), (b * 0.17).max(1.0))]
        }
        Badge::Z => {
            let h = b * 0.78;
            vec![z(c, h, (Z_STROKE * h).max(1.1).min(h / 3.0))]
        }
        Badge::Bang => {
            let (w, dot) = ((b * 0.2).max(1.1), (b * 0.12).max(0.75));
            let (top, bar_bottom) = (c.1 - b * 0.38, c.1 + b * 0.1);
            let bar = vec![(c.0 - w / 2.0, top), (c.0 + w / 2.0, top), (c.0 + w / 2.0, bar_bottom), (c.0 - w / 2.0, bar_bottom)];
            vec![bar, disc((c.0, c.1 + b * 0.3), dot)]
        }
        Badge::Arrow => vec![arrow(c, b * 0.8, (b * 0.14).max(1.0))],
    };
    (ground, glyph)
}
