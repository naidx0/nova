//! What says that an agent is at work: the arc in every list, a line that runs round a cell, the hexagon over the box, seven
//! cells that a light goes round, and in the talk seven cells that show what is done this second. Arc and hexagon are the
//! owner's words for the two: by other names of ours each stood in the place of the other.

use std::cell::RefCell;
use std::f64::consts::TAU;
use std::sync::LazyLock;

use nova_desk::Shape;
use stencil_math::Affine2;
use stencil_ui::color::Rgba;
use stencil_ui::gfx::{FillRule, Paint, Path, PathBuilder, Vec2};
use stencil_ui::{PaintCx, Painted, css::Property};

use super::small::{Bit, STILL, breathes};
use super::{lent, mix, under};

/// How long they take from one kind of work into the next, in seconds.
const TURNS: f64 = 0.26;
const THINK: f64 = 0.9;
const TURN: f64 = 1.0 / 1.7;
pub const EARLY: f64 = 4.0;

/// The cells of one talk. When its agent does something else, they go there from where they are at that moment.
pub struct Cells {
    pub does: Shape,
    pub still: bool,
    /// What they are on their way to, and from where and since when.
    goes: Shape,
    from: [Bit; 7],
    since: f64,
    pub ink: Rgba,
}

impl Cells {
    pub fn new(does: Shape) -> Self {
        Self { does, still: false, goes: does, from: cells(does, 0.0), since: 0.0, ink: Rgba::BLACK }
    }

    /// What goes round and round here and since which second, once they have come into it.
    pub fn round(&self, clock: f64) -> Option<(Shape, f64)> {
        (self.goes == self.does && !self.still && clock - self.since > TURNS).then_some((self.goes, self.since))
    }

    /// As they are at this second.
    pub fn at(&mut self, clock: f64) -> [Bit; 7] {
        if self.goes != self.does {
            self.from = self.between(clock);
            (self.goes, self.since) = (self.does, clock);
        }
        self.between(clock)
    }

    fn between(&self, clock: f64) -> [Bit; 7] {
        // Each kind of work begins at its beginning, so that nothing turns over while they still go there.
        let along = clock - self.since;
        let (there, to) = (out(along / TURNS), cells(self.goes, along));
        std::array::from_fn(|i| {
            let ((a, ha, la), (b, hb, lb)) = (self.from[i], to[i]);
            ([mix(a[0], b[0], there), mix(a[1], b[1], there)], mix(ha, hb, there), mix(la, lb, there))
        })
    }
}

/// The edge of a cell that is turned so far. Each corner is a little blunt.
pub fn blunt([x, y]: [f64; 2], half: f64, turn: f64) -> [[f64; 2]; 12] {
    let corner = |i: usize| {
        let (sin, cos) = (turn + i as f64 * TAU / 6.0 - TAU / 4.0).sin_cos();
        [x + half * cos, y + half * sin]
    };
    std::array::from_fn(|i| {
        let (at, to) = (corner(i / 2), corner(i / 2 + if i % 2 == 0 { 5 } else { 1 }));
        [0, 1].map(|k| at[k] + (to[k] - at[k]) * 0.1)
    })
}

/// In the `color` of its place.
fn fill(cx: &mut PaintCx<'_>, all: &[Bit]) {
    let (rect, ink) = (cx.content.raw(), cx.style.color(Property::Color));
    let size = f64::from(rect.w);
    for &([x, y], half, light) in all {
        let edge =
            blunt([x, y], half, 0.0).map(|[x, y]| Vec2::new(rect.x + (x * size) as f32, rect.y + (y * size) as f32));
        let mut path = PathBuilder::with_capacity(12);
        path.push_polyline(&edge, true);
        if let Some(path) = path.finish() {
            cx.scene.fill_path(
                &path,
                FillRule::NonZero,
                Affine2::IDENTITY,
                &Paint::Solid(ink.with_alpha(light as f32)),
            );
        }
    }
}

/// A session at work, where it is one of many: a line that runs along a hexagon round a cell. The clock is the same for all, so
/// forty of them go as one and cost the same pictures. With less motion it only gets brighter and darker.
pub struct Arc {
    pub still: bool,
    pub ink: Rgba,
    /// When it came into the place of a dot, by the clock of the document.
    pub came: Option<f64>,
}

/// What stands over the box while an agent is at work: seven cells that stand, and a light with a tail that goes round the outer
/// six.
pub struct Hexagon {
    pub ink: Rgba,
    pub came: Option<f64>,
}

/// Once round, in seconds.
pub const LAP: f64 = 1.25;
/// Milliseconds that a picture of the light stays at least where we paint it: so it asks for no more than the Comb that turned
/// before it. Whatever else brings a picture shows it as it is then.
const LIGHTS: f64 = 1000.0 / 12.0;
/// So many milliseconds a sign takes to come out of the dot. The system has none before that (`lent::CALM`).
pub const COMES: f64 = 250.0;
/// Half the dot of a session at rest, in the width of a sign.
const DOT: f64 = 0.25;

/// A cell of half a width of 1. Every one is this, only sized and moved, so forty signs cost no edge more than one.
static EDGE: LazyLock<Option<Path>> = LazyLock::new(|| closed(blunt([0.0; 2], 1.0, 0.0)));

fn closed<const N: usize>(edge: [[f64; 2]; N]) -> Option<Path> {
    let mut path = PathBuilder::with_capacity(N);
    path.push_polyline(&edge.map(|[x, y]| Vec2::new(x as f32, y as f32)), true);
    path.finish()
}

// The whole way of the arc and the line on it, as they were made last in a square of 1. All arcs of a picture show the same
// moment, so this serves a list of any length.
thread_local!(static LAST: RefCell<[(Run, Option<Path>); 2]> = const { RefCell::new([([0.0; 3], None), ([0.0; 3], None)]) });

fn cell(cx: &mut PaintCx<'_>, ([x, y], half, light): Bit, ink: Rgba) {
    let (Some(edge), place) = (&*EDGE, cx.content.raw()) else { return };
    let [x, y, half] = [x, y, half].map(|it| it as f32 * place.w);
    let at = Affine2::from_scale_angle_translation(Vec2::splat(half), 0.0, Vec2::new(place.x + x, place.y + y));
    cx.scene.fill_path(edge, FillRule::NonZero, at, &Paint::Solid(ink.with_alpha(light as f32)));
}

/// How far a sign is that came out of a dot: its middle, and all that stands round it. Each is 1 once it is there.
fn comes(cx: &mut PaintCx<'_>, came: &mut Option<f64>, calm: bool) -> [f64; 2] {
    let Some(since) = came.map(|it| cx.now - it).filter(|it| !calm && *it < COMES) else {
        *came = None;
        return [1.0; 2];
    };
    cx.request_frame();
    [out(since / 200.0), soft((since - 50.0) / 200.0)]
}

impl Painted for Hexagon {
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        if !cx.in_view(cx.content) {
            return;
        }
        let calm = cx.doc.reduced_motion;
        let held = under::holds(cx);
        let ink = cx.style.color(Property::Color);
        if lent::is(cx, &mut self.ink) {
            return;
        }
        let breath = if calm { breathes(cx, held) } else { 1.0 };
        let t = if calm { 0.0 } else { (held.unwrap_or(crate::pace::clock(cx.doc)) + EARLY) / 1000.0 };
        let [middle, others] = comes(cx, &mut self.came, crate::pace::at_once(cx.doc) || held.is_some());
        for ((at, half, light), n) in hexagon(t).into_iter().zip(0..) {
            let (half, comes) = if n == MIDDLE { (mix(DOT, half, middle), 1.0) } else { (half, others) };
            cell(cx, (at, half, light * breath * comes), ink);
        }
        if !calm && !cx.doc.occluded() && held.is_none() {
            // Every third of the pictures that the other signs have, or it wakes the window between them.
            let signs = crate::pace::signs(cx.doc);
            let every = (LIGHTS / signs - 1e-3).ceil().max(1.0);
            cx.request_frame_at(next(t, signs / 1000.0, every) * 1000.0 - EARLY);
        }
    }
}

/// The way of one that only waits. No part of it is brighter than another, so nobody takes it for one that runs, and its cell is
/// full.
const WAITS: [Run; 1] = [[0.0, 1.0, 0.32]];

impl Painted for Arc {
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        if !cx.in_view(cx.content) {
            return;
        }
        let calm = self.still || cx.doc.reduced_motion;
        let held = under::holds(cx);
        let (place, ink) = (cx.content.raw(), cx.style.color(Property::Color));
        if lent::is(cx, &mut self.ink) {
            return;
        }
        // One that waits is still for everybody.
        let breath = if calm && !self.still { breathes(cx, held) } else { 1.0 };
        let t = if calm { 0.0 } else { (held.unwrap_or(crate::pace::clock(cx.doc)) + EARLY) / 1000.0 };
        let [middle, others] = comes(cx, &mut self.came, crate::pace::at_once(cx.doc) || held.is_some());
        let ((at, half, light), runs) = arc(t);
        let (light, runs) = if self.still { (1.0, &WAITS[..]) } else { (light, &runs[..]) };
        cell(cx, (at, mix(DOT, half, middle), light * breath), ink);
        let to = Affine2::from_scale_angle_translation(Vec2::splat(place.w), 0.0, Vec2::new(place.x, place.y));
        LAST.with_borrow_mut(|last| {
            for ((of, path), run) in last.iter_mut().zip(runs) {
                // The light is no part of an edge.
                if of[..2] != run[..2] {
                    (*of, *path) = (*run, closed(edge(*run)));
                }
                if let Some(path) = path {
                    let ink = ink.with_alpha((run[2] * breath * others) as f32);
                    cx.scene.fill_path(path, FillRule::NonZero, to, &Paint::Solid(ink));
                }
            }
        });
        if !calm && !cx.doc.occluded() && held.is_none() {
            cx.request_frame_at(next(t, crate::pace::signs(cx.doc) / 1000.0, 1.0) * 1000.0 - EARLY);
        }
    }
}

/// When the next picture comes, with pictures that lie so far `apart`, all in seconds, and of those only one in so many. All
/// count the same ones, or two that mean one moment wake the window twice for it.
pub fn next(t: f64, apart: f64, every: f64) -> f64 {
    // A hair more, so that one that lies on the very moment is not the one before it.
    (((t / apart + 1e-6).floor() + 1.0) / every).ceil() * every * apart
}

/// Which one of them lies in the middle.
const MIDDLE: usize = 6;
/// From the middle to each of the six, and from the middle of a cell to its corner. So a line of a whole dot stays between
/// two of them at 14 points.
const WAY: f64 = 0.345;
const CORNER: f64 = 0.148;

/// The cells at this second in a square of 1: the six by the clock, and the middle.
pub fn hexagon(t: f64) -> [Bit; 7] {
    // After a round it is where it began, also after a week.
    let head = t.rem_euclid(LAP) / LAP * 6.0;
    std::array::from_fn(|i| {
        if i == MIDDLE {
            return ([0.5; 2], CORNER, 0.5);
        }
        let (sin, cos) = ((i as f64 + 0.5) * TAU / 6.0).sin_cos();
        // So many places the light is past this one. It comes softly before it, too: else there is a seam.
        let past = (head - i as f64).rem_euclid(6.0);
        let light = if past > 4.5 { soft((past - 4.5) / 1.5) } else { (1.0 - past / 3.6).max(0.0).powf(1.4) };
        ([0.5 + WAY * sin, 0.5 - WAY * cos], CORNER, 0.22 + 0.78 * light)
    })
}

/// From the middle of the hexagon to its corners, how round those are, and how wide the line is.
const FAR: f64 = 0.41;
const BENDS: f64 = 0.16;
pub const WIDE: f64 = 0.115;

/// A part of the way: where it begins and how long it is, both in rounds, and its light.
pub type Run = [f64; 3];

/// Where one is after so much of a round, and so far outside of the way, in a square of 1: first the corner, then the side.
fn along(part: f64, beside: f64) -> [f64; 2] {
    // So long is a side, and so far from the middle lies what a corner bends round.
    let side = FAR - BENDS * 2.0 / 3f64.sqrt();
    let bend = BENDS * TAU / 6.0;
    let at = part.rem_euclid(1.0) * 6.0;
    let far = at.fract() * (side + bend);
    let (over, corner) = ((far - bend).max(0.0), at.floor() * TAU / 6.0);
    let turn = corner + ((far / bend).min(1.0) - 0.5) * TAU / 6.0;
    let ((sin, cos), (out, up), bends) = (turn.sin_cos(), corner.sin_cos(), BENDS + beside);
    [0.5 + side * out + bends * sin + over * cos, 0.5 - side * up - bends * cos + over * sin]
}

/// The points of a part, near enough to each other for a round corner.
pub fn points([from, long, _]: Run) -> [[f64; 2]; 61] {
    std::array::from_fn(|n| along(from + long * n as f64 / 60.0, 0.0))
}

/// How many of them were made.
#[cfg(test)]
thread_local!(pub static EDGES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });

/// The edge of the line on that part, with round ends. The kit makes those of a few straight pieces, and at 14 points one sees it.
fn edge([from, long, _]: Run) -> [[f64; 2]; 144] {
    #[cfg(test)]
    EDGES.set(EDGES.get() + 1);
    let at = |n: usize, beside: f64| along(from + long * n as f64 / 60.0, beside * WIDE / 2.0);
    // Half round an end, from one side of the line to the other.
    let end = |of: usize, n: usize, beside: f64| {
        let (sin, cos) = (n as f64 / 12.0 * TAU / 2.0).sin_cos();
        let ([x, y], [side_x, side_y]) = (at(of, 0.0), at(of, beside));
        let [dx, dy] = [side_x - x, side_y - y];
        [x + dx * cos - dy * sin, y + dy * cos + dx * sin]
    };
    std::array::from_fn(|n| match n {
        0..=60 => at(n, 1.0),
        61..=71 => end(60, n - 60, 1.0),
        72..=132 => at(132 - n, -1.0),
        _ => end(0, n - 132, -1.0),
    })
}

/// The cell in the middle at this second in a square of 1, the whole way, and the line on it.
pub fn arc(t: f64) -> (Bit, [Run; 2]) {
    // It grows and shrinks once in two rounds, and then it is where it began, also after a week.
    let head = t.rem_euclid(2.0 * LAP) / LAP;
    let long = 0.4 + 0.12 * (head * TAU / 2.0).sin();
    (([0.5; 2], 0.15, 0.5), [[0.0, 1.0, 0.14], [head - long, long, 1.0]])
}

impl Painted for Cells {
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        if !cx.in_view(cx.content) {
            return;
        }
        let less = cx.doc.reduced_motion;
        let calm = self.still || less;
        if lent::is(cx, &mut self.ink) {
            return;
        }
        let held = under::holds(cx);
        let mut all =
            if calm { cells(self.does, STILL) } else { self.at(held.unwrap_or(crate::pace::clock(cx.doc)) / 1000.0) };
        // One whose computer is away is still for everybody.
        if less && !self.still {
            let breath = breathes(cx, held);
            all.iter_mut().for_each(|it| it.2 *= breath);
        }
        fill(cx, &all);
        if !calm && !cx.doc.occluded() && held.is_none() {
            // Hold the last picture of a turn or a full row of cells until movement resumes.
            let t = cx.now / 1000.0 - self.since;
            let wait = match self.does {
                Shape::Think if (t / THINK).fract() >= TURN => THINK - t.rem_euclid(THINK),
                Shape::Write if (7.0..9.0).contains(&writing(t)) => (9.0 - writing(t)) / 5.0,
                _ => 0.0,
            };
            if wait > 0.0 {
                cx.request_frame_at(cx.now + wait * 1000.0);
            } else {
                // All cells in the same pictures, also while a person moves something and there are more. In one of 30 a
                // second they go half a point at most, so only from one kind of work into the next there are twice as many.
                // A little early: one that comes at the very moment has it already.
                let step = crate::pace::signs(cx.doc) / if t < TURNS { 2.0 } else { 1.0 };
                cx.request_frame_at((((cx.now + EARLY) / step).floor() + 1.0) * step - EARLY);
            }
        }
    }
}

/// The seven cells of a honeycomb, by rows: how many steps each lies from the middle.
const CELLS: [[f64; 2]; 7] = [[-0.5, -1.0], [0.5, -1.0], [-1.0, 0.0], [0.0, 0.0], [1.0, 0.0], [-0.5, 1.0], [0.5, 1.0]];
/// Which one of the outer six it is, by the clock.
const ROUND: [Option<u8>; 7] = [Some(0), Some(1), Some(5), None, Some(2), Some(4), Some(3)];
/// From the middle of a cell to its corner.
const HALF: f64 = 0.158;

/// What an agent does this second, in a square of 1. Thinking turns by a sixth and rests; reading goes down the rows;
/// writing fills one after the other and fades; running goes round.
pub fn cells(does: Shape, t: f64) -> [Bit; 7] {
    let next = HALF * 3f64.sqrt() + 0.052;
    std::array::from_fn(|i| {
        let [x, y] = [CELLS[i][0] * next, CELLS[i][1] * next * 0.75f64.sqrt()];
        let lit = |v: f64| 0.26 + 0.74 * v;
        let (at, half, light) = match does {
            Shape::Think => {
                let turned = soft((t / THINK).fract() / TURN);
                let ((sin, cos), way) = ((turned * TAU / 6.0).sin_cos(), (turned * TAU / 2.0).sin());
                let near = 1.0 - 0.2 * way;
                let at = [(x * cos - y * sin) * near, (x * sin + y * cos) * near];
                (at, HALF, if ROUND[i].is_none() { 1.0 } else { 0.5 + 0.3 * way })
            }
            Shape::Read => {
                // The light that comes next is already on its way to the first row when this one leaves the last.
                let far = (t * 3.0).rem_euclid(4.0) - CELLS[i][1] - 1.6;
                let far = far.abs().min((far - 4.0).abs());
                ([x, y], HALF, lit(soft(1.0 - far * 0.8)))
            }
            Shape::Write => {
                let come = writing(t);
                let full = (come - i as f64).clamp(0.0, 1.0);
                let (large, light) = if come > 9.0 { (10.0 - come, 10.0 - come) } else { (out(full), full) };
                ([x, y], HALF * (0.72 + 0.28 * large), 0.24 + 0.76 * light)
            }
            Shape::Run | Shape::Helpers => {
                let behind = ROUND[i].map(|at| (t * 8.0 - f64::from(at)).rem_euclid(6.0));
                ([x, y], HALF, lit(behind.map_or(0.0, |far| (1.0 - far / 3.6).max(far * 2.0 - 11.0).max(0.0))))
            }
        };
        (at.map(|v| v + 0.5), half, light)
    })
}

fn writing(t: f64) -> f64 {
    (t * 5.0).rem_euclid(10.0)
}

/// Slow, fast and slow again, from 0 to 1.
fn soft(part: f64) -> f64 {
    let v = part.clamp(0.0, 1.0);
    v * v * (3.0 - 2.0 * v)
}

/// Fast, and then it lands.
pub fn out(part: f64) -> f64 {
    1.0 - (1.0 - part.clamp(0.0, 1.0)).powi(3)
}
