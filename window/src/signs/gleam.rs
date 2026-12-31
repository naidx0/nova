//! The light over the sign of a helper that is at work. It goes with the light over the words of the same talk, one sign after
//! the other, and then all of them rest: so it is seen in pictures that are drawn anyway. Where the system plays the signs it
//! has this light, too.

use stencil_math::Affine2;
use stencil_ui::color::Rgba;
use stencil_ui::gfx::{FillRule, Gradient, GradientGeometry, Paint, PathBuilder, Stop, Vec2};
use stencil_ui::{Document, NodeId, PaintCx, Painted, css::Property, ui};

use super::cells::{self, EARLY};
<<<<<<< the-base
use super::{lent, small, under};
||||||| 993d694b1b
=======
use super::under;
>>>>>>> as-it-was
use crate::clock;

/// So long it is on its way over one of them.
pub const OVER: f64 = 520.0;
/// So much later it comes to the next one, and so many follow each other. In one of twenty three go together.
const LATER: f64 = 60.0;
const WAVE: usize = 7;
/// How bright it is in its middle.
const LIGHT: f64 = 0.62;
/// The most of it over a whole sign, for whoever wants less motion.
const CALM: f64 = 0.4;
/// How wide it is, measured by the sign.
const WIDE: f64 = 0.9;
/// So far it is from the middle of a sign to its corners, as own/cell.svg, whose corners are round.
pub const HALF: f64 = 0.487;
/// From one edge of the light to the other it is as bright as this at each step.
const STEPS: usize = 8;
fn bright(step: usize) -> f64 {
    (0.5 - 0.5 * (step as f64 / STEPS as f64 * std::f64::consts::TAU).cos()) * LIGHT
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Goes {
    /// At work, the helper with this place.
    Round(usize),
    /// Once more, since this moment of the document: it is done.
    Once(f64),
}

pub struct Gleam {
    goes: Goes,
    #[cfg(test)]
    pub turns: bool,
}

impl Gleam {
    pub fn at_work(&self) -> bool {
        matches!(self.goes, Goes::Round(_))
    }
}

/// How far the light is, from 0 to 1, and in how many milliseconds it moves next. None: never again.
pub fn far(goes: Goes, light: f64, now: f64) -> (Option<f64>, Option<f64>) {
    let (since, again) = match goes {
        Goes::Round(place) => ((light - (place % WAVE) as f64 * LATER).rem_euclid(clock::WORDS), true),
        Goes::Once(from) => (now - from, false),
    };
    if (0.0..OVER).contains(&since) {
        (Some(since / OVER), Some(0.0))
    } else {
        (None, again.then(|| clock::WORDS - since))
    }
}

/// Over the sign that this node is.
pub fn over(doc: &mut Document, at: NodeId, goes: Goes) -> NodeId {
    let node = ui!(retain doc, at => <i class="gleam"></i>);
    if doc
        .painted::<Gleam>(node)
        .is_none_or(|it| it.goes != goes && !matches!((it.goes, goes), (Goes::Once(_), Goes::Once(_))))
    {
        doc.set_painted(
            node,
            Gleam {
                goes,
                #[cfg(test)]
                turns: false,
            },
        );
    }
    if matches!(goes, Goes::Round(_)) {
        lent::offers(doc, node);
    }
    node
}

impl Gleam {
    /// Which helper it goes over again and again, and since which millisecond of the document.
    pub fn round(&self, doc: &Document) -> Option<(usize, f64)> {
        let Goes::Round(place) = self.goes else { return None };
        Some((place, clock::began(doc).unwrap_or(0.0) + (place % WAVE) as f64 * LATER))
    }
}

/// As a picture for a system that moves it. It lies aslant, so on its way to the lower right it looks as if it went to the
/// right alone. `size`: how wide the sign is, in dots. `above`: so many lie over the sign in the picture, which is `high`.
/// Then where it begins, measured from the sign, and how far it goes until it comes again.
pub fn passes(size: f64, above: f64, high: usize) -> (nova_windows::Still, [f64; 2]) {
    let band = 2.0 * WIDE * size;
    let wide = (band + size).ceil() as usize;
    let dot = |x: usize, y: usize| {
        let at = ((x + y + 1) as f64 - above - size) / band * STEPS as f64;
        if !(0.0..STEPS as f64).contains(&at) {
            return [0; 4];
        }
        let (step, near) = (at as usize, at.fract());
        super::still::dot(Rgba::WHITE, bright(step) * (1.0 - near) + bright(step + 1) * near)
    };
    let dots = (0..high).flat_map(|y| (0..wide).flat_map(move |x| dot(x, y))).collect();
    (nova_windows::Still { wide, high, dots }, [-band - size, (band + 2.0 * size) * clock::WORDS / OVER])
}

impl Painted for Gleam {
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        if !cx.in_view(cx.content) || cx.doc.state::<lent::Lent>(cx.node).is_some() {
            return;
        }
<<<<<<< the-base
        if cx.doc.reduced_motion {
            // Nothing goes over it. All of it gets brighter and darker while it works.
            if matches!(self.goes, Goes::Round(_)) {
                let held = under::holds(cx);
                let light = CALM * small::breathes(cx, held);
                cell(cx, 0.0, &Paint::Solid(Rgba::WHITE.with_alpha(light as f32)));
            }
            return;
        }
        let held = under::holds(cx);
        let ago = cx.now - held.unwrap_or(cx.now);
        let (far, next) = far(self.goes, clock::light(cx.doc) - ago, cx.now - ago);
||||||| 993d694b1b
        let (far, next) = far(self.goes, clock::light(cx.doc), cx.now);
=======
        let held = under::holds(cx);
        let ago = cx.now - held.unwrap_or(cx.now);
        let (far, next) = far(self.goes, clock::light(cx.doc) - ago, cx.now - ago);
>>>>>>> as-it-was
        #[cfg(test)]
        if self.turns {
            turned(cx, far.unwrap_or(0.0));
        }
        #[cfg(test)]
        let far = far.filter(|_| !self.turns);
        if let Some(far) = far {
            light(cx, far);
        }
        let Some(next) = next.filter(|_| !cx.doc.occluded() && held.is_none()) else { return };
        // In the same pictures as the cells.
        let step = crate::pace::apart(cx.doc) * 2.0;
        cx.request_frame_at((((cx.now + next + EARLY) / step).floor() + 1.0) * step - EARLY);
    }
}

fn cell(cx: &mut PaintCx<'_>, turn: f64, paint: &Paint) {
    let rect = cx.content.raw();
    let size = f64::from(rect.w);
    let (sin, cos) = turn.sin_cos();
    let edge = cells::blunt([0.0, 0.0], HALF, 0.0).map(|[x, y]| {
        let [x, y] = [x * cos - y * sin + 0.5, x * sin + y * cos + 0.5];
        Vec2::new(rect.x + (x * size) as f32, rect.y + (y * size) as f32)
    });
    let mut path = PathBuilder::with_capacity(12);
    path.push_polyline(&edge, true);
    if let Some(path) = path.finish() {
        cx.scene.fill_path(&path, FillRule::NonZero, Affine2::IDENTITY, paint);
    }
}

/// From the upper left to the lower right, bright in its middle and gone at its edges.
fn light(cx: &mut PaintCx<'_>, far: f64) {
    let (rect, size) = (cx.content.raw(), f64::from(cx.content.raw().w));
    let middle = -WIDE / 2.0 + far * (1.0 + WIDE);
    let at = |along: f64| Vec2::new(rect.x + (along * size) as f32, rect.y + (along * size) as f32);
    let stops =
        (0..=STEPS).map(|i| Stop { offset: i as f32 / STEPS as f32, color: Rgba::WHITE.with_alpha(bright(i) as f32) });
    let line = GradientGeometry::Linear { start: at(middle - WIDE / 2.0), end: at(middle + WIDE / 2.0) };
    let paint = Paint::Gradient(Gradient::new(line, stops.collect::<Vec<_>>()));
    cell(cx, 0.0, &paint);
}

/// The other way, to look at both: the ground goes round by a sixth, and the picture in it stays.
#[cfg(test)]
fn turned(cx: &mut PaintCx<'_>, far: f64) {
    let ink = cx.style.color(Property::Color);
    let soft = far * far * (3.0 - 2.0 * far);
    cell(cx, soft * std::f64::consts::TAU / 6.0, &Paint::Solid(ink));
}
