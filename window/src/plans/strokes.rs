//! How far a plan or a list is, in one sign: short upright strokes, one for each step. What is done is a light blue, what runs
//! the brightest, what is to come pale. No ring: every ring for a number is out (50, 51).

use nova_desk::Far;
use stencil_ui::css::Property;
use stencil_ui::gfx::{Paint, Radii, Rect};
use stencil_ui::{Document, NodeId, PaintCx, Painted, ui};

/// In points: how wide a stroke is, and from one to the next.
const WIDE: f32 = 2.0;
const NEXT: f32 = 4.0;
/// Of more steps than these the strokes fill.
const MOST: usize = 6;

struct Strokes(Vec<Far>);

/// The words beside it, or the name of its button, say the same.
pub fn draw(doc: &mut Document, at: NodeId, steps: &[Far]) -> NodeId {
    let wide = of(steps).len().max(1) as f32 * NEXT - (NEXT - WIDE);
    let node =
        ui!(retain doc, at => <i class="plan-strokes" style={format!("width: {wide}px")} aria-hidden="true"></i>);
    if doc.painted::<Strokes>(node).is_none_or(|it| it.0 != steps) {
        doc.set_painted(node, Strokes(steps.to_vec()));
    }
    node
}

/// Its colour, one of tokens.css, and how much of it. At one that waits or stopped nobody works, so it is not as bright.
fn ink(far: Far) -> (&'static str, f32) {
    match far {
        Far::Done => ("--plan-done", 1.0),
        Far::Works => ("--words", 1.0),
        Far::Waits | Far::Stopped | Far::Limit => ("--words", 0.62),
        Far::ToCome => ("--words3", 0.3),
    }
}

/// The strokes that stand for these steps. The last of six is full only when all is done.
pub fn of(steps: &[Far]) -> Vec<Far> {
    if steps.len() <= MOST {
        return steps.to_vec();
    }
    let full = steps.iter().filter(|it| **it == Far::Done).count() * MOST / steps.len();
    let now = steps.iter().copied().find(|it| !matches!(it, Far::Done | Far::ToCome));
    let one = |at| if at < full { Far::Done } else { now.filter(|_| at == full).unwrap_or(Far::ToCome) };
    (0..MOST).map(one).collect()
}

impl Painted for Strokes {
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        if !cx.in_view(cx.content) {
            return;
        }
        let rect = cx.content.raw();
        for (at, far) in of(&self.0).into_iter().enumerate() {
            let one = Rect::new(rect.x + at as f32 * NEXT, rect.y, WIDE, rect.h);
            let (name, part) = ink(far);
            let ink = cx.style.var_color(name).unwrap_or_else(|| cx.style.color(Property::Color));
            cx.scene.fill(one, Radii::all(WIDE / 2.0), &Paint::Solid(ink.with_alpha(ink.a() * part)));
        }
    }
}

/// How many steps it says are done, at work and to come.
#[cfg(test)]
pub fn says(doc: &Document, node: NodeId) -> [usize; 3] {
    let it = doc.painted::<Strokes>(node).expect("strokes");
    let count = |is: &dyn Fn(&Far) -> bool| it.0.iter().filter(|it| is(it)).count();
    let (done, come) = (count(&|it| *it == Far::Done), count(&|it| *it == Far::ToCome));
    [done, it.0.len() - done - come, come]
}
