//! Over the line of a plan, as long as the pointer rests there: the next of its steps, as they stand in the opened one.

use nova_desk::Doing;
use nova_model::{ThingId, plans::By};
use stencil_ui::{Document, Event, ExitTransition, NodeId, ui};

use super::glass;
use crate::marks;
use crate::nova::Nova;
use crate::press::{press, soon};
use crate::start::Icon;

/// The pointer lies still for so many seconds before it comes, as at the sessions.
const AFTER: f64 = 0.3;
/// On the way from the line into it the pointer is on neither for a moment.
const LEAVES: f64 = 0.25;
/// Who typed a letter so short a time ago is writing.
const WRITES: f64 = 1.0;
/// So many lines it has at most.
const LINES: usize = 7;

#[derive(Default)]
pub struct Rests {
    on: Option<ThingId>,
    /// When it comes, and once it is there since when.
    due: f64,
    said: bool,
    /// Since when nobody is on it any more.
    left: Option<f64>,
    /// Pressed, or something else was done there: it stays away until the pointer comes anew.
    hushed: bool,
}

/// The pointer moves over the box. Not when something comes under a pointer that lies still.
pub fn moves(doc: &mut Document, ev: &Event, thing: ThingId) {
    let on = doc.closest(ev.target, ".step-now, .plan-near").is_some();
    soon(doc, move |n| if on { over(n, thing) } else { out(n, thing) });
}

fn over(nova: &mut Nova, thing: ThingId) {
    let due = nova.clock + AFTER;
    if nova.see::<Rests>().on == Some(thing) {
        // That draws nothing.
        let it = nova.quiet::<Rests>();
        it.left = None;
        if !it.said {
            it.due = due;
        }
    } else {
        *nova.my::<Rests>() = Rests { on: Some(thing), due, ..Rests::default() };
    }
}

pub fn out(nova: &mut Nova, thing: ThingId) {
    let (clock, it) = (nova.clock, nova.see::<Rests>());
    if it.on != Some(thing) || it.left.is_some() {
        return;
    }
    if it.said {
        nova.quiet::<Rests>().left = Some(clock);
    } else {
        *nova.quiet::<Rests>() = Rests::default();
    }
}

/// Its talk is not there any more. Who comes back to it did not point at anything.
pub fn gone(nova: &mut Nova, thing: ThingId) {
    if nova.see::<Rests>().on == Some(thing) {
        *nova.my::<Rests>() = Rests::default();
    }
}

/// Something is done there: it goes, and does not come again while the pointer stays.
pub fn hush(nova: &mut Nova, thing: ThingId) {
    let it = nova.see::<Rests>();
    if it.on == Some(thing) && !it.hushed {
        let it = nova.my::<Rests>();
        (it.said, it.hushed) = (false, true);
    }
}

/// Brings it when it is due and takes it away. Gives when it wants to be asked again.
pub fn beat(doc: &mut Document, nova: &Nova, thing: ThingId) -> Option<f64> {
    let it = nova.see::<Rests>();
    if it.on != Some(thing) || it.hushed {
        return None;
    }
    let goes = it.left.map(|left| left + LEAVES);
    if goes.is_some_and(|at| nova.clock + 0.001 >= at) || doc.get_element_by_id(&line(thing)).is_none() {
        soon(doc, |n| *n.my::<Rests>() = Rests::default());
        return None;
    }
    if it.said {
        // Who begins to write is done with it.
        if nova.typed >= it.due {
            soon(doc, move |n| hush(n, thing));
        }
        return goes;
    }
    let due = it.due.max(nova.typed + WRITES);
    if nova.clock + 0.001 < due {
        return Some(due);
    }
    let lies = doc.top_layer().is_some();
    soon(doc, move |n| {
        if lies {
            return hush(n, thing);
        }
        let clock = n.clock;
        let it = n.my::<Rests>();
        (it.said, it.due) = (true, clock);
    });
    None
}

pub fn is_there(nova: &Nova, thing: ThingId) -> bool {
    let it = nova.see::<Rests>();
    it.said && it.on == Some(thing) && !nova.is_open_in_box(thing)
}

/// What the line says. The name of a step fades there as it does in the list.
pub fn says(nova: &Nova, thing: ThingId, it: &Doing) -> String {
    if it.says == it.steps[it.at].1 { glass::name(nova, thing, it, it.at) } else { it.says.clone() }
}

fn line(thing: ThingId) -> String {
    format!("doing-{thing}")
}

/// Whose sign stands at the end of a step: who works on it, when that is somebody else.
fn who(nova: &Nova, thing: ThingId, nth: usize) -> Option<String> {
    let step = nova.desk.plan(thing)?.real().nth(nth)?;
    match &step.by {
        By::Here => None,
        By::Helper(pick) => {
            let does = step.thing.and_then(|it| nova.desk.agent_and_model(it)).map(|it| it.0);
            does.or_else(|| Some(pick.as_ref()?.agent.clone())).filter(|it| !it.is_empty())
        }
    }
}

/// `ends`: something stands before the plan in its line, so that is at the end of it.
pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, it: &Doing, ends: bool) -> NodeId {
    let (steps, more) = it.near(LINES);
    let done = it.done();
    ui!(retain doc, at =>
        <div class="plan-near glass" class:at-end={ends} aria-hidden="true" exit={ExitTransition::class("bye")} on:click={press(move |n| super::show(n, thing, line(thing)))}>
            if done > 0 { <div>{|doc: &mut Document, at| glass::done(doc, at, done)}</div> }
            for i in steps.iter().copied(), key = i {
                <div class="plan-of-list" class:now={glass::is_now(nova, thing, it, i)}>
                    <span class="plan-tick">{|doc: &mut Document, at| glass::mark(doc, at, nova, thing, it, i)}</span>
                    <span class="fades">{glass::name(nova, thing, it, i)}</span>
                    if let Some(agent) = Some(i).filter(|_| it.page).and_then(|i| who(nova, thing, i)) { <span class="plan-by"><i:{marks::agent(&agent)}/></span> }
                </div>
            }
            if more > 0 { <div class="plan-of-list past"><span class="plan-tick"></span><span>{format!("{more} more")}</span></div> }
        </div>
    )
}
