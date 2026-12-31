//! What an answer asks: one of several, a number, a day and an hour. All that one answer asks goes back together, with one press
//! or by Enter, as words of the person. Once they have said something after it, it only shows what was chosen, and nothing when
//! they said something else.

use std::collections::HashMap;

use nova_desk::RowId;
use nova_model::ThingId;
use nova_model::parts::{cells, star};
use stencil_ui::{Document, Event, Key, NodeId, ui};

use super::{day, slide};
use crate::press::{hand, taken};
use crate::rove;
use crate::start::Icon;

/// One of several, and as many as one likes.
pub const ONE: &str = "choice";
pub const MANY: &str = "choices";

/// What can be taken with a press or a digit. A part that has none of them always says something.
const TAKES: &str = ".part-takes";
const SEND: &str = "[data-does=send-picks]";

#[derive(Debug, PartialEq)]
pub struct Pick {
    name: String,
    /// What its agent would take: the one with the star.
    advice: bool,
    /// Why, or what it is.
    note: String,
    /// What it costs, how long it takes: one word or two at the end of its line.
    figure: String,
}

impl Pick {
    pub fn read(line: &str) -> Option<Self> {
        let mut all = cells(line);
        let (advice, name) = star(&all.remove(0));
        // Of more than two all stand beside each other, so that nothing that was said of it is lost.
        let figure = if all.len() == 2 { all.pop() } else { None };
        all.retain(|it| !it.is_empty());
        let it = Self { name, advice, note: all.join(", "), figure: figure.unwrap_or_default() };
        (!it.name.is_empty()).then_some(it)
    }
}

/// Whose talk it stands in, for the press that answers, and which answer it is.
#[derive(Clone, Copy)]
struct Asks(ThingId, RowId);

/// What was chosen and not sent yet. A row that is scrolled away is gone, and comes back with it.
#[derive(Default)]
pub struct Kept(HashMap<(ThingId, RowId), String>);

impl Kept {
    pub fn of(&self, thing: ThingId, row: RowId) -> Option<&str> {
        self.0.get(&(thing, row)).map(String::as_str)
    }
}

pub fn draw(doc: &mut Document, at: NodeId, title: &str, all: &[Pick], many: bool) -> NodeId {
    let role = if many { "checkbox" } else { "radio" };
    ui!(retain doc, at =>
        <div class="part-asks" class:is-many={many} data-is={title} on:keydown={|doc: &mut Document, ev: &mut Event| keys(doc, ev)}>
            <div class="part-picks" role={if many { "group" } else { "radiogroup" }} aria-label={title}>
                for (n, it) in all.iter().enumerate(), key = n {
                    <button class="part-pick part-takes" role={role} aria-checked="false" data-is={&it.name} disabled={true} on:click={|doc: &mut Document, ev: &mut Event| picks(doc, ev.current)}>
                        <i class="part-tick" aria-hidden="true">if n < 9 { <span class="part-digit digits">{(n + 1).to_string()}</span> }<i:{Icon::Check}/></i>
                        <span class="part-about">
                            <span class="part-top"><b>{&it.name}</b>if it.advice { <span class="part-advice">"My advice"</span> }</span>
                            if !it.note.is_empty() { <span class="part-note">{&it.note}</span> }
                        </span>
                        if !it.figure.is_empty() { <span class="part-figure digits">{&it.figure}</span> }
                    </button>
                }
            </div>
            {|doc: &mut Document, at| send(doc, at)}
        </div>
    )
}

/// Under each part; only the last one of an answer shows it.
pub fn send(doc: &mut Document, at: NodeId) -> NodeId {
    ui!(retain doc, at =>
        <div class="part-sends"><button class="act main" data-does="send-picks" disabled={true} on:click={|doc: &mut Document, ev: &mut Event| sends(doc, ev.current)}>"Send"</button></div>
    )
}

pub fn named(doc: &Document, node: NodeId) -> String {
    doc.attr(node, "data-is").and_then(|it| Some(it.text()?.into_owned())).unwrap_or_default()
}

/// It goes through all that stands in there, as `press::drawn_in` does.
pub fn within(doc: &Document, node: NodeId, what: &str) -> Vec<NodeId> {
    #[cfg(test)]
    crate::press::LOOKED.set(crate::press::LOOKED.get() + 1);
    doc.query_all_in(node, what).unwrap_or_default()
}

fn ticks(doc: &mut Document, pick: NodeId, on: bool) {
    doc.set_attr(pick, "aria-checked", if on { "true" } else { "false" });
    doc.toggle_class(pick, "on", on);
}

pub fn unticks(doc: &mut Document, asks: NodeId) {
    for it in within(doc, asks, ".part-takes.on") {
        ticks(doc, it, false);
    }
}

pub fn picks(doc: &mut Document, pick: NodeId) {
    let Some(asks) = doc.closest(pick, ".part-asks") else { return };
    let many = doc.has_class(asks, "is-many");
    let on = !many || !doc.has_class(pick, "on");
    if !many {
        unticks(doc, asks);
    }
    ticks(doc, pick, on);
    if !many {
        stops(doc, asks);
    }
    changed(doc, asks);
}

/// Tab comes once to those of which one takes one: to the one that is chosen, or to the first.
fn stops(doc: &mut Document, asks: NodeId) {
    for all in within(doc, asks, "[role=radiogroup]") {
        let all = within(doc, all, TAKES);
        let front = all.iter().position(|it| doc.has_class(*it, "on")).unwrap_or(0);
        for (n, it) in all.into_iter().enumerate() {
            doc.set_attr(it, "tabindex", rove::stop(n == front));
        }
    }
}

/// Something else is chosen in this part.
pub fn changed(doc: &mut Document, asks: NodeId) {
    let Some(row) = doc.closest(asks, ".row-answer") else { return };
    ready(doc, row);
    let (Some(Asks(thing, id)), words) = (doc.state::<Asks>(row).copied(), words(doc, row)) else { return };
    hand(doc, move |n| _ = n.quiet::<Kept>().0.insert((thing, id), words));
}

pub fn locks(doc: &mut Document, button: NodeId, on: bool) {
    if on {
        doc.set_attr(button, "disabled", true);
    } else {
        doc.remove_attr(button, "disabled");
    }
}

fn is_open(doc: &Document, asks: NodeId) -> bool {
    !within(doc, asks, TAKES).is_empty() && within(doc, asks, ".part-takes.on").is_empty()
}

/// The first part in which nothing is chosen.
fn first_open(doc: &Document, row: NodeId) -> Option<NodeId> {
    within(doc, row, ".part-asks").into_iter().find(|it| is_open(doc, *it))
}

fn ready(doc: &mut Document, row: NodeId) {
    let all = within(doc, row, ".part-asks");
    for (n, asks) in all.iter().enumerate() {
        doc.toggle_class(*asks, "goes-on-below", n + 1 < all.len());
    }
    let open = first_open(doc, row).is_some();
    for button in within(doc, row, SEND) {
        locks(doc, button, open);
    }
}

/// What can be taken in it now: of the hours only those of the day that is open.
fn in_sight(doc: &Document, asks: NodeId) -> Vec<NodeId> {
    let hours = !within(doc, asks, ".part-hours").is_empty();
    within(doc, asks, if hours { ".part-hours.is-open .part-takes" } else { TAKES })
}

/// A digit chooses, up and down choose the one beside it, and Enter sends. With several to take they only go there.
pub fn keys(doc: &mut Document, ev: &mut Event) {
    let asks = ev.current;
    if ev.mods.primary || ev.mods.secondary || ev.mods.alt {
        return;
    }
    let at = doc.closest(ev.target, TAKES);
    match ev.key {
        Some(Key::Char(it @ '1'..='9')) => {
            let all = in_sight(doc, asks);
            let Some(pick) = all.get(it as usize - '1' as usize).copied() else { return };
            taken(ev);
            rove::goes(doc, pick);
            picks(doc, pick);
        }
        Some(Key::Enter) if doc.closest(ev.target, ".icon, .act, .part-day:not(.is-open)").is_none() => {
            let many = doc.has_class(asks, "is-many");
            let Some(row) = doc.closest(asks, ".row-answer") else { return };
            taken(ev);
            if let Some(pick) = at.filter(|it| !many && !doc.has_class(*it, "on")) {
                return picks(doc, pick);
            }
            match first_open(doc, row).map(|it| in_sight(doc, it)) {
                Some(open) => open.first().copied().into_iter().for_each(|it| rove::goes(doc, it)),
                None => sends(doc, asks),
            }
        }
        _ => {
            if rove::along(doc, ev, asks, ".part-pick", [&[Key::Up], &[Key::Down]])
                && let Some(pick) = doc.focused().filter(|it| !doc.has_class(asks, "is-many") && Some(*it) != at)
            {
                picks(doc, pick);
            }
        }
    }
}

/// What was chosen in each part, a line for each. More than one part each say what they are about.
fn words(doc: &Document, row: NodeId) -> String {
    let all = within(doc, row, ".part-asks");
    let of = |asks: &NodeId| {
        let names: Vec<_> = within(doc, *asks, ".part-takes.on").into_iter().map(|it| named(doc, it)).collect();
        let (title, says) = (named(doc, *asks), slide::says(doc, *asks).unwrap_or_else(|| names.join(", ")));
        if all.len() < 2 || title.is_empty() {
            return says;
        }
        let colon = if title.ends_with('?') { "" } else { ":" };
        format!("{title}{colon} {says}")
    };
    all.iter().map(of).collect::<Vec<_>>().join("\n")
}

fn sends(doc: &mut Document, from: NodeId) {
    let Some(row) = doc.closest(from, ".row-answer:not(.picks-rest)") else { return };
    let Some(Asks(thing, id)) = doc.state::<Asks>(row).copied() else { return };
    let words = words(doc, row);
    rests(doc, row);
    hand(doc, move |n| {
        n.quiet::<Kept>().0.remove(&(thing, id));
        n.act(|d| d.say_back(thing, &words, vec![]));
        n.focus_box();
    });
}

/// It is answered: what is chosen stays, and nothing of it is pressed.
fn rests(doc: &mut Document, row: NodeId) {
    doc.remove_class(row, "picks-open");
    doc.add_class(row, "picks-rest");
    for button in within(doc, row, ".part-asks button") {
        locks(doc, button, true);
    }
    for it in within(doc, row, ".part-slide") {
        doc.set_attr(it, "tabindex", "-1");
        doc.set_attr(it, "aria-disabled", "true");
    }
}

/// The row of an answer was drawn. `heard`: what the person said next. `kept`: what they chose before the row was gone.
/// `whole`: nothing more of it comes.
pub fn stands(
    doc: &mut Document,
    row: NodeId,
    (thing, id): (ThingId, RowId),
    heard: Option<&str>,
    kept: Option<&str>,
    whole: bool,
) {
    doc.set_state(row, Asks(thing, id));
    let all = within(doc, row, ".part-asks");
    for asks in &all {
        doc.toggle_class(*asks, "still-comes", !whole);
        doc.remove_class(*asks, "says-nothing");
        day::stands(doc, *asks);
    }
    if let Some(says) = heard.or(kept).filter(|it| heard.is_some() || *it != words(doc, row)) {
        let fits = all.len() > 1 || says.lines().count() == 1;
        let mut lines = says.lines();
        for asks in &all {
            match lines.next() {
                Some(line) => reads(doc, *asks, if fits { line } else { "" }),
                // A part that came after the others were chosen stands as it is.
                None if heard.is_none() => {}
                None => reads(doc, *asks, ""),
            }
        }
    }
    if heard.is_some() {
        return rests(doc, row);
    }
    doc.remove_class(row, "picks-rest");
    doc.add_class(row, "picks-open");
    for button in within(doc, row, ".part-asks button") {
        locks(doc, button, false);
    }
    for asks in all {
        stops(doc, asks);
        day::turned(doc, asks);
    }
    for it in within(doc, row, ".part-slide") {
        doc.set_attr(it, "tabindex", "0");
        doc.remove_attr(it, "aria-disabled");
    }
    ready(doc, row);
}

/// This line as what was chosen in this part. Nothing is chosen when it says something else.
fn reads(doc: &mut Document, asks: NodeId, line: &str) {
    let title = named(doc, asks);
    let line =
        line.strip_prefix(&*title).and_then(|it| it.strip_prefix(": ").or(it.strip_prefix(' '))).unwrap_or(line).trim();
    let all = within(doc, asks, TAKES);
    if all.is_empty() {
        return slide::reads(doc, asks, line);
    }
    let names: Vec<_> = all.iter().map(|it| named(doc, *it)).collect();
    // Names can have a comma themselves, and stand in the order of the list.
    let (mut rest, mut chosen) = (line, vec![]);
    for (n, name) in names.iter().enumerate() {
        let behind =
            rest.strip_prefix(&**name).and_then(|it| if it.is_empty() { Some(it) } else { it.strip_prefix(", ") });
        if let Some(behind) = behind {
            (rest, _) = (behind, chosen.push(n));
        }
    }
    let many = doc.has_class(asks, "is-many");
    if !rest.is_empty() || !many && chosen.len() > 1 {
        chosen.clear();
    }
    for (n, pick) in all.iter().enumerate() {
        ticks(doc, *pick, chosen.contains(&n));
    }
    doc.toggle_class(asks, "says-nothing", chosen.is_empty());
    if let Some(pick) = chosen.first() {
        day::shows(doc, asks, all[*pick]);
    }
}

/// The newest answer asks something, or its numbers are changed, and the person has said nothing since: the button that is white is there.
pub fn open(nova: &crate::nova::Nova, thing: ThingId) -> bool {
    use nova_desk::Is;
    use nova_model::Who;
    let mut all = (0..nova.desk.rows(thing)).rev().filter_map(|i| nova.desk.row(thing, i));
    let last = all.find_map(|it| match it.is {
        Is::Said(it) if *it.by == Who::Me => Some(false),
        // What is changed there and not sent has its button too.
        Is::Words { .. } if nova.desk.in_cards(thing, it.id.item).any(|it| it.0 == nova_desk::IN_NUMBERS) => Some(true),
        Is::Words { text, live } if super::parts::may_ask(text) => Some(!live && super::parts::asks(text)),
        _ => None,
    });
    last == Some(true)
}
