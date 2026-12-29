//! The head of whatever is open over the box: a press anywhere on it folds that, so nobody has to find the button below again.
//! A button that stands in the head still does its own thing.

use nova_model::ThingId;
use stencil_ui::{Document, Event, NodeId, ui};

use super::crew::{self, Part};
use crate::press::hand;
use crate::start::Icon;

/// `called`: what is folded, for who hears it. `tip`: what is cut off in the head.
pub fn draw(doc: &mut Document, at: NodeId, thing: ThingId, called: &str, tip: Option<&str>, inside: Part) -> NodeId {
    ui!(retain doc, at =>
        <div class="over-head">
            <button class="over-fold" title={tip.map_or_else(|| "Hide".to_owned(), str::to_owned)} aria-label={format!("Hide {called}")} aria-expanded="true" on:click={move |doc: &mut Document, ev: &mut Event| folds(doc, ev, thing)}></button>
            <div class="over-says">{|doc: &mut Document, at| inside(doc, at)}</div>
            <span class="arrow over-down" aria-hidden="true"><i:{Icon::ChevronRight12} class="small"/></span>
        </div>
    )
}

/// The same for those that stand as a list: what it is, and how many or how far.
pub fn named(doc: &mut Document, at: NodeId, thing: ThingId, name: &str, count: &str) -> NodeId {
    let inside = |doc: &mut Document, at: NodeId| ui!(retain doc, at => <p class="over-name"><span>{name}</span><span class="digits">{|doc: &mut Document, at| crate::count::bare(doc, at, count)}</span></p>);
    draw(doc, at, thing, name, None, &inside)
}

fn folds(doc: &mut Document, ev: &Event, thing: ThingId) {
    crew::pointed(doc, ev, thing, None);
    hand(doc, move |n| {
        if n.is_open_in_box(thing) {
            n.shut();
        } else {
            crew::hides(n, thing);
            n.focus_box();
        }
    });
}
