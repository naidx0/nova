//! A fork: the line that says from which session it came, and where it works, as long as nothing was said in it.

use nova_desk::View;
use nova_model::{Forked, ThingId};
use stencil_kit::MenuItem;
use stencil_ui::{Document, NodeId, ui};

use super::projects;
use crate::float::Under;
use crate::nova::Nova;
use crate::press::{choice, item, press};
use crate::start::Icon;

/// The new one stands in front, and the next key is for its box.
pub fn begins(nova: &mut Nova, from: ThingId) {
    nova.act_then_type(|d| _ = d.fork(from));
}

/// In each menu of a session.
pub fn offers(nova: &Nova, id: ThingId) -> Option<MenuItem> {
    let line = || item(Icon::GitBranch, "Fork", move |n| begins(n, id)).title("Continue from here in a new session");
    nova.desk.can_fork(id).then(line)
}

/// Opens the first one. Under the pointer stands what did not come along.
pub fn line(doc: &mut Document, node: NodeId, whole: &str, it: &Forked) -> NodeId {
    let (from, left) = (it.from, (!it.left.is_empty()).then(|| it.left.clone()));
    ui!(retain doc, node =>
        <p class="ended"><button class="from forked-from" title={left} on:click={press(move |n| opens(n, from))}>{whole.to_owned()}</button></p>
    )
}

fn opens(nova: &mut Nova, from: ThingId) {
    match nova.desk.thing(from) {
        Some(_) => nova.act(|d| d.go(View::Thing(from))),
        None => nova.tell("That session was deleted."),
    }
}

/// Under the word for its folder.
pub fn folder(nova: &mut Nova, thing: ThingId, place: String) {
    let Some(now) = nova.desk.in_copy(thing) else { return projects::choose(nova, thing, place) };
    let one = |name: &str, hint: &str, on: bool| {
        choice(name, now == on, move |n| n.act_then_type(|d| d.works_in_copy(thing, on))).title(hint)
    };
    let all = vec![
        one("Separate copy", "Changes stay out of the project until you apply them", true),
        one("Same folder", "Works on the same files as the first session", false),
        MenuItem::separator(),
        item(Icon::Folder, "Another project", {
            let place = place.clone();
            move |n| projects::choose(n, thing, place.clone())
        }),
    ];
    nova.menu(Under::Below(place), "Folder", all);
}
