//! Beside the sentences of an open panel: when they came, as cards that lie on each other, the newest in front. The
//! wheel, an arrow or a press on one behind it goes through them, and what was done there is taken back line by line, or all of it.

use std::borrow::Cow;

use nova_desk::{Desk, whence::Known, words};
use nova_model::{Moment, MomentBy, MomentChange, MomentId, MomentLine, ThingId};
use stencil_ui::{Document, Event, EventKind, ExitTransition, NodeId, ui};

use super::row;
use super::{Mine, Page, change, visit, wall};
use crate::clock;
use crate::nova::Nova;
use crate::press::{self, hand, press, taken};
use crate::start::Icon;

/// So many lie behind the first one.
const BEHIND: usize = 5;
/// So far the wheel turns for the next one.
const FAR: f32 = 60.0;

/// Those of the panel that is open.
#[derive(Default)]
pub struct Moments {
    /// What its sentences are about. It stays when the last of them is taken back, or nobody could undo that.
    of: Vec<Option<String>>,
    /// So many are newer than the one in front.
    front: usize,
    /// Something was taken back here, and it can be put back as long as one stays.
    pub took: bool,
}

impl Moments {
    pub fn begins(d: &Desk, of: &Known) -> Self {
        // What waits is only answered, and the answer is no moment to come back to.
        if *of == Known::Waits {
            return Self::default();
        }
        let mut folders: Vec<_> = d.on_panel(of).iter().map(|it| it.folder.clone()).collect();
        folders.sort();
        folders.dedup();
        Self { of: folders, ..Self::default() }
    }

    fn all<'a>(&self, d: &'a Desk) -> Vec<(usize, Cow<'a, Moment>)> {
        d.moments(&self.of)
    }

    /// They have a place beside the sentences. It is kept until every computer has said what it knows.
    pub fn stand(&self, d: &Desk) -> bool {
        !self.of.is_empty() && (!d.moments_heard(&self.of) || !self.all(d).is_empty())
    }
}

/// As long as the panel is open.
pub fn asks(nova: &mut Nova) {
    let of = nova.see::<Mine>().0.borrow().moments.of.clone();
    if nova.desk.moments_due(&of) {
        nova.act(|d| d.ask_moments(&of));
    }
}

/// The next older one comes to the front, or the one before it again.
pub fn goes(nova: &mut Nova, by: isize) {
    let (near, of) = change(nova, |page, d| {
        let last = page.moments.all(d).len().saturating_sub(1);
        page.moments.front = page.moments.front.min(last).saturating_add_signed(by).min(last);
        (page.moments.front + 2 * BEHIND > last, page.moments.of.clone())
    });
    if near && by > 0 {
        nova.act(|d| d.ask_older_moments(&of));
    }
}

pub fn draw(doc: &mut Document, at: NodeId, d: &Desk, page: &Page) -> NodeId {
    let it = &page.moments;
    let all = it.all(d);
    let last = all.len().saturating_sub(1);
    let front = it.front.min(last);
    let some: Vec<_> = all.iter().map(|(h, it)| (*h, &**it)).enumerate().skip(front).take(BEHIND + 1).collect();
    let deep = some.len().saturating_sub(1);
    let place = |n: usize| {
        let behind = n - front;
        let (y, small, light) = (deep - behind, 1.0 - behind as f32 * 0.047, 80 - behind * 16);
        format!(
            "transform: translateY(calc({y} * var(--step))) scale({small:.3}); background: color-mix(in srgb, var(--picked) {light}%, var(--known))"
        )
    };
    // Its card gets narrower, and its words stay as large as they are.
    let large = |n: usize| {
        let small = 1.0 - (n - front) as f32 * 0.047;
        format!("width: {:.1}%; transform: scale({:.3})", small * 100.0, 1.0 / small)
    };
    let mut stack = NodeId::default();
    let node = ui!(retain doc, at =>
        <div ref={&mut stack} class="moments" style={format!("padding-bottom: calc({deep} * var(--step))")}>
            // The oldest first: what comes later lies over it.
            for (n, (h, it)) in some.into_iter().rev(), key = it.id.to_string() {
                <article class="moment" class:first={n == front} style={place(n)} exit={ExitTransition::class("bye")}>
                    if n == front { {|doc: &mut Document, at| first(doc, at, d, h, it, front)} } else {
                        <button class="moment-head" data-n={n.to_string()} tabindex="-1" style={large(n)} on:click={press(move |nova| goes(nova, n as isize - front as isize))}>{|doc: &mut Document, at| head(doc, at, d, it)}</button>
                    }
                </article>
            }
        </div>
    );
    let turned = doc.take_state::<Turned>(stack);
    if turned.is_none() {
        doc.on_event(stack, EventKind::Wheel, move |doc, ev| turns(doc, ev, stack));
    }
    doc.set_state(stack, Turned { far: turned.map_or(0.0, |it| it.far), newer: front > 0, older: front < last });
    node
}

/// This line of it, or all of it, is taken back or put back.
fn takes(nova: &mut Nova, h: usize, id: MomentId, line: Option<i64>, puts: bool) {
    change(nova, |page, d| {
        page.moments.took = true;
        d.take_back_moment(h, id, line, puts);
    });
}

/// How far the wheel turned since the last card went, and where there are more.
struct Turned {
    far: f32,
    newer: bool,
    older: bool,
}

fn turns(doc: &mut Document, ev: &mut Event, stack: NodeId) {
    let by = ev.delta.y;
    // The lines of a long one go on under the wheel first.
    let lines = doc.query_all_in(stack, ".moment-did").ok().and_then(|it| it.first().copied());
    let inside = lines.is_some_and(|it| {
        let (now, end) = (doc.node(it).scroll.y, doc.max_scroll(it).y);
        doc.closest(ev.target, ".moment-did").is_some() && if by > 0.0 { now + 1.0 < end } else { now > 1.0 }
    });
    let Some(it) = doc.state_mut::<Turned>(stack) else { return };
    // With no card in that direction the page goes on.
    if inside || ev.delta.x.abs() > by.abs() || !(if by > 0.0 { it.older } else { it.newer }) {
        return;
    }
    // Turned back, it begins anew.
    it.far = if it.far * by < 0.0 { by } else { it.far + by };
    let far = it.far;
    if far.abs() >= FAR {
        it.far = 0.0;
        hand(doc, move |n| goes(n, if far > 0.0 { 1 } else { -1 }));
    }
    taken(ev);
}

/// The day, and who it was. Of a session that is gone nothing is said.
fn head(doc: &mut Document, at: NodeId, d: &Desk, it: &Moment) -> NodeId {
    let (then, ahead) = (it.at, wall());
    let day = move |ms| {
        let day = words::on_day(then, row::begins(then, ahead) + ms, ahead);
        let day = day.strip_prefix("on ").unwrap_or(&day);
        day[..1].to_uppercase() + &day[1..]
    };
    let by = match it.by {
        MomentBy::Session(id) => session(d, id).unwrap_or_default(),
        MomentBy::Person => "You",
        MomentBy::Unknown(_) => "",
    };
    ui!(retain doc, at => <span class="moment-says"><b>{|doc: &mut Document, at| clock::tells(doc, at, row::begins(then, ahead), day)}</b><span class="fades">{by}</span></span>)
}

fn session(d: &Desk, id: ThingId) -> Option<&str> {
    d.thing(id).map(|it| it.name.as_str()).filter(|it| !it.is_empty())
}

/// What was done, the words that it had, and those that it has.
fn says(it: &MomentChange) -> (&str, &str, &str) {
    match it {
        MomentChange::Added { text, .. } => ("New", "", text),
        MomentChange::Changed { was, text, .. } => ("Changed", was, text),
        MomentChange::Gone { text, .. } => ("Forgotten", "", text),
        MomentChange::Unknown(_) => ("", "", words::NEWER_ITEM),
    }
}

/// What was added goes at any age, and as long as its line stands there it comes back. The rest only as long as the engine
/// still knows how it was.
fn may(it: &Moment, line: &MomentLine, d: &Desk) -> bool {
    match line.change {
        MomentChange::Unknown(_) => false,
        MomentChange::Added { .. } => true,
        _ => it.until.is_some_and(|until| until > d.now()),
    }
}

fn first(doc: &mut Document, at: NodeId, d: &Desk, h: usize, it: &Moment, front: usize) -> NodeId {
    let id = it.id;
    let there = |back: bool| it.did.iter().filter(|line| line.back == back && may(it, line, d)).count();
    let (left, back) = (there(false), there(true));
    let of = if let MomentBy::Session(of) = it.by { session(d, of).map(|_| of) } else { None };
    ui!(retain doc, at =>
        <div class="moment-in">
            <div class="moment-head">
                if let Some(of) = of {
                    <button class="act bare moment-from" title="Show me where" on:click={press::opens(move |n| visit(n, of, None))}>{|doc: &mut Document, at| head(doc, at, d, it)}</button>
                } else { {|doc: &mut Document, at| head(doc, at, d, it)} }
                if front > 0 { <button id="moment-newer" class="icon small" title="Newer" aria-label="Newer" on:click={press(|n| goes(n, -1))}><i:arrow-down/></button> }
            </div>
            <ul class="moment-did scrolls">
                for (n, line) in it.did.iter().map(|it| (it.n, it)), key = n {
                    <li class:moment-gone={line.back}>
                        <em>{says(&line.change).0}</em>
                        <span>
                            if !says(&line.change).1.is_empty() { <span class="moment-was">{says(&line.change).1}</span> }
                            <span class="moment-words">{says(&line.change).2}</span>
                        </span>
                        if may(it, line, d) {
                            if line.back {
                                if left > 0 || back > 1 { <button class="act bare moment-again" data-does="again" aria-label={format!("{} {}", words::UNDO, says(&line.change).2)} on:click={press(move |nova| takes(nova, h, id, Some(n), true))}>{words::UNDO}</button> }
                            } else if left > 1 || back > 0 {
                                <button class="icon small moment-goes" data-does="back" title="Remove" aria-label={format!("Remove: {}", says(&line.change).2)} on:click={press(move |nova| takes(nova, h, id, Some(n), false))}><i:x/></button>
                            }
                        }
                    </li>
                }
            </ul>
            if left > 0 {
                <button id="moment-all" class="act" title={if left > 1 { "All of it" } else { "" }} on:click={press(move |n| takes(n, h, id, None, false))}>"Remove"</button>
            } else if back > 0 {
                <button id="moment-all" class="act" on:click={press(move |n| takes(n, h, id, None, true))}>{words::UNDO}</button>
            }
        </div>
    )
}
