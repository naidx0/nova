//! What is typed on one device and not sent comes up in the box of the others by itself, and it is there when Nova starts
//! again: the desk does that. Here is only the quiet line above the box, for when something else was typed there, and the
//! clock.

use nova_desk::{With, words};
use nova_model::ThingId;
use stencil_ui::{Document, NodeId, Sheet, sheet, ui};

use crate::nova::{Nova, now};
use crate::press::press;

pub const SHEET: Sheet = sheet!("drafts.css");

#[cfg(test)]
mod tests;

/// The window turns again when there is something to write, or a session comes back that was put away for a while.
pub fn turn(nova: &Nova) -> Option<f64> {
    let due = nova.desk.due()?;
    Some(nova.clock + (due - now()).clamp(1, 60_000) as f64 / 1000.0)
}

pub fn line(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let here_too = !nova.desk.paper(thing).text.trim().is_empty();
    let it = nova.desk.also(thing).map(|it| {
        let first = it.text.split_whitespace().take(40).collect::<Vec<_>>().join(" ");
        (it.id, it.rev, words::typed_on(&it.on, here_too), first)
    });
    ui!(retain doc, at =>
        <div class="also-place">
            if let Some((id, rev, on, first)) = it {
                <div class="also">
                    <span class="also-on">{&on}</span>
                    <span class="also-says fades" title={first.clone()}>{&first}</span>
                    for (with, key, name) in [(With::Take, "take", words::TAKE_IT), (With::Both, "both", words::BOTH), (With::Leave, "leave", words::LEAVE_IT)]
                        .into_iter().filter(|(_, key, _)| here_too || *key != "both"), key = (key, id, rev) {
                        <button id={format!("draft-{key}-{id}-{rev}")} class={format!("act bare draft-{key}")} aria-label={format!("{name}. {on}: {first}")} on:click={press(move |n| n.act_then_type(|d| d.take_draft(thing, (id, rev), with)))}>{name}</button>
                    }
                </div>
            }
        </div>
    )
}
