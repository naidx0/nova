//! A plan that the agent has just written, at the box as a question is: what it is, its steps by their names, and Start.
//! Continuing the talk leaves one line. Dismissing either leaves the plan in the menu.

use std::collections::HashMap;

use nova_model::{Rev, ThingId, called, plain, plans::Plan};
use stencil_ui::{Document, Event, ExitTransition, Key, NodeId, ui};

use super::{beside, open, start, view};
use crate::news::News;
use crate::nova::Nova;
use crate::press::{focus, press};
use crate::start::Icon;

/// So many names are read at once.
const MOST: usize = 6;

const PIECE: &str = "dismissed-plans";

/// A decision about this version on this device. Never hide a newer offer or a running step.
#[derive(Default)]
pub struct Dismissed(HashMap<ThingId, Rev>);

impl Dismissed {
    pub fn knows(&mut self, kept: &[(String, Vec<u8>)]) {
        self.0 =
            kept.iter().find(|it| it.0 == PIECE).and_then(|it| serde_json::from_slice(&it.1).ok()).unwrap_or_default();
    }
}

fn dismiss(nova: &mut Nova, thing: ThingId, rev: Rev) {
    nova.my::<Dismissed>().0.insert(thing, rev);
    if let Ok(bytes) = serde_json::to_vec(&nova.see::<Dismissed>().0) {
        nova.keep(PIECE, Some(bytes));
    }
    nova.focus_box();
}

/// The talk draws the box, and has to hear that one was put off.
pub fn changed(news: &News) -> bool {
    news.own::<Dismissed>()
}

pub fn offered(nova: &Nova, it: &Plan) -> bool {
    nova.see::<Dismissed>().0.get(&it.thing) != Some(&it.rev) && !beside(nova, it.thing)
}

/// It stands at the box now.
pub fn stands(nova: &Nova, thing: ThingId) -> Option<&Plan> {
    nova.desk.plan_comes(thing).filter(|it| offered(nova, it))
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, it: &Plan) -> NodeId {
    let thing = it.thing;
    let all = it.real().count();
    let more = if all > MOST + 1 { all - MOST } else { 0 };
    let title = if it.title.is_empty() { "A plan".into() } else { plain(&it.title) };
    ui!(retain doc, at =>
        <div class="question plan-comes" role="group" aria-label={format!("Plan: {title}")} exit={ExitTransition::class("question-goes")}><div class="question-in">
            <div class="question-words scrolls">
                <p class="asked"><i class="plan-is" aria-hidden="true"><i:{Icon::Goal}/></i><span class="fades" title={title.clone()}>{&title}</span></p>
                <ol class="plan-names">
                    for (nth, step) in it.real().take(all - more).enumerate(), key = step.id {
                        <li><span class="pl-sign">{|doc: &mut Document, at| view::sign(doc, at, nova, thing, step, nth + 1)}</span><span class="fades">{called(&step.words)}</span></li>
                    }
                    if more > 0 { <li class="plan-more"><span class="pl-sign"></span><span>{format!("{more} more")}</span></li> }
                </ol>
            </div>
            <div class="question-answers">{|doc: &mut Document, at| actions(doc, at, it, true)}</div>
        </div></div>
    )
}

pub fn actions(doc: &mut Document, at: NodeId, it: &Plan, full: bool) -> NodeId {
    let (thing, rev) = (it.thing, it.rev);
    ui!(retain doc, at =>
        <div class={if full { "answers line plan-starts" } else { "plan-starts" }} on:keydown={move |doc: &mut Document, ev: &mut Event| leave(doc, ev, thing)}>
            <button id={start_id(thing)} class="act main" class:pill={full} on:click={press(move |n| {
                if n.desk.plan(thing).is_some_and(|p| p.rev == rev && p.waits() && offered(n, p)) {
                    start(n, thing, rev);
                    n.focus_box();
                }
            })}>"Start"</button>
            if full { <button id={format!("change-{thing}")} class="act bare" on:click={press(move |n| open(n, thing))}>"Change"</button> }
            <button id={format!("dismiss-{thing}")} class="act bare" on:click={press(move |n| dismiss(n, thing, rev))}>"Dismiss"</button>
        </div>
    )
}

/// Out of the empty box Tab comes to Start. Behind the last one it goes on past the box, or one would go round here for ever.
fn leave(doc: &mut Document, ev: &mut Event, thing: ThingId) {
    let alone = !ev.mods.shift && !ev.mods.alt && !ev.mods.primary && !ev.mods.secondary;
    if ev.key == Some(Key::Tab)
        && alone
        && doc.tab_stops(ev.current).last().copied() == doc.focused()
        && focus(doc, &format!("plus-{thing}"))
    {
        ev.prevent();
    }
}

pub fn start_id(thing: ThingId) -> String {
    format!("start-{thing}")
}
