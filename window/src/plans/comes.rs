//! A plan that the agent has just written, at the box as a question is: what it is, its steps by their names, and Start.
//! Continuing the talk leaves one line. Dismissing either leaves the way to its page there, until it is started.

use std::collections::{HashMap, HashSet};

use nova_desk::AtBox;
use nova_model::{Rev, ThingId, called, plain, plans::Plan};
use stencil_ui::input::FieldIdentity;
use stencil_ui::{Document, Event, ExitTransition, Key, NodeId, ui};

use super::{beside, open, start, view};
use crate::news::News;
use crate::nova::{Nova, box_id};
use crate::press::{focus, press};
use crate::talk;

/// So many names are read at once.
const MOST: usize = 6;

const PIECE: &str = "dismissed-plans";

/// What was put away is kept with the session, for every window. Here is only what its computer does not know: from before
/// 0.0.12, or because that one is from before. Never hide a newer offer or a running step.
#[derive(Default)]
pub struct Dismissed {
    only_here: HashMap<ThingId, Rev>,
    /// Their computers were told in this run.
    told: HashSet<ThingId>,
}

impl Dismissed {
    pub fn knows(&mut self, kept: &[(String, Vec<u8>)]) {
        self.only_here =
            kept.iter().find(|it| it.0 == PIECE).and_then(|it| serde_json::from_slice(&it.1).ok()).unwrap_or_default();
    }
}

fn keep(nova: &Nova) {
    let all = &nova.see::<Dismissed>().only_here;
    nova.keep(PIECE, if all.is_empty() { None } else { serde_json::to_vec(all).ok() });
}

fn dismiss(nova: &mut Nova, thing: ThingId, rev: Rev) {
    // Only what was read is put away.
    if nova.desk.plan(thing).is_none_or(|it| it.rev != rev) {
        return;
    }
    let Some(version) = nova.act(|d| d.put_plan_off(thing)) else { return };
    nova.tell_with("The plan stays over the box", nova_desk::words::UNDO, move |n| {
        if n.see::<Dismissed>().only_here.contains_key(&thing) {
            n.my::<Dismissed>().only_here.remove(&thing);
            keep(n);
        }
        n.act(|d| d.plan_back(thing, version));
        n.focus_box();
    });
    nova.focus_box();
}

/// Before each picture. Each computer hears once what was put away here before it could keep that, and what it cannot keep
/// stays here.
pub fn turn(nova: &mut Nova) {
    let back = nova.act(|d| d.take_off_only_here());
    let it = nova.see::<Dismissed>();
    let plan = |thing| nova.desk.plan(thing).filter(|_| !nova.desk.is_guest(thing));
    let known = it.only_here.iter().filter(|(thing, _)| !it.told.contains(*thing));
    // One that this window has not heard of yet is waited for.
    let known = known.filter_map(|(thing, rev)| {
        let now = plan(*thing)?.rev;
        (now >= *rev).then_some((*thing, now == *rev))
    });
    let known: Vec<_> = known.collect();
    if back.is_empty() && known.is_empty() {
        return;
    }
    for (thing, _) in &known {
        nova.my::<Dismissed>().only_here.remove(thing);
    }
    // A newer one is offered.
    for (thing, _) in known.into_iter().filter(|it| it.1) {
        nova.my::<Dismissed>().told.insert(thing);
        nova.act(|d| d.put_plan_off(thing));
    }
    for (thing, rev) in back {
        let it = nova.my::<Dismissed>();
        it.told.insert(thing);
        it.only_here.insert(thing, rev);
    }
    keep(nova);
}

/// The talk draws the box, and has to hear that one was put off, or that the pointer rests on its line.
pub fn changed(news: &News) -> bool {
    news.own::<Dismissed>() || news.own::<super::near::Rests>()
}

pub fn offered(nova: &Nova, it: &Plan) -> bool {
    !put_off(nova, it) && !beside(nova, it.thing)
}

/// The person put it away. It waits on its page, and the line over the box leads there.
pub fn put_off(nova: &Nova, it: &Plan) -> bool {
    nova.see::<Dismissed>().only_here.get(&it.thing) == Some(&it.rev) || nova.desk.is_put_off(it)
}

/// The way to one that was put away. Its name is for who asks.
pub fn way(doc: &mut Document, at: NodeId, it: &Plan, id: String) -> NodeId {
    let thing = it.thing;
    let title = named(it);
    ui!(retain doc, at =>
        <button id={id} class="step-now plan-off" title={title.clone()} aria-label={format!("Open the plan: {title}")} on:click={press(move |n| open(n, thing))}>
            {|doc: &mut Document, at| super::strokes::draw(doc, at, &it.real().map(nova_desk::far).collect::<Vec<_>>())}<span class="fades">"Plan"</span>
        </button>
    )
}

fn is_aside(nova: &Nova, it: &Plan) -> bool {
    nova.desk.is_put_aside(it.thing, AtBox::Plan(it.version()))
}

/// It stands at the box now.
pub fn stands(nova: &Nova, thing: ThingId) -> Option<&Plan> {
    nova.desk.plan_comes(thing).filter(|it| offered(nova, it) && !is_aside(nova, it))
}

/// It waits there, and was put aside as it is now.
pub fn aside(nova: &Nova, thing: ThingId) -> Option<&Plan> {
    nova.desk.plan_comes(thing).filter(|it| offered(nova, it) && is_aside(nova, it))
}

pub fn named(it: &Plan) -> String {
    if it.title.is_empty() { "A plan".into() } else { plain(&it.title) }
}

/// `beside`: so much else was put aside at this box.
pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, it: &Plan, beside: usize) -> NodeId {
    let thing = it.thing;
    let all = it.real().count();
    let more = if all > MOST + 1 { all - MOST } else { 0 };
    let title = named(it);
    ui!(retain doc, at =>
        <div class="question plan-comes" role="group" aria-label={format!("Plan: {title}")} exit={ExitTransition::class("question-goes")} on:keydown={move |doc: &mut Document, ev: &mut Event| talk::aside::keys(doc, ev, thing)}><div class="question-in">
            <div class="question-words scrolls">
                <p class="asked"><span class="plan-is">{|doc: &mut Document, at| super::strokes::draw(doc, at, &it.real().map(nova_desk::far).collect::<Vec<_>>())}</span><span class="fades" title={title.clone()}>{&title}</span>
                    if beside > 0 { <span class="question-more">{format!("{beside} more")}</span> }</p>
                if !it.why.is_empty() { <p class="plan-why" title={plain(&it.why)}>{plain(&it.why)}</p> }
                <ol class="plan-names">
                    for (nth, step) in it.real().take(all - more).enumerate(), key = step.id {
                        <li><span class="pl-sign">{|doc: &mut Document, at| view::sign(doc, at, nova, thing, step, nth + 1)}</span><button class="act bare" tabindex="-1" title="Say something about this step" aria-label={format!("Step {}: {}", nth + 1, called(&step.words))}
                            on:click={press(move |n| say_about(n, thing, nth + 1))}><span class="fades">{called(&step.words)}</span></button></li>
                    }
                    if more > 0 { <li class="plan-more"><span class="pl-sign"></span><span>{format!("{more} more")}</span></li> }
                </ol>
            </div>
            {|doc: &mut Document, at| talk::aside::button(doc, at, move |doc, _| talk::aside::puts(doc, thing))}
            <div class="question-answers">{|doc: &mut Document, at| actions(doc, at, it, true)}</div>
        </div></div>
    )
}

/// What the person says about this step goes into the box, each on a line of its own. With the keys one writes it there.
fn say_about(nova: &mut Nova, thing: ThingId, nth: usize) {
    let (begins, text) = (format!("Step {nth}:"), nova.desk.paper(thing).text.to_owned());
    if !text.lines().any(|it| it.starts_with(&begins)) {
        let mut all: Vec<&str> = text.trim_end().lines().collect();
        // One that was pressed before and of which nothing was said.
        let empty = |it: &&str| {
            it.strip_prefix("Step ")
                .and_then(|it| it.trim_end().strip_suffix(':'))
                .is_some_and(|it| it.parse::<usize>().is_ok())
        };
        if all.last().is_some_and(empty) {
            all.pop();
        }
        let before = all.join("\n");
        let all = if before.is_empty() { format!("{begins} ") } else { format!("{before}\n{begins} ") };
        nova.act(|d| d.typed(thing, &all));
        // The desk draws no box anew for words that change in it.
        nova.later(move |doc, _| {
            if let Some(field) = doc.get_element_by_id(&box_id(thing)) {
                doc.sync_input_value(field, FieldIdentity::Stable, &all);
                let end = all.chars().count();
                doc.select_input_range(field, end, end);
            }
        });
    }
    nova.focus_box();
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
