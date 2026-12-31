//! "In progress" in the Inbox: every agent that works, on every computer, with its helpers under it and what it does this
//! moment. One can stop or talk to one of them, or to several at once. One that asks stands above, with its question.
//! And what is done: by agents, by the person and by their rules.

use nova_desk::{
    Desk, Done, Need, Press as Does, Sign,
    words::{self, minutes},
};
use nova_model::{Ms, ThingId};
use stencil_ui::{Document, NodeId, ui};

use super::row::{self, Item, can, groups as drawn, says_to};
use super::{At, Field, Page, change, inbox, visit, write};
use crate::nova::Nova;
use crate::press::{opens, press};
use crate::start::Icon;
use crate::{clock, marks, pages, signs};

/// What one asks an agent that has said nothing for long.
const HOW_FAR: &str = "How far are you, and what are you waiting for? Say it in one sentence, then go on.";

/// The sessions among what is done, as the list has them.
fn done(d: &Desk) -> Vec<ThingId> {
    d.done_lately().into_iter().filter_map(|it| if let Done::Thing(id) = it.1 { Some(id) } else { None }).collect()
}

pub fn groups(d: &Desk) -> Vec<(String, Vec<At>)> {
    let all: Vec<_> = d.all_at_work().into_iter().map(|(id, _)| At::Agent(id)).collect();
    if all.is_empty() { vec![] } else { vec![(String::new(), all)] }
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let deep = nova.desk.all_at_work();
    ui!(retain doc, at =>
        <div class="right-now">{|doc: &mut Document, at| drawn(doc, at, nova, page, |doc, at, row| {
            let At::Agent(id) = row else { return at };
            let deep = deep.iter().find(|it| it.0 == id).map_or(0, |it| it.1);
            agent(doc, at, nova, page, id, deep)
        })}</div>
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
            <div>{|doc: &mut Document, at| drawn(doc, at, nova, page, |doc, at, row| {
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

fn agent(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, id: ThingId, deep: usize) -> NodeId {
    let d = &nova.desk;
    let Some(it) = d.entry(id) else { return at };
    let still = d.still(id);
    let from = d.thing(id).and_then(|it| it.from).filter(|from| d.nova() != Some(*from));
    let from = from.and_then(|from| d.thing(from)).map(|from| from.name.clone());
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
    let act = |key: &str, words: &str, title: String, does| (key.to_owned(), words.to_owned(), title, does);
    let acts = [
        act("say", "Say something", format!("Say something to {name}"), press(move |n| write(n, Field::Say(id)))),
        act("stop", words::STOP, format!("{} {name}", words::STOP), press(move |n| n.act(|d| d.stop(id)))),
    ];
    // Until its plan opens nobody works on it: nothing turns, and the hour stands there in place of a clock.
    let limit = it.sign == Sign::Limit;
    let sign = move |doc: &mut Document, at: NodeId| {
        if limit { marks::draw(doc, at, Sign::Limit, Icon::Limit) } else { signs::work(doc, at, signs::does(nova, id)) }
    };
    let until = it.until.clone().filter(|_| limit);
    let time = move |doc: &mut Document, at: NodeId| match until.clone() {
        Some((until, says)) => pages::End::Until(until, says).draw(doc, at),
        None if limit => ui!(retain doc, at => <span></span>),
        None => clock::short(doc, at, since),
    };
    let item = Item {
        sign: Some(Box::new(sign)),
        title: name.into(),
        about: d.does_now(id),
        calls: still.is_some(),
        deep,
        acts: Some(Box::new(move |doc, at| row::end(doc, at, &time, &acts))),
        more: Some(Box::new(more)),
        ..Item::default()
    };
    row::draw(doc, at, page, At::Agent(id), &item)
}
