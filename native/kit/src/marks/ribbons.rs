//! Ribbons (docs/pilot-states-plan.md slices 3 and 4; open-bot-avatar 0.3, MIT, Dominik Scholz: `effects.ts`
//! `ribbonPieces`, `motion.ts` work turns and the done celebration, `render.ts` `ribbonPalette`).
//!
//! A working Pilot every few seconds throws itself into the work: a band of three to five ribbons sweeps once round it
//! on one hoop, then draws back in. A Pilot that is done celebrates: a few turns inside a cage of nine ribbons on three
//! hoops, a rest, and again later the other way round. The ribbons are steps along a ramp of the body's own colour.
//!
//! Geometry is upstream's, in the frame's box: a hoop is a ring tipped out of the screen (a flat ellipse) and rolled in
//! the picture, its near half (the top) in front of the body and its far half behind it, its inner ring just off the
//! body's outline along the hoop's own direction. Lengths upstream gives in design units are scaled by `unit` (box units
//! per design unit), so a ribbon is the same share of the body at every size.

use super::body::P;
use std::f32::consts::{PI, TAU};

/// Stateless hash noise in [0, 1) (motion.ts `noise`), so the ports agree on every per-avatar draw.
pub fn noise(seed: u32, n: u32) -> f32 {
    let mut h = seed ^ n.wrapping_mul(0x9e37_79b1);
    h = (h ^ (h >> 16)).wrapping_mul(0x85eb_ca6b);
    h = (h ^ (h >> 13)).wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    (h as f64 / 4_294_967_296.0) as f32
}

fn mix(r: (f32, f32), u: f32) -> f32 {
    r.0 + (r.1 - r.0) * u
}

fn smooth(u: f32) -> f32 {
    let x = u.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

// ---------------------------------------------------------------------------------------------------------------------
// Timing (motion.ts)

/// A working Pilot's turns: the first WORK_FIRST_S (plus up to WORK_FIRST_JITTER_S) into the state, then one every
/// WORK_GAP_S, each up to WORK_JITTER_S late; a turn takes WORK_TURN_S and eases in like a critically damped spring.
const WORK_FIRST_S: f32 = 1.2;
const WORK_FIRST_JITTER_S: f32 = 1.2;
const WORK_GAP_S: f32 = 7.5;
const WORK_JITTER_S: f32 = 1.5;
pub const WORK_TURN_S: f32 = 1.5;
const WORK_EASE: f32 = 6.2;

/// How far into a working turn `age` seconds into the state is (seconds), or `None` between turns.
pub fn work_turn(seed: u32, age: f32) -> Option<f32> {
    let first = WORK_FIRST_S + WORK_FIRST_JITTER_S * noise(seed, 41);
    if age < first {
        return None;
    }
    let n = ((age - first) / WORK_GAP_S).floor() as i64;
    for k in [n, n - 1] {
        if k < 0 {
            continue;
        }
        let start = first + k as f32 * WORK_GAP_S + if k > 0 { WORK_JITTER_S * noise(seed, 60 + k as u32) } else { 0.0 };
        if age >= start && age < start + WORK_TURN_S {
            return Some(age - start);
        }
    }
    None
}

/// The working turn `into` seconds in: how far round it has gone (radians, a spring settling on a full circle), how
/// far the ribbons are out (0..1), and how much the body swells into it.
pub fn work_pose(into: f32) -> (f32, f32, f32) {
    let e = WORK_EASE * into;
    let turn = TAU * (1.0 - (1.0 + e) * (-e).exp());
    let presence = (into / 0.16).clamp(0.0, 1.0) * ((WORK_TURN_S - into) / 0.5).clamp(0.0, 1.0);
    (turn, presence, (turn / 2.0).sin())
}

/// Done celebrates in cycles: the ribbons go round DONE_SWEEPS times while the body turns a third as often, then draw
/// back in over DONE_DRAW_IN_S and the Pilot rests. A cycle lasts DONE_CYCLE_S or up to 15% longer, per avatar.
pub const DONE_TURN_S: f32 = 3.87;
pub const DONE_CYCLE_S: f32 = 6.2;
const DONE_SWEEPS: f32 = 9.0;
const DONE_DRAW_IN_S: f32 = 0.5;
const CELEBRATION_END_S: f32 = 3.79;

/// How far a celebration's ribbons have gone round `t` seconds in (radians): half a radian of wind-up the other way
/// over 0.24 s, a speed-up to a steady run, then from 2.54 s a slow-down landing on DONE_SWEEPS whole turns.
pub fn celebration(t: f32) -> f32 {
    let v = (DONE_SWEEPS * TAU + 0.5) / 2.4625;
    match t {
        t if t <= 0.0 => 0.0,
        t if t < 0.24 => -0.25 * (1.0 - (PI * t / 0.24).cos()),
        t if t < 0.54 => -0.5 + v * (t - 0.24).powi(2) / 0.6,
        t if t < 2.54 => -0.5 + v * (t - 0.39),
        t if t < CELEBRATION_END_S => -0.5 + v * 2.15 + 1.25 * v * (1.0 - (1.0 - (t - 2.54) / 1.25).powi(4)) / 4.0,
        _ => DONE_SWEEPS * TAU,
    }
}

/// A done Pilot `age` seconds into the state: `Some((since, way))` while a celebration runs (seconds into it, and +1 or
/// -1 for its direction, which alternates), `None` while it rests; with the seconds until the next one.
pub fn done_cycle(seed: u32, age: f32) -> (Option<(f32, f32)>, f32) {
    let length = DONE_CYCLE_S * (1.0 + 0.15 * noise(seed, 31));
    let cycle = (age / length).floor();
    let since = age - cycle * length;
    if since < DONE_TURN_S {
        (Some((since, if cycle as i64 % 2 != 0 { -1.0 } else { 1.0 })), 0.0)
    } else {
        (None, length - since)
    }
}

/// The celebration `since` seconds in, going `way`: the body's extra turn (radians), the ribbons' presence (0..1),
/// their sweep (radians, signed) and how much the body swells.
pub fn done_pose(since: f32, way: f32) -> (f32, f32, f32, f32) {
    let swell = (PI * since / DONE_TURN_S).sin();
    let turned = celebration(since) * way;
    // The body turns a third as often as the ribbons go round, the nearest way to it.
    let third = turned / 3.0;
    let yaw = third - TAU * (third / TAU).round();
    let presence = (since / 0.1).clamp(0.0, 1.0) * ((DONE_TURN_S - since) / DONE_DRAW_IN_S).clamp(0.0, 1.0);
    // The ribbons only set off once the turn goes forward: the wind-up does not carry them.
    (yaw, presence, way * celebration(since).max(0.0), swell)
}

// ---------------------------------------------------------------------------------------------------------------------
// Geometry (effects.ts)

/// The design space upstream measured the ribbons in, the typical body's larger side in it, and one design unit in
/// outline (0..100 box) units.
const DESIGN: f32 = 228.541;
const BODY: f32 = 80.0;
pub const UNIT: f32 = BODY / DESIGN;
/// A hoop's inner ring stands this far (outline units) outside the body along the hoop's own direction.
pub const RIM_MARGIN: f32 = 2.0;
const HOOP_TILT: f32 = 0.386;
const HOOP_ROLL: f32 = 0.157;
const HOOP_JITTER: f32 = 0.24;
const HOOP_TILT_JITTER: f32 = 0.08;
const LADDER: f32 = 38.0;
const ARC: (f32, f32) = (2.2, 3.4);
const FOLLOW: (f32, f32) = (0.74, 0.94);
const DRIFT: (f32, f32) = (0.5, 1.1);
const WIDEN: f32 = 2.5;
const START: f32 = 0.18;
const SIZE_FEW: (f32, f32) = (8.0, 10.5);
const SIZE_FOUR: (f32, f32) = (6.6, 8.6);
const SIZE_MANY: (f32, f32) = (5.6, 7.4);
const WORK_LANES: (f32, f32) = (3.0, 5.0);
const BRUSH: f32 = 1.7 * 1.98;
const FAR: f32 = 0.72;
const GROW_S: f32 = 0.34;
const STAGGER: (f32, f32) = (0.055, 0.105);
const SWEEP_RATE: (f32, f32) = (6.3, 15.0);
const SWEEP_LONGEST: f32 = 4.0;
pub const LANES: usize = 3;
pub const HOOPS: usize = 3;
const SAMPLES: usize = 24;
const STRETCH: usize = 6;
const SLIVER: f32 = 0.02;
const CAP: usize = 7;
/// Directions sampled for the farthest reach (over a half turn).
const RIM_STEPS: usize = 36;

fn size_for(count: usize) -> (f32, f32) {
    match count {
        0..=3 => SIZE_FEW,
        4 => SIZE_FOUR,
        _ => SIZE_MANY,
    }
}

/// Where the hoops are centred and the body's outlines (in the poses it takes) they stand off.
pub struct Rim<'a> {
    pub c: P,
    pub outlines: &'a [Vec<P>],
}

impl Rim<'_> {
    /// How far the outlines reach from the centre along `a` (radians), either way, exactly.
    pub fn at(&self, a: f32) -> f32 {
        let (ux, uy) = (a.cos(), a.sin());
        let (cx, cy) = self.c;
        let mut far = 0.0f32;
        for poly in self.outlines {
            for i in 0..poly.len() {
                let ((x1, y1), (x2, y2)) = (poly[i], poly[(i + 1) % poly.len()]);
                let (ex, ey) = (x2 - x1, y2 - y1);
                let den = ux * ey - uy * ex;
                if den.abs() < 1e-9 {
                    continue;
                }
                let t = ((x1 - cx) * ey - (y1 - cy) * ex) / den;
                let s = ((x1 - cx) * uy - (y1 - cy) * ux) / den;
                if (0.0..=1.0).contains(&s) {
                    far = far.max(t.abs());
                }
            }
        }
        far
    }
    /// The farthest the outlines reach in any direction, with a little allowance between samples.
    pub fn max(&self) -> f32 {
        (0..RIM_STEPS).map(|k| self.at(k as f32 * PI / RIM_STEPS as f32)).fold(0.0, f32::max) * 1.03
    }
}

/// How far the ribbons can reach from the hoops' centre round a body reaching `rim_max`, with `unit` box units per
/// design unit and `margin` the ring's stand-off: the farthest ring plus half the widest ribbon (effects.ts
/// `ribbonReach`).
pub fn reach(rim_max: f32, unit: f32, margin: f32) -> f32 {
    rim_max + margin + (LADDER + WIDEN * SWEEP_LONGEST) * unit + SIZE_FEW.1 * BRUSH * unit / 2.0
}

/// How far the ribbons drawn now can reach from the hoops' centre, a bound as tight as the layout allows: the ring of
/// the hoops this `seed` rolls (one for a working turn, the widest of three for a celebration), the ladder of lanes,
/// the widening over as long as the sweep can run (a turn's circle takes a second, a celebration up to SWEEP_LONGEST)
/// and half the widest ribbon of the layout.
pub fn reach_now(rim: &Rim, seed: u32, cage: f32, unit: f32, margin: f32) -> f32 {
    let rolls = hoop_rolls(seed);
    let more = cage >= 0.5;
    let ring = if more { rolls.iter().map(|&r| rim.at(r)).fold(0.0, f32::max) } else { rim.at(rolls[0]) } + margin;
    let (longest, widest) = if more { (SWEEP_LONGEST, SIZE_MANY.1) } else { (TAU / SWEEP_RATE.0, SIZE_FEW.1) };
    ring + (LADDER + WIDEN * longest) * unit + widest * BRUSH * unit / 2.0
}

/// One piece of a ribbon: its outline, whether it is in front of the body, the ribbon it belongs to (hoop * LANES +
/// lane, from the inner ring out) and the stretch of the ribbon it covers (0 tail .. 1 head).
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub pts: Vec<P>,
    pub front: bool,
    pub ribbon: usize,
    pub along: (f32, f32),
}

/// How each hoop is rolled in the picture for a seed: hoop 0 is a working turn's.
fn hoop_rolls(seed: u32) -> [f32; HOOPS] {
    std::array::from_fn(|i| HOOP_ROLL + i as f32 * PI / HOOPS as f32 + (noise(seed, 450 + i as u32) - 0.5) * HOOP_JITTER)
}

/// The ribbons at one moment as filled outlines (effects.ts `ribbonPieces`): round at both ends, narrower at the tail
/// and behind the body, split where a ribbon passes from behind the body to in front of it. `presence` 0..1 draws them
/// out and back in; `cage` below 0.5 is a working turn's one hoop of 3 to 5, above it a celebration's three hoops of
/// three; `sweep` (radians, signed) is how far the turn has carried them. `unit` is box units per design unit and
/// `margin` the ring's stand-off from the outline, in box units.
pub fn pieces(rim: &Rim, presence: f32, seed: u32, sweep: f32, cage: f32, unit: f32, margin: f32) -> Vec<Piece> {
    let k = presence.clamp(0.0, 1.0);
    let more = cage >= 0.5;
    if k <= 0.01 {
        return Vec::new();
    }
    let (cx, cy) = rim.c;
    let rolls = hoop_rolls(seed);
    let cage_ring = rolls.iter().map(|&r| rim.at(r)).fold(0.0, f32::max) + margin;
    let dir = if sweep < 0.0 { -1.0 } else { 1.0 };
    let since = sweep.abs() / mix(SWEEP_RATE, if more { 1.0 } else { 0.0 });
    let mut out = Vec::new();
    for (i, &roll) in rolls.iter().enumerate().take(if more { HOOPS } else { 1 }) {
        let tilt = HOOP_TILT + (noise(seed, 460 + i as u32) - 0.5) * HOOP_TILT_JITTER;
        let ring = if more { cage_ring } else { rim.at(roll) + margin };
        let lanes = if i > 0 || more { LANES } else { mix(WORK_LANES, noise(seed, 47)).round() as usize };
        for l in 0..lanes {
            let n = |m: u32| noise(seed, 500 + ((i * LANES + l) * 11) as u32 + m);
            let order = if more { l * HOOPS + i } else { l };
            let at = order as f32 * mix(STAGGER, n(7));
            let life = since - at;
            if life <= 0.0 {
                continue;
            }
            let before = if since > 0.0 { sweep.abs() * (at / since) } else { 0.0 };
            let (flat, depth) = (tilt.sin(), tilt.cos());
            let (cr, sr) = (roll.cos(), roll.sin());
            let r = ring + l as f32 * LADDER * unit / (lanes - 1) as f32 + mix((0.0, WIDEN), n(2)) * unit * life;
            let travel = (sweep.abs() - before) * mix(FOLLOW, n(3)) + mix(DRIFT, n(4)) * life;
            let head = dir * (before + travel - START * n(5));
            let ret = 1.0 - (k * 1.25).clamp(0.0, 1.0);
            let length = mix(ARC, n(6)).min(travel) * (1.0 - ret * ret * (3.0 - 2.0 * ret));
            if length <= 0.02 {
                continue;
            }
            let size = if more { mix(SIZE_MANY, n(8)) } else { mix(size_for(lanes), n(8)) };
            let near_head = (head.cos() * depth).clamp(0.0, 1.0);
            let mut full = size * BRUSH * unit * (FAR + (1.0 - FAR) * near_head) * smooth(life / GROW_S) * (1.0 - 0.72 * ret * ret);
            let lam_at = |u: f32| head - dir * length * (1.0 - u);
            let point = |lam: f32| -> P {
                let (a, y) = (lam.sin(), -lam.cos() * flat);
                (cx + r * (a * cr - y * sr), cy + r * (a * sr + y * cr))
            };
            // Sample evenly, plus exactly where the ribbon changes layer (the hoop's sides) and a sliver either side.
            let along = |lam: f32| 1.0 - (head - lam) / (dir * length);
            let sliver = SLIVER / length;
            let mut ss: Vec<f32> = (0..=SAMPLES).map(|j| j as f32 / SAMPLES as f32).collect();
            let (lo, hi) = (head.min(head - dir * length), head.max(head - dir * length));
            let mut side = ((lo - PI / 2.0) / PI).ceil() as i32;
            while PI / 2.0 + side as f32 * PI < hi {
                let u = along(PI / 2.0 + side as f32 * PI);
                for d in [-sliver, 0.0, sliver] {
                    if u + d > 0.0 && u + d < 1.0 {
                        ss.push(u + d);
                    }
                }
                side += 1;
            }
            ss.sort_by(|a, b| a.total_cmp(b));
            let near: Vec<bool> = ss.iter().map(|&u| (lam_at(u) + dir * 1e-6).cos() > 0.0).collect();
            let (mut mid, mut halfs, mut norm, mut bend) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
            for &u in &ss {
                let lam = lam_at(u);
                let (nx, ny) = (lam.sin() * flat, -lam.cos());
                let nl = nx.hypot(ny).max(1e-9);
                let (ux, uy) = (nx / nl, ny / nl);
                mid.push(point(lam));
                norm.push((ux * cr - uy * sr, ux * sr + uy * cr));
                halfs.push(0.5 + 0.5 * u);
                let (c, s) = (lam.cos(), lam.sin());
                bend.push(r * (c * c + flat * flat * s * s).powf(1.5) / flat);
            }
            let last = ss.len() - 1;
            let on_screen: f32 = (1..=last).map(|j| (mid[j].0 - mid[j - 1].0).hypot(mid[j].1 - mid[j - 1].1)).sum();
            full = full.min(0.34 * on_screen);
            for j in 0..=last {
                halfs[j] = (halfs[j] * full / 2.0).min(0.9 * bend[j]);
            }
            let edge = |j: usize, sign: f32| -> P { (mid[j].0 + sign * norm[j].0 * halfs[j], mid[j].1 + sign * norm[j].1 * halfs[j]) };
            // A half circle round an end, from one edge to the other through the point ahead of it (or behind).
            let cap = |j: usize, ahead: bool| -> Vec<P> {
                let o = if ahead { mid[j - 1] } else { mid[j + 1] };
                let (mut tx, mut ty) = if ahead { (mid[j].0 - o.0, mid[j].1 - o.1) } else { (o.0 - mid[j].0, o.1 - mid[j].1) };
                let tl = tx.hypot(ty).max(1e-9);
                (tx, ty) = (tx / tl, ty / tl);
                let ((nx, ny), h) = (norm[j], halfs[j]);
                (1..CAP)
                    .map(|c| {
                        let t = PI * c as f32 / CAP as f32;
                        let (e, g) = if ahead { (t.cos(), t.sin()) } else { (-t.cos(), -t.sin()) };
                        (mid[j].0 + (nx * e + tx * g) * h, mid[j].1 + (ny * e + ty * g) * h)
                    })
                    .collect()
            };
            // Runs on one side, at most a stretch long, become pieces overlapping by a sample so no seam shows.
            let mut from = 0;
            for j in 1..=last {
                let turns = j < last && near[j] != near[from];
                if j < last && !turns && j - from < STRETCH {
                    continue;
                }
                let to = j;
                let behind = !near[from];
                let end = if to < last && (!turns || behind) { to + 1 } else { to };
                let start = if from > 0 && behind && near[from - 1] { from - 1 } else { from };
                let mut pts: Vec<P> = (start..=end).map(|q| edge(q, 1.0)).collect();
                if end == last {
                    pts.extend(cap(last, true));
                }
                pts.extend((start..=end).rev().map(|q| edge(q, -1.0)));
                if start == 0 {
                    pts.extend(cap(0, false));
                }
                out.push(Piece { pts, front: near[from], ribbon: i * LANES + l, along: (ss[from], ss[to]) });
                from = j;
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------------
// Colour (render.ts `ribbonPalette`)

/// The ramp: each step this much lighter or darker in OKLCH, turning this many degrees toward yellow as it lightens and
/// toward blue as it darkens, inside this lightness range; each ribbon's run from tail to head moves further by
/// GRADIENT_LIGHT, turning GRADIENT_HUE, in GRADIENT_STOPS colours. A body below NEUTRAL chroma gets tinted grays.
const RAMP_LIGHT: f32 = 0.09;
const RAMP_HUE: f32 = 14.0;
const RAMP_RANGE: (f32, f32) = (0.36, 0.9);
const WARM: f32 = 100.0;
const GRADIENT_LIGHT: f32 = 0.13;
const GRADIENT_HUE: f32 = 25.0;
const GRADIENT_STOPS: usize = 5;
pub const NEUTRAL: f32 = 0.04;
const NEUTRAL_TINT: f32 = 0.025;
/// Which ramp shades each band's lanes take, a working Pilot's band first.
const BAND_SHADES: [[usize; 3]; 3] = [[0, 1, 2], [2, 0, 3], [1, 2, 0]];

fn to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn from_linear(c: f32) -> f32 {
    if c <= 0.003_130_8 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

/// An 0xRRGGBB colour as OKLCH (lightness 0..1, chroma, hue in degrees).
pub fn to_oklch(rgb: u32) -> (f32, f32, f32) {
    let ch = |s: u32| to_linear(((rgb >> s) & 0xff) as f32 / 255.0);
    let (r, g, b) = (ch(16), ch(8), ch(0));
    let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    let (ll, a, bb) = (0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s, 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s, 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s);
    (ll, a.hypot(bb), bb.atan2(a).to_degrees().rem_euclid(360.0))
}

/// Linear sRGB for an OKLCH colour, possibly out of gamut.
fn oklch_linear(l: f32, c: f32, h: f32) -> [f32; 3] {
    let (a, b) = (c * h.to_radians().cos(), c * h.to_radians().sin());
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_, -1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_38 * s_, -0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_]
}

/// An OKLCH colour as 0xRRGGBB, its chroma eased down until it fits sRGB.
pub fn oklch(l: f32, c: f32, h: f32) -> u32 {
    let fits = |c: f32| oklch_linear(l, c, h).iter().all(|v| (-1e-4..=1.0001).contains(v));
    let c = if fits(c) {
        c
    } else {
        let (mut lo, mut hi) = (0.0f32, c);
        for _ in 0..16 {
            let m = (lo + hi) / 2.0;
            if fits(m) { lo = m } else { hi = m }
        }
        lo
    };
    let [r, g, b] = oklch_linear(l, c, h).map(|v| (from_linear(v.clamp(0.0, 1.0)) * 255.0).round() as u32);
    (r << 16) | (g << 8) | b
}

/// Turns hue `h` by up to `by` degrees toward hue `to`, never past it.
fn turn_toward(h: f32, to: f32, by: f32) -> f32 {
    let d = (to - h + 540.0).rem_euclid(360.0) - 180.0;
    (h + d.signum() * d.abs().min(by) + 360.0).rem_euclid(360.0)
}

/// The colour runs of the ribbons on a body this colour, one per band and lane (`Piece::ribbon` indexes it): five
/// steps along its own ramp, at least as vivid as the body; a white, gray or black body gets grays with a hint of a hue
/// its seed picks. Each run goes from the ribbon's tail to its head.
pub fn palette(ink: u32, seed: u32) -> Vec<Vec<u32>> {
    let (light, chroma, hue) = to_oklch(ink);
    let neutral = chroma < NEUTRAL;
    let base = if neutral { (130.0 + noise(seed, 500) * 310.0).rem_euclid(360.0) } else { hue };
    let c = if neutral { NEUTRAL_TINT } else { chroma.max(0.17) };
    let from = light.clamp(RAMP_RANGE.0, RAMP_RANGE.1);
    let mut steps: Vec<i32> = Vec::new();
    for k in 1..10 {
        for step in [k, -k] {
            let l = from + step as f32 * RAMP_LIGHT;
            if steps.len() < 5 && l >= RAMP_RANGE.0 - 1e-6 && l <= RAMP_RANGE.1 + 1e-6 {
                steps.push(step);
            }
        }
        if steps.len() >= 5 {
            break;
        }
    }
    while steps.len() < 5 {
        steps.push(*steps.last().unwrap_or(&1));
    }
    let shades: Vec<(i32, Vec<u32>)> = steps
        .iter()
        .map(|&step| {
            let l = from + step as f32 * RAMP_LIGHT;
            let h = turn_toward(base, if step > 0 { WARM } else { WARM + 180.0 }, RAMP_HUE * step.unsigned_abs() as f32);
            let away = if step > 0 { 1.0 } else { -1.0 };
            let run = (0..GRADIENT_STOPS)
                .map(|n| {
                    let t = n as f32 / (GRADIENT_STOPS - 1) as f32;
                    let hue = turn_toward(h, if away > 0.0 { WARM } else { WARM + 180.0 }, GRADIENT_HUE * t);
                    oklch((l + away * GRADIENT_LIGHT * t).clamp(0.26, 0.9), c, hue)
                })
                .collect();
            (step, run)
        })
        .collect();
    // Each band takes three shades, lightest on the inside lane to darkest on the outside.
    BAND_SHADES
        .iter()
        .flat_map(|pick| {
            let mut band: Vec<&(i32, Vec<u32>)> = pick.iter().map(|&n| &shades[n]).collect();
            band.sort_by_key(|x| std::cmp::Reverse(x.0));
            band.into_iter().map(|(_, run)| run.clone()).collect::<Vec<_>>()
        })
        .collect()
}

/// The colour `t` (0..1) of the way along a run, mixed in sRGB between its stops.
pub fn run_at(run: &[u32], t: f32) -> u32 {
    if run.len() < 2 {
        return run.first().copied().unwrap_or(0);
    }
    let x = t.clamp(0.0, 1.0) * (run.len() - 1) as f32;
    let n = (x.floor() as usize).min(run.len() - 2);
    super::palette::mix(run[n], run[n + 1], x - n as f32)
}
