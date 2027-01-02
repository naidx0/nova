//! The routines, beside Nova's talk: each is a name, how often it comes, and a switch. A press opens all else. A new one is said in
//! Nova's own box, and stands in the talk as the same piece. What is known, what Nova decides by itself and what agents may do is a
//! part of the Inbox: plain sentences, and a press changes one where it stands.

use std::{
    collections::HashSet,
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

use nova_desk::connected::Row;
use nova_desk::settings::{may, ways as choices};
use nova_desk::words::{self, came};
use nova_desk::{Reach, Sign, View, services};
use nova_model::{
    ItemId, Ms, Pick, Routine, RoutineId, Rule, ThingId, begins_large, first_line,
    routines::{self, Came, DoRoutine, Paused, Run},
};
use stencil_kit::MenuItem;
use stencil_ui::{Document, Event, Key, NodeId, ScrollBlock, ui};

use super::row::{self, Entry, Item, field, id_of, switch, undo_just, way, ways, ways_more};
use super::{
    At, Field, List, Only, Page, What, change, connect, library as made, memory, now, open, own, visit, write,
};
use crate::clock;
use crate::float::{Under, asks};
use crate::nova::Nova;
use crate::press::{self, choice, hand, item as item_of, press, soon, taken, typing};
use crate::rove::several;
use crate::start::Icon;
use crate::{marks, pages, reach, signs};

/// So many of its last times show.
const RUNS: usize = 5;
const ITSELF: &str = "Routines";
const SMALLEST: &str = "Smallest capable model";
/// Under the switch, so that nobody finds out later what a run does there.
const ONLY_READS: &str = "It can only read there. Posting, sending and buying are left to you.";
const TABS: [(&str, &str, bool); 2] = [("nova-activity", "Activity", false), ("nova-library", "Library", true)];
const RULES: &str = "What Nova decides automatically";
const KNOWS: &str = "Memory";
const MAY: &str = "Agent permissions";
const FIELD: &str = "new-rule";
/// What one could begin with: what, and when.
const READY: [(&str, &str); 3] = [
    ("Summarize what came in overnight", "Every day at 8:00"),
    ("Summarize this week's work", "Fridays at 16:00"),
    ("Explain why a check failed", "When a check fails"),
];

/// Enter in the field for what Nova decides by itself.
fn add(nova: &mut Nova, words: &str) {
    if words.trim().is_empty() {
        return;
    }
    let here = nova.desk.own_computers().first().map_or(0, |(at, _)| *at);
    nova.act(|d| d.add_rule(here, words.trim()));
    fill(nova, FIELD, "");
}

/// A new routine is said in Nova's own box, which has a plate for it from now on.
pub fn begins(nova: &mut Nova) {
    nova.shut();
    reach::show(nova);
    nova.act(|d| d.plate(true));
    nova.focus_box();
}

/// This stands in the field from now on. Nothing: it is empty again, for the next one.
pub fn fill(nova: &mut Nova, id: &'static str, words: &'static str) {
    nova.later(move |doc, _| {
        if let Some(field) = doc.get_element_by_id(id) {
            doc.set_input_value(field, words);
            doc.focus(field);
        }
    });
}

/// Its own place with the routines in sight, and this one open.
pub fn show(nova: &mut Nova, row: Option<At>) {
    reach::shows_does(nova);
    change(nova, |page, _| (page.open, page.at) = (row, row));
    let to = row.map_or_else(|| "routines".into(), id_of);
    nova.later(move |doc, _| {
        if let Some(node) = doc.get_element_by_id(&to) {
            doc.scroll_into_view(node, ScrollBlock::Nearest)
        }
    });
}

/// The Inbox with what Nova decides by itself, knows and may do.
pub fn knows(nova: &mut Nova) {
    inbox(nova, Only::Memory);
}

pub(super) fn inbox(nova: &mut Nova, only: Only) {
    nova.shut();
    nova.act(|d| d.go(View::Control));
    on_page(nova, move |n| {
        change(n, |page, d| {
            page.only = Some(only);
            page.shuts();
            // It begins with all that is known.
            (page.panel, page.stood) = (None, 0.0);
            if only == Only::Memory {
                d.look_at_facts();
            }
        })
    });
}

/// The page that comes begins with everything, so this is done once it stands there.
pub(super) fn on_page(nova: &mut Nova, does: impl FnOnce(&mut Nova) + 'static) {
    nova.later(move |doc, _| soon(doc, does));
}

/// The two tabs: what it does, or what it made.
fn turns(nova: &mut Nova, library: bool) {
    change(nova, |_, d| d.show_library(library));
}

/// The line in the talk was pressed: the routine that it is about, or the run when that is gone.
pub fn opens(nova: &mut Nova, to: Option<ThingId>) {
    let d = &nova.desk;
    let of = |to: ThingId| d.routine(RoutineId(to.0)).or_else(|| d.routine(d.thing(to)?.routine?)).map(|it| it.id);
    match (to.and_then(of), to.filter(|to| d.thing(*to).is_some())) {
        (None, Some(run)) => visit(nova, run, None),
        (id, _) => show(nova, id.map(At::Routine)),
    }
}

/// Beside the talk, where it has room now.
pub fn beside(doc: &mut Document, at: NodeId, nova: &Nova, page: Option<&Page>) {
    ui!(retain doc, at =>
        <aside class="beside-nova" aria-label={reach::DOES}>
            if let Some(page) = page {
                {|doc: &mut Document, at| draw(doc, at, nova, page, false)}
                <div class="nova-edge">{|doc: &mut Document, at| reach::between(doc, at, nova)}</div>
            }
        </aside>
    );
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, over: bool) -> NodeId {
    let d = &nova.desk;
    let routines: Vec<_> = d.routines().into_iter().filter(|it| !page.removing(At::Routine(it.id))).collect();
    let removed = page.gone_of(|w| matches!(w, What::Routine(_)));
    let library = d.at_library();
    ui!(retain doc, at =>
        <div class="nova-does scrolls soft-end" class:over={over}>
            <div>{|doc: &mut Document, at| own::who(doc, at, nova, page)}</div>
            <div class="side-tabs">{|doc: &mut Document, at| several(doc, at, "Details", "several", TABS.map(|(id, name, it)| (id.into(), name.into(), it)), library, turns)}</div>
            if library { <div>{|doc: &mut Document, at| made::of_nova(doc, at, nova, page)}</div> } else {
            <div>{|doc: &mut Document, at| now::draw(doc, at, nova)}</div>
            <div>{|doc: &mut Document, at| own::wants(doc, at, nova, page)}</div>
            <section aria-label={ITSELF}><h3 id="routines" class="head"><span class="grows">{ITSELF}</span>if d.works_alone() { <button id="new-routine" class="act bare" on:click={press(begins)}><i:plus/>"New"</button> }</h3>
            <div class="side-plate routines">
            for it in routines.iter().copied(), key = it.id.to_string() { <div class="does-one" class:wrong={d.went_wrong(it)} on:keydown={|doc: &mut Document, ev: &mut Event| if ev.key == Some(Key::Escape) { shuts(doc, ev); }}>{|doc: &mut Document, at| routine(doc, at, nova, page, it)}</div> }
            for it in removed.iter(), key = format!("gone-{}", it.id) {
                <div>{|doc: &mut Document, at| undo_just(doc, at, it)}</div>
            }
            if !d.works_alone() { <p class="to-start entry-about">{words::NOBODY_ALONE}</p> } else if routines.is_empty() && removed.is_empty() {
                for (what, when) in READY.map(|(what, when)| (what, routines::When::read(when).map_or_else(|| when.into(), |it| words::due(&it)))), key = what {
                    <div class="to-start"><span class="entry-words"><span class="entry-title fades" title={what}>{what}</span><span class="entry-about fades">{&when}</span></span>
                        <button class="act pill" aria-label={format!("Start: {what}, {when}")} on:click={press(move |n| _ = n.act(|d| d.add_routine(&format!("{when}: {what}"))))}>"Start"</button></div>
                }
            }
            </div></section>
            <button id="nova-knows" class="head nova-more" on:click={press(knows)}>"Memory and permissions"<i:{Icon::ChevronRight12}/></button>
            }
        </div>
    )
}

/// In the Inbox: what Nova decides by itself, what it knows and what it may do.
pub fn about(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let d = &nova.desk;
    let on = d
        .own_computers()
        .into_iter()
        .filter_map(|(at, it)| Some((at, it.name.to_owned(), d.rights_at(at).filter(|_| it.reach == Reach::Here)?)));
    ui!(retain doc, at =>
        <div class="nova-about">
            <section aria-label={KNOWS}>{|doc: &mut Document, at| memory::draw(doc, at, nova, page)}</section>
            <div class="nova-ways">
            <div>{|doc: &mut Document, at| super::came::knows(doc, at, nova)}</div>
            <section aria-label={RULES}>
                <h3 class="head centre-head">{RULES}</h3>
                for it in d.rules(), key = it.id.to_string() { <div>{|doc: &mut Document, at| rule(doc, at, nova, page, it)}</div> }
                <div class="centre-new">{|doc: &mut Document, at|
                    Entry { id: FIELD, name: "For example: newsletters can wait", begins: "", secret: false, types: None, enter: Rc::new(add), leave: None }.draw(doc, at)
                }</div>
            </section>
            <section aria-label={MAY}>
                <h3 class="head centre-head">{MAY}</h3>
                for (at, name, now) in on, key = at {
                    <div><button id={format!("may-{at}")} class="may row-of" aria-haspopup="menu" on:click={press(move |n| {
                        let all = choices(Some(now)).map(|it| choice(it.name, it.rights == now, move |n| n.act(|d| d.let_agents(at, it.rights))));
                        n.menu(Under::Node(format!("may-{at}")), MAY, all.collect());
                    })}>{format!("Agents on {name}: ")}<b>{may(now).name}</b></button>
                    if let Some(says) = d.would_not_answer(at) { <p class="may may-not">{says}</p> }
                    </div>
                }
                for (name, may, list, row) in uses(nova), key = name.clone() {
                    <div>{|doc: &mut Document, at| line(doc, at, &name, may, move |n| {
                        open(n, list);
                        change(n, |page, _| page.open = row.map(At::Connected));
                    })}</div>
                }
            </section>
            </div>
        </div>
    )
}

/// One that only leads somewhere else.
fn line(doc: &mut Document, at: NodeId, name: &str, about: &str, goes: impl Fn(&mut Nova) + 'static) -> NodeId {
    ui!(retain doc, at =>
        <button class="entry row-of" on:click={press(goes)}><span class="entry-words">
            <span class="entry-title fades">{name}</span><span class="entry-about fades">{about}</span>
        </span></button>
    )
}

/// What Nova may use, what it may do there, and where that is changed.
fn uses(nova: &Nova) -> Vec<(String, &'static str, List, Option<Row>)> {
    let d = &nova.desk;
    let servers = d.servers().into_iter().filter(|it| it.on && it.is_open()).map(|it| {
        let name = services::known(it).map_or(&*it.name, |it| it.name);
        (
            begins_large(name),
            if it.writes { "Read and make changes" } else { "Read-only" },
            List::Connected,
            Some(Row::Server(it.id)),
        )
    });
    let sites = pages::signed::open_to(nova)
        .into_iter()
        .filter(|it| it.1 == nova_pages::Agents::May)
        .map(|it| (it.0, "Use your sign-in there", List::Connected, None));
    servers.chain(sites).collect()
}

/// All that its line says: what it is called, and how often it comes or what it asks for, and whether it asks.
fn says(nova: &Nova, it: &Routine) -> (String, String, bool) {
    let often = nova.desk.how_often(it);
    let asks = often.is_err();
    (it.called(), often.unwrap_or_else(|why| why), asks)
}

/// In a talk, where it was just made, stands when it comes next, or why it does not.
fn due_there(nova: &Nova, it: &Routine) -> Result<(Ms, Ms), String> {
    nova.desk.routine_lacks(it).map_or_else(|| nova.desk.due_next(it), |service| Err(format!("Needs {}", service.name)))
}

fn comes(doc: &mut Document, at: NodeId, due: Result<(Ms, Ms), String>) -> NodeId {
    match due {
        Ok(then) => row::comes(doc, at, then),
        Err(why) => ui!(retain doc, at => <span>{why}</span>),
    }
}

/// What of a piece in a talk is open: a routine, or what was removed.
#[derive(Default)]
pub struct Opened(HashSet<(ItemId, Option<RoutineId>)>);

fn opened(nova: &Nova, part: (ItemId, Option<RoutineId>)) -> bool {
    nova.see::<Opened>().0.contains(&part)
}

fn toggles(nova: &mut Nova, part: (ItemId, Option<RoutineId>)) {
    let all = &mut nova.my::<Opened>().0;
    if !all.remove(&part) {
        all.insert(part);
    }
}

/// All that a piece in the talk shows, as one number. Nothing: there is nothing to show.
pub fn state(nova: &Nova, thing: ThingId, item: ItemId) -> Option<u64> {
    let it = nova.desk.changed_routines(thing, item);
    if it.now.is_empty() && it.says().is_none() {
        return None;
    }
    let mut hash = DefaultHasher::new();
    (it.says(), it.undoes(), &it.gone, opened(nova, (item, None))).hash(&mut hash);
    for it in &it.now {
        let run = runs(it).and_then(|run| run.thing);
        (it.called(), due_there(nova, it), &it.what, run, opened(nova, (item, Some(it.id)))).hash(&mut hash);
        it.paused.is_none().hash(&mut hash);
        (stuck(it), nova.desk.waits_in(it)).hash(&mut hash);
    }
    Some(hash.finish())
}

/// Its switch.
fn on_off(doc: &mut Document, at: NodeId, it: &Routine, key: &str) -> NodeId {
    let (id, on) = (it.id, it.paused.is_none());
    switch(doc, at, &format!("switch-{key}"), &it.called(), on, move |n| {
        n.act(|d| d.do_routine(DoRoutine::Pause { id, paused: on }))
    })
}

/// What it needs is not connected: one press leads there.
fn connects(doc: &mut Document, at: NodeId, service: &'static services::Service) -> NodeId {
    ui!(retain doc, at => <button class="act pill" data-does="connect" title={format!("{} isn't connected", service.name)} aria-label={format!("Connect {}", service.name)} on:click={press(move |n| connect::go(n, service))}>"Connect"</button>)
}

/// In a talk, where it was just made: its sign while it runs or waits, and its switch. One that is off has a press in its place
/// that says what it does.
fn acts(doc: &mut Document, at: NodeId, nova: &Nova, it: &Routine, key: &str) -> NodeId {
    let (id, on) = (it.id, it.paused.is_none());
    let lacks = nova.desk.routine_lacks(it);
    ui!(retain doc, at =>
        <div class="entry-turns">
            if stuck(it) { <span>{|doc: &mut Document, at| marks::draw(doc, at, Sign::Stopped, Icon::Wrong)}</span> } else if nova.desk.waits_in(it) { <i class="needs"><i:{Icon::Asks}/></i> } else if runs(it).is_some() { <span>{|doc: &mut Document, at| signs::one_of_many(doc, at, false)}</span> }
            if let Some(service) = lacks { {|doc: &mut Document, at| connects(doc, at, service)} } else if !on { <button class="act pill" data-does="on" aria-label={format!("Turn on {}", it.called())} on:click={{
                let key = format!("switch-{key}");
                press(move |n| {
                    n.act(|d| d.do_routine(DoRoutine::Pause { id, paused: false }));
                    // Whoever goes by keys stays where they are.
                    let key = key.clone();
                    n.later(move |doc, _| if let Some(it) = doc.get_element_by_id(&key) { doc.focus(it) });
                })
            }}>"Turn on"</button> }
            if on || lacks.is_some() { {|doc: &mut Document, at| on_off(doc, at, it, key)} }
        </div>
    )
}

fn try_now(it: &Routine) -> row::Way {
    let id = it.id;
    match runs(it).and_then(|run| run.thing) {
        Some(run) => way("stop", "Stop now", move |n| n.act(|d| d.stop(run))),
        None => way("now", "Run now", move |n| n.act(|d| d.do_routine(DoRoutine::Now { id }))),
    }
}

/// Beside the talk, open to be changed.
fn changes(nova: &mut Nova, id: RoutineId) {
    show(nova, Some(At::Routine(id)));
    write(nova, Field::Routine(id));
}

/// All that one turn did with routines, in the talk: one line for each that is there, and one Undo.
pub fn piece(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, item: ItemId) -> NodeId {
    let all = nova.desk.changed_routines(thing, item);
    let (head, open) = (all.says(), opened(nova, (item, None)));
    let undo = move |n: &mut Nova| n.act(|d| d.undo_routines(thing, item));
    let undoes = all.undoes();
    let times = |was: &str| routines::read(was).map(|(when, _)| words::due(&when)).unwrap_or_default();
    let called = |(was, name): &(&str, &str)| {
        let (when, what) = routines::read(was)?;
        let it = Routine::new(RoutineId(item.0), what, when, None, 0);
        Some(Routine { name: (*name).into(), ..it }.called())
    };
    ui!(retain doc, at =>
        <div class="nova-piece" role="group" aria-label={head.clone().unwrap_or_else(|| ITSELF.into())}>
            if let Some(head) = &head {
                <div class="does-head">
                    if all.gone.is_empty() { <span class="grows">{head}</span> } else {
                        <button class="act bare does-was" aria-expanded={open.to_string()} on:click={press(move |n| toggles(n, (item, None)))}><span class="fades">{head}</span><span class="arrow" class:down={open}><i:{Icon::ChevronRight12} class="small"/></span></button>
                    }
                    if undoes { <button class="act bare" data-does="undo" on:click={press(undo)}>"Undo"</button> }
                </div>
                {|doc: &mut Document, at| crate::unroll::rolls(doc, at, open && !all.gone.is_empty(), |doc, at| ui!(retain doc, at => <div class="does-gone">
                    for (n, it) in all.gone.iter().enumerate(), key = n { <p><span class="fades">{called(it).unwrap_or_default()}</span><span>{times(it.0)}</span></p> }
                </div>))}
            }
            for it in all.now.iter().copied(), key = it.id.to_string() {
                <div>{|doc: &mut Document, at| in_talk(doc, at, nova, it, (thing, item), undoes && head.is_none())}</div>
            }
        </div>
    )
}

/// One of them. A press opens what it does, and the right button shows what one can do with it.
fn in_talk(
    doc: &mut Document,
    at: NodeId,
    nova: &Nova,
    it: &Routine,
    (thing, item): (ThingId, ItemId),
    undoes: bool,
) -> NodeId {
    let (id, title, due) = (it.id, it.called(), due_there(nova, it));
    let open = opened(nova, (item, Some(id)));
    let mut list = vec![try_now(it), way("change", "Edit", move |n| changes(n, id))];
    if undoes {
        list.push(way("undo", "Undo", move |n| n.act(|d| d.undo_routines(thing, item))));
    }
    let menu: Vec<_> = list.iter().map(|it| (it.1.clone(), Rc::clone(&it.2))).collect();
    let mut head = NodeId::default();
    let node = ui!(retain doc, at =>
        <div class="does-one" class:open={open}>
            <div class="entry-head">
                <button ref={&mut head} class="entry" aria-expanded={open.to_string()} on:click={press(move |n| toggles(n, (item, Some(id))))}
                    on:pointerdown={move |doc: &mut Document, ev: &mut Event| {
                        let menu = menu.clone();
                        asks(doc, ev, move |n, under| {
                            let icons = [Icon::Works, Icon::Pencil, Icon::Undo];
                            let lines = icons.into_iter().zip(menu).map(|(icon, (words, does))| item_of(icon, words, move |n| does(n)));
                            n.menu(under, ITSELF, lines.collect());
                        });
                    }}><span class="entry-words"><span class="entry-title fades">{&title}</span><span class="entry-about">{|doc: &mut Document, at| comes(doc, at, due.clone())}</span></span></button>
                <div class="entry-acts">{|doc: &mut Document, at| acts(doc, at, nova, it, &format!("{item}-{id}"))}</div>
            </div>
            {|doc: &mut Document, at| crate::unroll::rolls(doc, at, open, |doc, at| ui!(retain doc, at => <div class="centre-says">
                <p class="does-what">{&it.what}</p>
                <p class="does-when">{words::due(&it.when)}</p>
                <div>{|doc: &mut Document, at| ways(doc, at, &list)}</div>
            </div>))}
        </div>
    );
    match due {
        Ok(then) => row::names(doc, head, title, then),
        Err(why) => clock::forgets(doc, head, "aria-label", &format!("{title}, {why}")),
    }
    node
}

/// Its line: the name, how often, and the switch, which opens nothing. Open it has all else under it, and Escape shuts it.
fn routine(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, it: &Routine) -> NodeId {
    let (id, (title, about, calls)) = (it.id, says(nova, it));
    let item = Item {
        bare: true,
        title,
        tips: true,
        dim: it.paused == Some(Paused::ByYou),
        about,
        calls,
        acts: Some(Box::new(|doc, at| on_off(doc, at, it, &id.to_string()))),
        more: Some(Box::new(|doc, at| more(doc, at, nova, page, it))),
        ..Item::default()
    };
    row::draw(doc, at, page, At::Routine(id), &item)
}

fn runs(it: &Routine) -> Option<&Run> {
    it.runs.iter().find(|run| run.came == Came::Runs)
}

/// A run stands beside Nova's talk, where its routine is.
fn goes_beside(nova: &mut Nova, run: ThingId) {
    match nova.desk.nova() {
        Some(of) => nova.act_then_type(|d| d.look_beside(of, run)),
        None => visit(nova, run, None),
    }
}

/// The line of the one that is open is as all the others again, and has the keyboard.
fn shuts(doc: &mut Document, ev: &mut Event) {
    let Some(&line) = doc.query_all(".does-one .row-of.open .entry").ok().as_ref().and_then(|it| it.first()) else {
        return;
    };
    taken(ev);
    doc.focus(line);
    hand(doc, |n| {
        change(n, |page, _| {
            if let Some(at @ At::Routine(_)) = page.open {
                page.toggle(at);
            }
        })
    });
}

/// It went wrong too often, and rests until the person says so.
fn stuck(it: &Routine) -> bool {
    matches!(it.paused, Some(Paused::WentWrong(_)))
}

const NAME: &str = "routine-name";
pub const WHEN: &str = "routine-when";
const WHAT: &str = "routine-what";

/// What stands in the three fields is the routine from now on.
fn saves(doc: &mut Document, id: RoutineId) {
    let all = [NAME, WHEN, WHAT];
    let all = all.map(|it| doc.get_element_by_id(it).map(|it| doc.input_value(it).to_owned()).unwrap_or_default());
    hand(doc, move |n| {
        let [name, when, what] = &all;
        if what.trim().is_empty() {
            return n.tell("Describe what to do.");
        }
        if !n.act(|d| d.change_routine(id, [name, when, what])) {
            return n.tell(routines::SAY_WHEN);
        }
        change(n, |page, _| page.unwrite());
    });
}

/// All that can be changed, in one: what it does, who does it, when, and its name. Only words that one began to change wait
/// for "Save"; until then the fields say what the routine is.
fn form(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, it: &Routine) -> NodeId {
    let id = it.id;
    let writes = page.field == Some(Field::Routine(id));
    let begins = move |n: &mut Nova| change(n, |page, _| page.field = Some(Field::Routine(id)));
    let leave = |n: &mut Nova| change(n, |page, _| page.unwrite());
    let enter: Rc<dyn Fn(&mut Nova, &str)> = Rc::new(move |n, _| n.later(move |doc, _| saves(doc, id)));
    let types: Rc<dyn Fn(&mut Nova, &str)> = Rc::new(move |n, _| begins(n));
    let line = |id, name, begins| Entry {
        id,
        name,
        begins,
        secret: false,
        types: Some(types.clone()),
        enter: enter.clone(),
        leave: writes.then_some(leave),
    };
    let (called, due) = (it.called(), words::due(&it.when));
    // Which one Nova takes by itself nobody needs to know.
    let by = nova.desk.routine_by(it).filter(|_| it.chosen).unwrap_or_else(|| SMALLEST.into());
    let (under, as_you) = (format!("who-{id}"), it.as_you);
    let fresh = row::stands(doc, at, WHAT).is_none();
    let next = if it.paused == Some(Paused::ByYou) { Err("It's off".into()) } else { nova.desk.due_next(it) };
    let node = ui!(retain doc, at =>
        <div class="does-form">
            <textarea id={WHAT} class="types own-field" rows="1" placeholder="Task" aria-label="Task"
                on:input={move |doc: &mut Document, ev: &mut Event| typing(doc, ev, move |n, _| begins(n))}
                on:keydown={move |doc: &mut Document, ev: &mut Event| match ev.key {
                    Some(Key::Escape) if writes => { taken(ev); hand(doc, leave); }
                    Some(Key::Enter) if ev.mods.primary => { taken(ev); saves(doc, id); }
                    _ => {}
                }}></textarea>
            <div class="does-line"><span>"Model"</span><button id={under.clone()} class="act bare does-who" data-does="who" title="Choose model" aria-label={format!("Model: {by}")} aria-haspopup="menu" on:click={{
                let under = under.clone();
                press(move |n| who(n, id, under.clone()))
            }}><span class="fades">{&by}</span><i:{Icon::ChevronRight12} class="small"/></button></div>
            <div class="does-line"><span>"Time"</span>{|doc: &mut Document, at| line(WHEN, "For example: every day at 9:00 and 17:00", &due).draw(doc, at)}</div>
            <div class="does-line does-next"><span>"Next"</span><p>{|doc: &mut Document, at| comes(doc, at, next)}</p></div>
            if let Some(service) = nova.desk.routine_lacks(it) {
                <div class="does-line does-lacks"><span>"Needs"</span><p>{service.name}</p>{|doc: &mut Document, at| connects(doc, at, service)}</div>
            }
            <div class="does-line"><span>"Name"</span>{|doc: &mut Document, at| line(NAME, "Name", &called).draw(doc, at)}</div>
            {|doc: &mut Document, at| row::switch_line(doc, at, "does-as-you", ("Use your sign-ins on websites", Some(ONLY_READS)), (&format!("as-you-{id}"), "Use your sign-ins on websites"), as_you, move |n| n.act(|d| d.do_routine(DoRoutine::AsYou { id, on: !as_you })))}
            if writes {
                <div class="centre-ways">
                    <button class="act pill" data-does="save" on:click={move |doc: &mut Document, _: &mut Event| saves(doc, id)}>"Save"</button>
                    <button class="act bare" data-does="leave" on:click={press(leave)}>"Cancel"</button>
                </div>
            }
        </div>
    );
    if fresh || !writes {
        for (field, is) in [(WHAT, &it.what), (WHEN, &due), (NAME, &called)] {
            if let Some(field) = row::stands(doc, node, field)
                && doc.input_value(field) != is
            {
                doc.set_input_value(field, is);
            }
        }
    }
    // Also when it comes back with a wider window.
    if fresh
        && writes
        && let Some(when) = row::stands(doc, node, WHEN)
    {
        doc.focus(when);
    }
    node
}

/// Who does it from the next time on.
fn who(nova: &mut Nova, id: RoutineId, under: String) {
    let Some(it) = nova.desk.routine(id) else { return };
    let is = it.pick.clone().filter(|_| it.chosen);
    let model = move |pick: Option<Pick>| {
        move |n: &mut Nova| n.act(|d| d.do_routine(DoRoutine::Model { id, pick: pick.clone() }))
    };
    let mut all = vec![choice(SMALLEST, is.is_none(), model(None))];
    for (program, models) in nova.desk.routine_models(id) {
        all.push(MenuItem::section(program));
        let on = |pick: &Pick| is.as_ref().is_some_and(|is| (&is.agent, &is.model) == (&pick.agent, &pick.model));
        all.extend(models.into_iter().map(|(name, pick)| choice(name, on(&pick), model(Some(pick)))));
    }
    nova.menu(Under::Node(under), "Model", all);
}

/// All that it is, open to be changed, how it went the last times, and what can be done with it.
fn more(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, it: &Routine) -> NodeId {
    let id = it.id;
    let why = if let Some(Paused::WentWrong(why)) = &it.paused { Some(first_line(why)) } else { None };
    // What came again and again is one line, with the last time.
    let last: Vec<_> = it
        .runs
        .chunk_by(|a, b| came(&a.came) == came(&b.came) && !matches!(a.came, Came::Done(_)))
        .take(RUNS)
        .map(|all| {
            let run = &all[0];
            let late = if run.late.is_some() { "late, " } else { "" };
            let before = if all.len() > 1 { format!("{} times, {late}", all.len()) } else { late.to_owned() };
            let took = Some(words::run_took(run)).filter(|it| !it.is_empty()).map(|it| it + ", ").unwrap_or_default();
            (came(&run.came), before + &took, run.at, run.thing, matches!(run.came, Came::Wrong(_)))
        })
        .collect();
    let limits = format!("At most {} runs a day, {} min each", it.a_day, it.minutes);
    // Do not repeat the same error directly above run rows that already say it.
    let why = why.filter(|why| !last.first().is_some_and(|(words, ..)| words.contains(why)));
    let list = [try_now(it)];
    let without = nova.desk.routine_lacks(it).map(|service| {
        let says = format!("Doesn't need {}", service.name);
        (Icon::X, way("without", says, move |n| n.act(|d| d.routine_without(id, service))))
    });
    let always = [
        (Icon::Clock, way("limits", &limits, move |n| write(n, Field::Limits(id)))),
        (Icon::Trash, way("remove", "Remove", move |n| change(n, |page, d| page.remove_routine(d, id)))),
    ];
    let more: Vec<_> = without.into_iter().chain(always).collect();
    ui!(retain doc, at =>
        <div class="centre-says">
            {|doc: &mut Document, at| form(doc, at, nova, page, it)}
            if let Some(why) = why { <p>{why}</p> }
            if !last.is_empty() {
                <div class="centre-runs">
                    for (i, (words, before, then, thing, wrong)) in last.iter().enumerate(), key = i {
                        <button class="centre-run" class:wrong={*wrong} disabled={thing.is_none()} on:click={{
                            let thing = *thing;
                            press::opens(move |n| if let Some(thing) = thing { goes_beside(n, thing) })
                        }}><span class="fades">{words}</span><span class="digits">{&**before}{|doc: &mut Document, at| clock::brief(doc, at, *then)}</span></button>
                    }
                </div>
            }
            if page.field == Some(Field::Limits(id)) {
                <div>{|doc: &mut Document, at| field(Field::Limits(id), "At most 20 runs a day, 30 min each", &limits)(doc, at)}</div>
            } else if page.field != Some(Field::Routine(id)) {
                <div>{|doc: &mut Document, at| ways_more(doc, at, format!("more-{id}"), &list, &more)}</div>
            }
        </div>
    )
}

fn rule(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, it: &Rule) -> NodeId {
    let id = it.id;
    let more = |doc: &mut Document, at: NodeId| {
        let list = [
            way("change", "Edit", move |n| write(n, Field::Rule(id))),
            way("drop", "Delete", move |n| n.act(|d| d.reword_rule(id, ""))),
        ];
        ui!(retain doc, at => <div class="centre-says"><div>{|doc: &mut Document, at| ways(doc, at, &list)}</div></div>)
    };
    let about = match nova.desk.decided_by(&it.text) {
        0 => String::new(),
        1 => "used once this week".into(),
        n => format!("used {n} times this week"),
    };
    let item = Item {
        bare: true,
        title: it.text.clone(),
        about,
        more: Some(Box::new(more)),
        writes: Some((Field::Rule(id), "Edit. Leave empty to delete.", it.text.clone())),
        ..Item::default()
    };
    row::draw(doc, at, page, At::Rule(id), &item)
}
