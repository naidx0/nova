//! What Nova does now, in its own talk: a bubble where its answer will stand, with the light of a talk over its words. While it waits
//! for its plan nothing moves in it, as in every other talk.

use nova_desk::Sign;
use nova_model::Ms;
use stencil_ui::{Document, ExitTransition, NodeId, TimerId, ui};

use crate::{clock, glide, marks, signs, start::Icon};

/// Words are said once they have stood for this long, in milliseconds. What is over sooner would only flicker.
const HOLDS: f64 = 400.0;
/// But where one short step follows the other, what is no longer so stands for this long, and then the next one is said.
const MOST: f64 = 1200.0;
/// Not one that began this moment, for the answer may be what comes next.
const LEAST: f64 = 80.0;

#[derive(Default)]
struct Says {
    /// What it does now. No words: it types. None: there is no bubble.
    now: Option<String>,
    shown: Option<String>,
    /// It waits until its plan opens: then, and how far the hours of the person are ahead.
    plan: Option<(Ms, Ms)>,
    /// Since when it does something else than what is shown, or works while there is no bubble, and what will say so.
    waits: Option<(f64, TimerId)>,
}

pub fn draw(doc: &mut Document, parent: NodeId, now: Option<String>, plan: Option<(Ms, Ms)>) -> NodeId {
    let at = ui!(retain doc, parent => <div></div>);
    let had = doc.take_state::<Says>(at);
    // Whoever opens the talk finds it there.
    let opens = had.is_none();
    let mut it = had.unwrap_or_default();
    it.plan = plan;
    if it.now != now {
        it.now = now;
        let waited = it.waits.take().map(|(since, timer)| {
            doc.cancel_timer_for(at, timer);
            since
        });
        // It goes at once for the answer.
        if it.now.is_none() || opens {
            it.shown.clone_from(&it.now);
            show(doc, at, it.shown.as_deref(), it.plan, false);
        }
        if it.shown != it.now {
            // Its room is made as soon as it works, so that the bubble moves nothing when it comes.
            if it.shown.is_none() && waited.is_none() {
                show(doc, at, None, None, true);
            }
            let since = waited.unwrap_or(doc.now);
            let gone = doc.now - since;
            // The bubble comes once Nova has worked for a while, with whatever it does then. Other words come once they last.
            let left = if it.shown.is_none() {
                HOLDS - gone
            } else {
                // Steps that are all shorter than that would put it off for ever.
                HOLDS.min((MOST - gone).max(LEAST)).min(MOST + LEAST - gone)
            };
            let timer = doc.after_for(at, left.max(0.0), move |doc| {
                let Some(it) = doc.state_mut::<Says>(at) else { return };
                it.waits = None;
                it.shown.clone_from(&it.now);
                let (says, plan) = (it.shown.clone(), it.plan);
                show(doc, at, says.as_deref(), plan, false);
            });
            it.waits = Some((since, timer));
        }
    }
    doc.set_state(at, it);
    at
}

fn show(doc: &mut Document, at: NodeId, says: Option<&str>, plan: Option<(Ms, Ms)>, room: bool) {
    let stood = |doc: &Document| doc.query_all_in(at, ".typing-row:not(.bye) .typing").ok()?.first().copied();
    let from = stood(doc).map(|it| glide::shown(doc, it, doc.box_size(it).w));
    // Words that go keep the end that they had, for their place is as wide as the next ones.
    if let Some(&goes) = doc.query_all_in(at, ".typing-words:not(.bye)").unwrap_or_default().first() {
        let wide = doc.box_size(goes).w / doc.current_zoom(goes);
        doc.style(goes).var("--wide", &format!("{wide}px"));
    }
    let mut shining = None;
    ui!(retain doc, at =>
        <div>
            if let Some(says) = says {
                <div class="talk-row row-answer typing-row" exit={ExitTransition::class("bye")}><div class="bubbles" role="status" aria-label={if says.is_empty() { "Nova is writing" } else { says }}>
                    <div class="bubble typing">
                        if plan.is_some() {
                            {|doc: &mut Document, at| marks::draw(doc, at, Sign::Limit, Icon::Limit)}
                        } else {
                            {|doc: &mut Document, at| signs::writes(doc, at)}
                        }
                        <div class="typing-says">
                            for says in Some(says).filter(|it| !it.is_empty()), key = says.to_owned() {
                                <div class="typing-words" class:comes={from.is_some()} exit={ExitTransition::class("bye")}>
                                    if let Some(plan) = plan {
                                        <span class="talk-says rests fades">{|doc: &mut Document, at| clock::plan_opens(doc, at, plan)}</span>
                                    } else {
                                        <span ref={&mut shining} class="talk-says fades">{says}</span>
                                    }
                                </div>
                            }
                        </div>
                    </div>
                </div></div>
            }
            if room { <div class="talk-row row-answer typing-room" aria-hidden="true"></div> }
        </div>
    );
    clock::shine(doc, shining, clock::Light::Words);
    if let Some((from, node)) = from.zip(stood(doc)).filter(|_| !crate::pace::at_once(doc)) {
        doc.rect(node);
        glide::ends(doc, node, [from, doc.box_size(node).w], glide::SLIDES);
    }
}
