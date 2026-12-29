//! "Right now" in the Inbox: every agent that works, on every computer, with its helpers under it and what it does this
//! moment. One can stop or talk to one of them, or to several at once. One that asks stands above, with its question.
//! And what is done: by agents, by the person and by their rules.

use std::rc::Rc;

use nova_desk::{
    Desk, Done, Helper, Need, Press as Does,
    words::{self, minutes},
};
use nova_model::{Fares, Ms, ThingId};
use stencil_ui::{Document, NodeId, ui};

use super::row::{self, Entry, Item, Same, can, groups as drawn, says_to};
use super::{At, Field, List, Page, change, helpers_id, inbox, tell_all, visit, write};
use crate::nova::Nova;
use crate::press::{opens, press};
use crate::start::Icon;
use crate::talk::{crew, trace};
use crate::{clock, count, signs};

const NOW: &str = "Right now";
/// More than so many are looked through with words.
const FINDS: usize = 8;
/// What one asks an agent that has said nothing for long.
const HOW_FAR: &str = "How far are you, and what are you waiting for? Say it in one sentence, then go on.";

/// The sessions among what is done, as the list has them.
fn done(d: &Desk) -> Vec<ThingId> {
    d.done_lately().into_iter().filter_map(|it| if let Done::Thing(id) = it.1 { Some(id) } else { None }).collect()
}

pub fn groups(d: &Desk) -> Vec<(String, Vec<At>)> {
    let all: Vec<_> = d.all_at_work().into_iter().map(|(id, _)| At::Agent(id)).collect();
    if all.is_empty() { vec![] } else { vec![(NOW.into(), all)] }
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let deep = nova.desk.all_at_work();
    ui!(retain doc, at =>
        <div class="right-now">{|doc: &mut Document, at| drawn(doc, at, nova, page, |_| Same(None), |doc, at, row| {
            let At::Agent(id) = row else { return at };
            let deep = deep.iter().find(|it| it.0 == id).map_or(0, |it| it.1);
            agent(doc, at, nova, page, id, deep)
        })}</div>
    )
}

/// How one stands, as the person picks it.
fn stands(it: &Helper, now: Ms) -> &'static str {
    match it.fares(now) {
        Fares::Needs => "Needs you",
        Fares::Stopped { failed: true } => "Failed",
        Fares::Stopped { .. } => "Stopped",
        Fares::Quiet => "Quiet",
        Fares::Works => "At work",
        Fares::Waits => "Waits",
        Fares::Done => "Done",
    }
}

/// Who helps this session, of what is looked for: by the part of the work when there are several. They stay in the order in
/// which they were sent, whatever becomes of them.
pub fn helping(d: &Desk, page: &Page, of: ThingId) -> Vec<(String, Vec<At>)> {
    let all = d.helpers_of(of);
    let (words, parts) = (page.find.trim().to_lowercase(), crew::parts(&all));
    let found = |it: &&Helper| {
        page.stands.is_none_or(|one| stands(it, d.now()) == one)
            && page
                .part
                .as_ref()
                .is_none_or(|part| if parts.contains(part) { it.part == *part } else { !parts.contains(&it.part) })
            && [&it.does, &it.line, &it.role, &it.part].into_iter().any(|text| text.to_lowercase().contains(&words))
    };
    let mut groups: Vec<(String, Vec<At>)> = parts.iter().map(|part| (part.clone(), vec![])).collect();
    groups.push((if parts.is_empty() { String::new() } else { "Others".into() }, vec![]));
    for it in all.iter().filter(found) {
        let at = parts.iter().position(|part| *part == it.part).unwrap_or(parts.len());
        groups[at].1.extend(it.thing.map(At::Agent));
    }
    groups.retain(|it| !it.1.is_empty());
    groups
}

/// All who help one session, beside its talk: the rows of the Inbox.
pub fn all_help(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, of: ThingId) -> NodeId {
    let all = nova.desk.helpers_of(of);
    let mut kinds: Vec<(Fares, &str, usize)> = vec![];
    for it in &all {
        let (fares, name) = (it.fares(nova.desk.now()), stands(it, nova.desk.now()));
        match kinds.iter_mut().find(|it| it.1 == name) {
            Some(it) => it.2 += 1,
            None => kinds.push((fares, name, 1)),
        }
    }
    // The one that is picked stays, also when nobody stands like that any more: one has to get out of it.
    if let Some(name) = page.stands.filter(|name| kinds.iter().all(|it| it.1 != *name)) {
        kinds.push((Fares::Done, name, 0));
    }
    kinds.sort_by_key(|it| (it.0, it.1));
    let (several, works) = (kinds.len() > 1, all.iter().filter(|it| it.took.is_none()).count());
    let none = match page.groups(&nova.desk).is_empty() {
        true if all.is_empty() => "Nobody helps here yet.",
        true => "Nobody like that.",
        false => "",
    };
    let types = |n: &mut Nova, text: &str| change(n, |page, _| page.find = text.into());
    ui!(retain doc, at =>
        <div id={helpers_id(of)} class="centre helpers-all" tabindex="-1" role="region" aria-label={words::HELPERS}>
            if all.len() > FINDS {
                <div class="helpers-find">{|doc: &mut Document, at|
                    Entry { id: "find-helper", name: "Find", begins: &page.find, secret: false, types: Some(types), enter: Rc::new(|_, _| ()), leave: None }.draw(doc, at)
                }</div>
            }
            if kinds.len() > 1 || works > 1 {
                <div class="helpers-only" role="group" aria-label="Show only">
                    for (_, name, many) in kinds.into_iter().filter(|_| several), key = name {
                        <button class="act bare helpers-one" class:on={page.stands == Some(name)} class:calls-you={name == "Needs you"} aria-pressed={(page.stands == Some(name)).to_string()}
                            on:click={press(move |n| change(n, |page, _| page.stands = (page.stands != Some(name)).then_some(name)))}>
                            <span>{name}</span><span class="digits">{|doc: &mut Document, at| count::draw(doc, at, &many.to_string())}</span></button>
                    }
                    if works > 1 { <button id="helpers-tell" class="act bare" on:click={press(move |n| tell_all(n, of))}>"Tell all"</button> }
                </div>
            }
            <div class="centre-scroll scrolls soft-end">
                <div class="centre-in">
                    if !none.is_empty() { <p class="centre-none">{none}</p> }
                    <div class="right-now">{|doc: &mut Document, at| drawn(doc, at, nova, page, |row| Same(looks(nova, page, row)), |doc, at, row| {
                        if let At::Agent(id) = row { agent(doc, at, nova, page, id, 0) } else { at }
                    })}</div>
                </div>
            </div>
            <div class="inbox-bar">if !page.picked.is_empty() { <div>{|doc: &mut Document, at| chosen(doc, at, nova, page)}</div> }</div>
        </div>
    )
}

/// What is done since the person is here, what ended while they were away, and what they have had before that.
pub fn lately(d: &Desk) -> Vec<(String, Vec<At>)> {
    let (away, mut all) = (
        d.was_away(),
        ["", "While you were away", "Earlier today", "Before today"].map(|name| (name.to_owned(), vec![])),
    );
    for (at, it) in d.done_lately() {
        let of = match at {
            _ if away.contains(&at) => 1,
            _ if at < d.today() => 3,
            _ if at < away.start => 2,
            _ => 0,
        };
        all[of].1.push(row_of(it));
    }
    all.into_iter().filter(|it| !it.1.is_empty()).collect()
}

fn row_of(done: Done) -> At {
    match done {
        Done::Thing(id) => At::Agent(id),
        Done::Decision(id) => At::Done(id),
    }
}

pub fn draw_done(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let when = nova.desk.done_lately();
    let done = done(&nova.desk).len();
    ui!(retain doc, at =>
        <div class="right-now">
            <div>{|doc: &mut Document, at| drawn(doc, at, nova, page, |_| Same(None), |doc, at, row| {
                over(doc, at, nova, page, row, when.iter().find(|it| row_of(it.1) == row).map_or(0, |it| it.0))
            })}</div>
            if done > 1 {
                <button id="settle-all" class="act bare need-quiet" on:click={press(|n| change(n, |page, d| { let all = self::done(d); page.settle(d, all) }))}>
                    {format!("Settle all {done} that are done")}
                </button>
            }
        </div>
    )
}

/// One that is done: what, what came of it, and when.
fn over(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, row: At, when: Ms) -> NodeId {
    let d = &nova.desk;
    let act = |key: &str, words: &str, title: &str, does| {
        (key.to_owned(), words.to_owned(), format!("{words}: {title}"), does)
    };
    let (title, about, place, acts) = match row {
        At::Agent(id) => {
            let Some(it) = d.entry(id) else { return at };
            let settle =
                act("settle", words::SETTLE, it.name, press(move |n| change(n, |page, d| page.settle(d, vec![id]))));
            let place = if it.project == words::NO_PROJECT { "" } else { it.project };
            (
                it.name.to_owned(),
                it.line,
                place.to_owned(),
                vec![act("open", "Open", it.name, opens(move |n| visit(n, id, None))), settle],
            )
        }
        At::Done(id) => {
            let (Some(it), Some(card)) = (d.decision(id), d.card(Need::Decision(id), None)) else { return at };
            let chose = d.decided(id);
            let back = act(
                "back",
                words::UNDO,
                &card.what,
                press(move |n| change(n, |page, d| page.through.undo_decision(d, id))),
            );
            let look = act("open", "Open", &card.what, press(move |n| inbox::pressed(n, &Does::Look(id))));
            let there = it.url.is_some().then_some(look).into_iter().chain(it.can_undo().then_some(back));
            (card.what, chose, card.who, there.collect())
        }
        _ => return at,
    };
    let time = d.at_the_wall(when);
    let said = |doc: &mut Document, at: NodeId| ui!(retain doc, at => <div class="centre-says"><p>{&about}</p></div>);
    let item = Item {
        sign: Some(Box::new(|doc, at| ui!(retain doc, at => <i class="entry-done"><i:{Icon::Check}/></i>))),
        title,
        // The tick says it, and all of them would say the same.
        about: if about == words::TAKEN_OFF { String::new() } else { about.clone() },
        place,
        acts: Some(Box::new(|doc, at| row::end(doc, at, |doc, at| ui!(retain doc, at => <span>{&time}</span>), &acts))),
        more: Some(Box::new(said)),
        ..Item::default()
    };
    row::draw(doc, at, page, row, &item)
}

/// What one can do with all that were picked.
pub fn chosen(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let d = &nova.desk;
    let stops = page.picked.iter().any(|id| d.can_stop(*id));
    let failed = page.picked.iter().any(|id| failed(d, *id));
    let acts = |doc: &mut Document, at: NodeId| {
        ui!(retain doc, at =>
            <div class="centre-ways">
                if page.field == Some(Field::SayAll) {
                    {|doc: &mut Document, at| says_to(doc, at, page, Field::SayAll, "Say something to all of them")}
                } else {
                    <button id="say-picked" class="act main" on:click={press(|n| write(n, Field::SayAll))}>"Say something"</button>
                    if stops {
                        <button id="stop-picked" class="act" on:click={press(|n| change(n, |page, d| {
                            std::mem::take(&mut page.picked).into_iter().filter(|id| d.can_stop(*id)).collect::<Vec<_>>().into_iter().for_each(|id| d.stop(id));
                        }))}>{words::STOP}</button>
                    }
                    if failed {
                        <button id="again-picked" class="act" on:click={press(|n| change(n, |page, d| {
                            std::mem::take(&mut page.picked).into_iter().filter(|id| self::failed(d, *id)).collect::<Vec<_>>().into_iter().for_each(|id| d.again(id));
                        }))}>{AGAIN}</button>
                    }
                }
            </div>
        )
    };
    row::chosen(doc, at, page.picked.len(), acts, press(|n| change(n, |page, _| page.picked.clear())))
}

const AGAIN: &str = "Try again";

fn failed(d: &Desk, id: ThingId) -> bool {
    d.helper(id).is_some_and(|it| it.failed)
}

/// How long it worked since it is there, as far as that is known.
fn worked(d: &Desk, id: ThingId) -> Option<Ms> {
    let times = &d.thing(id)?.times;
    let now = times.last.last().filter(|it| it.until.is_none() && !it.waits).map_or(0, |it| d.now() - it.from);
    Some(times.hours.iter().map(|(_, ms)| ms).sum::<Ms>() + now).filter(|ms| *ms >= 60_000)
}

/// Who helps, how that one stands, and whether it can be stopped, has the keys and is chosen.
#[derive(PartialEq)]
pub struct Looks(Box<Helper>, Fares, bool, bool, bool, bool);

/// Of a line that is open or written in nobody says that: with it goes much that is worked out only there.
fn looks(nova: &Nova, page: &Page, row: At) -> Option<Looks> {
    let (At::Agent(id), d) = (row, &nova.desk) else { return None };
    if page.open == Some(row) {
        return None;
    }
    let it = d.helper(id)?;
    let fares = it.fares(d.now());
    Some(Looks(
        Box::new(it),
        fares,
        d.can_stop(id),
        page.at == Some(row),
        page.picked.contains(&id),
        d.still(id).is_some(),
    ))
}

fn agent(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, id: ThingId, deep: usize) -> NodeId {
    let d = &nova.desk;
    let Some(it) = d.entry(id) else { return at };
    let still = d.still(id);
    // Beside the talk of their session each stands as in the row over its box.
    let one = d.helper(id).filter(|_| matches!(page.list, List::Helpers(_)));
    let from = d.thing(id).and_then(|it| it.from).filter(|from| one.is_none() && d.nova() != Some(*from));
    let from = from.and_then(|from| d.thing(from)).map(|from| from.name.clone());
    let quiet = one.as_ref().filter(|it| it.fares(d.now()) == Fares::Quiet).and_then(|it| it.heard);
    let does = match &one {
        Some(_) if quiet.is_some() => "Quiet".into(),
        Some(it) => crew::does(it, None),
        None => d.does_now(id),
    };
    let full =
        d.thing(id).and_then(|it| it.fill).filter(|it| it.all > 0).map(|it| (it.used as f64 / it.all as f64).min(1.0));
    let mut all = vec![];
    if still.is_some() {
        all.push("It may be stuck, or run something long".into());
        all.push(if it.line.is_empty() {
            words::sign(it.sign).into()
        } else {
            it.line.trim_end_matches('.').to_owned()
        });
    }
    if quiet.is_some()
        && let Some(it) = &one
    {
        all.push(crew::does(it, None));
    }
    all.extend(worked(d, id).filter(|_| still.is_none()).map(|ms| format!("It has worked for {}", minutes(ms))));
    all.extend(full.map(|part| format!("Its memory is {:.0}% full", part * 100.0)));
    all.extend(from.map(|from| format!("\u{201c}{from}\u{201d} started it")));
    // Who started it stands above.
    if ![words::NO_PROJECT, words::WORKER].contains(&it.project) {
        all.push(format!("In {}", it.project));
    }
    let all =
        all.into_iter().map(|it| if it.ends_with(['?', '!']) { it } else { it + "." }).collect::<Vec<_>>().join(" ");
    let picked = page.picked.contains(&id);
    // Within the program of its session nobody sees what they say to each other.
    let letters =
        if let List::Helpers(of) = page.list { d.thing(id).is_some_and(|it| !it.inside).then_some(of) } else { None };
    let more = |doc: &mut Document, at: NodeId| {
        ui!(retain doc, at =>
            <div class="centre-says">
                if !all.is_empty() { <p>{&all}</p> }
                if page.field == Some(Field::Say(id)) {
                    {|doc: &mut Document, at| says_to(doc, at, page, Field::Say(id), "Say something to it")}
                } else {
                    <div class="centre-ways">
                        <span>{|doc: &mut Document, at| can(doc, at, "open", "Open", move |n| visit(n, id, None))}</span>
                        if still.is_some() { <span>{|doc: &mut Document, at| can(doc, at, "how", "Ask how far it is", move |n| n.say_to(id, HOW_FAR))}</span> }
                        if let Some(of) = letters { <span>{|doc: &mut Document, at| can(doc, at, "letters", "Its messages", move |n| trace::of(n, of, id))}</span> }
                        <button class="act bare need-quiet" data-does="pick" on:click={press(move |n| change(n, |page, _| page.pick(id)))}>
                            {if picked { "Not this one" } else { "Choose several" }}<kbd>"X"</kbd>
                        </button>
                    </div>
                }
            </div>
        )
    };
    let name = it.name;
    // One time in a line: how long it works, or how long it has said nothing.
    let since = still.map_or_else(|| d.since(id).unwrap_or(d.now()), |quiet| d.now() - quiet);
    // Of one that is done no time stands there, and of a computer that is away since when.
    let since = match &one {
        Some(it) if it.took.is_some() || it.asks => None,
        Some(it) => Some(it.away.as_ref().map(|it| it.1).or(quiet).unwrap_or(it.since)),
        None => Some(since),
    };
    let act = |key: &str, words: &str, title: String, does| (key.to_owned(), words.to_owned(), title, does);
    let mut acts =
        vec![act("say", "Say something", format!("Say something to {name}"), press(move |n| write(n, Field::Say(id))))];
    if d.can_stop(id) || one.is_none() {
        acts.push(act("stop", words::STOP, format!("{} {name}", words::STOP), press(move |n| n.act(|d| d.stop(id)))));
    } else if failed(d, id) {
        let again = nova_desk::START_AGAIN;
        acts.push(act("again", again, format!("{again}: {name}"), press(move |n| n.act(|d| d.again(id)))));
    }
    let sign = |doc: &mut Document, at: NodeId| match &one {
        Some(it) => crew::sign(doc, at, it),
        None => signs::work(doc, at, signs::does(nova, id)),
    };
    let item = Item {
        sign: Some(Box::new(sign)),
        title: name.into(),
        about: does,
        calls: still.is_some() || one.as_ref().is_some_and(|it| it.asks),
        deep,
        dim: one.as_ref().is_some_and(|it| it.took.is_some()),
        place: one.as_ref().map(|it| it.role.clone()).unwrap_or_default(),
        acts: Some(Box::new(move |doc, at| {
            row::end(
                doc,
                at,
                |doc, at| match since {
                    Some(since) => clock::short(doc, at, since),
                    None => ui!(retain doc, at => <span></span>),
                },
                &acts,
            )
        })),
        more: Some(Box::new(more)),
        ..Item::default()
    };
    row::draw(doc, at, page, At::Agent(id), &item)
}
