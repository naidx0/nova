//! What one agent says to another: one kind of line, the same in the talk of either and among all messages of their work.
//! To the right it asks or tells, to the left an answer comes back.

use nova_desk::{Arrived, Passed, RowId, Talk, words};
use nova_model::ThingId;
use stencil_ui::{Document, Event, ExitTransition, NodeId, ui};

use super::crew::Crew;
use super::rows::unfold;
use super::trace;
use crate::clock;
use crate::nova::{Nova, now};
use crate::press::{self, press, soon};
use crate::signs::{self, Stands};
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
                Some(id) => <span class="hop-who">{|doc: &mut Document, at| signs::helps(doc, at, nova.desk.provider(id), Stands::Named)}</span>,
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
/// How long ago one was is said only from then on: until then the work around it says when.
const LATER: i64 = 3_600_000;

/// What this talk and others said to each other in one turn, a line for each of those. A press goes there, and one on how
/// many it is shows all of them here.
pub fn draw(
    doc: &mut Document,
    node: NodeId,
    nova: &Nova,
    (thing, id): (ThingId, RowId),
    all: &[Talk],
    open: bool,
) -> NodeId {
    ui!(retain doc, node =>
        <div class="work hops" class:just={all.iter().any(|it| now() - it.newest.at < JUST)}>
            for (it, place) in all.iter().map(|it| (it, it.place())), key = it.other.0 {
                <div class="work-head">
                    <button class="work-line" data-tab-thing={it.other.to_string()} on:click={move |doc: &mut Document, _: &mut Event| press::open(doc, move |n| n.act_then_type(|d| d.go_to_talk(place)))}>
                        {|doc: &mut Document, at| one(doc, at, nova, it)}
                    </button>
                    // Each of several has its own beside its words.
                    if let [late] = &it.late[..] { {|doc: &mut Document, at| cancel(doc, at, late)} }
                    <button class="act bare hop-many digits" aria-expanded={open.to_string()} on:click={move |doc: &mut Document, ev: &mut Event| unfold(doc, ev, thing, id)}>{|doc: &mut Document, at| crate::count::bare(doc, at, &words::messages(it.many))}</button>
                </div>
            }
            {|doc: &mut Document, at| crate::unroll::rolls(doc, at, open, |doc, at| ui!(retain doc, at => <div class="gave hop-whole"><div class="gave-out scrolls">
                for (it, whole, several) in all.iter().flat_map(|of| of.all.iter().map(move |it| (&it.0, it.1, of.late.len() > 1))), key = (it.id, it.answer) {
                    <div class="hop-one">
                        <p class="hop-by"><span class="fades">{if it.from == thing { "This session" } else { nova.desk.name_then(it.from, it.name) }}</span><span class="digits">{|doc: &mut Document, at| clock::ago(doc, at, it.at)}</span>if several && it.cancels() { {|doc: &mut Document, at| cancel(doc, at, it)} }</p>
                        {|doc: &mut Document, at| crate::plans::reads(doc, at, if whole.is_empty() { &it.line } else { whole.trim_end() })}
                    </div>
                }
            </div><button class="act bare hop-every" on:click={press(move |n| n.act(|d| d.follow_all(thing)))}>{nova.desk.follows(thing)}</button></div>))}
        </div>
    )
}

/// Its sign, its name and the newest between the two. One that comes takes the place of the last: that goes up.
fn one(doc: &mut Document, at: NodeId, nova: &Nova, it: &Talk) -> NodeId {
    let newest = &it.newest;
    let agent = nova.desk.provider(it.other);
    ui!(retain doc, at =>
        <span class="hop">
            <span class="hop-who">{|doc: &mut Document, at| signs::helps(doc, at, agent, Stands::Named)}</span>
            <span class="hop-names fades">{nova.desk.name_then(it.other, newest.name)}</span>
            <span class="hop-line">
                for (id, says) in [((newest.id, newest.answer), &*newest.line)], key = id { <span class="hop-says fades" exit={ExitTransition::class("bye")}>{says}</span> }
            </span>
            <span class="hop-when digits" class:hop-never={newest.is == Arrived::Never} class:hop-ago={newest.is == Arrived::There && it.waits.is_none()}>
                {newest.stands()}
                if let Some(since) = it.waits { {|doc: &mut Document, at| clock::waits(doc, at, since)} }
                if it.waits.is_none() && newest.is == Arrived::There && now() - newest.at >= LATER { {|doc: &mut Document, at| clock::ago(doc, at, newest.at)} }
            </span>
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
fn heads(agents: &[String]) -> Vec<signs::One<'_>> {
    fn one(agent: &str) -> signs::One<'_> {
        signs::One { key: agent.to_owned(), agent, stands: Stands::Named, name: String::new(), thing: None }
    }
    agents.iter().map(|it| one(it)).collect()
}

/// Those who help: a head and a line for each while they work, and the head alone when all are done. One alone is its line.
pub fn job(doc: &mut Document, node: NodeId, nova: &Nova, (thing, id): (ThingId, RowId), open: bool) -> NodeId {
    let it = nova.desk.job(thing, id, open);
    let (works, ends, says) = (it.works(), it.ends, it.says());
    let alone = ends.all == 1 && !it.crew.is_empty();
    let asks = it.needs_you();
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
    let crew = ((open || alone) && !it.crew.is_empty()).then(|| Crew::of_job(it.crew, it.lines));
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
                        <span class="job-who" aria-hidden="true">{|doc: &mut Document, at| signs::together(doc, at, signs::HEAD, &heads(&signs), 0)}</span>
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
