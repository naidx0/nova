//! A helper with a list of parts: over the box one line says on which computer it runs and what comes next. One that was
//! stopped, or whose computer is away, goes on elsewhere from there, and the first one leads to the next one.

use nova_desk::relay::{ELSEWHERE, Next};
use nova_model::{Place, ThingId};
use stencil_kit::components::MenuChild;
use stencil_ui::{Document, NodeId, ui};

use crate::float::Under;
use crate::nova::Nova;
use crate::press::{item, opens, press};
use crate::start::Icon;
use crate::{helpers, marks};

use super::there;

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let line = nova.desk.stands_at(thing);
    let of = nova.desk.thing(thing).and_then(|it| it.from);
    ui!(retain doc, at =>
        <div class="lacks-place">
            if let Some(it) = line {
                <div class="lacks talk-relay" role="status">
                    <i:{marks::computer(it.made.unwrap_or(nova_model::computer::Kind::Desktop))}/>
                    <b>{it.head}</b>
                    <span class="fades lacks-says">{it.says}</span>
                    if it.next == Next::Elsewhere {
                        <div class="lacks-acts">{|doc: &mut Document, at| button(doc, at, thing, "line", "")}</div>
                    }
                    if it.next == Next::Waits {
                        <div class="lacks-acts"><button class="act lacks-yes" data-does="shows" title="Its session comes in front on that computer. Nothing is answered from here." on:click={press(move |n| there::waits(n, thing))}>"Show it there"</button></div>
                    }
                    if let (Next::Leads(Some(to)), Some(of)) = (it.next, of) {
                        <div class="lacks-acts"><button class="act lacks-yes" data-does="there" on:click={opens(move |n| helpers::shows(n, of, to))}>"Open"</button></div>
                    }
                </div>
            }
        </div>
    )
}

/// It opens the computers. `place` tells two of the same helper apart.
pub fn button(doc: &mut Document, at: NodeId, thing: ThingId, place: &str, name: &str) -> NodeId {
    let id = format!("elsewhere-{place}-{thing}");
    let label = if name.is_empty() { ELSEWHERE.to_owned() } else { format!("{ELSEWHERE}: {name}") };
    ui!(retain doc, at =>
        <button id={id.clone()} class="act" data-does="elsewhere" title="Another helper does what is missing, on the computer you choose." aria-label={label} aria-haspopup="menu"
            on:click={press(move |n| open(n, thing, id.clone()))}>{ELSEWHERE}</button>
    )
}

/// What stands in the way of a computer is said beside its name, before anybody presses.
fn open(nova: &mut Nova, thing: ThingId, under: String) {
    let own: Vec<_> = nova.desk.own_computers().into_iter().map(|(_, it)| it).collect();
    let sign = |it: &Place| {
        let known = own.iter().find(|own| own.road.and_then(|road| nova.desk.host_on(road)) == Some(it.host));
        marks::computer(known.map_or(nova_model::computer::Kind::Desktop, |it| it.made))
    };
    let line = |it: Place| {
        let (icon, host) = (sign(&it), it.host);
        let line = item(icon, it.name, move |n| n.act(|d| d.go_on_at(thing, host)));
        if let Some(why) = it.why { line.sub(why).disabled(true) } else { line }
    };
    let all: Vec<_> = nova.desk.places_for(thing).into_iter().map(line).collect();
    nova.menu(Under::Node(under), ELSEWHERE, all);
}
