//! What an agent does this second: seven cells of a honeycomb. The arithmetic is that of sign 8 in
//! `docs/ideas/signs/second.html`.

use std::f64::consts::TAU;
use std::sync::LazyLock;

use nova_desk::Shape;
use stencil_math::Affine2;
use stencil_ui::color::Rgba;
use stencil_ui::gfx::{FillRule, Paint, Path, PathBuilder, Vec2};
use stencil_ui::{PaintCx, Painted, css::Property};

<<<<<<< the-base
use super::small::{Bit, STILL, breathes};
use super::{lent, mix, under};
||||||| 993d694b1b
use super::small::{Bit, STILL};
use super::{lent, mix};
=======
use super::small::{Bit, STILL};
use super::{lent, mix, under};
>>>>>>> as-it-was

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

/// A session at work: seven cells that turn one step, rest, and turn again. The clock is the same for all, so thirty of them
/// turn as one and cost the same few pictures, and while they rest nobody asks for any. Still it asks for none. With less
/// motion it stays in its place and only gets brighter and darker.
pub struct Ring {
    pub still: bool,
    pub ink: Rgba,
}

/// One step of it with its rest, in seconds, and how much of that it moves.
pub const STEP: f64 = 1.5;
pub const MOVES: f64 = 0.42;

/// A cell of half a width of 1. Every one is this, only turned, sized and moved, so forty signs cost no edge more than one.
static EDGE: LazyLock<Option<Path>> = LazyLock::new(|| {
    let mut path = PathBuilder::with_capacity(12);
    path.push_polyline(&blunt([0.0; 2], 1.0, 0.0).map(|[x, y]| Vec2::new(x as f32, y as f32)), true);
    path.finish()
});

impl Painted for Ring {
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        if !cx.in_view(cx.content) {
            return;
        }
        let calm = self.still || cx.doc.reduced_motion;
<<<<<<< the-base
        let held = under::holds(cx);
||||||| 993d694b1b
        let step = if calm { 0 } else { ((cx.now + EARLY) / STAYS).floor() as i64 };
        // At three points across nobody sees corners, and a path for each cell cost ten times as much.
=======
        let held = under::holds(cx);
        let step = if calm { 0 } else { ((held.unwrap_or(cx.now) + EARLY) / STAYS).floor() as i64 };
        // At three points across nobody sees corners, and a path for each cell cost ten times as much.
>>>>>>> as-it-was
        let (place, ink) = (cx.content.raw(), cx.style.color(Property::Color));
        if lent::is(cx, &mut self.ink) {
            return;
        }
        // One that waits is still for everybody.
        let breath = if calm && !self.still { breathes(cx, held) } else { 1.0 };
        let t = if calm { 0.0 } else { (held.unwrap_or(cx.now) + EARLY) / 1000.0 };
        for ((([x, y], half, light), turn), n) in comb(t).into_iter().zip(0..) {
            let Some(edge) = &*EDGE else { break };
            let light = if self.still && n != MIDDLE { 0.32 } else { light * breath };
            let [x, y, half] = [x, y, half].map(|it| it as f32 * place.w);
            let at = Affine2::from_scale_angle_translation(
                Vec2::splat(half),
                turn as f32,
                Vec2::new(place.x + x, place.y + y),
            );
            cx.scene.fill_path(edge, FillRule::NonZero, at, &Paint::Solid(ink.with_alpha(light as f32)));
        }
<<<<<<< the-base
        if !calm && !cx.doc.occluded() && held.is_none() {
            let apart = crate::pace::apart(cx.doc) * 2.0;
            cx.request_frame_at(next_of_comb(t, apart / 1000.0) * 1000.0 - EARLY);
||||||| 993d694b1b
        if !calm && !cx.doc.occluded() {
            cx.request_frame_at((step + 1) as f64 * STAYS - EARLY);
=======
        if !calm && !cx.doc.occluded() && held.is_none() {
            cx.request_frame_at((step + 1) as f64 * STAYS - EARLY);
>>>>>>> as-it-was
        }
    }
}

/// When it looks another way next, with pictures that lie so far `apart`, all in seconds. The first of a step is the one in
/// which it has begun to move, and the last the one in which it rests.
pub fn next_of_comb(t: f64, apart: f64) -> f64 {
    let step = (t / STEP).floor();
    let from = if t / STEP - step < MOVES { t } else { (step + 1.0) * STEP };
    // A hair more, so that one that lies on the very moment is not the one before it.
    ((from / apart + 1e-6).floor() + 1.0) * apart
}

/// Which one of them lies in the middle.
const MIDDLE: usize = 6;

/// The cells at this second in a square of 1, and how far each is turned. The arithmetic is that of the Comb in
/// `docs/ideas/signs/at-work.html`.
pub fn comb(t: f64) -> [(Bit, f64); 7] {
    let (step, part) = ((t / STEP).floor(), (t / STEP).rem_euclid(1.0) / MOVES);
    // After six steps it is where it began, also after a week.
    let turn = (step.rem_euclid(6.0) + soft(part)) * TAU / 6.0;
    let pull = (part.min(1.0) * TAU / 2.0).sin();
    std::array::from_fn(|i| {
        if i == MIDDLE {
            return (([0.5; 2], HALF * (1.0 - 0.35 * pull), 1.0), -turn);
        }
        let ((sin, cos), way) = ((turn + (i as f64 + 0.5) * TAU / 6.0).sin_cos(), 0.335 - 0.045 * pull);
        (([0.5 + way * sin, 0.5 - way * cos], HALF, 0.5 + 0.1 * i as f64), turn)
    })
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
<<<<<<< the-base
        let held = under::holds(cx);
        let mut all = if calm { cells(self.does, STILL) } else { self.at(held.unwrap_or(cx.now) / 1000.0) };
        // One whose computer is away is still for everybody.
        if less && !self.still {
            let breath = breathes(cx, held);
            all.iter_mut().for_each(|it| it.2 *= breath);
        }
||||||| 993d694b1b
        let all = if calm { cells(self.does, STILL) } else { self.at(cx.now / 1000.0) };
=======
        let held = under::holds(cx);
        let all = if calm { cells(self.does, STILL) } else { self.at(held.unwrap_or(cx.now) / 1000.0) };
>>>>>>> as-it-was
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
                let step = crate::pace::apart(cx.doc) * if t < TURNS { 1.0 } else { 2.0 };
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
