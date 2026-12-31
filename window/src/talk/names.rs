//! The list that `@` and `/` bring over the box, and the chips in it. `nova_desk` says what fits and what is done; here is
//! where it stands and what the keys do. It is there in the picture of its letter and nothing moves, because one types too
//! often for that.

use nova_desk::{Offer, Offered, View, Where, Wish, services};
use nova_model::{Kind, ServerId, ThingId, does, plugs, rooms::AGENT, tools::NAMED};
use stencil_kit::{Atoms, MenuItem};
use stencil_ui::css::HighlightName;
use stencil_ui::placement::Side;
use stencil_ui::top_layer::{Anchor, AnchorPlacement, InputTrap, LayerTier};
use stencil_ui::{Document, Event, FieldBehavior, FieldHighlight, Key, NodeId, ScrollBlock, ui};

use crate::clock;
use crate::nova::Nova;
use crate::press::{hand, item};
use crate::start::Icon;
use crate::{control, marks, plans};

/// Kept at the field, because the next key may come before the next picture.
#[derive(Default)]
struct List {
    /// Where the sign stands that was typed. What is pasted opens nothing, and what was closed stays closed.
    sign: Option<usize>,
    /// Where the next letter comes in. A press can move that, and a box that was sent begins anew.
    from: usize,
    /// The words before the caret that this fits.
    before: String,
    all: Vec<Row>,
    /// The one that Enter takes. Nothing: Enter is for the box.
    at: Option<usize>,
    /// One went through it, with the keys or the hand: no row goes to another place until the next letter.
    held: bool,
<<<<<<< the-base
    /// Who is in a room stands here, and not what the project has.
    room: bool,
    /// In a room: every agent of its owner stands here.
    adding: bool,
    /// Another list comes behind the same letters.
    anew: bool,
    /// All that fitted these letters went, so whoever comes then was not looked for.
    lost: bool,
    /// How high it stays while it is held and rows come or go, so that no edge of it moves. 0: as high as its rows.
    tall: f32,
||||||| e0998650b7
=======
    adding: bool,
>>>>>>> as-it-was
    /// How wide it stands there. 0: it does not yet.
    wide: f32,
    over: NodeId,
    grounds: NodeId,
    /// Where it stands now.
    here: Option<NodeId>,
}

#[derive(Clone, PartialEq)]
struct Row {
    it: Offer,
    /// It went while the list was held. Its place stays empty, so that those around it stay under the hand.
    gone: bool,
}

impl Row {
    fn can(&self) -> bool {
        !self.gone && self.it.is != Offered::Unavailable
    }
}

/// The rows of before, each in its place, and under them who came since.
fn stay(was: &[Row], mut now: Vec<Row>) -> Vec<Row> {
    let mut all = vec![];
    for row in was {
        let at = now.iter().position(|it| same(&it.it, &row.it));
        all.push(at.map_or_else(|| Row { gone: true, ..row.clone() }, |at| now.remove(at)));
    }
    all.extend(now);
    if all.iter().all(|it| it.gone) { vec![] } else { all }
}

fn list(doc: &mut Document, field: NodeId) -> Option<&mut List> {
    doc.state_mut::<List>(field)
}

pub fn keep(doc: &mut Document, field: NodeId, over: NodeId, grounds: NodeId) {
    if let Some(it) = list(doc, field) {
        // It stands through a box that is drawn anew, which happens at each step of an agent.
        if it.over != over {
            it.wide = 0.0;
        }
        (it.over, it.grounds) = (over, grounds);
    } else {
        doc.set_state(field, List { over, grounds, ..List::default() });
        doc.set_field_behavior(field, Some(Box::new(Atoms::default())));
    }
}

pub fn open(doc: &Document, field: NodeId) -> bool {
    doc.state::<List>(field).is_some_and(|it| !it.all.is_empty())
}

/// Something was typed. A sign alone brings the list, once the desk has the words.
pub fn typed(doc: &mut Document, field: NodeId, thing: ThingId) {
    let caret = doc.node(field).input().caret();
    let at = nova_desk::sign(&doc.input_value(field)[..caret]).map(|it| it.0);
    list(doc, field)
        .into_iter()
        .for_each(|it| it.sign = at.filter(|at| it.sign == Some(*at) || *at == it.from && at + 1 == caret));
    hand(doc, move |n| n.later(move |doc, n| looks(doc, field, n, thing)));
}

/// What fits the words before the caret now, and the chips in all of them.
pub fn looks(doc: &mut Document, field: NodeId, nova: &Nova, thing: ThingId) {
    let input = doc.node(field).input();
    let (text, caret) = (input.value().to_owned(), input.caret());
    let from = caret.min(input.anchor());
    let here = doc.focused() == Some(field);
    let still = caret == input.anchor() && input.preedit().is_none() && here;
    let chips = nova.desk.chips(thing, &text);
    if Atoms::of(doc, field).iter().map(|it| &it.range).ne(&chips) {
        let run = |range| FieldHighlight { range, highlight: HighlightName::new("chip") };
        let all: Vec<_> = chips.into_iter().map(run).collect();
        doc.field_behavior_mut::<Atoms>(field).into_iter().for_each(|it| it.restore(Some(Box::new(all.clone()))));
    }
    let wide = doc.closest(field, ".box").map_or(0.0, |paper| doc.rect(paper).raw().w / nova.larger());
    let stands = doc.state::<List>(field).and_then(|it| it.here);
    let tall = stands.map_or(0.0, |it| doc.rect(it).raw().h / nova.larger());
    let under = stands.is_some_and(|it| doc.hovered_within(it).is_some());
    let Some(it) = list(doc, field) else { return };
    it.from = from;
    // Who went away from it is done with it, and it does not come again by itself.
    it.sign = it.sign.filter(|_| here);
    let before = &text[..caret];
<<<<<<< the-base
    let sign = it.sign.filter(|_| still);
    let company = nova.desk.company(thing);
    let typed = sign.and_then(|at| nova_desk::sign(before).filter(|it| it.0 == at)).map(|it| it.2);
    let adding = company.zip(typed).filter(|_| it.adding);
    it.adding = adding.is_some();
    let all = if let Some((room, typed)) = adding {
        nova.desk.room_names(room, typed, true)
    } else {
        sign.and_then(|at| nova.desk.offers(thing, before).filter(|it| it.0 == at)).map(|it| it.1).unwrap_or_default()
    };
    let mut all: Vec<_> = all.into_iter().map(|it| Row { it, gone: false }).collect();
    let letters = std::mem::take(&mut it.anew) || before != it.before;
    it.lost &= !letters && sign.is_some();
    let new = letters || it.all.is_empty() && !it.lost;
    // The first guest came, or the last one went: these are other rows, and nobody chose one of them.
    let other = std::mem::replace(&mut it.room, company.is_some()) != it.room && !new;
    it.held &= !new && !other;
    it.held |= it.room && under && !new && !other;
    let mut high = 0.0;
    if it.held && it.room {
        all = stay(&it.all, all);
        high = if it.tall > 0.0 || all == it.all { it.tall } else { tall };
    } else if it.held && !all.is_empty() {
||||||| e0998650b7
    let found = it.sign.filter(|_| still).and_then(|sign| nova.desk.offers(thing, before).filter(|it| it.0 == sign));
    let mut all = found.map(|it| it.1).unwrap_or_default();
    let new = before != it.before || it.all.is_empty();
    it.held &= !new;
    if it.held && !all.is_empty() {
=======
    let found = it.sign.filter(|_| still).and_then(|sign| nova.desk.offers(thing, before).filter(|it| it.0 == sign));
    let mut all = found.map(|it| it.1).unwrap_or_default();
    it.adding &= it.sign.is_some() && still;
    if it.adding {
        all = nova.desk.room(thing).map(|room| nova.desk.room_names(room, "", true)).unwrap_or_default();
    }
    let new = before != it.before || it.all.is_empty();
    it.held &= !new;
    if it.held && !all.is_empty() && nova.desk.room(thing).is_none() {
>>>>>>> as-it-was
        // What came since stands under them, and none goes because another one is newer now.
        let mut stay = it.all.clone();
        for one in all {
            match stay.iter_mut().find(|was| same(&was.it, &one.it)) {
                Some(was) => *was = one,
                None => stay.push(one),
            }
        }
        all = stay;
    }
    if !letters && !other && (wide, high) == (it.wide, it.tall) && all == it.all {
        return;
    }
<<<<<<< the-base
    it.lost |= it.room && sign.is_some() && !new && all.is_empty();
    let first = || all.iter().position(Row::can);
    let was = it.at.and_then(|at| it.all.get(at));
    let followed = was.and_then(|was| all.iter().position(|it| same(&it.it, &was.it))).filter(|at| all[*at].can());
    it.at = if new {
        // `@agent` says all that it has to, and is no letter of a name.
        first().filter(|_| !it.room || it.adding || typed.is_none_or(|it| it.to_lowercase() != AGENT))
    } else if it.room || other {
        // Nobody stands in for the one that went.
        followed.filter(|_| !other)
    } else {
        // Other files can come while one chooses: the same row stays chosen, once somebody went to it.
        followed.filter(|_| it.at > Some(0)).or_else(first)
    };
    (it.all, it.before, it.wide, it.tall) = (all, before.into(), wide, high);
||||||| e0998650b7
    // Other files can come while one chooses: the same row stays chosen, once somebody went to it.
    let was = it.all.get(it.at).filter(|_| !new && it.at > 0);
    it.at = was.and_then(|was| all.iter().position(|it| same(it, was))).unwrap_or(0);
    (it.all, it.before, it.wide) = (all, before.into(), wide);
=======
    // Other files can come while one chooses: the same row stays chosen, once somebody went to it.
    let was = it.all.get(it.at).filter(|_| !new && it.at > 0);
    it.at = was.and_then(|was| all.iter().position(|it| same(it, was))).unwrap_or(0);
    if all.get(it.at).is_some_and(|o| o.is == Offered::Unavailable) {
        it.at = all.iter().position(|o| o.is != Offered::Unavailable).unwrap_or(0);
    }
    (it.all, it.before, it.wide) = (all, before.into(), wide);
>>>>>>> as-it-was
    draw(doc, field, nova, thing);
    if new {
        shows(doc, field, thing);
    }
}

/// What is told of it changes while one looks: when something came there last, what it does, and in a room even its name.
fn same(a: &Offer, b: &Offer) -> bool {
    match (&a.is, &b.is) {
        (Offered::Calls(a), Offered::Calls(b)) => a == b,
        (Offered::Calls(_) | Offered::Unavailable, Offered::Calls(_) | Offered::Unavailable) => {
            (&a.group, &a.writes) == (&b.group, &b.writes)
        }
        _ => (&a.group, &a.writes, &a.is) == (&b.group, &b.writes, &b.is),
    }
}

/// Brings the chosen row into sight. Only where somebody typed or chose: else the list went from under the hand.
fn shows(doc: &mut Document, field: NodeId, thing: ThingId) {
    let Some(at) = list(doc, field).and_then(|it| it.at) else { return };
    let row = doc.get_element_by_id(&format!("name-{thing}-{at}"));
    row.into_iter().for_each(|it| doc.scroll_into_view(it, ScrollBlock::Nearest));
}

fn holds(doc: &mut Document, field: NodeId) {
    list(doc, field).into_iter().for_each(|it| it.held = true);
}

fn draw(doc: &mut Document, field: NodeId, nova: &Nova, thing: ThingId) {
    let Some(it) = list(doc, field) else { return };
    let (all, at, over, wide, tall) = (it.all.clone(), it.at, it.over, it.wide, it.tall);
    let mut here = None;
    let row = |i: usize| format!("name-{thing}-{i}");
    ui!(retain doc, over =>
        <div>
        if !all.is_empty() {
            <div ref={&mut here} class="glass names scrolls" role="listbox" aria-label="What fits" on:pointerdown={|_: &mut Document, ev: &mut Event| ev.prevent()}
                on:pointermove={move |doc: &mut Document, _: &mut Event| holds(doc, field)} on:wheel={move |doc: &mut Document, _: &mut Event| holds(doc, field)}>
<<<<<<< the-base
                for (i, Row { it, gone }) in all.iter().enumerate(), key = i {
                    <button id={row(i)} class="row" class:name-row={!gone} class:name-gone={*gone} disabled={*gone || it.is == Offered::Unavailable} class:on={Some(i) == at} class:apart={i > 0 && all[i - 1].it.group != it.group}
                        role="option" aria-selected={(Some(i) == at).to_string()} aria-hidden={gone.to_string()} tabindex="-1" on:click={move |doc: &mut Document, _: &mut Event| takes(doc, field, thing, i)}>
                        if !gone {
                            if let Some(icon) = icon(nova, it) { <i:{icon}/> }
                            <span class="is fades">{&it.name}</span><span class="tells fades">{&it.about}if let Some(then) = it.touched { ", "{|doc: &mut Document, at| clock::brief(doc, at, then)} }</span><span class="whose">{&it.group}</span>
                        }
||||||| e0998650b7
                for (i, it) in all.iter().enumerate(), key = i {
                    <button id={row(i)} class="row name-row" class:on={i == at} class:apart={i > 0 && all[i - 1].group != it.group}
                        role="option" aria-selected={(i == at).to_string()} tabindex="-1" on:click={move |doc: &mut Document, _: &mut Event| takes(doc, field, thing, i)}>
                        if let Some(icon) = icon(nova, it) { <i:{icon}/> }
                        <span class="is fades">{&it.name}</span><span class="tells fades">{&it.about}if let Some(then) = it.touched { ", "{|doc: &mut Document, at| clock::brief(doc, at, then)} }</span><span class="whose">{&it.group}</span>
=======
                for (i, it) in all.iter().enumerate(), key = i {
                    <button id={row(i)} class="row name-row" disabled={it.is == Offered::Unavailable} class:on={i == at} class:apart={i > 0 && all[i - 1].group != it.group}
                        role="option" aria-selected={(i == at).to_string()} tabindex="-1" on:click={move |doc: &mut Document, _: &mut Event| takes(doc, field, thing, i)}>
                        if let Some(icon) = icon(nova, it) { <i:{icon}/> }
                        <span class="is fades">{&it.name}</span><span class="tells fades">{&it.about}if let Some(then) = it.touched { ", "{|doc: &mut Document, at| clock::brief(doc, at, then)} }</span><span class="whose">{&it.group}</span>
>>>>>>> as-it-was
                    </button>
                }
            </div>
        }
        </div>
    );
    doc.set_attr(field, "aria-expanded", here.is_some().to_string());
    list(doc, field).into_iter().for_each(|it| it.here = here);
    // Enter is for one of these now, and what stands under the box says it is for that.
    doc.get_element_by_id(&format!("under-{thing}"))
        .into_iter()
        .for_each(|it| doc.toggle_class(it, "waits", at.is_some()));
    doc.set_attr(field, "aria-activedescendant", at.map(row).unwrap_or_default());
    let Some((here, paper)) = here.zip(doc.closest(field, ".box")) else { return };
    let larger = nova.larger();
    doc.style(here).var("--wide", &format!("{wide}px"));
    let tall = if tall > 0.0 { format!("{tall}px") } else { "auto".into() };
    doc.style(here).var("--tall", &tall);
    doc.show_top_layer(here, LayerTier::Popover, InputTrap::None);
    let place =
        AnchorPlacement { anchor: Anchor::Node(paper), prefer: Side::Above, gap: 8.0 * larger, margin: 8.0 * larger };
    doc.set_layer_anchor(here, Some(place));
    doc.set_layer_light_dismiss(here, Some(paper));
    doc.on_layer_dismiss(here, move |doc| {
        dismiss(doc, field, thing);
    });
}

fn dismiss(doc: &mut Document, field: NodeId, thing: ThingId) {
    let caret = doc.node(field).input().caret();
    let active = doc.focused() == Some(field);
    let Some(it) = list(doc, field) else { return };
    if it.adding
        && let Some(at) = it.sign
        && active
    {
        (it.adding, it.anew) = (false, true);
        if at + 1 < caret {
            doc.replace_misspelling(field, at + 1..caret, "");
        }
    } else {
        it.sign = None;
    }
    hand(doc, move |n| n.later(move |doc, n| looks(doc, field, n, thing)));
}

/// Only what is named has a picture. What is done says what it is by its word.
fn icon(nova: &Nova, it: &Offer) -> Option<Icon> {
<<<<<<< the-base
    match it.group.as_str() {
        "Agent" => return Some(marks::agent(it.writes.trim_start_matches('@'))),
        "Person" => return Some(Icon::Person),
        "Shared" => return Some(Icon::FileText),
        _ if it.is == Offered::AddAgent => return Some(Icon::Plus),
        _ => {}
    }
||||||| e0998650b7
=======
    match it.group.as_str() {
        "Agent" => return Some(marks::agent(it.writes.trim_start_matches('@'))),
        "Person" => return Some(Icon::Users),
        "Shared" => return Some(Icon::FileText),
        _ if it.is == Offered::AddAgent => return Some(Icon::Plus),
        _ => {}
    }
>>>>>>> as-it-was
    if it.group == "Computer" {
        let its = nova.desk.own_computers().into_iter().find(|(_, computer)| computer.name == it.name);
        return Some(marks::computer(its.map(|it| it.1.made).unwrap_or_default()));
    }
    let Offered::Named(what) = &it.is else { return None };
    if let Some(sign) = sign(nova, what) {
        return Some(sign);
    }
    let plain = if matches!(&*it.group, "Project" | "Folder") { Icon::Folder } else { Icon::FileText };
    Some(what.strip_prefix(NAMED).map_or(plain, |id| marks::of(nova, id.parse().ok().map(ThingId))))
}

/// The sign of something that Nova can do.
fn sign(nova: &Nova, what: &str) -> Option<Icon> {
    let (key, which, _) = does::chosen(what)?;
    Some(match key {
        does::CANVAS => Icon::Canvas,
        "browser" => Icon::Globe,
        "terminal" => Icon::Terminal,
        "library" => Icon::Library,
        "inbox" => Icon::Inbox,
        "memory" => Icon::Memories,
        "plan" => Icon::Goal,
        "helper" => Icon::Users,
        does::WINDOW => Icon::Monitor,
        _ => {
            let server = nova.desk.servers().into_iter().find(|it| it.name == which);
            server.and_then(services::known).map_or(Icon::Plug, control::connect::mark)
        }
    })
}

/// What Nova can do, as lines of the menu that the plus opens: a press writes it into the box. A plan and a window have
/// lines of their own there.
pub fn lines(nova: &Nova, thing: ThingId) -> Vec<MenuItem> {
    let all = nova.desk.ours_for(thing).into_iter().filter_map(|it| {
        let Offered::Named(what) = &it.is else { return None };
        let sign = sign(nova, what).filter(|_| !matches!(does::chosen(what), Some(("plan" | does::WINDOW, ..))))?;
        Some(item(sign, it.name.clone(), move |n| {
            let end = n.desk.paper(thing).text.len();
            n.act_then_type(|d| d.puts(thing, end, &it));
        }))
    });
    all.collect()
}

/// A key that is for the list. False: it is for the box.
pub fn key(doc: &mut Document, ev: &Event, thing: ThingId) -> bool {
    let field = ev.current;
    let input = doc.node(field).input();
    let caret = input.caret();
    let ends = caret == input.anchor() && caret == input.value().len() && input.value().ends_with(' ');
    let plain = !ev.mods.shift && !ev.mods.alt && !ev.mods.primary && !ev.mods.secondary;
    let Some(it) = list(doc, field).filter(|_| plain) else { return false };
    let (many, at) = (it.all.len(), it.at);
    match ev.key {
        // The space came with the chip, so it goes with it.
        Some(Key::Backspace) if ends => {
            let chip = Atoms::of(doc, field).last().map(|it| it.range.clone()).filter(|it| it.end + 1 == caret);
            return chip.is_some_and(|it| doc.replace_misspelling(field, it.start..caret, ""));
        }
        Some(Key::Escape) if it.adding => {
            dismiss(doc, field, thing);
            return true;
        }
        _ if many == 0 => return false,
        Some(Key::Down | Key::Up) => {
            let step = if ev.key == Some(Key::Down) { 1 } else { many - 1 };
            let from = at.unwrap_or(if step == 1 { many - 1 } else { 0 });
            let next = (1..=many).map(|n| (from + n * step) % many).find(|i| it.all[*i].can());
            it.at = next.or(at);
        }
        Some(Key::Enter | Key::Tab) => {
            let Some(at) = at else {
                // It is for the box, and what was typed is what is meant.
                if ev.key == Some(Key::Enter) {
                    it.sign = None;
                    hand(doc, move |n| n.later(move |doc, n| looks(doc, field, n, thing)));
                }
                return false;
            };
            takes(doc, field, thing, at);
            return true;
        }
        _ => return false,
    }
    for _ in 0..many {
        if it.all[it.at].is != Offered::Unavailable {
            break;
        }
        it.at = (it.at + if ev.key == Some(Key::Down) { 1 } else { many - 1 }) % many;
    }
    holds(doc, field);
    hand(doc, move |n| {
        n.later(move |doc, n| {
            draw(doc, field, n, thing);
            shows(doc, field, thing);
        });
    });
    true
}

/// It stands in the box in the place of its letters, or is done and they go.
fn takes(doc: &mut Document, field: NodeId, thing: ThingId, i: usize) {
    let input = doc.node(field).input();
    let (caret, more) = (input.caret(), input.value()[input.caret()..].starts_with(char::is_whitespace));
<<<<<<< the-base
    let Some(state) = list(doc, field) else { return };
    let Some(it) = state.all.get(i).filter(|it| it.can()).map(|it| it.it.clone()) else { return };
    if it.is == Offered::AddAgent {
        let Some(sign) = state.sign else { return };
        (state.adding, state.anew) = (true, true);
        hand(doc, move |n| n.later(move |doc, n| looks(doc, field, n, thing)));
        // They found this row and are no letters of an agent.
        if sign + 1 < caret {
            doc.replace_misspelling(field, sign + 1..caret, "");
        }
||||||| e0998650b7
    let Some((sign, it)) = list(doc, field).and_then(|it| Some((it.sign.take()?, it.all.get(i)?.clone()))) else {
=======
    let Some(state) = list(doc, field) else { return };
    match state.all.get(i).map(|o| &o.is) {
        Some(Offered::Unavailable) => return,
        Some(Offered::AddAgent) => {
            state.adding = true;
            state.at = 0;
            hand(doc, move |n| n.later(move |doc, n| looks(doc, field, n, thing)));
            return;
        }
        _ => state.adding = false,
    }
    let Some((sign, it)) = list(doc, field).and_then(|it| Some((it.sign.take()?, it.all.get(i)?.clone()))) else {
>>>>>>> as-it-was
        return;
    }
    state.adding = false;
    let Some(sign) = state.sign.take() else { return };
    let puts = if matches!(it.is, Offered::Done | Offered::Sits(_)) {
        String::new()
    } else {
        format!("{}{}", it.writes, if more { "" } else { " " })
    };
    hand(doc, move |n| {
<<<<<<< the-base
        if let Offered::Calls(_) = it.is {
            return n.act(|d| d.chooses(thing, sign, &it));
        }
||||||| e0998650b7
=======
        if n.desk.room(thing).is_some() {
            return;
        }
>>>>>>> as-it-was
        n.act(|d| d.takes(thing, &it));
        if it.is == Offered::Done
            && let Some(wish) = n.desk.act_of(thing, &it.writes)
        {
            does(n, thing, wish);
        }
    });
    doc.replace_misspelling(field, sign..caret, &puts);
}

/// A message that only tells Nova to do something here is done and not sent.
pub fn acts(nova: &mut Nova, thing: ThingId) -> bool {
    let text = nova.desk.paper(thing).text.trim().to_owned();
    let Some(wish) = nova.desk.act_of(thing, &text) else {
        // Said once. Who sends it again means it.
        let said = nova.desk.unknown(thing, &text).filter(|it| nova.note() != Some(it));
        return said.map(|it| nova.tell(it)).is_some();
    };
    if wish == Wish::Words {
        nova.tell(format!("Write it behind {text}"));
    } else if let Wish::Routine(words) = wish {
        control::itself::begins(nova);
        nova.act(|d| d.typed(thing, &words));
        return words.is_empty();
    } else if does(nova, thing, wish) {
        nova.act(|d| d.typed(thing, ""));
    }
    true
}

/// False: it could not be done, and the foot says why.
fn does(nova: &mut Nova, thing: ThingId, wish: Wish) -> bool {
    match wish {
        Wish::Here(it) => {
            control::shows(nova, None, &it);
            let said = nova.act(|d| d.here(&it));
            if !said.ok {
                nova.tell(said.text);
                return false;
            }
        }
        Wish::Models => super::models::open(nova, thing),
        Wish::Go(View::Plan(thing)) => plans::open(nova, thing),
        Wish::Go(view) => nova.act(|d| d.go(view)),
        Wish::Run(command) => nova.act_then_type(|d| d.run(command)),
        Wish::Shorten => nova.act(|d| d.shorten(thing)),
        Wish::Routine(_) => control::itself::begins(nova),
        Wish::Words => {}
    }
    true
}

/// A ground behind each chip, as its letters stand now: the kit's own has no round corners.
pub fn grounds(doc: &mut Document, field: NodeId, larger: f32) {
    let Some(at) = doc.state::<List>(field).map(|it| it.grounds) else { return };
    let chips: Vec<_> = Atoms::of(doc, field).iter().map(|it| it.range.clone()).collect();
    let (around, mut all) = (doc.rect(field).raw(), vec![]);
    for line in if chips.is_empty() { vec![] } else { doc.field_lines(field) } {
        for chip in &chips {
            let mut inside = line.stops.iter().filter(|it| (chip.start..=chip.end).contains(&it.0)).map(|it| it.1);
            if let Some((from, to)) = inside.next().zip(inside.next_back()) {
                let [x, y, w, h] =
                    [from - around.x, line.rect.y - around.y, to - from, line.rect.h].map(|it| it / larger);
                all.push(format!(
                    "left: {}px; top: {}px; width: {}px; height: {}px",
                    x - 2.0,
                    y + 1.0,
                    w + 4.0,
                    h - 2.0
                ));
            }
        }
    }
    ui!(retain doc, at => <div aria-hidden="true">for (i, place) in all.into_iter().enumerate(), key = i { <i style={place}></i> }</div>);
}

/// Where a press on something that Nova can do leads, from the message in which it was chosen.
enum Goes {
    Thing(ThingId),
    Inbox,
    To(Where),
    Plan,
    Service(ServerId),
}

fn goes(nova: &Nova, thing: ThingId, what: &str) -> Option<Goes> {
    let (key, which, _) = does::chosen(what)?;
    // The one of this session that was used last.
    let last = |is: fn(&Kind) -> bool| {
        let all = nova.desk.tools_of(thing).into_iter().filter_map(|it| nova.desk.thing(it)).filter(|it| is(&it.kind));
        all.max_by_key(|it| (it.touched, it.id)).map(|it| Goes::Thing(it.id))
    };
    match key {
        does::CANVAS => last(|it| it.file().is_some_and(|it| plugs::of(&it).is_some())),
        "browser" => last(|it| matches!(it, Kind::Page { .. }) && it.file().is_none()),
        "terminal" => last(|it| matches!(it, Kind::Terminal { .. })),
        "library" => Some(Goes::To(Where::Library)),
        "memory" => Some(Goes::To(Where::Memory)),
        "inbox" => Some(Goes::Inbox),
        "plan" => nova.desk.plan(thing).map(|_| Goes::Plan),
        does::CONNECTOR => nova.desk.servers().into_iter().find(|it| it.name == which).map(|it| Goes::Service(it.id)),
        _ => None,
    }
}

/// It may have gone since it was drawn, and then nothing happens.
pub fn follow(nova: &mut Nova, thing: ThingId, what: &str) {
    match goes(nova, thing, what) {
        Some(Goes::Thing(it)) => nova.act_then_type(|d| d.go(View::Thing(it))),
        Some(Goes::Inbox) => control::front(nova),
        Some(Goes::To(it)) => control::to(nova, it),
        Some(Goes::Plan) => plans::open(nova, thing),
        Some(Goes::Service(id)) => control::connected::to(nova, id),
        None => {}
    }
}

/// Which of the tools in a message lead somewhere now, as a number: its row is drawn anew when that changes.
pub fn lead(nova: &Nova, thing: ThingId, files: &[String]) -> u64 {
    let all = files.iter().filter(|it| does::chosen(it).is_some());
    all.enumerate().filter(|(_, it)| goes(nova, thing, it).is_some()).fold(0, |all, (n, _)| all | 1 << (n % 64))
}

/// The words of a message that was sent. A press on a chip opens it, as one on any link. A tool that leads nowhere
/// looks the same and is no link.
pub fn sent(
    doc: &mut Document,
    at: NodeId,
    (nova, thing): (&Nova, ThingId),
    words: &str,
    named: &[(std::ops::Range<usize>, String)],
) -> NodeId {
    let from = |i: usize| i.checked_sub(1).map_or(0, |i| named[i].0.end);
    let leads = |what: &str| does::chosen(what).is_none() || goes(nova, thing, what).is_some();
    ui!(retain doc, at =>
        <span>
            for (i, (over, what)) in named.iter().enumerate(), key = i {
                <span>
                    {&words[from(i)..over.start]}
                    if leads(what) { <a class="named" data-go={what.clone()}>{&words[over.clone()]}</a> } else { <span class="named">{&words[over.clone()]}</span> }
                </span>
            }
            {&words[from(named.len())..]}
        </span>
    )
}

#[test]
fn room_names_show_one_person() {
    let s = crate::tests::Screen::new();
    let person = Offer {
        group: "Person".into(),
        name: "Visitor".into(),
        about: String::new(),
        touched: None,
        writes: "@Visitor".into(),
        is: Offered::Word,
    };
    assert!(matches!(icon(&s.window.nova, &person), Some(mark) if !matches!(mark, Icon::Users)));
}
