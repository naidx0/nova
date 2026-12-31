//! In an open panel: when what stands there came, as cards that lie on each other, the newest in front. The wheel and the
//! keys go through them, and what one of them did can be taken back, line by line or all of it.

use std::cell::Cell;

use nova_desk::{Desk, table};
use nova_model::{Moment, MomentBy, MomentChange, MomentLine, Ms, ThingId};
use stencil_ui::{Document, Event, EventKind, ExitTransition, NodeId, ui};

use super::{change, visit};
use crate::nova::Nova;
use crate::press::{hand, press, taken};
use crate::start::Icon;

/// So many lie behind the first one.
const BEHIND: usize = 5;
/// Of each of them one sees so much.
const STEP: usize = 44;
/// So far the wheel turns for the next one.
const FAR: f32 = 60.0;

type Folders = [Option<String>];

/// The next older one comes to the front, or the one before it again.
pub fn goes(nova: &mut Nova, by: isize) {
    let folders = folders(nova);
    let near = change(nova, |page, d| {
        let last = d.moments(&folders).len().saturating_sub(1);
        page.panels.front = page.panels.front.saturating_add_signed(by).min(last);
        page.panels.front + 2 * BEHIND > last
    });
    if near {
        nova.act(|d| d.ask_older_moments(&folders));
    }
}

/// As long as a panel is open.
pub fn asks(nova: &mut Nova) {
    let folders = folders(nova);
    if nova.see::<super::Mine>().0.borrow().panels.open.is_some() && nova.desk.moments_due(&folders) {
        nova.act(|d| d.ask_moments(&folders));
    }
}

/// What the open panel is about.
fn folders(nova: &Nova) -> Vec<Option<String>> {
    let page = nova.see::<super::Mine>().0.borrow();
    page.panels.of.clone()
}

pub fn draw(doc: &mut Document, at: NodeId, d: &Desk, folders: &Folders, front: usize) -> NodeId {
    let all = d.moments(folders);
    let front = front.min(all.len().saturating_sub(1));
    let some: Vec<_> = all.iter().copied().enumerate().skip(front).take(BEHIND + 1).collect();
    let deep = some.len().saturating_sub(1);
    let place = |n: usize| {
        let behind = n - front;
        let (y, light) = ((deep - behind) * STEP, 100 - behind * 14);
        let small = 1.0 - behind as f32 * 0.03;
        format!(
            "transform: translateY({y}px) scale({small:.2}); background: color-mix(in srgb, var(--raised) {light}%, var(--kind))"
        )
    };
    let mut stack = NodeId::default();
    let node = ui!(retain doc, at =>
        <div ref={&mut stack} class="moments" role="group" aria-label="When it came" style={format!("padding-bottom: {}px", deep * STEP)}>
            // The oldest first: what comes later lies over it.
            for (n, (h, it)) in some.into_iter().rev(), key = it.id.to_string() {
                <article class="moment" class:first={n == front} style={place(n)} exit={ExitTransition::class("bye")}>
                    if n == front { {|doc: &mut Document, at| first(doc, at, d, h, it, front)} } else {
                        <button class="moment-head" tabindex="-1" on:click={press(move |nova| goes(nova, n as isize - front as isize))}>{|doc: &mut Document, at| head(doc, at, d, it)}</button>
                    }
                </article>
            }
        </div>
    );
    if doc.state_mut::<Turned>(stack).is_none() {
        doc.set_state(stack, Turned::default());
        doc.on_event(stack, EventKind::Wheel, move |doc, ev| turns(doc, ev, stack));
    }
    node
}

/// How far the wheel turned since the last card went.
#[derive(Default)]
struct Turned(Cell<f32>);

fn turns(doc: &mut Document, ev: &mut Event, stack: NodeId) {
    // The lines of a long one go on under the wheel first.
    if ev.delta.x.abs() > ev.delta.y.abs() {
        return;
    }
    taken(ev);
    let by = ev.delta.y;
    let Some(turned) = doc.state_mut::<Turned>(stack) else { return };
    let far = turned.0.get() + by;
    let goes_on = far.abs() >= FAR;
    turned.0.set(if goes_on { 0.0 } else { far });
    if goes_on {
        hand(doc, move |n| goes(n, if far > 0.0 { 1 } else { -1 }));
    }
}

/// The person's day: "Today", "Yesterday", "22 December".
fn day(d: &Desk, at: Ms) -> String {
    let ahead = super::wall();
    match table::day_of(d.now(), ahead) - table::day_of(at, ahead) {
        ..=0 => "Today".into(),
        1 => "Yesterday".into(),
        _ => date(at),
    }
}

pub fn date(at: Ms) -> String {
    let at = chrono::DateTime::from_timestamp_millis(at + super::wall());
    at.map_or(String::new(), |it| it.format("%-d %B").to_string())
}

fn session(d: &Desk, id: ThingId) -> &str {
    d.thing(id).map(|it| it.name.as_str()).filter(|it| !it.is_empty()).unwrap_or("A session that is gone")
}

fn by<'a>(d: &'a Desk, it: &Moment) -> &'a str {
    match it.by {
        MomentBy::Session(id) => session(d, id),
        MomentBy::Person => "You",
        MomentBy::Night => "Tidied at night",
        MomentBy::Inbox(_) => "Your inbox",
        MomentBy::Unknown(_) => "",
    }
}

fn head(doc: &mut Document, at: NodeId, d: &Desk, it: &Moment) -> NodeId {
    ui!(retain doc, at => <span class="moment-says"><b>{day(d, it.at)}</b><span class="fades">{by(d, it)}</span></span>)
}

/// What was done, and with which words: those that it had, and those that it has.
fn says(it: &MomentChange) -> (String, Vec<&str>, &str) {
    let plain = |name: &str| (name.to_owned(), vec![]);
    let (name, was) = match it {
        MomentChange::Added { until: Some(until), .. } => (format!("Until {}", date(*until)), vec![]),
        MomentChange::Added { .. } => plain("New"),
        MomentChange::Changed { was, .. } => ("Changed".into(), vec![was.as_str()]),
        MomentChange::Merged { was, .. } => ("One of them".into(), was.iter().map(String::as_str).collect()),
        MomentChange::Lasts { until: Some(until), .. } => (format!("Until {}", date(*until)), vec![]),
        MomentChange::Lasts { .. } => plain("Stays"),
        MomentChange::Gone { .. } => plain("Forgotten"),
        MomentChange::Slept { .. } => plain("Asleep"),
        MomentChange::Woke { .. } => plain("Awake"),
        MomentChange::Unknown(_) => return ("Changed".into(), vec![], "By a newer Nova"),
    };
    (name, was, it.about().map_or("", |it| it.1))
}

/// What was added goes at any age, and as long as its line stands there it comes back. The rest only as long as the engine
/// still knows how it was.
fn may(it: &Moment, line: &MomentLine, now: Ms) -> bool {
    match line.change {
        MomentChange::Unknown(_) => false,
        MomentChange::Added { .. } => true,
        _ => it.until.is_some_and(|until| until > now),
    }
}

fn first(doc: &mut Document, at: NodeId, d: &Desk, h: usize, it: &Moment, front: usize) -> NodeId {
    let (id, now) = (it.id, d.now());
    let there = |back: bool| it.did.iter().filter(|line| line.back == back && may(it, line, now)).count();
    let (left, back) = (there(false), there(true));
    let words = if it.by == MomentBy::Night { "Take back" } else { "Remove" };
    let of = match it.by {
        MomentBy::Session(of) if d.thing(of).is_some() => Some(of),
        _ => None,
    };
    ui!(retain doc, at =>
        <div class="moment-in">
            <div class="moment-head">
                if let Some(of) = of {
                    <button class="act bare moment-from" title="Show me where" on:click={press(move |n| visit(n, of, None))}>{|doc: &mut Document, at| head(doc, at, d, it)}</button>
                } else { {|doc: &mut Document, at| head(doc, at, d, it)} }
                if front > 0 { <button id="moment-newer" class="icon small" title="Newer" aria-label="Newer" on:click={press(|n| goes(n, -1))}><i:arrow-down/></button> }
            </div>
            <ul class="moment-did scrolls">
                for (n, line) in it.did.iter().map(|it| (it.n, it)), key = n {
                    <li class:moment-gone={line.back}>
                        <em>{says(&line.change).0}</em>
                        <span>
                            for (n, was) in says(&line.change).1.into_iter().enumerate(), key = n { <span class="moment-was">{was}</span> }
                            <span class="moment-words">{says(&line.change).2}</span>
                        </span>
                        if may(it, line, now) {
                            if line.back {
                                <button class="act bare" data-does="again" aria-label={format!("Undo {}", says(&line.change).2)} on:click={press(move |nova| nova.act(|d| d.take_back_moment(h, id, Some(n), true)))}>"Undo"</button>
                            } else {
                                <button class="icon small moment-goes" data-does="back" title={words} aria-label={format!("{words} {}", says(&line.change).2)} on:click={press(move |nova| nova.act(|d| d.take_back_moment(h, id, Some(n), false)))}><i:x/></button>
                            }
                        }
                    </li>
                }
            </ul>
            if left > 0 {
                <button id="moment-all" class="act" on:click={press(move |n| n.act(|d| d.take_back_moment(h, id, None, false)))}>{if left > 1 { format!("{words} all {left}") } else { words.into() }}</button>
            } else if back > 0 {
                <button id="moment-all" class="act" on:click={press(move |n| n.act(|d| d.take_back_moment(h, id, None, true)))}>"Undo"</button>
            }
        </div>
    )
}
