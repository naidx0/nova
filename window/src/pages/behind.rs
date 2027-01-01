//! What an agent works on while nobody watches: a line for each page, window and terminal in the menu over the box of its
//! talk. Resting on a page there shows it large, and a press brings it beside the talk. The page is the same all the time, and
//! its agent notices nothing.

use nova_desk::{View, words};
use nova_model::ThingId;
use stencil_image::Limits;
use stencil_ui::{Document, Event, NodeId, ui};

use super::hand::{let_go_on, page_of, waits};
use super::{Page, page, seen};
use crate::files::Seen;
use crate::nova::Nova;
use crate::press::{opens, press, soon};
use crate::start::Icon;
use crate::talk::going::{End, Line, NAME, RUNS};
use crate::talk::sees;
use crate::{terminal, windows};

/// How wide a picture is at the most, in dots.
const DOTS: u32 = 1_400;
/// How long one rests on a page until it is large, in thousandths of a second.
const RESTS: f64 = 600.0;

/// The page that is large, and its newest picture with a number.
#[derive(Default)]
pub struct Glance(Option<(ThingId, u32, Option<Seen>)>);

/// Before each picture: it goes with the menu, and once the person has to do something there.
pub fn turn(nova: &mut Nova) {
    let Some((thing, ..)) = nova.see::<Glance>().0 else { return };
    if nova.unseen || !nova.is_open(NAME) || page(nova, thing).is_none_or(waits) {
        goes(nova, None);
    }
}

/// From now on this one is large. While it is, its page gives a picture whenever something changed there (`eyes.rs`).
fn goes(nova: &mut Nova, to: Option<ThingId>) {
    let was = nova.see::<Glance>().0.as_ref().map(|it| it.0);
    if was == to {
        return;
    }
    nova.my::<Glance>().0 = to.map(|it| (it, 0, None));
    for (thing, on) in was.map(|it| (it, false)).into_iter().chain(to.map(|it| (it, true))) {
        #[cfg(test)]
        super::web(nova).did(thing, format_args!("rests {on}"));
        seen(nova).with(thing, |pages, id| pages.rests_on(id, on));
    }
}

/// The page gave a picture. True when only the large one shows it: then its agent is at work on another page.
pub(super) fn hears(nova: &Nova, thing: ThingId, by: ThingId, jpeg: &str) -> bool {
    if nova.see::<Glance>().0.as_ref().is_none_or(|it| it.0 != thing) {
        return false;
    }
    let (post, jpeg) = (nova.post(), jpeg.to_owned());
    std::thread::spawn(move || {
        if let Some(dots) = Limits::EMBEDDED.decode_premul(&nova_pages::bytes(&jpeg)) {
            let dots = super::no_wider(dots, DOTS);
            post.send(move |n| came(n, thing, Seen::dots(dots)));
        }
    });
    page_of(nova, by) != Some(thing)
}

pub(super) fn came(nova: &mut Nova, thing: ThingId, new: Seen) {
    if let Some((_, n, seen)) = nova.my::<Glance>().0.as_mut().filter(|it| it.0 == thing) {
        (*n, *seen) = (*n + 1, Some(new));
    }
}

/// The pointer came to a line of the menu, or went.
pub fn rests(doc: &mut Document, ev: &Event, thing: Option<ThingId>) {
    let at = ev.current;
    doc.debounce(at, if thing.is_some() { RESTS } else { 0.0 }, move |doc| soon(doc, move |n| goes(n, thing)));
}

/// The large one, with its first picture.
pub fn large(nova: &Nova) -> Option<(ThingId, u32, &Seen)> {
    nova.see::<Glance>().0.as_ref().and_then(|(thing, n, seen)| Some((*thing, *n, seen.as_ref()?)))
}

/// Over the menu.
pub fn shows(doc: &mut Document, at: NodeId, (thing, n, seen): (ThingId, u32, &Seen)) -> NodeId {
    let mut room = NodeId::default();
    let node = ui!(retain doc, at => <div class="page-look glass" data-look={thing.to_string()} aria-hidden="true"><span ref={&mut room} class="glance"></span></div>);
    sees::paint(doc, room, &format!("{thing} {n}"), seen);
    node
}

/// "shop.example": where it is, without what every address has.
fn site(address: &str) -> &str {
    super::known::site(address)
}

/// What the agent of a talk has out of sight: the pages and windows that it works on in this turn, the pages that stayed from
/// earlier ones, and its terminals.
pub fn lines(doc: &Document, nova: &Nova, talk: ThingId) -> [Vec<Line>; 3] {
    // A pane that has no room beside the others is not drawn.
    let panes = nova.desk.tab().map_or(vec![], |tab| tab.panes());
    let drawn = |view: View| {
        panes.iter().any(|it| it.view == view && doc.get_element_by_id(&format!("pane-{}", it.id)).is_some())
    };
    let has = |it: &Page| it.hand.as_ref().is_some_and(|hand| hand.by == talk);
    let behind = nova.desk.behind(talk);
    let mut all: Vec<_> = seen(nova).open.iter().filter(|(_, it)| has(it)).map(|(it, _)| *it).collect();
    all.extend(behind.iter().filter(|it| super::address_of(nova, **it).is_some()));
    all.retain(|it| !drawn(View::Thing(*it)));
    all.sort_by_key(|it| (nova.desk.thing(*it).map(|it| it.made), *it));
    all.dedup();
    // The same address twice is one line, that of the page it has in its hand, else of the newest.
    let (mut pages, mut earlier): (Vec<(String, Vec<ThingId>)>, _) = (vec![], vec![]);
    for it in all {
        let address = page(nova, it)
            .map(|it| it.address.clone())
            .filter(|it| !it.is_empty())
            .or_else(|| Some(super::address_of(nova, it)?.0.to_owned()))
            .unwrap_or_default();
        match pages.iter_mut().find(|same| !address.is_empty() && same.0 == address) {
            Some((_, same)) => same.push(it),
            None => pages.push((address, vec![it])),
        }
    }
    let mut now = vec![];
    for (address, mut same) in pages {
        same.sort_by_key(|it| page(nova, *it).is_some_and(has));
        let works = same.last().and_then(|it| page(nova, *it)).is_some_and(has);
        if works { &mut now } else { &mut earlier }.push(one(nova, &address, same));
    }
    if let Some((name, turn)) = windows::at_work(nova, talk).filter(|_| !drawn(View::Windows(talk)) && !nova.small) {
        now.push(Line {
            key: format!("window-to-{talk}"),
            sign: Icon::Monitor,
            name: name.into(),
            says: turn.unwrap_or(words::AT_WORK).into(),
            holds: None,
            alone: None,
            calls: turn.is_some(),
            since: None,
            heard: None,
            end: None,
            looks: None,
            goes: press(move |n| n.act(|d| d.go(View::Windows(talk)))),
        });
    }
    let shells = behind.into_iter().filter(|it| terminal::of(nova, View::Thing(*it)).is_some());
    [
        now,
        earlier,
        shells
            .filter_map(|it| tool(nova, vec![it], [nova.desk.thing(it)?.name.clone(), RUNS.into()], Icon::Terminal))
            .collect(),
    ]
}

/// What the line of this one is known by.
pub fn key_of(thing: ThingId) -> String {
    format!("page-to-{thing}")
}

fn tool(nova: &Nova, all: Vec<ThingId>, [name, says]: [String; 2], sign: Icon) -> Option<Line> {
    let thing = *all.last()?;
    let since = nova.desk.thing(thing).map(|it| it.made);
    let end = End {
        sign: Some(Icon::X),
        says: "Close",
        does: press(move |n| n.act(|d| all.iter().for_each(|it| d.end_tool(View::Thing(*it))))),
    };
    Some(Line {
        key: key_of(thing),
        sign,
        name,
        says,
        holds: None,
        alone: None,
        calls: false,
        since,
        heard: None,
        end: Some(end),
        looks: None,
        goes: opens(move |n| n.act(|d| d.go(View::Thing(thing)))),
    })
}

fn one(nova: &Nova, address: &str, all: Vec<ThingId>) -> Line {
    let thing = all[all.len() - 1];
    let it = page(nova, thing);
    let name =
        Some(site(address)).filter(|it| !it.is_empty()).unwrap_or(nova.desk.look(View::Thing(thing)).name).to_owned();
    // What its agent does there, and of one that rests what it is called.
    let does = it.filter(|it| it.hand.is_some()).map(|it| &*it.does);
    let called = nova.desk.thing(thing).map(|it| &*it.name).filter(|it| *it != name);
    let says = does.filter(|it| !it.is_empty()).or(called).filter(|it| !it.is_empty());
    let says = says.unwrap_or(if does.is_some() { words::AT_WORK } else { "Open" }).to_owned();
    let line = tool(nova, all, [name, says], Icon::Globe).expect("there is one");
    let Some(hand) = it.and_then(|it| it.hand.as_ref()) else { return line };
    let (turn, since) = (hand.turn.clone(), line.since.max(Some(hand.since)));
    // While the person has to do something there, nothing of it is shown elsewhere.
    match turn {
        Some(says) => Line { says, calls: true, since: None, end: None, ..line },
        None if it.is_some_and(waits) => {
            let end = End { sign: None, says: "Let it go on", does: press(move |n| let_go_on(n, thing)) };
            Line { says: "You have this page".into(), since: None, end: Some(end), ..line }
        }
        None => Line { since, looks: Some(thing), ..line },
    }
}
