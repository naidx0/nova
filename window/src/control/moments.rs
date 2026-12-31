//! Beside the sentences of an open panel: when they came, as cards that lie on each other, the newest in front. A press on one
//! behind it or an arrow goes through them, and what was done there is taken back line by line, or all of it.

use nova_desk::{Desk, whence::Known, words};
use nova_model::{Moment, MomentBy, MomentChange, MomentLine, ThingId};
use stencil_ui::{Document, ExitTransition, NodeId, ui};

use super::row;
use super::{Mine, Page, change, visit, wall};
use crate::clock;
use crate::nova::Nova;
use crate::press::{self, press};
use crate::start::Icon;

/// So many lie behind the first one.
const BEHIND: usize = 4;
/// Of each of them one sees so much.
const STEP: usize = 40;

/// Those of the panel that is open.
#[derive(Default)]
pub struct Moments {
    /// What its sentences are about. It stays when the last of them is taken back, or nobody could undo that.
    of: Vec<Option<String>>,
    /// Only what came in the last days.
    fresh: bool,
    /// So many are newer than the one in front.
    front: usize,
    /// In a narrow window they show, too.
    whole: bool,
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
        Self { of: folders, fresh: *of == Known::New, ..Self::default() }
    }

    fn all<'a>(&self, d: &'a Desk) -> Vec<(usize, &'a Moment)> {
        let mut all = d.moments(&self.of);
        all.retain(|(_, it)| !self.fresh || d.lately(it.at));
        all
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

/// What shows them where they have no room beside the sentences.
pub fn opens(doc: &mut Document, at: NodeId, page: &Page) -> NodeId {
    let whole = page.moments.whole;
    let turns = |n: &mut Nova| change(n, |page, _| page.moments.whole = !page.moments.whole);
    ui!(retain doc, at => <button id="panel-when" class="act bare" aria-expanded={whole.to_string()} on:click={press(turns)}>"When it came"</button>)
}

pub fn draw(doc: &mut Document, at: NodeId, d: &Desk, page: &Page) -> NodeId {
    let it = &page.moments;
    let all = it.all(d);
    let front = it.front.min(all.len().saturating_sub(1));
    let some: Vec<_> = all.into_iter().enumerate().skip(front).take(BEHIND + 1).collect();
    let deep = some.len().saturating_sub(1);
    let place = |n: usize| {
        let behind = n - front;
        let (y, small, part) = ((deep - behind) * STEP, 1.0 - behind as f32 * 0.03, 20 - behind * 2);
        format!(
            "transform: translateY({y}px) scale({small:.2}); background: color-mix(in srgb, var(--of) {part}%, var(--page))"
        )
    };
    ui!(retain doc, at =>
        // Beside the sentences it is always whole, and over them it unrolls.
        <aside class="moments-room rolls" class:opens={it.whole} aria-label="When it came"><div class="rolled">
        <div class="moments" style={format!("padding-bottom: {}px", deep * STEP)}>
            // The oldest first: what comes later lies over it.
            for (n, (h, it)) in some.into_iter().rev(), key = it.id.to_string() {
                <article class="moment" class:first={n == front} style={place(n)} exit={ExitTransition::class("bye")}>
                    if n == front { {|doc: &mut Document, at| first(doc, at, d, h, it, front)} } else {
                        <button class="moment-head" data-n={n.to_string()} tabindex="-1" on:click={press(move |nova| goes(nova, n as isize - front as isize))}>{|doc: &mut Document, at| head(doc, at, d, it)}</button>
                    }
                </article>
            }
        </div></div></aside>
    )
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

/// What was done when it was no new sentence, the words that it had, and those that it has.
fn says(it: &MomentChange) -> (&str, &str, &str) {
    match it {
        MomentChange::Added { text, .. } => ("", "", text),
        MomentChange::Changed { was, text, .. } => ("", was, text),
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
                        <span>
                            if !says(&line.change).0.is_empty() { <em>{says(&line.change).0}</em> }
                            if !says(&line.change).1.is_empty() { <span class="moment-was">{says(&line.change).1}</span> }
                            <span class="moment-words">{says(&line.change).2}</span>
                        </span>
                        if may(it, line, d) {
                            if line.back {
                                if left > 0 || back > 1 { <button class="act bare moment-again" data-does="again" aria-label={format!("{} {}", words::UNDO, says(&line.change).2)} on:click={press(move |nova| nova.act(|d| d.take_back_moment(h, id, Some(n), true)))}>{words::UNDO}</button> }
                            } else if left > 1 || back > 0 {
                                <button class="icon small moment-goes" data-does="back" title="Take back" aria-label={format!("Take back: {}", says(&line.change).2)} on:click={press(move |nova| nova.act(|d| d.take_back_moment(h, id, Some(n), false)))}><i:x/></button>
                            }
                        }
                    </li>
                }
            </ul>
            if left > 0 {
                <button id="moment-all" class="act bare" on:click={press(move |n| n.act(|d| d.take_back_moment(h, id, None, false)))}>{if left > 1 { format!("Take back all {left}") } else { "Take back".into() }}</button>
            } else if back > 0 {
                <button id="moment-all" class="act bare" on:click={press(move |n| n.act(|d| d.take_back_moment(h, id, None, true)))}>{words::UNDO}</button>
            }
        </div>
    )
}
