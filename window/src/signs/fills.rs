//! How full something is: a small ring that fills, clockwise from its top. It says that much and no more, so what it counts
//! stands before it, and its number under the pointer.

use std::f32::consts::TAU;

use stencil_math::Affine2;
use stencil_ui::gfx::{LineCap, Paint, Path, PathBuilder, StrokeStyle, Vec2};
use stencil_ui::{Document, NodeId, PaintCx, Painted, css::Property, ui};

/// Beside the letters under the box and in the foot.
const SIZE: f32 = 14.0;
const LINE: f32 = 2.0;
/// The part of the ring that is not used yet, in the colour of the rest.
const TRACK: f32 = 0.28;

/// Of a hundred, in the `color` of its place.
pub struct Fills(pub u8);

/// The part of a ring of this size that is used, or all of it.
fn edge(middle: Vec2, half: f32, part: f32) -> Option<Path> {
    let mut path = PathBuilder::with_capacity(8);
    if part >= 1.0 {
        path.push_circle(middle.x, middle.y, half);
    } else {
        let (sin, cos) = (part * TAU).sin_cos();
        let top = Vec2::new(middle.x, middle.y - half);
        path.move_to(top);
        path.arc(top, Vec2::new(middle.x + half * sin, middle.y - half * cos), half, half, 0.0, part > 0.5, true);
    }
    path.finish()
}

impl Painted for Fills {
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        if !cx.in_view(cx.content) {
            return;
        }
        let (place, ink) = (cx.content.raw(), cx.style.color(Property::Color));
        let middle = Vec2::new(place.x + place.w / 2.0, place.y + place.h / 2.0);
        let line = place.w * LINE / SIZE;
        let part = f32::from(self.0.min(100)) / 100.0;
        for (part, light) in [(1.0, TRACK), (part, 1.0)] {
            if part > 0.0
                && let Some(path) = edge(middle, (place.w - line) / 2.0, part)
            {
                let stroke = StrokeStyle { width: line, cap: LineCap::Round, ..StrokeStyle::default() };
                cx.scene.stroke_path(&path, &stroke, Affine2::IDENTITY, &Paint::Solid(ink.with_alpha(light)));
            }
        }
    }
}

/// So many of a hundred. Who has it read aloud hears the number from the line that it stands in.
pub fn fills(doc: &mut Document, at: NodeId, part: u8) -> NodeId {
    let node = ui!(retain doc, at => <i class="full-ring" aria-hidden="true"></i>);
    match doc.painted_mut::<Fills>(node).map(|mut it| std::mem::replace(&mut it.0, part) != part) {
        None => doc.set_painted(node, Fills(part)),
        Some(true) => doc.mark_paint(node),
        Some(false) => {}
    }
    node
}
