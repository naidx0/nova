//! How far a plan or a list is, in one sign: a ring with a part for each step. What is done is full, what is at work half lit,
//! what is to come pale. Of many steps it is one ring that fills.

use nova_desk::Far;
use stencil_math::Affine2;
use stencil_ui::css::Property;
use stencil_ui::gfx::{LineCap, Paint, PathBuilder, StrokeStyle, Vec2};
use stencil_ui::{Document, NodeId, PaintCx, Painted, ui};

/// From its middle to its line, in points. It stands in a square of 16.
pub const WAY: f32 = 6.0;
const WIDE: f32 = 2.0;
/// Between two parts, in points along the ring.
const GAP: f32 = 2.0;
/// Of more than these none could be told from the next.
const MOST: usize = 8;

struct Ring(Vec<Far>);

/// Its place, the ring in the ink of what stands there. The words beside it, or the name of its button, say the same.
pub fn draw(doc: &mut Document, at: NodeId, steps: &[Far]) -> NodeId {
    let node = ui!(retain doc, at => <i class="plan-strokes" aria-hidden="true"></i>);
    if doc.painted::<Ring>(node).is_none_or(|it| it.0 != steps) {
        doc.set_painted(node, Ring(steps.to_vec()));
    }
    node
}

fn light(far: Far) -> f32 {
    match far {
        Far::Done => 1.0,
        Far::Works | Far::Waits | Far::Stopped => 0.62,
        Far::ToCome => 0.26,
    }
}

/// From where to where round the ring, of 1 and from its top, and how bright.
fn parts(steps: &[Far]) -> Vec<(f32, f32, f32)> {
    let one = 1.0 / steps.len().max(1) as f32;
    if steps.len() <= MOST {
        // One step has no neighbour, and its ring is whole.
        let gap = if steps.len() > 1 { GAP / (std::f32::consts::TAU * WAY) / 2.0 } else { 0.0 };
        let part = |(at, far): (usize, &Far)| (at as f32 * one + gap, (at + 1) as f32 * one - gap, light(*far));
        return steps.iter().enumerate().map(part).collect();
    }
    let done = steps.iter().filter(|it| **it == Far::Done).count() as f32 * one;
    let now = steps.iter().filter(|it| !matches!(it, Far::Done | Far::ToCome)).count() as f32 * one;
    let all = [(0.0, done, Far::Done), (done, done + now, Far::Works), (done + now, 1.0, Far::ToCome)];
    all.into_iter().filter(|it| it.1 - it.0 > 1e-4).map(|(from, to, far)| (from, to, light(far))).collect()
}

/// The strokes that stand for these steps.
pub fn of(steps: &[Far]) -> Vec<Far> {
    steps.to_vec()
}

impl Painted for Ring {
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        if !cx.in_view(cx.content) {
            return;
        }
        let (rect, ink) = (cx.content.raw(), cx.style.color(Property::Color));
        let middle = Vec2::new(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        for (from, to, light) in parts(&self.0) {
            // As many short lines as make it round at every scale.
            let lines = ((to - from) * 96.0).ceil().max(2.0) as usize;
            let on = |n: usize| {
                let (sin, cos) = ((from + (to - from) * n as f32 / lines as f32) * std::f32::consts::TAU).sin_cos();
                Vec2::new(middle.x + sin * WAY, middle.y - cos * WAY)
            };
            let line: Vec<_> = (0..=lines).map(on).collect();
            let mut path = PathBuilder::with_capacity(line.len());
            path.push_polyline(&line, false);
            let stroke = StrokeStyle { width: WIDE, cap: LineCap::Butt, ..StrokeStyle::default() };
            if let Some(path) = path.finish() {
                cx.scene.stroke_path(&path, &stroke, Affine2::IDENTITY, &Paint::Solid(ink.with_alpha(ink.a() * light)));
            }
        }
    }
}

/// How many steps it says are done, at work and to come.
#[cfg(test)]
pub fn says(doc: &Document, node: NodeId) -> [usize; 3] {
    let it = doc.painted::<Ring>(node).expect("a ring");
    let count = |is: &dyn Fn(&Far) -> bool| it.0.iter().filter(|it| is(it)).count();
    let (done, come) = (count(&|it| *it == Far::Done), count(&|it| *it == Far::ToCome));
    [done, it.0.len() - done - come, come]
}
