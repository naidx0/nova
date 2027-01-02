//! What one agent says to another: one kind of line, the same in the talk of either and among all messages of their work.
//! To the right it asks or tells, to the left an answer comes back.

use nova_desk::{Arrived, Passed, RowId, Talk, words};
use nova_model::{Sent, ThingId};
use stencil_ui::{Document, Event, ExitTransition, NodeId, ui};

use super::crew::{self, Crew};
use super::rows::unfold;
use super::trace;
use crate::nova::{Nova, now};
use crate::press::{self, press, soon};
use crate::signs::{self, Stands};
use crate::start::Icon;
use crate::{clock, marks};

/// What stands in its line, between the edges of whatever holds it.
pub fn line(doc: &mut Document, at: NodeId, nova: &Nova, it: &Passed, me: Option<ThingId>) -> NodeId {
    let between = nova.desk.between(it, me);
    let comes = me == Some(it.to) && !it.answer;
    let helper = Some(it.from).filter(|id| comes && nova.desk.thing(*id).is_some_and(|it| it.from.is_some()));
    ui!(retain doc, at =>
        <span class="hop">
            // One that comes in has the sign of who sent it.
            match helper {
                Some(id) => <span class="hop-who">{|doc: &mut Document, at| signs::named(doc, at, nova.desk.provider(id), Stands::Named, &crew::named_of(nova, id))}</span>,
                None => <span class="hop-who"><i:{if it.answer || comes { Icon::ArrowLeft } else { Icon::ArrowRight }}/></span>,
            }
            <span class="hop-names fades">{between}</span>
            <span class="hop-says fades">{&*it.line}</span>
            <span class="hop-when digits" class:hop-ago={it.is == Arrived::There}>
                {it.stands()}
                if it.is == Arrived::Waits { {|doc: &mut Document, at| clock::waits(doc, at, it.at)} }
                if it.is == Arrived::There && me.is_some() { {|doc: &mut Document, at| clock::ago(doc, at, it.at)} }
            </span>
        </span>
    )
}

/// It waits, and the person does not want that it is said: one press, and nothing comes into the box. Who sent it hears so.
pub fn cancel(doc: &mut Document, at: NodeId, it: &Passed) -> NodeId {
    let (to, id) = (it.to, it.id);
    ui!(retain doc, at =>
        <button class="act bare hop-all" aria-label={format!("Cancel: {}", it.line)} on:click={press(move |n| n.act(|d| d.take_back(to, id)))}>{words::CANCEL}</button>
    )
}

/// So long ago at most a message came just now.
const JUST: i64 = 3_000;

/// So many of each were there when somebody opened it.
#[derive(Default)]
struct Had(Option<Vec<(ThingId, usize)>>);

/// The newest first, because the line over it says that one. What comes while somebody reads there goes under all of it, and moves
/// nothing. An answer stays under what it answers.
fn in_order<'a>(had: &[(ThingId, usize)], of: &'a Talk<'a>) -> impl Iterator<Item = &'a (Passed<'a>, &'a str)> {
    let old = had.iter().find(|it| it.0 == of.other).map_or(0, |it| it.1).min(of.all.len());
    let (old, new) = of.all.split_at(if of.asked.is_none() { old } else { 0 });
    old.iter().rev().chain(new)
}

/// Whether the one who looks can go to that session: it is there, and its computer answers. Who is a guest has only this one.
pub fn leads(nova: &Nova, thing: ThingId, other: ThingId) -> bool {
    !nova.desk.is_guest(thing) && nova.desk.thing(other).is_some() && nova.desk.absent_from(other).is_none()
}

/// What this talk and others said to each other here, a line for each of those. A press shows all of it in its place, and another
/// one shuts it. What came back to what was sent stands under that.
pub fn draw(
    doc: &mut Document,
    node: NodeId,
    nova: &Nova,
    (thing, id): (ThingId, RowId),
    all: &[Talk],
    open: bool,
) -> NodeId {
    let alone = all.iter().map(|it| it.many).sum::<usize>() == 1;
    let had = doc.state::<Had>(node).and_then(|it| it.0.clone()).filter(|_| open);
    let had = had.or_else(|| open.then(|| all.iter().map(|it| (it.other, it.all.len())).collect()));
    doc.set_state(node, Had(had.clone()));
    let had = had.unwrap_or_default();
    ui!(retain doc, node =>
        <div class="work hops" class:just={all.iter().any(|it| now() - it.newest.at < JUST)}>
            for it in all, key = it.other.0 {
                <div class="hop-pair">
                    <div class="work-head">
                        <button class="work-line" data-tab-thing={it.other.to_string()} aria-expanded={open.to_string()} on:click={move |doc: &mut Document, ev: &mut Event| unfold(doc, ev, thing, id)}>
                            {|doc: &mut Document, at| one(doc, at, nova, it, open)}
                        </button>
                        // Each of several has its own beside its words.
                        if let [late] = &it.late[..] { {|doc: &mut Document, at| cancel(doc, at, late)} }
                    </div>
                    if let Some(back) = it.answer().filter(|_| !open) {
                        <button class="work-line hop-back" aria-expanded="false" on:click={move |doc: &mut Document, ev: &mut Event| unfold(doc, ev, thing, id)}>
                            <span class="hop">
                                <span class="hop-who"><i:{Icon::ArrowLeft}/></span>
                                <span class="hop-says fades">{&*back.line}</span>
                                {|doc: &mut Document, at| hour(doc, at, back.at)}
                            </span>
                        </button>
                    }
                </div>
            }
            {|doc: &mut Document, at| crate::unroll::rolls(doc, at, open, |doc, at| ui!(retain doc, at => <div class="gave hop-whole"><div class="gave-out scrolls">
                for (it, whole, several) in all.iter().flat_map(|of| in_order(&had, of).map(move |it| (&it.0, whole(nova, it), of.late.len() > 1))), key = (it.id, it.answer) {
                    <div class="hop-one">
                        // One alone has its name and its hour in the line over it.
                        if !alone { <p class="hop-by"><span class="fades">{if it.from == thing { "This session" } else { nova.desk.name_then(it.from, it.name) }}</span>{|doc: &mut Document, at| hour(doc, at, it.at)}if several && it.cancels() { {|doc: &mut Document, at| cancel(doc, at, it)} }</p> }
                        {|doc: &mut Document, at| crate::plans::reads(doc, at, whole)}
                    </div>
                }
            </div><div class="hop-ways">
                for (other, place) in all.iter().filter(|it| leads(nova, thing, it.other)).map(|it| (it.other, it.place())), key = other.0 {
                    <button class="act bare hop-there" data-tab-thing={other.to_string()} on:click={move |doc: &mut Document, _: &mut Event| press::open(doc, move |n| n.act_then_type(|d| d.go_to_talk(place)))}>{there(nova, other, all.len())}</button>
                }
                <button class="act bare hop-every" on:click={press(move |n| n.act(|d| d.follow_all(thing)))}>{nova.desk.follows(thing)}</button>
            </div></div>))}
        </div>
    )
}

/// The way to the other session. Of several each says its name.
fn there(nova: &Nova, other: ThingId, many: usize) -> String {
    if many > 1 { format!("Open {}", nova.desk.name_then(other, "")) } else { "Open session".into() }
}

/// All of a message. Of what was sent only the beginning is here, and all of it where the other talk is here as well.
fn whole<'a>(nova: &'a Nova, (it, whole): &'a (Passed, &str)) -> &'a str {
    match whole.trim_end() {
        "" => nova.desk.heard_there(it).map_or(&*it.line, |said| said.text.trim_end()),
        all => all,
    }
}

/// The hour of the day at which it came. These words never change.
fn hour(doc: &mut Document, at: NodeId, then: nova_model::Ms) -> NodeId {
    ui!(retain doc, at => <span class="hop-at digits">{words::hour(then + crate::control::wall())}</span>)
}

/// How a line stands, when it did not simply arrive.
pub fn stands(nova: &Nova, it: &Talk) -> &'static str {
    match &it.asked {
        // It says so by what stands under it.
        Some(_) if it.answer().is_some() => "",
        Some(asked) if asked.is == Arrived::There || asked.is == Arrived::Waits => match nova.desk.heard_there(asked) {
            Some(said) if said.sent == Sent::Waiting => "Not delivered yet",
            Some(said) if said.sent == Sent::Taken && it.waits.is_none() => "Read",
            _ => "",
        },
        Some(asked) => asked.stands(),
        None => it.newest.stands(),
    }
}

/// Its sign, its name, the newest from it or what was said to it, and how that stands. One that comes right behind takes the place
/// of the last: that goes up. Open, its words stand under it and not here as well.
fn one(doc: &mut Document, at: NodeId, nova: &Nova, it: &Talk, open: bool) -> NodeId {
    let says = it.asked.as_ref().unwrap_or(&it.newest);
    let (agent, name) = (nova.desk.provider(it.other), nova.desk.name_then(it.other, it.newest.name));
    let stands = stands(nova, it);
    ui!(retain doc, at =>
        <span class="hop">
            <span class="hop-who">{|doc: &mut Document, at| signs::named(doc, at, agent, Stands::Named, &crew::named_of(nova, it.other))}</span>
            <span class="hop-names fades">{if it.asked.is_some() { format!("To {name}") } else { name.to_owned() }}</span>
            <span class="hop-line">
                for (id, says) in Some(((says.id, says.answer), &*says.line)).filter(|_| !open), key = id { <span class="hop-says fades" exit={ExitTransition::class("bye")}>{says}</span> }
            </span>
            if it.asked.is_none() && it.many > 1 { <span class="hop-many digits">{|doc: &mut Document, at| crate::count::bare(doc, at, &words::messages(it.many))}</span> }
            <span class="hop-when digits" class:hop-never={says.is == Arrived::Never}>
                {stands}
                if let Some(since) = it.waits.filter(|_| stands.is_empty()) { {|doc: &mut Document, at| clock::waits(doc, at, since)} }
            </span>
            {|doc: &mut Document, at| hour(doc, at, says.at)}
        </span>
    )
}

/// So one block stood the last time.
struct Stood(bool);

/// What the person folded or opened, for the next start.
const PIECE: &str = "blocks";

pub fn chosen_blocks(kept: &[(String, Vec<u8>)]) -> Vec<(nova_model::ItemId, bool)> {
    kept.iter().find(|it| it.0 == PIECE).and_then(|it| serde_json::from_slice(&it.1).ok()).unwrap_or_default()
}

/// Who stands in the head of a job that is folded: its words say how they stand.
fn heads<'a>(agents: &'a [String], models: &[(String, String, String)]) -> Vec<signs::One<'a>> {
    agents
        .iter()
        .map(|agent| {
            let name = model_detail(models.iter().filter(|it| it.0 == *agent));
            signs::One { key: agent.clone(), agent, stands: Stands::Named, name, thing: None }
        })
        .collect()
}

fn model_detail<'a>(models: impl Iterator<Item = &'a (String, String, String)>) -> String {
    let all: Vec<_> = models.filter(|it| !it.2.is_empty()).collect();
    let mut detail: Vec<_> = all.iter().take(8).map(|it| marks::listed(&[&it.1, &it.2])).collect();
    if all.len() > 8 {
        detail.push(format!("and {} more", all.len() - 8));
    }
    detail.join("\n")
}

/// Those who help: a head and a line for each while they work, and the head alone when all are done. One alone is its line.
pub fn job(doc: &mut Document, node: NodeId, nova: &Nova, (thing, id): (ThingId, RowId), open: bool) -> NodeId {
    let it = nova.desk.job(thing, id, open);
    let (works, ends, says) = (it.works(), it.ends, it.says());
    let alone = ends.all == 1 && !it.crew.is_empty();
    let asks = it.needs_you();
    // With which model each runs is under the pointer, and not in words.
    let detail = model_detail(it.models.iter());
    let detail = (!detail.is_empty()).then_some(detail);
    let crew = ((open || alone) && !it.crew.is_empty()).then(|| Crew::of_job(it.crew, it.lines));
    let (messages, among, signs, models) = (it.messages, it.among, it.signs, it.models);
    let letters = |doc: &mut Document, at| {
        let Some(label) = &messages else { return at };
        let among = among.clone();
        ui!(retain doc, at =>
            <button class="act bare hop-all" aria-label={label} on:click={press(move |n| trace::of_job(n, among.clone()))}>
                <i:{Icon::MessageSquare}/><span>{label}</span>
            </button>
        )
    };
    // Its signs come together only where one saw the rows: an older talk stands as it is.
    let turned = doc.state::<Stood>(node).is_some_and(|it| it.0 != open);
    if turned {
        for (class, is) in [("job-folds", !open), ("job-opens", open)] {
            doc.toggle_class(node, class, is);
        }
        // It answers no key then, and what the person typed last does not make it jump.
        doc.toggle_class(node, "job-itself", !nova.desk.chosen_blocks().iter().any(|it| it.0 == id.item));
    }
    doc.set_state(node, Stood(open));
    // One alone that gets company is that head from then on, in the same place.
    ui!(retain doc, node =>
        <div class="work hops job" class:job-one={alone} class:working={works} style:--of={signs.len()}
            on:pointerleave={|doc: &mut Document, _: &mut Event| doc.wake_at(doc.now)}>
            if let Some(crew) = crew.as_ref().filter(|_| alone) {
                {|doc: &mut Document, at| crew.block(doc, at, nova, thing)}
                if messages.is_some() { {|doc: &mut Document, at| letters(doc, at)} }
            } else {
            <div class="work-head">
                <button class="work-line job-head" title={detail.clone()} aria-expanded={open.to_string()} on:click={move |doc: &mut Document, ev: &mut Event| {
                    unfold(doc, ev, thing, id);
                    soon(doc, |n| n.keep(PIECE, serde_json::to_vec(n.desk.chosen_blocks()).ok()));
                }}>
                    if !open {
                        <span class="job-who" aria-hidden="true">{|doc: &mut Document, at| signs::together(doc, at, signs::HEAD, &heads(&signs, &models), 0)}</span>
                    }
                    <span class="job-name digits fades">{&it.name}</span>
                    if let Some(asks) = &asks { <span class="job-asks digits">{asks}</span> }
                    if !says.is_empty() { <span class="job-done digits">for (n, part) in says.split_inclusive(", ").enumerate(), key = n { <span class:job-failed={part.contains("failed")}>{|doc: &mut Document, at| crate::count::bare(doc, at, part)}</span> }</span> }
                    <span class="arrow"><i:{Icon::ChevronRight12} class="small"/></span>
                </button>
                if messages.is_some() { {|doc: &mut Document, at| letters(doc, at)} }
            </div>
            {|doc: &mut Document, at| crate::unroll::rolls(doc, at, crew.is_some(), |doc, at| crew.as_ref().map_or(at, |it| it.block(doc, at, nova, thing)))}
            }
        </div>
    )
}
