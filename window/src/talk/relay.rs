//! A helper that was stopped, or whose computer is away: over the box one line says so and how far it is, and from there
//! another one goes on with it. The first one leads to the next one. While it works there is no such line. The same line says of
//! every session that its computer is away.

use nova_desk::View;
use nova_desk::relay::{ELSEWHERE, Gone, Next, START_ELSEWHERE};
use nova_model::{HostId, Place, ThingId, computer::Kind};
use stencil_ui::{Document, NodeId, ui};

use crate::float::Under;
use crate::nova::Nova;
use crate::press::{item, opens, press};
use crate::start::Icon;
use crate::{clock, helpers, marks, signs};

use super::there;

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let line = nova.desk.stands_at(thing);
    let of = nova.desk.thing(thing).and_then(|it| it.from);
    let way = nova.desk.goes_on_with(thing);
    let left = nova.desk.is_left(thing);
    let gone = nova.desk.absent_from(thing).filter(|gone| line.as_ref().is_some_and(|it| it.head == gone.says()));
    let mut says = NodeId::default();
    let node = ui!(retain doc, at =>
        <div class="lacks-place">
            if let Some(it) = line {
                <div ref={&mut says} id={line_of(thing)} class="lacks talk-relay" role="status">
                    {move |doc: &mut Document, at| sign(doc, at, it.made.unwrap_or(Kind::Desktop), it.gone)}
                    <b>{it.head}</b>
                    <span class="fades lacks-says">{it.says}</span>
                    if let (Next::Elsewhere, Some(way)) = (it.next, &way) {
                        <div class="lacks-acts">{|doc: &mut Document, at| button(doc, at, thing, way, false, "line", "")}</div>
                    }
                    if it.next == Next::Waits {
                        <div class="lacks-acts"><button class="act lacks-yes" data-does="shows" title="Its session comes in front on that computer. Nothing is answered from here." on:click={press(move |n| there::waits(n, thing))}>"Show it there"</button></div>
                    }
                    if it.next == Next::Stays {
                        <div class="lacks-acts"><button class="act lacks-yes" data-does="stays" on:click={press(move |n| n.act(|d| d.stay_here(thing)))}>"Stay here"</button></div>
                    }
                    if it.next == Next::Here {
                        <div class="lacks-acts"><button class="act lacks-yes" data-does="here" on:click={press(move |n| n.act(|d| d.stay_here(thing)))}>"Go on here"</button></div>
                    }
                    if let (Next::Leads(Some(to)), true) = (it.next, left) {
                        <div class="lacks-acts"><button class="act lacks-yes" data-does="there" on:click={opens(move |n| n.act_then_type(|d| d.go(View::Thing(to))))}>"Open"</button></div>
                    } else if let (Next::Leads(Some(to)), Some(of)) = (it.next, of) {
                        <div class="lacks-acts"><button class="act lacks-yes" data-does="there" on:click={opens(move |n| helpers::shows(n, of, to))}>"Open"</button></div>
                    }
                </div>
            }
        </div>
    );
    // Since when, and what that means for what one sends.
    match gone {
        Some(gone) => clock::names(doc, says, "title", gone.seen, move |ms| gone.tells(ms)),
        None if says != NodeId::default() => clock::forgets(doc, says, "title", ""),
        None => {}
    }
    node
}

fn sign(doc: &mut Document, at: NodeId, made: Kind, gone: Option<Gone>) -> NodeId {
    match gone {
        Some(gone) => signs::asleep(doc, at, made, gone == Gone::Silent),
        None => ui!(retain doc, at => <i:{marks::computer(made)}/>),
    }
}

/// What the press says, and the computer when there is only one.
pub type Way = (String, Option<HostId>);

fn line_of(thing: ThingId) -> String {
    format!("relay-{thing}")
}

/// It goes on at the only other computer at once, and of several it opens the list. `begins`: it waits,
/// and begins there. `place` tells two of the same helper apart.
pub fn button(
    doc: &mut Document,
    at: NodeId,
    thing: ThingId,
    (says, on): &Way,
    begins: bool,
    place: &str,
    name: &str,
) -> NodeId {
    let id = format!("elsewhere-{place}-{thing}");
    let label = if name.is_empty() { says.clone() } else { format!("{says}: {name}") };
    if let Some(on) = *on {
        let title = if begins {
            format!("{says}: another helper begins there with the same order.")
        } else {
            "Another helper does there what is missing.".into()
        };
        return ui!(retain doc, at =>
            <button id={id} class="act" data-does="elsewhere" title={title} aria-label={label}
                on:click={press(move |n| n.act(|d| d.go_on_at(thing, on)))}>if begins { <i:{marks::computer(Kind::Desktop)}/> }<span>{says}</span></button>
        );
    }
    // Over the line like the other lists over the box, and never on what one writes.
    let under = match place {
        "line" => Under::Above { place: line_of(thing), pressed: id.clone(), wide: 0.0 },
        "own" => Under::Above { place: super::compose::line_of(thing), pressed: id.clone(), wide: 0.0 },
        _ => Under::Node(id.clone()),
    };
    let title = if begins {
        format!("{says}: another helper begins with the same order, on the computer you choose.")
    } else {
        "Another helper does what is missing, on the computer you choose.".into()
    };
    ui!(retain doc, at =>
        <button id={id.clone()} class="act" data-does="elsewhere" title={title} aria-label={label} aria-haspopup="menu"
            on:click={press(move |n| open(n, thing, under.clone(), if begins { START_ELSEWHERE } else { ELSEWHERE }))}>if begins { <i:{marks::computer(Kind::Desktop)}/> }<span>{says}</span></button>
    )
}

/// What stands in the way of a computer is said beside its name, before anybody presses.
fn open(nova: &mut Nova, thing: ThingId, under: Under, called: &'static str) {
    let own: Vec<_> = nova.desk.own_computers().into_iter().map(|(_, it)| it).collect();
    let sign = |it: &Place| {
        let known = own.iter().find(|own| own.road.and_then(|road| nova.desk.host_on(road)) == Some(it.host));
        marks::computer(known.map_or(Kind::Desktop, |it| it.made))
    };
    let line = |it: Place| {
        let (icon, host) = (sign(&it), it.host);
        let line = item(icon, it.name, move |n| n.act(|d| d.go_on_at(thing, host)));
        if let Some(why) = it.why { line.sub(why).disabled(true) } else { line }
    };
    let all: Vec<_> = nova.desk.places_for(thing).into_iter().map(line).collect();
    nova.menu(under, called, all);
}
