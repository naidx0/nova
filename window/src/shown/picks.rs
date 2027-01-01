//! What an answer asks: one of several, a number, a day and an hour. All that one answer asks goes back together, with one press
//! or by Enter, as words of the person. Once they have said something after it, it only shows what was chosen, and nothing when
//! they said something else.

use std::collections::HashMap;

use nova_desk::RowId;
use nova_model::ThingId;
use nova_model::parts::{cells, labelled, star};
use nova_model::sums::is_sentence;
use stencil_ui::{Document, Event, Key, NodeId, ui};

use super::{day, slide, sums};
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
    /// What is said of it: what it costs, how long it takes, why, or what it is.
    says: Vec<String>,
}

impl Pick {
    pub fn read(line: &str) -> Option<Self> {
        let mut all = cells(line);
        let (advice, name) = star(&all.remove(0));
        let it = Self { name, advice, says: all };
        (!it.name.is_empty()).then_some(it)
    }

    /// The word or two at the end of its line. Of more than two all stand beside each other, so that nothing is lost.
    fn figure(&self) -> Option<&str> {
        if self.says.len() == 2 { self.says.last().map(String::as_str) } else { None }.filter(|it| !it.is_empty())
    }

    fn notes(&self) -> impl Iterator<Item = &str> {
        let many = if self.says.len() == 2 { 1 } else { self.says.len() };
        self.says[..many].iter().map(String::as_str).filter(|it| !it.is_empty())
    }

    /// Something in it is reckoned from numbers of the same answer.
    pub fn tells(&self) -> bool {
        self.says.iter().any(|it| is_sentence(it))
    }

    /// `€14,500 today` in its two parts, when it begins with that.
    fn amount(&self) -> Option<(&str, &str)> {
        let is = self.says.first()?;
        let end = if is.starts_with('{') {
            is.find('}')? + 1
        } else {
            // The sign or the letters of its money can stand before it.
            let (first, more) = is.split_once(' ').unwrap_or((is, ""));
            let is_number = |it: &str| {
                it.trim_start_matches(|it: char| !it.is_alphanumeric()).starts_with(|it: char| it.is_ascii_digit())
            };
            let is_money =
                |it: &str| it.chars().count() < 4 && it.chars().all(|it| it.is_uppercase() || !it.is_alphanumeric());
            match () {
                () if is_number(first) => first.len(),
                () if is_money(first) && is_number(more) => first.len() + 1 + more.find(' ').unwrap_or(more.len()),
                () => return None,
            }
        };
        let (is, more) = is.split_at(end);
        (more.chars().count() <= 24).then_some((is, more.trim()))
    }

    fn is_card(&self) -> bool {
        self.amount().is_some() && self.says[1..].iter().any(|it| !labelled(it).0.is_empty())
    }
}

/// Two or three that say what each costs and what comes of it stand beside each other, each with its button. The others are a
/// line below them. `whole`: nothing more of it comes.
pub fn are_cards(all: &[Pick], many: bool, whole: bool) -> bool {
    // The second one is still to come.
    !many && (if whole { 2 } else { 1 }..=3).contains(&all.iter().filter(|it| it.is_card()).count())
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

/// Words, or what follows from the numbers of its answer: `sums` writes that in here.
fn told(doc: &mut Document, at: NodeId, it: &str) -> NodeId {
    if is_sentence(it) {
        ui!(retain doc, at => <span class="part-told">{it}</span>)
    } else {
        ui!(retain doc, at => <span>{it}</span>)
    }
}

fn cards(doc: &mut Document, at: NodeId, title: &str, all: &[Pick]) -> NodeId {
    let many = all.iter().filter(|it| it.is_card()).count();
    // One colour goes through the chart above them and the cards.
    let coloured = sums::lines_above(doc, at) == many;
    ui!(retain doc, at =>
        <div class="part-asks is-cards" data-is={title} on:keydown={|doc: &mut Document, ev: &mut Event| keys(doc, ev)} on:pointerdown={|doc: &mut Document, ev: &mut Event| sums::presses(doc, ev)}>
            <div class="pick-cards" role="group" aria-label={title}>
                for (n, (it, (is, more))) in all.iter().filter(|it| it.is_card()).filter_map(|it| Some((it, it.amount()?))).enumerate(), key = n {
                    <div class="pick-card" class:pick-star={it.advice} class:pick-past={n % 2 == 1} role="group" aria-label={&it.name}>
                        <span class="pick-top">if coloured { <i class="pick-colour" aria-hidden="true"></i> }<b>{&it.name}</b>if it.advice { <span class="pick-advice">"My advice"</span> }</span>
                        <span class="pick-amount digits"><strong>{|doc: &mut Document, at| told(doc, at, is)}</strong>if !more.is_empty() { <span class="pick-more">{more}</span> }</span>
                        for (n, (name, is)) in it.says[1..].iter().filter(|it| !it.is_empty()).map(|it| labelled(it)).enumerate(), key = n {
                            <span class="pick-row">if !name.is_empty() { <span>{name}</span> }<span class="pick-is digits">{|doc: &mut Document, at| told(doc, at, is)}</span></span>
                        }
                        <button class="act large part-takes" class:main={it.advice} data-is={&it.name} aria-label={format!("Take this one: {}", it.name)} disabled={true} on:click={|doc: &mut Document, ev: &mut Event| takes(doc, ev.current)}><span class="pick-take">"Take this one"</span><span class="pick-taken"><i:{Icon::Check}/>"Taken"</span></button>
                    </div>
                }
            </div>
            for (n, it) in all.iter().filter(|it| !it.is_card()).enumerate(), key = n {
                <button class="act bare pick-line part-takes" data-is={&it.name} disabled={true} on:click={|doc: &mut Document, ev: &mut Event| takes(doc, ev.current)}>
                    <b>{&it.name}</b>
                    for (n, it) in it.says.iter().filter(|it| !it.is_empty()).enumerate(), key = n { <span>{|doc: &mut Document, at| told(doc, at, it)}</span> }
                </button>
            }
            {|doc: &mut Document, at| send(doc, at)}
        </div>
    )
}

/// One press takes it and sends it. Where its answer asks something else too it waits for that.
fn takes(doc: &mut Document, pick: NodeId) {
    if doc.attr(pick, "disabled").is_some() || sums::halts(doc, pick) {
        return;
    }
    picks(doc, pick);
    if doc.closest(pick, ".row-answer").is_some_and(|row| first_open(doc, row).is_none()) {
        sends(doc, pick);
    }
}

pub fn draw(doc: &mut Document, at: NodeId, title: &str, all: &[Pick], (many, whole): (bool, bool)) -> NodeId {
    if are_cards(all, many, whole) {
        return cards(doc, at, title, all);
    }
    let role = if many { "checkbox" } else { "radio" };
    ui!(retain doc, at =>
        <div class="part-asks" class:is-many={many} data-is={title} on:keydown={|doc: &mut Document, ev: &mut Event| keys(doc, ev)} on:pointerdown={|doc: &mut Document, ev: &mut Event| sums::presses(doc, ev)}>
            <div class="part-picks" role={if many { "group" } else { "radiogroup" }} aria-label={title}>
                for (n, it) in all.iter().enumerate(), key = n {
                    <button class="part-pick part-takes" role={role} aria-checked="false" title={(n >= rove::NUMBERED).then_some(rove::LETTERS)} data-is={&it.name} disabled={true} on:click={|doc: &mut Document, ev: &mut Event| picks(doc, ev.current)}>
                        <i class="part-tick" aria-hidden="true">if n < rove::NUMBERED { <span class="part-digit digits">{(n + 1).to_string()}</span> }<i:{Icon::Check}/></i>
                        <span class="part-about">
                            <span class="part-top"><b>{&it.name}</b>if it.advice { <span class="part-advice">"My advice"</span> }</span>
                            if it.notes().next().is_some() {
                                <span class="part-note">for (n, it) in it.notes().enumerate(), key = n { <span>if n > 0 { ", " }{|doc: &mut Document, at| told(doc, at, it)}</span> }</span>
                            }
                        </span>
                        if let Some(it) = it.figure() { <span class="part-figure digits">{|doc: &mut Document, at| told(doc, at, it)}</span> }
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
    if let Some(card) = doc.closest(pick, ".pick-card") {
        doc.toggle_class(card, "on", on);
    }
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
        doc.toggle_class(*asks, "asks-alone", all.len() == 1);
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

/// A digit chooses, up and down choose the one beside it, and Enter sends. With several to take they only go there. Of more
/// than have a number the first letters choose too.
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
            // One press takes a card and sends it: a digit only goes there.
            if !doc.has_class(asks, "is-cards") {
                picks(doc, pick);
            }
        }
        Some(Key::Enter) if doc.closest(ev.target, ".icon, .act, .part-day:not(.is-open)").is_none() => {
            let many = doc.has_class(asks, "is-many");
            let Some(row) = doc.closest(asks, ".row-answer") else { return };
            taken(ev);
            if let Some(pick) = at.filter(|_| doc.has_class(asks, "is-cards")) {
                return takes(doc, pick);
            }
            if let Some(pick) = at.filter(|it| !many && !doc.has_class(*it, "on")) {
                return picks(doc, pick);
            }
            match first_open(doc, row).map(|it| in_sight(doc, it)) {
                Some(open) => open.first().copied().into_iter().for_each(|it| rove::goes(doc, it)),
                None => sends(doc, asks),
            }
        }
        Some(Key::Char(_)) => {
            let all = within(doc, asks, ".part-pick");
            if let Some(pick) =
                rove::spelled(doc, ev, &all).filter(|it| !doc.has_class(asks, "is-many") && Some(*it) != at)
            {
                picks(doc, pick);
            }
        }
        _ if doc.has_class(asks, "is-cards") => {
            _ = rove::along(doc, ev, asks, TAKES, [&[Key::Up, Key::Left], &[Key::Down, Key::Right]]);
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

/// What each part asks, and what was chosen there.
fn chosen(doc: &Document, row: NodeId) -> Vec<(String, String)> {
    let of = |asks: NodeId| {
        let names: Vec<_> = within(doc, asks, ".part-takes.on").into_iter().map(|it| named(doc, it)).collect();
        (named(doc, asks), slide::says(doc, asks).unwrap_or_else(|| names.join(", ")))
    };
    within(doc, row, ".part-asks").into_iter().map(of).collect()
}

/// A line for each. More than one part each say what they are about.
pub fn lines(all: &[(impl AsRef<str>, impl AsRef<str>)]) -> String {
    let of = |(title, says): &(_, _)| {
        let (title, says): (&str, &str) = (AsRef::as_ref(title), AsRef::as_ref(says));
        if all.len() < 2 || title.is_empty() {
            return says.to_owned();
        }
        let colon = if title.ends_with('?') { "" } else { ":" };
        format!("{title}{colon} {says}")
    };
    all.iter().map(of).collect::<Vec<_>>().join("\n")
}

fn words(doc: &Document, row: NodeId) -> String {
    lines(&chosen(doc, row))
}

fn sends(doc: &mut Document, from: NodeId) {
    let Some(row) = doc.closest(from, ".row-answer:not(.picks-rest)") else { return };
    let Some(Asks(thing, id)) = doc.state::<Asks>(row).copied() else { return };
    if sums::halts(doc, from) {
        return;
    }
    let chosen = chosen(doc, row);
    rests(doc, row);
    // Numbers that are changed in the same answer go with it.
    let back = sums::goes_with(doc, row).map(|mut it| {
        chosen.iter().for_each(|(asks, is)| it.takes(asks, is));
        it.says()
    });
    let numbers = back.is_some();
    let words = back.unwrap_or_else(|| lines(&chosen));
    hand(doc, move |n| {
        n.quiet::<Kept>().0.remove(&(thing, id));
        n.act(|d| {
            if numbers {
                d.fills_card(thing, id.item, nova_desk::IN_NUMBERS, None);
            }
            d.say_back(thing, &words, vec![]);
        });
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
        // One press takes a card and sends it, and more of the answer may ask something else.
        let waits = !whole && doc.closest(button, ".is-cards").is_some();
        locks(doc, button, waits);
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
    use nova_model::parts::Back;
    use nova_model::sums::{Sums, may_change};
    // Numbers that were sent leave what the same answer asks open.
    let mut sent: Vec<Back> = vec![];
    let mut all = (0..nova.desk.rows(thing)).rev().filter_map(|i| nova.desk.row(thing, i));
    let last = all.find_map(|it| match it.is {
        Is::Said(it) if *it.by == Who::Me => match Back::read(it.text).filter(|it| it.taken().next().is_none()) {
            Some(back) => {
                sent.push(back);
                None
            }
            None => Some(false),
        },
        // What is changed there and not sent has its button too.
        Is::Words { .. } if nova.desk.in_cards(thing, it.id.item).any(|it| it.0 == nova_desk::IN_NUMBERS) => Some(true),
        Is::Words { text, live } if super::parts::may_ask(text) => {
            let is_open = !live && super::parts::asks(text);
            let of_it = || {
                may_change(text) && {
                    let sums = Sums::of(text);
                    sent.iter().all(|it| sums.hears(it).is_some())
                }
            };
            Some(is_open && (sent.is_empty() || of_it()))
        }
        _ => None,
    });
    last == Some(true)
}
