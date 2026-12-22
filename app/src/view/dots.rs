//! The small marks made of dots: one that turns while something works, and the graph of how fast it goes.

use std::cell::Cell;

use nova_model::Kind;
use stencil_ui::{
    Document, NodeId, PaintCx, Painted, RetainedComponent, Tag,
    color::Rgba,
    gfx::{Radii, Rect},
};

/// Between two steps of a turning mark.
const STEP: f64 = 80.0;
/// Once round.
const ROUND: f64 = 960.0;
/// The graph, in dots.
const WIDE: usize = 20;
const HIGH: u8 = 4;

/// The one place that knows the colours of work.
pub const fn colour(kind: Kind) -> u32 {
    match kind {
        Kind::Think => 0xb7_a3ff,
        Kind::Read => 0x6c_b6ff,
        Kind::Edit => 0xf0_c04a,
        Kind::Run => 0x56_d1bf,
    }
}

pub fn css(kind: Kind) -> String {
    format!("#{:06x}", colour(kind))
}

fn dot(cx: &mut PaintCx<'_>, x: f32, y: f32, radius: f32, colour: Rgba) {
    let at = cx.content.raw();
    let rect = Rect::new(at.x + x - radius, at.y + y - radius, 2.0 * radius, 2.0 * radius);
    cx.scene.fill(rect, Radii::all(radius), &colour.into());
}

/// Six dots, lit one after the other, in the colour of the work.
pub struct Turning(Kind);

impl Painted for Turning {
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        const ROUND_THE_CELL: [(f32, f32); 6] =
            [(2.0, 2.0), (6.0, 2.0), (6.0, 6.0), (6.0, 10.0), (2.0, 10.0), (2.0, 6.0)];
        let still = cx.doc.preferences().reduce_motion;
        let now = if still { 0.0 } else { (cx.now / STEP).floor() * STEP };
        let (lit, dark) = (Rgba::from_u32(colour(self.0)), Rgba::from_u32(0x33_3333));
        for (i, (x, y)) in ROUND_THE_CELL.into_iter().enumerate() {
            let age = (now / ROUND - i as f64 / 6.0).rem_euclid(1.0);
            let gone = (age / 0.7).min(1.0) as f32;
            let shade = Rgba(std::array::from_fn(|c| lit.0[c] + (dark.0[c] - lit.0[c]) * gone));
            dot(cx, x, y, 1.25, shade);
        }
        if !still {
            cx.request_frame_at(now + STEP);
        }
    }
}

impl RetainedComponent for Turning {
    type Action = ();
    type Props<'a> = Kind;
    type State = Cell<Kind>;

    fn mount(doc: &mut Document, parent: NodeId, kind: Kind) -> (NodeId, Self::State) {
        let node = doc.create(Tag::I);
        doc.add_class(node, "br");
        doc.set_painted(node, Self(kind));
        doc.append(parent, node);
        (node, Cell::new(kind))
    }

    fn patch(doc: &mut Document, node: NodeId, state: &mut Self::State, kind: Kind) {
        if state.replace(kind) != kind {
            doc.update_painted(node, |mark: &mut Self| mark.0 = kind);
        }
    }
}

type Column = Option<(Kind, u8)>;

/// Height is pace, colour is the kind of work, flat means nothing comes back. It is drawn again only when a column
/// changes.
#[derive(Clone, Copy, PartialEq)]
pub struct Graph([Column; WIDE]);

impl Graph {
    /// The newest values while a turn runs, all of it squeezed in afterwards.
    pub fn of(pace: &[(Kind, f32)], running: bool) -> Self {
        let column =
            |&(kind, rate): &(Kind, f32)| (kind, ((rate * f32::from(HIGH)).round() as u8).max(u8::from(rate > 0.0)));
        let mut columns = [None; WIDE];
        if running || pace.len() < WIDE {
            for (to, from) in columns.iter_mut().rev().zip(pace.iter().rev()) {
                *to = Some(column(from));
            }
        } else {
            for (i, to) in columns.iter_mut().enumerate() {
                *to = Some(column(&pace[i * pace.len() / WIDE]));
            }
        }
        Self(columns)
    }

    /// Shows `self` in a graph that is on screen.
    pub fn show(self, doc: &mut Document, node: NodeId) {
        let same = doc.painted::<Self>(node).is_none_or(|was| *was == self);
        if !same {
            doc.update_painted(node, |graph: &mut Self| *graph = self);
        }
    }
}

impl Painted for Graph {
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let rest = Rgba::from_u32(0x26_2626);
        for (x, column) in self.0.into_iter().enumerate() {
            for y in 0..HIGH {
                let lit = column.filter(|c| y < c.1).map(|c| Rgba::from_u32(colour(c.0)));
                dot(cx, 1.5 + 3.0 * x as f32, 12.0 - 3.4 * f32::from(y), 1.05, lit.unwrap_or(rest));
            }
        }
    }
}

impl RetainedComponent for Graph {
    type Action = ();
    type Props<'a> = Self;
    type State = ();

    fn mount(doc: &mut Document, parent: NodeId, graph: Self) -> (NodeId, ()) {
        let node = doc.create(Tag::I);
        doc.add_class(node, "wv");
        doc.set_painted(node, graph);
        doc.append(parent, node);
        (node, ())
    }

    fn patch(doc: &mut Document, node: NodeId, (): &mut (), graph: Self) {
        graph.show(doc, node);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_running_turn_shows_its_newest_values_at_the_right() {
        let graph = Graph::of(&[(Kind::Read, 1.0), (Kind::Run, 0.5)], true);
        assert_eq!(graph.0[17..], [None, Some((Kind::Read, 4)), Some((Kind::Run, 2))]);
        let long: Vec<_> = (0..100).map(|i| (Kind::Read, if i < 80 { 1.0 } else { 0.0 })).collect();
        assert!(Graph::of(&long, true).0.iter().all(|c| *c == Some((Kind::Read, 0))));
    }

    #[test]
    fn a_finished_turn_shows_all_of_itself() {
        let pace: Vec<_> = (0..100).map(|i| (if i < 50 { Kind::Think } else { Kind::Run }, 1.0)).collect();
        let kinds = Graph::of(&pace, false).0.map(|c| c.map(|c| c.0));
        assert_eq!(
            (kinds[0], kinds[9], kinds[10], kinds[19]),
            (Some(Kind::Think), Some(Kind::Think), Some(Kind::Run), Some(Kind::Run))
        );
    }
}
