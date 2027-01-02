//! A new tab in the side of a session begins with what runs in that session, and quiet below it what else can be opened.

use std::collections::HashSet;

use nova_desk::{Entry, View, words};
use nova_model::{Job, JobState, ThingId};
use stencil_ui::{Document, Event, NodeId, ui};
use stencil_window::system::OpenDialog;

use crate::nova::{Nova, now};
use crate::press::{Press, leaves, opens, press, stands};
use crate::start::Icon;
use crate::{files, pages, terminal};

/// So many files that were made last are offered.
const MADE: usize = 3;

/// The list as it stood when the pointer came over it: nothing moves under a hand, so what ends keeps its row and what
/// begins comes last until the pointer has left. It is about one new tab, and is over with that one.
#[derive(Default)]
pub struct Still(Option<Held>);

struct Held {
    new: ThingId,
    jobs: Vec<Job>,
    /// What each line is known by, from the first to the last.
    lines: Vec<uuid::Uuid>,
}

/// The new tab in which all of those files are shown.
#[derive(Default)]
pub struct Whole(Option<ThingId>);

/// The room for which the line was measured.
struct Fitted(f32);

/// The lines of files in sight. They say it: to search a talk for them in every picture costs too much.
struct Lines(Vec<NodeId>);

/// This one was just drawn, and is measured anew.
pub fn in_line(doc: &mut Document, line: NodeId) {
    doc.take_state::<Fitted>(line);
    let root = doc.root();
    match doc.state_mut::<Lines>(root) {
        Some(all) if all.0.contains(&line) => {}
        Some(all) => all.0.push(line),
        None => doc.set_state(root, Lines(vec![line])),
    }
}

pub fn fit_all(doc: &mut Document) {
    let root = doc.root();
    let Some(mut all) = doc.take_state::<Lines>(root) else { return };
    all.0.retain(|it| doc.is_attached(*it));
    all.0.iter().for_each(|it| fit(doc, *it));
    doc.set_state(root, all);
}

/// One line, whatever its files are called: those without room in it are a number at its end.
fn fit(doc: &mut Document, line: NodeId) {
    let bounds = doc.rect(line).raw();
    let room = bounds.w;
    if doc.state::<Fitted>(line).is_some_and(|it| it.0 == room) {
        return;
    }
    doc.set_state(line, Fitted(room));
    // Names do not shrink. If every name is visible and the last fits, showing the
    // overflow button just to measure it would force a second layout of the talk.
    if doc.has_class(line, "made-names")
        && let [files @ .., last, more] = doc.children(line)
        && doc.has_class(*more, "away")
        && !doc.has_class(*last, "away")
        && files.iter().all(|&id| !doc.has_class(id, "away"))
    {
        let end = doc.rect(*last).raw();
        if end.x + end.w <= bounds.x + room {
            return;
        }
    }
    let all = |doc: &Document, what| doc.query_all_in(line, what).unwrap_or_default();
    let (files, rest, says) = (all(doc, ".made-last"), all(doc, ".made-rest"), all(doc, ".made-rest > *"));
    if files.is_empty() {
        return;
    }
    let whole = doc.has_class(line, "made-whole");
    files.iter().chain(&rest).for_each(|it| doc.remove_class(*it, "away"));
    // The longest number: any other one has room there too.
    says.iter().enumerate().for_each(|(n, it)| doc.toggle_class(*it, "away", n + 1 < says.len()));
    let each: Vec<_> = doc.children(line).to_vec().into_iter().map(|it| (it, doc.rect(it).raw())).collect();
    let ends = |it: Option<&(NodeId, stencil_math::Rect)>| it.map_or(0.0, |it| it.1.x + it.1.w);
    let (from, last) = (each[0].1.x, each.len() - 1);
    let more = ends(each.last()) - ends(each.get(last - 1));
    let has = |n: usize| (last - files.len() + n).checked_sub(1).map_or(0.0, |it| ends(each.get(it)) - from);
    let fits = if whole || has(files.len()) <= room {
        files.len()
    } else {
        (0..files.len()).rev().find(|n| has(*n) + more <= room).unwrap_or(0)
    };
    files.iter().enumerate().for_each(|(n, it)| doc.toggle_class(*it, "away", n >= fits));
    let left = files.len() - fits;
    rest.iter().for_each(|it| doc.toggle_class(*it, "away", left == 0));
    says.iter().enumerate().for_each(|(n, it)| doc.toggle_class(*it, "away", n + 1 != left));
}

fn still(nova: &mut Nova, of: Option<(ThingId, ThingId)>) {
    if nova.see::<Still>().0.as_ref().map(|it| it.new) == of.map(|it| it.0) {
        return;
    }
    let held = of.map(|(new, talk)| Held {
        new,
        jobs: nova.desk.jobs_of(talk).into_iter().cloned().collect(),
        lines: all(nova, new, talk).into_iter().map(|(line, _)| line).collect(),
    });
    nova.my::<Still>().0 = held;
}

/// Each with whether it is still there.
fn rows(nova: &Nova, new: ThingId, talk: ThingId) -> Vec<(&Job, bool)> {
    let live = nova.desk.jobs_of(talk);
    let held = nova.see::<Still>().0.iter().filter(|it| it.new == new).flat_map(|it| &it.jobs);
    let mut all: Vec<_> =
        held.map(|old| live.iter().find(|it| it.id == old.id).map_or((old, false), |it| (*it, true))).collect();
    for it in live {
        if !all.iter().any(|(other, _)| other.id == it.id) {
            all.push((it, true));
        }
    }
    all
}

/// What has a line of its own there.
enum One<'a> {
    /// And whether it is still there.
    Job(&'a Job, bool),
    /// A terminal of which nobody knows yet what runs in it.
    Shell(ThingId, Entry<'a>),
}

/// All of them, each with what it is known by: what listens first, then as they began, then the terminals. A terminal keeps its
/// line when it turns out what runs there, and under the hand its place too: a press that begins on it ends on the same.
fn all(nova: &Nova, new: ThingId, talk: ThingId) -> Vec<(uuid::Uuid, One<'_>)> {
    let jobs = rows(nova, new, talk);
    let in_job = |id: &ThingId| jobs.iter().any(|(it, _)| it.terminal == Some(*id));
    let shells: Vec<_> =
        nova.desk.tools_of(talk).into_iter().filter(|it| terminal::runs(nova, *it) && !in_job(it)).collect();
    let mut seen = HashSet::new();
    let mut all: Vec<_> = vec![];
    for (it, there) in jobs {
        // Two can run in one terminal, one of them behind.
        let first = it.terminal.filter(|id| seen.insert(*id));
        all.push((first.map_or(it.id.0, |id| id.0), One::Job(it, there)));
    }
    all.extend(shells.into_iter().filter_map(|id| Some((id.0, One::Shell(id, nova.desk.entry(id)?)))));
    if let Some(held) = nova.see::<Still>().0.as_ref().filter(|it| it.new == new) {
        all.sort_by_key(|(line, _)| held.lines.iter().position(|it| it == line).unwrap_or(usize::MAX));
    }
    all
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, new: ThingId, talk: ThingId) -> NodeId {
    let all = all(nova, new, talk);
    let here = nova.desk.is_here(talk);
    let made: Vec<String> =
        nova.desk.wrote_last(talk).into_iter().take(if here { MADE } else { 0 }).map(str::to_owned).collect();
    let mut line = NodeId::default();
    let node = ui!(retain doc, at =>
        <div class="in-side">
            if !all.is_empty() {
                <div class="lasts runs" role="group" aria-label="Running here"
                    on:pointerenter={move |doc: &mut Document, ev: &mut Event| {
                        stands(doc, ev, move |n, held| still(n, held.then_some((new, talk))));
                    }}
                    on:pointerleave={|doc: &mut Document, ev: &mut Event| leaves(doc, ev)}>
                    <h3 class="head">"Running here"</h3>
                    for (key, it) in all.iter(), key = *key {
                        <div class="run">{|doc: &mut Document, at| row(doc, at, nova, (new, talk), it)}</div>
                    }
                </div>
            }
            <div class="kinds" role="group" aria-label="Open in side pane">
                <button id="new-terminal" class="act bare kind" on:click={press(move |n| terminal::start(n, new, None))}><i:{Icon::Terminal}/><span>"Terminal"</span></button>
                if here {
                    <button id="new-file" class="act bare kind" on:click={press(move |n| n.choose(OpenDialog::default(), move |n, all| {
                        for file in all { reads(n, new, talk, &nova_model::files::file_url(&file.to_string_lossy())); }
                    }))}><i:{Icon::FileText}/><span>"File"</span></button>
                }
            </div>
            if !made.is_empty() {
            <div ref={&mut line} class="kinds made-line" class:made-whole={nova.see::<Whole>().0 == Some(new)} role="group" aria-label="Recently changed">
                <span class="kinds-last">"Recently changed"</span>
                for path in made.iter(), key = path.clone() {
                    <button class="act bare kind made-last" title={path.clone()} on:click={opens({ let path = path.clone(); move |n| reads(n, new, talk, &path) })}>
                        <i:{Icon::FileText}/><span class="fades">{nova_model::files::names(path).next().unwrap_or(path).to_owned()}</span>
                    </button>
                }

                    <button class="act bare digits kind made-rest" on:click={press(move |n| n.my::<Whole>().0 = Some(new))}>
                        for n in 1..=made.len(), key = n { <span>{format!("{n} more")}</span> }
                    </button>
            </div>
            }
        </div>
    );
    if !made.is_empty() {
        in_line(doc, line);
    }
    node
}

fn sign(doc: &mut Document, at: NodeId, icon: Icon) -> NodeId {
    ui!(retain doc, at => <span class="goes-picture"><i:{icon}/></span>)
}

/// The new tab was only the way there.
pub(super) fn goes(new: ThingId, to: View) -> Press {
    opens(move |n| {
        n.act_then_type(|d| {
            d.leaves(new);
            d.go(to);
        })
    })
}

fn reads(nova: &mut Nova, new: ThingId, talk: ThingId, file: &str) {
    nova.act(|d| d.leaves(new));
    files::open(nova, talk, file, false);
}

/// What it is called, where it listens, since when, and under the pointer the one thing to do with it.
fn row(doc: &mut Document, at: NodeId, nova: &Nova, (new, talk): (ThingId, ThingId), it: &One) -> NodeId {
    let (it, there) = match it {
        One::Job(it, there) => (*it, *there),
        One::Shell(id, it) => {
            let names = [it.name, terminal::began(nova, *id).unwrap_or("")];
            let to = Some(goes(new, View::Thing(*id)));
            return drawn(doc, at, (it.name, false), Icon::Terminal, names, pages::End::Ago(it.touched), to, vec![]);
        }
    };
    // A server that shows no page is not offered as one.
    let page = it.ports.iter().find(|port| port.page.is_some());
    let name =
        page.and_then(|port| port.page.clone()).filter(|name| !name.is_empty()).unwrap_or_else(|| it.words.clone());
    let port = page.or(it.ports.first()).map_or(String::new(), |port| format!("localhost:{}", port.port));
    let again = there && nova.desk.starts_again(it);
    let when = match it.state {
        _ if !there => pages::End::says("Ended"),
        _ if again => pages::End::says(""),
        JobState::Runs => pages::End::Runs(nova.desk.job_holds(it), None, Box::new(pages::End::Ago(it.since))),
        JobState::Stopping => pages::End::says("Stopping"),
        JobState::Stopped => pages::End::says("Stopped"),
    };
    // Its page is on its own computer: from another one this address leads to something else.
    let address =
        page.filter(|_| there && it.state == JobState::Runs && nova.desk.is_here(talk)).map(nova_model::Port::address);
    let to = match (address, it.terminal.filter(|id| nova.desk.thing(*id).is_some_and(|it| !it.settled)), it.call) {
        (Some(address), ..) => Some(opens(move |n: &mut Nova| {
            n.act_then_type(|d| {
                d.leaves(new);
                d.follow(talk, &address);
            })
        })),
        (_, Some(terminal), _) => Some(goes(new, View::Thing(terminal))),
        (.., Some(call)) => Some(opens(move |n: &mut Nova| n.act(|d| d.go_to(talk, Some(call))))),
        _ => None,
    };
    let on = it.state == JobState::Stopped;
    let does = if there && it.state != JobState::Stopping { vec![turns(it, again)] } else { vec![] };
    let icon = if page.is_some() { Icon::Globe } else { Icon::Terminal };
    drawn(doc, at, (&it.words, !there || on), icon, [&name, &port], when, to, does)
}

/// What one can do with it, under the pointer and the keys.
pub(super) struct Does {
    says: &'static str,
    /// What it is done to.
    of: Option<String>,
    /// Nothing: the words stand there, also without the pointer.
    sign: Option<Icon>,
    does: Press,
}

impl Does {
    pub fn stops(does: Press) -> Self {
        Self { says: "Stop", of: None, sign: Some(Icon::Stop), does }
    }

    /// To the session that it runs for.
    pub fn goes_there(talk: String, does: Press) -> Self {
        Self { says: "Open session", of: Some(talk), sign: Some(Icon::MessageSquare), does }
    }
}

/// Stops it, or starts it again. `again`: a moment ago somebody stopped it here, so that stands there in words.
pub(super) fn turns(it: &Job, again: bool) -> Does {
    let (talk, id, on) = (it.thing, it.id, it.state == JobState::Stopped);
    let does = press(move |n| n.act(|d| d.turn_job(talk, id, on)));
    if on { Does { says: AGAIN, of: None, sign: (!again).then_some(Icon::RefreshCw), does } } else { Does::stops(does) }
}

pub const AGAIN: &str = "Restart";

#[allow(clippy::too_many_arguments)]
pub(super) fn drawn(
    doc: &mut Document,
    at: NodeId,
    (title, over): (&str, bool),
    icon: Icon,
    names: [&str; 2],
    when: pages::End,
    to: Option<Press>,
    does: Vec<Does>,
) -> NodeId {
    let still = to.is_none();
    let to = to.unwrap_or_else(|| press(|_| ()));
    let words = does.iter().any(|it| it.sign.is_none());
    let called = |it: &Does| match &it.of {
        Some(of) => format!("{}, {of}", it.says),
        None => format!("{} {}", it.says, names[0]),
    };
    ui!(retain doc, at =>
        <div class="run-line" class:run-over={over} title={title.to_owned()}>
            <div class="run-goes" class:run-still={still}>{|doc: &mut Document, at| pages::leads(doc, at, false, |doc, at| sign(doc, at, icon), names, when.clone(), to.clone())}</div>
            if !does.is_empty() {
                <div class="run-ways" class:run-again={words}>
                    for (it, sign) in does.iter().filter_map(|it| Some((it, it.sign?))), key = it.says {
                        <button class="icon small run-does" title={it.says} aria-label={called(it)} on:click={Press::clone(&it.does)}><i:{sign}/></button>
                    }
                    for it in does.iter().filter(|it| it.sign.is_none()), key = it.says {
                        <button class="act bare run-does" title={it.says} aria-label={called(it)} on:click={Press::clone(&it.does)}>{it.says}</button>
                    }
                </div>
            }
        </div>
    )
}
