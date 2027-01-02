//! What Nova could do first, for who is new here and has an empty box before them. The words that one reads are the words that
//! go to the agent. With the first work they are gone.

use nova_model::ThingId;
use stencil_ui::{Document, NodeId, ui};

use super::{Meant, Way};
use crate::nova::Nova;
use crate::press::press;
use crate::start::Icon;
use crate::{first, talk};

/// Something to find out, something to see, something for the day, and something about their own files.
const IDEAS: [(Icon, &str); 4] = [
    (Icon::Search, "Find out where to see the northern lights"),
    (Icon::Globe, "Make a page with a tea timer"),
    (Icon::List, "Plan three dinners and the shopping list"),
    (Icon::Folder, "List what's in my Downloads"),
];

/// Somebody can do it, or is on the way.
pub fn there(nova: &Nova, thing: ThingId) -> bool {
    let comes = || matches!(first::minute(nova, thing), Some(first::Stands::Comes { .. }));
    nova.desk.is_new() && (nova.desk.ready(thing).is_some() || comes())
}

pub fn draw(doc: &mut Document, at: NodeId) -> NodeId {
    ui!(retain doc, at =>
        <div class="ideas" role="group" aria-label="Ideas">
            for (n, (sign, words)) in IDEAS.into_iter().enumerate(), key = n {
                <button id={format!("idea-{n}")} class="goes idea" on:click={press(move |nova| takes(nova, words))}>
                    <span class="goes-picture"><i:{sign}/></span>
                    <span class="fades">{words}</span>
                    <i:{Icon::ChevronRight12} class="idea-goes"/>
                </button>
            }
        </div>
    )
}

pub(crate) fn takes(nova: &mut Nova, words: &str) {
    let thing = first::page(nova);
    if nova.desk.nobody(thing) && nova.desk.could(thing).is_none() {
        // Nobody can answer on that other computer, and only here Nova can bring somebody.
        nova.act(|d| d.stays_here(thing));
    }
    nova.act(|d| d.typed(thing, words));
    if first::holds_idea(nova, thing) {
        return;
    }
    asks_an_agent(nova, thing);
    talk::send(nova, thing, None);
}

/// Not a search in the web, whatever the words look like.
pub fn asks_an_agent(nova: &mut Nova, thing: ThingId) {
    *nova.my::<Meant>() = Meant(Some((thing, Way::Ask)), false);
}
