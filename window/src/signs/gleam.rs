//! The light over the sign of a helper that is at work. It goes with the light over the words of the same talk, one sign after
//! the other, and then all of them rest: so it is seen in pictures that are drawn anyway.

use stencil_math::Affine2;
use stencil_ui::color::Rgba;
use stencil_ui::gfx::{FillRule, Gradient, GradientGeometry, Paint, PathBuilder, Stop, Vec2};
use stencil_ui::{Document, NodeId, PaintCx, Painted, css::Property, ui};

use super::cells::{self, EARLY};
use super::under;
use crate::clock;

/// So long it is on its way over one of them.
pub const OVER: f64 = 520.0;
/// So much later it comes to the next one, and so many follow each other. In one of twenty three go together.
const LATER: f64 = 60.0;
const WAVE: usize = 7;
/// How bright it is in its middle.
const LIGHT: f32 = 0.62;
/// How wide it is, measured by the sign.
const WIDE: f64 = 0.9;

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
    node
}

impl Painted for Gleam {
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        if !cx.in_view(cx.content) || cx.doc.reduced_motion {
            return;
        }
        let held = under::holds(cx);
        let ago = cx.now - held.unwrap_or(cx.now);
        let (far, next) = far(self.goes, clock::light(cx.doc) - ago, cx.now - ago);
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
    // As own/cell.svg, whose corners are round.
    let edge = cells::blunt([0.0, 0.0], 0.487).map(|[x, y]| {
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
    const STEPS: usize = 8;
    let (rect, size) = (cx.content.raw(), f64::from(cx.content.raw().w));
    let middle = -WIDE / 2.0 + far * (1.0 + WIDE);
    let at = |along: f64| Vec2::new(rect.x + (along * size) as f32, rect.y + (along * size) as f32);
    let stops = (0..=STEPS).map(|i| {
        let along = i as f32 / STEPS as f32;
        let bright = 0.5 - 0.5 * (f64::from(along) * std::f64::consts::TAU).cos();
        Stop { offset: along, color: Rgba::WHITE.with_alpha(bright as f32 * LIGHT) }
    });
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
