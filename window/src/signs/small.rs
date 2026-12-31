//! Three dots where Nova itself writes. Each stands still and only gets brighter and darker, and nothing lies behind it.
//! The arithmetic is that of `docs/ideas/fifth/signs.js`.

use std::f64::consts::TAU;

use super::cells::EARLY;
use super::{lent, under};
use stencil_ui::color::Rgba;
use stencil_ui::gfx::{Paint, Radii, Rect};
use stencil_ui::{PaintCx, Painted, css::Property};

/// Who wants less motion sees it as it is at this second, and it only gets brighter and darker (`breathes`).
pub const STILL: f64 = 0.6;

/// Milliseconds from bright over dark to bright, as long as the light over the words takes to come again.
const BREATH: f64 = 2400.0;

/// Milliseconds between two pictures of a breath.
const STAYS: f64 = 125.0;

/// In points, each way.
pub const SIZE: f64 = 15.0;

/// Nova writes, and nobody else has this: a light goes along three dots.
pub struct Dots {
    pub ink: Rgba,
}

impl Painted for Dots {
    /// In the `color` of its place. The clock is the same for all, so what works beside each other keeps step.
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        if !cx.in_view(cx.content) {
            return;
        }
        let still = cx.doc.reduced_motion;
        let (rect, ink) = (cx.content.raw(), cx.style.color(Property::Color));
        if lent::is(cx, &mut self.ink) {
            return;
        }
<<<<<<< the-base
        let held = under::holds(cx);
        let breath = if still { breathes(cx, held) } else { 1.0 };
        for ([x, y], half, light) in dots(if still { STILL } else { held.unwrap_or(cx.now) / 1000.0 }, SIZE) {
||||||| 993d694b1b
        for ([x, y], half, light) in dots(if still { STILL } else { cx.now / 1000.0 }, SIZE) {
=======
        let held = under::holds(cx);
        for ([x, y], half, light) in dots(if still { STILL } else { held.unwrap_or(cx.now) / 1000.0 }, SIZE) {
>>>>>>> as-it-was
            let [x, y] = [rect.x + (x - half) as f32, rect.y + (y - half) as f32];
            let wide = 2.0 * half as f32;
            cx.scene.fill(
                Rect::new(x, y, wide, wide),
                Radii::all(half as f32),
                &Paint::Solid(ink.with_alpha((light * breath) as f32)),
            );
        }
        if !still && !cx.doc.occluded() && held.is_none() {
            // They only get brighter and darker, so 30 a second are enough, in the same pictures as the cells.
            let step = crate::pace::apart(cx.doc) * 2.0;
            cx.request_frame_at((((cx.now + EARLY) / step).floor() + 1.0) * step - EARLY);
        }
    }
}

/// How bright a sign that works is at this moment, of 1, for whoever wants less motion.
pub fn breath(now: f64) -> f64 {
    0.5 + 0.5 * wave(now / BREATH)
}

/// When it is another one next: eight times a second, all signs in the same pictures.
pub fn next_breath(now: f64) -> f64 {
    (((now + EARLY) / STAYS).floor() + 1.0) * STAYS - EARLY
}

/// How bright it is in this picture, and the next one is asked for. `held` as `under::holds` says it.
pub fn breathes(cx: &mut PaintCx<'_>, held: Option<f64>) -> f64 {
    if !cx.doc.occluded() && held.is_none() {
        cx.request_frame_at(next_breath(cx.now));
    }
    breath(held.unwrap_or(cx.now))
}

/// What a sign is made of: the middle, half its width and how bright, of 1.
pub type Bit = ([f64; 2], f64, f64);

/// The light at this part of its way, of 1. It comes round to the same place, also after a week.
pub fn wave(part: f64) -> f64 {
    let v = 0.5 + 0.5 * (part.rem_euclid(1.0) * TAU).cos();
    v * v * (3.0 - 2.0 * v)
}

/// Three dots in the middle of its square, one after the other a third of the way later, so that together they are always
/// as bright.
pub fn dots(t: f64, size: f64) -> impl Iterator<Item = Bit> {
    (0..3).map(move |i| {
        let v = wave(t * 0.75 - f64::from(i) / 3.0);
        ([size * (0.5 + (f64::from(i) - 1.0) * 0.34), size * 0.5], size * (0.085 + 0.02 * v), 0.26 + 0.74 * v)
    })
}
