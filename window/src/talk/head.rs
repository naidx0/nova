//! The head of whatever is open over the box: a press anywhere on it folds that, so nobody has to find the button below again.
//! A button that stands in the head still does its own thing.

use nova_model::ThingId;
use stencil_ui::{Document, Event, NodeId, ui};

use super::crew::{self, Part};
use crate::nova::Nova;
use crate::press::hand;
use crate::start::Icon;

/// `called`: what is folded, for who hears it. `tip`: what is cut off in the head.
pub fn draw(doc: &mut Document, at: NodeId, thing: ThingId, called: &str, tip: Option<&str>, inside: Part) -> NodeId {
    ui!(retain doc, at =>
        <div class="over-head">
            <button class="over-fold" title={tip.map_or_else(|| "Hide".to_owned(), str::to_owned)} aria-label={format!("Hide {called}")} aria-expanded="true" on:click={move |doc: &mut Document, ev: &mut Event| pressed(doc, ev, thing)}></button>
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

fn pressed(doc: &mut Document, ev: &Event, thing: ThingId) {
    crew::pointed(doc, ev, thing, None);
    hand(doc, move |n| _ = folds(n, thing));
}

/// Something has its head over the box that this field is in.
pub fn is_open_over(doc: &Document, field: NodeId) -> bool {
    let Some(dock) = doc.closest(field, ".dock") else { return false };
    doc.query_all_in(dock, ".over-view.open .over-fold").is_ok_and(|it| !it.is_empty())
}

/// What is open over its box goes, and the keyboard is in that. False: only a pointer that rests there shows it.
pub fn folds(nova: &mut Nova, thing: ThingId) -> bool {
    if nova.is_open_in_box(thing) {
        nova.shut();
        return true;
    }
    let watched = crew::watched(nova, thing);
    crew::hides(nova, thing);
    nova.focus_box();
    watched
}
