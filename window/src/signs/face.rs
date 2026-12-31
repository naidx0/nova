//! Nova's face: one piece, white with the edge of the logo drawn in towards a disc unless the person chose another colour or
//! shape, and two eyes. Nobody else has one.
//!
//! The arithmetic is that of `docs/ideas/fifth/face.js`, kind `soft`. A mood only names goals, and one follower carries
//! every number there from wherever it is, so any mood goes over into any other. While it thinks or works a band of light
//! runs over it. Else nothing is drawn between two looks, and some time after the last thing happened it does not look
//! about any more. The noise and the blink in slots are after open-bot-avatar (MIT, `THIRD-PARTY.md`).

use std::sync::LazyLock;

use stencil_math::Affine2;
use stencil_ui::color::Rgba;
use stencil_ui::gfx::{FillRule, Gradient, GradientGeometry, LineCap, Paint, PathBuilder, Stop, StrokeStyle, Vec2};
use stencil_ui::{PaintCx, Painted, VarColor, css::Property};

use super::small::{self, wave};
use super::{FRAME, LATE, LONG, follow, mix, under};

/// How grey it is at work where there is no light, of 255.
const DIM: f64 = 170.0;
/// Seconds from one wave of light to the next: as long as over words and along the edge of the box.
const ROUND: f64 = 2.4;
/// Without motion the light lies in the middle.
const STILL: f64 = 0.55;
/// Seconds a blink takes, how often there is one, how long the tick stays.
const BLINK: f64 = 0.2;
const EVERY: f64 = 5.4;
const TICK: f64 = 1.3;
/// So long after something happened it still blinks and looks about. Then it rests, and nothing is drawn.
const AWAKE: f64 = 30.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mood {
    Rest,
    /// It looks down at what is typed.
    Listens,
    Thinks,
    Works,
    /// Straight at the person, the sign of what waits on its shoulder.
    Needs,
    /// The eyes lean together into the tick, then it rests.
    Done,
    Asleep,
}

/// Where it looks, how far the eyes are open, and how much of the tick, the dot, the moon and the two lights there is.
const RATE: [f64; 8] = [22.0, 22.0, 22.0, 17.0, 17.0, 9.0, 6.0, 6.0];
const GX: usize = 0;
const GY: usize = 1;
const OPEN: usize = 2;
const TICKS: usize = 3;
const DOT: usize = 4;
const SLEEP: usize = 5;
const THINK: usize = 6;
const WORK: usize = 7;

#[derive(Clone)]
struct Now {
    /// Each where it is and how fast it goes.
    all: [[f64; 2]; 8],
    mood: Mood,
    since: f64,
    at: f64,
    rests: bool,
}

/// The shape of the face. A name that is not known here is the first one.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Form {
    Soft,
    Round,
    Square,
    Petals,
}

impl Form {
    pub const ALL: [(Self, &'static str); 4] =
        [(Self::Soft, "Soft"), (Self::Round, "Round"), (Self::Square, "Square"), (Self::Petals, "Petals")];

    pub fn of(name: &str) -> Self {
        Self::ALL.into_iter().find(|it| it.1.eq_ignore_ascii_case(name)).map_or(Self::Soft, |it| it.0)
    }

    /// Its edge, of radius 1 and never past that, so that all moods fit every shape.
    fn edge(self) -> Vec<[f64; 2]> {
        let round = |far: fn(f64) -> f64| {
            (0..96)
                .map(|i| f64::from(i) / 96.0 * std::f64::consts::TAU)
                .map(|a| [a.cos() * far(a), a.sin() * far(a)])
                .collect()
        };
        match self {
            Self::Soft => EDGE.clone(),
            Self::Round => round(|_| 0.97),
            Self::Square => round(|a| (a.cos().powi(4) + a.sin().powi(4)).powf(-0.25) * 0.84),
            Self::Petals => round(|a| 0.92 + 0.08 * (a * 5.0 + std::f64::consts::FRAC_PI_2).cos()),
        }
    }
}

/// Nova's face, drawn by the kit. `color` is what it is made of, `--ground` what lies behind it.
pub struct Face {
    mood: Mood,
    form: Form,
    edge: Vec<[f64; 2]>,
    now: Option<Now>,
    ground: VarColor,
}

impl Face {
    pub fn new(mood: Mood, form: Form) -> Self {
        Self { mood, form, edge: form.edge(), now: None, ground: VarColor::default() }
    }

    pub fn at_work(&self) -> bool {
        matches!(self.mood, Mood::Works | Mood::Thinks)
    }

    /// What Nova is at, and its shape. True when one of them is another one.
    pub fn set(&mut self, mood: Mood, form: Form) -> bool {
        if form != self.form {
            (self.form, self.edge) = (form, form.edge());
            self.mood = mood;
            return true;
        }
        std::mem::replace(&mut self.mood, mood) != mood
    }
}

impl Painted for Face {
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        if !cx.in_view(cx.content) {
            // It comes back as it is then, not on its way there.
            self.now = None;
            return;
        }
        self.ground.sync(cx.style, "--ground");
        let (ground, ink) = (self.ground.get(Rgba::BLACK), cx.style.color(Property::Color));
        let held = under::holds(cx);
        let (rect, clock) = (cx.content.raw(), held.unwrap_or(crate::pace::clock(cx.doc)) / 1000.0);
        let size = f64::from(rect.w);
        let middle = Vec2::new(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        let at = |[x, y]: [f64; 2]| Vec2::new(x as f32, y as f32) + middle;
        let still = cx.doc.reduced_motion;
        let (parts, shine, wait) = draw(&mut self.now, clock, self.mood, &Cut::new(size, f64::from(cx.scale)), still);
        for (i, it) in parts.into_iter().enumerate() {
            let light = |of: Rgba| Paint::Solid(of.with_alpha(it.light as f32));
            let r = it.wide / 2.0;
            if i == 0 {
                let edge = self.edge.iter().map(|[x, y]| at([x * r, y * r]));
                let paint =
                    if shine[0] > 0.0 { over(ink, shine, at([-size / 2.0; 2]), size, it.light) } else { light(ink) };
                fill(cx, edge, &paint);
            } else if it.color == Ink::Ask {
                // Its sign lies there, `signs::nova`.
            } else if it.shadow {
                fill(cx, bite(it.from, r).map(at), &light(ground));
            } else {
                let paint = light(match it.color {
                    Ink::White => ink,
                    _ => ground,
                });
                line(cx, at(it.from), at(it.to), it.wide as f32, &paint);
            }
        }
        if wait < LONG && !cx.doc.occluded() && held.is_none() {
            // Seen from another computer it moves in as few steps as the other signs.
            let least = if crate::pace::afar(cx.doc) { crate::pace::signs(cx.doc) / 1000.0 } else { 0.0 };
            let wait = wait.max(least);
            cx.request_frame_at(cx.now + wait * 1000.0);
        }
    }
}

fn fill(cx: &mut PaintCx<'_>, edge: impl Iterator<Item = Vec2>, paint: &Paint) {
    let edge: Vec<_> = edge.collect();
    let mut path = PathBuilder::with_capacity(edge.len());
    path.push_polyline(&edge, true);
    if let Some(path) = path.finish() {
        cx.scene.fill_path(&path, FillRule::NonZero, Affine2::IDENTITY, paint);
    }
}

/// With round ends. Without a length it is a circle.
fn line(cx: &mut PaintCx<'_>, from: Vec2, to: Vec2, wide: f32, paint: &Paint) {
    let half = wide / 2.0;
    let mut path = PathBuilder::with_capacity(8);
    let (along, long) = (to - from, (to - from).length());
    if long < 1e-3 {
        path.push_circle(from.x, from.y, half);
        if let Some(path) = path.finish() {
            cx.scene.fill_path(&path, FillRule::NonZero, Affine2::IDENTITY, paint);
        }
        return;
    }
    path.move_to(from);
    path.line_to(from + along);
    let stroke = StrokeStyle { width: wide, cap: LineCap::Round, ..StrokeStyle::default() };
    if let Some(path) = path.finish() {
        cx.scene.stroke_path(&path, &stroke, Affine2::IDENTITY, paint);
    }
}

/// The light from corner to corner of the square in which the face stands.
fn over(ink: Rgba, shine: Shine, corner: Vec2, size: f64, light: f64) -> Paint {
    const STEPS: u8 = 24;
    let stops: Vec<_> = (0..=STEPS)
        .map(|i| f64::from(i) / f64::from(STEPS))
        .map(|along| Stop { offset: along as f32, color: tint(ink, lit(shine, along)).with_alpha(light as f32) })
        .collect();
    let end = corner + Vec2::new(size as f32, size as f32);
    Paint::Gradient(Gradient::new(GradientGeometry::Linear { start: corner, end }, stops))
}

fn soft(v: f64) -> f64 {
    let v = v.clamp(0.0, 1.0);
    v * v * (3.0 - 2.0 * v)
}

fn noise(n: i64) -> f64 {
    let mut h = (n as u32).wrapping_mul(0x9e37_79b1);
    h = (h ^ (h >> 16)).wrapping_mul(0x85eb_ca6b);
    h = (h ^ (h >> 13)).wrapping_mul(0xc2b2_ae35);
    f64::from(h ^ (h >> 16)) / 4_294_967_296.0
}

fn blink_at(k: f64) -> f64 {
    k * EVERY + 0.4 + noise(k as i64 * 2) * (EVERY - 1.2)
}

fn shut(t: f64) -> f64 {
    let u = (t - blink_at((t / EVERY).floor())) / BLINK;
    match u {
        u if u <= 0.0 || u >= 1.0 => 0.0,
        u if u < 0.35 => soft(u / 0.35),
        u => 1.0 - soft((u - 0.35) / 0.65),
    }
}

/// The goals of a mood, and for how long they stay the same.
fn wants(mood: Mood, age: f64, t: f64, still: bool) -> ([f64; 8], f64) {
    // At rest it looks a little past a person, never at them.
    let mut g = [0.34, -0.1, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    let mut until = LONG;
    match mood {
        Mood::Done if age < TICK => {
            g[TICKS] = 1.0;
            until = TICK - age;
        }
        Mood::Rest | Mood::Done if !still && age < AWAKE => {
            // Once in twelve seconds it looks somewhere else for a while.
            let k = (t / 12.0).floor();
            let n = k as i64 * 3;
            let from = k * 12.0 + 3.0 + noise(n) * 5.0;
            let to = from + 1.7;
            until = if t < from { from - t } else { (k + 1.0) * 12.0 + 3.0 - t }.min(AWAKE - age);
            if (from..to).contains(&t) {
                (g[GX], g[GY]) = (if noise(n + 1) < 0.5 { -0.8 } else { 0.85 }, (noise(n + 2) - 0.5) * 0.9);
                until = to - t;
            }
        }
        Mood::Rest | Mood::Done => {}
        Mood::Listens => (g[GX], g[GY], g[OPEN]) = (0.0, 0.75, 1.14),
        Mood::Thinks => {
            let k = (age / 2.8).floor();
            (g[GX], g[GY], g[OPEN], g[THINK]) = (if k % 2.0 == 0.0 { 0.62 } else { -0.62 }, -0.85, 0.86, 1.0);
            until = (k + 1.0) * 2.8 - age;
        }
        Mood::Works => {
            let k = if still { 1.0 } else { (age / 1.3).floor() };
            (g[GX], g[GY], g[OPEN], g[WORK]) = ([-0.5, 0.0, 0.5][k as usize % 3], 0.72, 0.8, 1.0);
            until = (k + 1.0) * 1.3 - age;
        }
        Mood::Needs => (g[GX], g[GY], g[OPEN], g[DOT]) = (0.0, 0.0, 1.1, 1.0),
        Mood::Asleep => (g[GX], g[GY], g[OPEN], g[SLEEP]) = (0.0, 0.3, 0.0, 1.0),
    }
    (g, until)
}

/// The light that runs over it: how strong, and how much of a round it has gone, 0 to 1.
type Shine = [f64; 2];

fn draw(now: &mut Option<Now>, t: f64, mood: Mood, cut: &Cut, still: bool) -> (Vec<Part>, Shine, f64) {
    let first = now.is_none() || still;
    // One that was not seen yet has nothing to be done with.
    let new = Now { all: [[0.0; 2]; 8], mood, since: t - TICK, at: t, rests: false };
    let now = now.get_or_insert(new);
    if now.mood != mood {
        (now.mood, now.since) = (mood, t);
    }
    let dt = (t - now.at).clamp(0.0, if now.rests { 1.0 / 30.0 } else { LATE });
    now.at = t;
    let (mut goals, until) = wants(mood, t - now.since, t, still);
    // A look comes to rest on whole pixels.
    for (g, far) in [(GX, cut.far[0]), (GY, cut.far[1])] {
        goals[g] = (goals[g] * far * cut.scale + 0.5).floor() / (far * cut.scale);
    }
    let mut moves = false;
    for ((n, goal), rate) in now.all.iter_mut().zip(goals).zip(RATE) {
        if first { *n = [goal, 0.0] } else { moves |= follow(n, goal, rate, dt) }
    }
    let p = now.all.map(|n| n[0]);
    // Nothing is left out in the middle of a blink: it counts when it begins.
    let awake = |blink: f64| matches!(mood, Mood::Thinks | Mood::Works) || blink < now.since + AWAKE;
    let k = (t / EVERY).floor();
    let lid = if still || !awake(blink_at(k)) { 0.0 } else { shut(t) };
    let shape = parts(p, lid, cut);
    let mut shine = [(p[WORK] + 0.6 * p[THINK]).min(1.0), if still { STILL } else { t / ROUND }.fract()];
    let next = if blink_at(k) > t { blink_at(k) } else { blink_at(k + 1.0) };
    let next = if p[OPEN] > 0.0 && awake(next) { next - t } else { LONG };
    now.rests = false;
    if still && shine[0] > 0.0 {
        // The light stays where it is, and gets brighter and darker.
        let now = t * 1000.0;
        shine[0] *= small::breath(now);
        return (shape, shine, (small::next_breath(now) - now) / 1000.0);
    }
    if still {
        return (shape, shine, if mood == Mood::Done { until } else { LONG });
    }
    if moves || lid > 0.0 {
        return (shape, shine, FRAME);
    }
    if shine[0] > 0.0 {
        return (shape, shine, until.min(next).clamp(0.0, FRAME));
    }
    now.rests = true;
    (shape, shine, until.min(next).max(0.0))
}

/// The eyes are cut for each size, as letters are: small ones are stronger and stand further apart, and at rest their
/// edges lie on whole pixels.
struct Cut {
    size: f64,
    /// Pixels to a point.
    scale: f64,
    wide: f64,
    high: f64,
    at: [f64; 2],
    far: [f64; 2],
}

impl Cut {
    fn new(size: f64, scale: f64) -> Self {
        let k = ((44.0 - size) / 24.0).clamp(0.0, 1.0);
        let of = |large, small| mix(large, small, k) * size;
        let whole = |v: f64| (v * scale + 0.5).floor() / scale;
        let edge = |middle: f64, long: f64| whole(middle - long / 2.0) + long / 2.0;
        let (wide, high) = (whole(of(0.074, 0.13)).max(1.0), whole(of(0.19, 0.29)).max(2.0));
        let at = [edge(of(0.115, 0.165), wide), edge(size / 2.0 + of(-0.04, -0.05), high) - size / 2.0];
        Self { size, scale, wide, high, at, far: [of(0.14, 0.11), of(0.14, 0.09)] }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Ink {
    White,
    /// What lies behind it.
    Ground,
    Ask,
}

/// Everything is a line with round ends, from the middle of the face. One without a length is a circle. The first is
/// the face itself, whose edge is `EDGE`.
struct Part {
    from: [f64; 2],
    to: [f64; 2],
    wide: f64,
    light: f64,
    color: Ink,
    /// It is as large as the face and only seen on it.
    shadow: bool,
}

/// The edge of the logo, of radius 1: its eight points, and between them a notch, by turns a deep and a flat one.
static EDGE: LazyLock<Vec<[f64; 2]>> = LazyLock::new(|| {
    // How much of the notches is left, and how much of each corner is round.
    const DEEP: f64 = 0.34;
    const ROUND: f64 = 0.5;
    const SOFT: i32 = 6;
    // A point stands so far from the diagonal, as in the logo.
    let half = (15.63f64 / 46.0).atan();
    let quarter = std::f64::consts::FRAC_PI_2;
    let corners: Vec<[f64; 2]> = (0..4)
        .flat_map(|i| {
            let from = f64::from(i) * quarter;
            [(half, 1.0), (quarter / 2.0, 0.76), (quarter - half, 1.0), (quarter, 0.62)].map(|(a, r)| (from + a, r))
        })
        .map(|(a, r)| (a.cos() * mix(1.0, r, DEEP), a.sin() * mix(1.0, r, DEEP)).into())
        .collect();
    let to = |a: [f64; 2], b: [f64; 2], k| [mix(a[0], b[0], k), mix(a[1], b[1], k)];
    let count = corners.len();
    let bend = |i: usize| {
        let [before, corner, after] = [i + count - 1, i, i + 1].map(|i| corners[i % count]);
        let (from, end) = (to(corner, before, ROUND), to(corner, after, ROUND));
        // Where one bend ends the next begins.
        (1..=SOFT)
            .map(move |k| f64::from(k) / f64::from(SOFT))
            .map(move |k| to(to(from, corner, k), to(corner, end, k), k))
    };
    (0..count).flat_map(bend).collect()
});

/// As bright as `v` is beside 245, the white of the words.
fn tint(ink: Rgba, v: f64) -> Rgba {
    let of = |c: f32| (c * (v / 245.0) as f32).min(1.0);
    Rgba::new(of(ink.r()), of(ink.g()), of(ink.b()), 1.0)
}

/// How bright it is at this part of the way from corner to corner. There is always light on it: as one wave leaves, the
/// next one comes.
fn lit([strong, gone]: Shine, along: f64) -> f64 {
    const LONG: f64 = 0.9;
    mix(245.0, mix(DIM, 255.0, wave(along / LONG - gone)), strong)
}

/// What a shadow around `at` takes from a face as large as itself, and a hair more, so that no rim of the face is left.
/// Nothing beside the face gets darker.
fn bite(at: [f64; 2], r: f64) -> impl Iterator<Item = [f64; 2]> {
    let (far, out) = (at[0].hypot(at[1]), r + 0.75);
    // The middle of what both cover, seen from the face along the line to the shadow.
    let mid = (far - r + out) / 2.0;
    let edge =
        move |from: f64, r: f64, cos: f64| (r * r - from * from * (1.0 - cos * cos)).max(0.0).sqrt() - from * cos;
    let along = [at[0] / far, at[1] / far];
    let count = if mid < out { 64 } else { 0 };
    (0..count).map(move |i| {
        let (sin, cos) = (f64::from(i) / 64.0 * std::f64::consts::TAU).sin_cos();
        let long = edge(mid, out, cos).min(edge(mid - far, r, cos));
        let (x, y) = (mid + long * cos, long * sin);
        [x * along[0] - y * along[1], x * along[1] + y * along[0]]
    })
}

/// The tick: from, corner, to.
const CHECK: [[f64; 2]; 3] = [[-0.2, 0.03], [-0.07, 0.16], [0.205, -0.15]];

/// So far right of the middle and over it lies the sign that Nova needs the person.
pub fn shoulder(size: f64) -> f64 {
    mix(0.375, 0.35, ((size - 28.0) / 60.0).clamp(0.0, 1.0)) * size
}

fn parts(p: [f64; 8], shut: f64, e: &Cut) -> Vec<Part> {
    let (size, ground, large) = (e.size, Ink::Ground, ((e.size - 28.0) / 60.0).clamp(0.0, 1.0));
    let mut all = vec![];
    let big = mix(0.49, 0.45, large) * size;
    let mut put = |from, to, wide, light: f64, color: Ink| {
        if light > 0.004 {
            let shadow = color == Ink::Ground && wide >= 2.0 * big;
            all.push(Part { from, to, wide, light: light.min(1.0), color, shadow });
        }
    };
    put([0.0; 2], [0.0; 2], 2.0 * big, mix(1.0, 0.5, p[SLEEP]), Ink::White);
    let open = (p[OPEN] * (1.0 - shut)).clamp(0.0, 1.2);
    let lid = 1.0 - open.min(1.0);
    let k = p[TICKS];
    for (side, [a, b]) in [(-1.0, [CHECK[0], CHECK[1]]), (1.0, [CHECK[2], CHECK[1]])] {
        let (x, y) = (b[0] - a[0], b[1] - a[1]);
        let mid = [(a[0] + b[0]) / 2.0 * size, (a[1] + b[1]) / 2.0 * size];
        let wide = mix(mix(e.wide, e.wide * 1.7, lid * lid), e.wide, k);
        let high = mix(mix((e.wide * 0.46).max(1.0), e.high, open), x.hypot(y) * size + e.wide, k);
        let at = [
            mix(side * e.at[0] + p[GX] * e.far[0], mid[0], k),
            mix(e.at[1] + p[GY] * e.far[1] + e.high * 0.12 * lid, mid[1], k),
        ];
        let (sin, cos) = ((-x).atan2(y) * k).sin_cos();
        let (thick, half) = (wide.min(high), (wide.max(high) - wide.min(high)) / 2.0);
        let way = if high >= wide { [-sin * half, cos * half] } else { [cos * half, sin * half] };
        let ends = [[at[0] - way[0], at[1] - way[1]], [at[0] + way[0], at[1] + way[1]]];
        put(ends[0], ends[1], thick, 1.0 - soft(p[SLEEP] * 2.0 - 1.0), ground);
    }
    // Asleep its own shadow comes over it: a moon.
    if p[SLEEP] > 0.004 {
        let far = mix(0.98, 0.3, p[SLEEP]) * size;
        put([far * 0.78, -far * 0.62], [far * 0.78, -far * 0.62], 2.0 * big, 1.0, ground);
    }
    // What needs a person, cut free by a ring of the ground.
    let far = shoulder(size);
    let (at, r) = ([far, -far], size * mix(0.135, 0.11, large) * mix(0.6, 1.0, p[DOT]));
    put(at, at, 2.0 * (r + (size * 0.045).max(1.2)), p[DOT], ground);
    put(at, at, 2.0 * r, p[DOT], Ink::Ask);
    all
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// The mood, for how many pictures, how long the last one can stay (0: not known), and its lines: from, to, how
    /// wide, how light.
    pub type Said = (Mood, u32, f64, &'static [[f64; 6]]);

    /// Goes through it from second 40 on and holds each against what was said.
    pub fn film(size: f64, all: &[Said]) {
        let (mut now, mut t, cut) = (None, 40.0, Cut::new(size, 2.0));
        for (i, (mood, count, wait, lines)) in all.iter().enumerate() {
            let (mut is, mut waits) = (vec![], 0.0);
            for _ in 0..*count {
                t += FRAME;
                (is, _, waits) = draw(&mut now, t, *mood, &cut, false);
            }
            // The picture also goes on while two numbers settle that a disc does not show. Here it may rest by then.
            assert!(*wait == 0.0 || (waits - wait).abs() < 1e-3, "{size} {i}, {mood:?}: waits {waits}, not {wait}");
            assert_eq!(is.len(), lines.len(), "{size} {i}, {mood:?}");
            for (is, want) in is.iter().zip(*lines) {
                let is = [is.from[0], is.from[1], is.to[0], is.to[1], is.wide, is.light];
                let off = is.iter().zip(want).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
                assert!(off < 0.002, "{size} {i}, {mood:?}: {is:?}, not {want:?}");
            }
        }
    }

    /// Pictures drawn in so many seconds, the first of them `after` seconds after it began.
    fn drawn(mood: Mood, still: bool, after: f64, seconds: f64) -> u32 {
        let (mut now, mut due, mut count) = (None, 0.0, 0);
        for i in 0..((after + seconds) / FRAME) as u32 {
            let t = 40.0 + f64::from(i) * FRAME;
            if t >= due {
                due = t + draw(&mut now, t, mood, &Cut::new(28.0, 2.0), still).2;
                count += u32::from(t >= 40.0 + after);
            }
        }
        count
    }

    #[test]
    fn each_shape_holds_the_eyes_and_the_moon_and_an_unknown_one_is_the_first() {
        for (form, name) in Form::ALL {
            assert_eq!(Form::of(&name.to_lowercase()), form);
            assert!(form.edge().iter().all(|[x, y]| (0.8..=1.0001).contains(&x.hypot(*y))), "{name}");
        }
        assert_eq!(Form::of("a shape of next year"), Form::Soft);
    }

    #[test]
    fn its_edge_is_that_of_the_picture() {
        // Every third corner of it, out of `face.js`: where a bend begins, its middle, where it ends.
        let picture = [
            [[0.9088, 0.1609], [0.9468, 0.3217], [0.7981, 0.4856]],
            [[0.7981, 0.4856], [0.6494, 0.6494], [0.4856, 0.7981]],
            [[0.1609, 0.9088], [0.0, 0.8708], [-0.1609, 0.9088]],
            [[-0.7981, -0.4856], [-0.9468, -0.3217], [-0.9088, -0.1609]],
        ];
        for [from, corner, to] in picture {
            // A bend goes half of the way to its corner.
            let middle = [0, 1].map(|k| (from[k] + 2.0 * corner[k] + to[k]) / 4.0);
            for (want, near) in [(from, 0.001), (to, 0.001), (middle, 0.004)] {
                let off = EDGE.iter().map(|at| (at[0] - want[0]).hypot(at[1] - want[1])).fold(9.0, f64::min);
                assert!(off < near, "{want:?} is {off} off the edge");
            }
        }
        assert!(EDGE.iter().all(|[x, y]| x.hypot(*y) <= 1.0));
    }

    #[test]
    fn at_work_light_goes_over_it_without_end_and_at_rest_there_is_none() {
        let (mut now, cut) = (None, Cut::new(28.0, 2.0));
        let mut shines = |mood: Mood, from: f64| -> Vec<_> {
            (0..300)
                .map(|i| draw(&mut now, from + f64::from(i) * FRAME, mood, &cut, false))
                .map(|it| (it.1, it.2))
                .collect()
        };
        assert!(shines(Mood::Rest, 40.0).iter().all(|(shine, _)| shine[0] == 0.0), "at rest it is plain");
        let works = shines(Mood::Works, 45.0).split_off(120);
        // What of the way from corner to corner lies on the face.
        let on = |shine: Shine| (15..=85).map(move |i| lit(shine, f64::from(i) / 100.0));
        let mut before = works[0].0;
        for (shine, wait) in &works[1..] {
            assert!(*wait <= FRAME, "the light does not stand");
            let [dark, bright] = on(*shine).fold([255.0, 0.0], |[a, b]: [f64; 2], v| [a.min(v), b.max(v)]);
            assert!(bright > 225.0 && dark < 195.0, "{shine:?}: from {dark} to {bright}");
            // A picture later it is a little further, and nowhere does it jump.
            let most = on(*shine).zip(on(before)).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
            assert!(most < 5.0 && most > 0.5, "{shine:?}: {most}");
            before = *shine;
        }
        assert_eq!(shines(Mood::Rest, 50.0).last().unwrap().0[0], 0.0, "and it goes out again");
    }

    #[test]
    fn it_looks_about_for_a_while_and_then_nothing_is_drawn_any_more() {
        for mood in [Mood::Rest, Mood::Done, Mood::Listens, Mood::Needs] {
            assert!((20..400).contains(&drawn(mood, false, 0.0, 28.0)), "{mood:?} {}", drawn(mood, false, 0.0, 28.0));
            assert_eq!(drawn(mood, false, 32.0, 3000.0), 0, "{mood:?}");
        }
        assert_eq!(drawn(Mood::Asleep, false, 1.0, 3000.0), 0);
        // At work the light moves in every picture of the screen. It once moved 20 times a second to save work, and a
        // person saw it jerk.
        for mood in [Mood::Thinks, Mood::Works] {
            assert_eq!(drawn(mood, false, 600.0, 60.0), 3600, "{mood:?}");
        }
    }

    #[test]
    fn with_less_motion_each_mood_is_one_picture_and_only_work_gets_brighter_and_darker() {
        for mood in [Mood::Rest, Mood::Listens, Mood::Needs, Mood::Asleep] {
            assert_eq!(drawn(mood, true, 0.0, 600.0), 1, "{mood:?}");
        }
        // These were one picture, too, and somebody who sat there over Remote Desktop took them for stopped.
        for mood in [Mood::Thinks, Mood::Works] {
            let many = drawn(mood, true, 0.0, 600.0);
            assert!((4700..=4801).contains(&many), "eight a second: {mood:?} {many}");
        }
        // Also when it was in another one: it is there at once, and not on its way for ever.
        let (cut, mut now, mut fresh) = (Cut::new(28.0, 2.0), None, None);
        draw(&mut now, 40.0, Mood::Rest, &cut, true);
        let at = |parts: Vec<Part>| parts.iter().map(|it| (it.from, it.to, it.light)).collect::<Vec<_>>();
        let went = at(draw(&mut now, 41.0, Mood::Needs, &cut, true).0);
        assert_eq!(went, at(draw(&mut fresh, 41.0, Mood::Needs, &cut, true).0));
    }

    #[test]
    fn it_never_leaps_also_when_the_mood_changes_on_the_way() {
        const ALL: [Mood; 7] =
            [Mood::Rest, Mood::Listens, Mood::Thinks, Mood::Works, Mood::Needs, Mood::Done, Mood::Asleep];
        let cut = Cut::new(20.0, 2.0);
        for i in 0..343 {
            let way = [ALL[i % 7], ALL[i / 7 % 7], ALL[i / 49]];
            let (mut now, mut t, mut before) = (None, 40.0, None::<Vec<[f64; 2]>>);
            for (mood, count) in way.into_iter().zip([60, 9, 90]) {
                for _ in 0..count {
                    t += FRAME;
                    let parts = draw(&mut now, t, mood, &cut, false).0;
                    // The two eyes, while they are there: the disc is first, and what is cut out later comes and goes.
                    let eyes: Vec<_> =
                        parts.iter().skip(1).take(2).filter(|it| it.wide < 8.0 && it.light > 0.5).collect();
                    let eyes: Vec<_> = eyes.iter().flat_map(|it| [it.from, it.to]).collect();
                    if let Some(before) = before.filter(|b| b.len() == eyes.len()) {
                        let far =
                            before.iter().zip(&eyes).map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).fold(0.0, f64::max);
                        assert!(far < 1.8, "{way:?} at {t}: {far} points in one picture");
                    }
                    before = Some(eyes);
                }
            }
        }
    }
}
