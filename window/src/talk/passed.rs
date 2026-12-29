//! What one agent says to another: one kind of line, the same in the talk of either and among all messages of their work.
//! To the right it asks or tells, to the left an answer comes back.

use nova_desk::{Arrived, Passed, RowId, words};
use nova_model::ThingId;
use stencil_ui::{Document, Event, NodeId, ui};

use super::crew::Crew;
use super::rows::unfold;
use super::trace;
use crate::clock;
use crate::nova::Nova;
use crate::press::{self, press, soon};
use crate::signs;
use crate::start::Icon;

/// What stands in its line, between the edges of whatever holds it.
pub fn line(doc: &mut Document, at: NodeId, nova: &Nova, it: &Passed, me: Option<ThingId>) -> NodeId {
    let between = nova.desk.between(it, me);
    let comes = me == Some(it.to) && !it.answer;
    let helper = Some(it.from).filter(|id| comes && nova.desk.thing(*id).is_some_and(|it| it.from.is_some()));
    ui!(retain doc, at =>
        <span class="hop">
            // One that comes in has the sign of who sent it.
            match helper {
                Some(id) => <span class="hop-who">{|doc: &mut Document, at| signs::named(doc, at, id)}</span>,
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

/// The lines of one row of a talk. `follows`: they are the last ones there, and lead to all of them.
pub fn draw(
    doc: &mut Document,
    node: NodeId,
    nova: &Nova,
    (thing, id): (ThingId, RowId),
    all: &[Passed],
    (whole, open): (&str, bool),
    follows: bool,
) -> NodeId {
    let opens = !whole.is_empty();
    ui!(retain doc, node =>
        <div class="work hops" class:just={all.iter().any(|it| crate::nova::now() - it.at < JUST)}>
            for (i, it, place) in all.iter().enumerate().map(|(i, it)| (i, it, it.place)), key = i {
                <div class="work-head">
                    <button class="work-line" data-tab-thing={opens.then(|| it.from.to_string())} aria-expanded={opens.then(|| open.to_string())} on:click={move |doc: &mut Document, ev: &mut Event| {
                        if opens { unfold(doc, ev, thing, id) } else { press::open(doc, move |n| n.act_then_type(|d| d.go_to(place.0, place.1))) }
                    }}>
                        {|doc: &mut Document, at| line(doc, at, nova, it, Some(thing))}
                    </button>
                    if it.cancels() { {|doc: &mut Document, at| cancel(doc, at, it)} }
                    if follows && i + 1 == all.len() {
                        <button class="act bare hop-all" on:click={press(move |n| n.act(|d| d.follow_all(thing)))}>{nova.desk.follows(thing)}</button>
                    }
                </div>
            }
            if opens { {|doc: &mut Document, at| crate::unroll::rolls(doc, at, open, |doc, at| ui!(retain doc, at => <div class="gave hop-whole"><div class="gave-out scrolls">{|doc: &mut Document, at| crate::plans::reads(doc, at, whole.trim_end())}</div></div>))} }
        </div>
    )
}

/// So one block stood the last time.
struct Stood(bool);

/// What the person folded or opened, for the next start.
const PIECE: &str = "blocks";

pub fn chosen_blocks(kept: &[(String, Vec<u8>)]) -> Vec<(nova_model::ItemId, bool)> {
    kept.iter().find(|it| it.0 == PIECE).and_then(|it| serde_json::from_slice(&it.1).ok()).unwrap_or_default()
}

/// Those who help: a head and a line for each while they work, and the head alone when all are done. One alone is its line.
pub fn job(doc: &mut Document, node: NodeId, nova: &Nova, (thing, id): (ThingId, RowId), open: bool) -> NodeId {
    let it = nova.desk.job(thing, id, open);
    let (works, ends, says) = (it.works(), it.ends, it.says());
    let alone = ends.all == 1 && !it.crew.is_empty();
    let asks = match it.asks {
        0 => None,
        1 => Some("1 needs you".to_owned()),
        n => Some(format!("{n} need you")),
    };
    let mut models: Vec<&str> = Vec::new();
    for helper in it.crew.iter().filter(|it| works && it.took.is_none() && !it.by.is_empty()) {
        if !models.contains(&helper.by.as_str()) {
            models.push(helper.by.as_str());
        }
    }
    let model = match models.as_slice() {
        [] => String::new(),
        [name] => name.to_string(),
        _ => format!("{} models", models.len()),
    };
    let detail = (!model.is_empty()).then(|| {
        it.crew
            .iter()
            .filter(|it| it.took.is_none() && !it.by.is_empty())
            .take(8)
            .map(|it| format!("{}   {}", it.does, it.by))
            .collect::<Vec<_>>()
            .join("\n")
    });
    let crew = ((open || alone) && !it.crew.is_empty()).then(|| Crew::of_job(it.crew));
    let (messages, among, signs) = (it.messages, it.among, it.signs);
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
                <button class="work-line job-head" title={detail} aria-expanded={open.to_string()} on:click={move |doc: &mut Document, ev: &mut Event| {
                    unfold(doc, ev, thing, id);
                    soon(doc, |n| n.keep(PIECE, serde_json::to_vec(n.desk.chosen_blocks()).ok()));
                }}>
                    if !open {
                        <span class="job-pile" aria-hidden="true">
                            for (n, who) in signs.iter().enumerate(), key = n { <span style={format!("--n: {n}")}>{|doc: &mut Document, at| signs::who(doc, at, *who, false)}</span> }
                        </span>
                    }
                    <span class="job-name digits fades">{&it.name}</span>
                    if let Some(asks) = &asks { <span class="job-asks digits">{asks}</span> }
                    if !says.is_empty() { <span class="job-done digits">for (n, part) in says.split_inclusive(", ").enumerate(), key = n { <span class:job-failed={part.contains("failed")}>{|doc: &mut Document, at| crate::count::bare(doc, at, part)}</span> }</span> }
                    if !model.is_empty() { <span class="job-model fades">{&model}</span> }
                    <span class="arrow"><i:{Icon::ChevronRight12} class="small"/></span>
                </button>
                if messages.is_some() { {|doc: &mut Document, at| letters(doc, at)} }
            </div>
            {|doc: &mut Document, at| crate::unroll::rolls(doc, at, crew.is_some(), |doc, at| crew.as_ref().map_or(at, |it| it.block(doc, at, nova, thing)))}
            }
        </div>
    )
}
