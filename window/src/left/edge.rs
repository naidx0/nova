//! While one pane is alone the list is away, and in the whole screen the row of tabs too. A pointer that rests at that
//! edge brings them over the pane, and they go when it leaves.

use stencil_ui::{Document, Event, NodeId, ui};

use crate::moving;
use crate::nova::Nova;
use crate::press::soon;

/// It rests there for so many seconds, and what came waits as long as the pointer needs from the edge onto it.
const RESTS: f64 = 0.2;
const LEAVES: f64 = 0.1;

#[derive(Clone, Copy, PartialEq)]
pub enum Edge {
    List,
    Tabs,
}

#[derive(Default)]
pub struct Edges {
    out: Option<Edge>,
    /// What comes, or that it goes, and when.
    due: Option<(Option<Edge>, f64)>,
}

pub fn is_out(nova: &Nova, edge: Edge) -> bool {
    nova.large() && nova.see::<Edges>().out == Some(edge)
}

/// For a hand that holds something, and that it goes when that is empty.
pub fn comes(nova: &mut Nova) {
    *nova.my() = Edges { out: Some(Edge::List), due: None };
}

pub fn goes(nova: &mut Nova) {
    if is_out(nova, Edge::List) {
        nova.my::<Edges>().due = Some((None, nova.clock + LEAVES));
    }
}

/// The pointer came to the edge or to what it brought, or left it.
pub fn at(doc: &mut Document, edge: Edge, there: bool) {
    soon(doc, move |n| {
        let (clock, out) = (n.clock, n.see::<Edges>().out);
        let due = match (there, out == Some(edge)) {
            (true, true) => None,
            (true, false) => Some((Some(edge), clock + RESTS)),
            (false, true) => Some((None, clock + LEAVES)),
            (false, false) => None,
        };
        // A hand that holds something and passes there does not want it, and one that stays says so to `moving`.
        let passes = there && out != Some(edge) && moving::is_held(n);
        if !passes && n.large() && (edge == Edge::List || n.screen) && n.see::<Edges>().due != due {
            n.my::<Edges>().due = due;
        }
    });
}

pub fn draw(doc: &mut Document, host: NodeId, nova: &Nova) {
    let rims = [(Edge::List, "rim rim-list"), (Edge::Tabs, "rim rim-tabs")];
    let rims = &rims[..usize::from(nova.large()) + usize::from(nova.large() && nova.screen)];
    ui!(retain doc, host =>
        <div class="rims" aria-hidden="true">
            for (edge, class) in rims.iter().copied(), key = class {
                <div class={class} on:pointerenter={move |doc: &mut Document, _: &mut Event| at(doc, edge, true)} on:pointerleave={move |doc: &mut Document, _: &mut Event| at(doc, edge, false)}></div>
            }
        </div>
    );
    doc.toggle_class(host, "list-out", is_out(nova, Edge::List));
    doc.toggle_class(host, "tabs-out", is_out(nova, Edge::Tabs));
}

/// Comes or goes when it is due. While a menu of the list is open, or one of its heads is in the hand, it stays.
pub fn beat(doc: &mut Document, nova: &Nova) -> Option<f64> {
    let it = nova.see::<Edges>();
    if !nova.large() {
        if it.out.is_some() || it.due.is_some() {
            soon(doc, |n| *n.my() = Edges::default());
        }
        return None;
    }
    let (to, due) = it.due?;
    if nova.clock + 0.001 < due {
        return Some(due);
    }
    if to.is_none()
        && (doc.top_layer().is_some() || super::holds_head(nova) || nova.see::<super::Mine>().naming.is_some())
    {
        return Some(nova.clock + LEAVES);
    }
    soon(doc, move |n| *n.my() = Edges { out: to, due: None });
    None
}
