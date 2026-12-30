//! What Nova does now, in its own talk: a bubble where its answer will stand, with the light of a talk over its words.

use stencil_ui::{Document, ExitTransition, NodeId, TimerId, ui};

use crate::{clock, glide, signs};

/// Words are said once they have stood for this long, in milliseconds. What is over sooner would only flicker.
const HOLDS: f64 = 400.0;
/// But where one short step follows the other, what is no longer so stands for this long at the most.
const MOST: f64 = 1200.0;

#[derive(Default)]
struct Says {
    /// What it does now. No words: it types. None: there is no bubble.
    now: Option<String>,
    shown: Option<String>,
    /// Since when it does something else than what is shown, and what will say so.
    waits: Option<(f64, TimerId)>,
}

pub fn draw(doc: &mut Document, parent: NodeId, now: Option<String>) -> NodeId {
    let at = ui!(retain doc, parent => <div></div>);
    let mut it = doc.take_state::<Says>(at).unwrap_or_default();
    if it.now != now {
        it.now = now;
        let waited = it.waits.take().map(|(since, timer)| {
            doc.cancel_timer_for(at, timer);
            since
        });
        // Its sign is there at once, and goes at once for the answer.
        if it.now.is_none() || it.shown.is_none() {
            it.shown = it.now.as_ref().map(|_| String::new());
            show(doc, at, it.shown.as_deref());
        }
        if it.shown != it.now {
            let since = waited.unwrap_or(doc.now);
            let left = HOLDS.min(since + MOST - doc.now).max(0.0);
            let timer = doc.after_for(at, left, move |doc| {
                let Some(it) = doc.state_mut::<Says>(at) else { return };
                it.waits = None;
                it.shown.clone_from(&it.now);
                let says = it.shown.clone();
                show(doc, at, says.as_deref());
            });
            it.waits = Some((since, timer));
        }
    }
    doc.set_state(at, it);
    at
}

fn show(doc: &mut Document, at: NodeId, says: Option<&str>) {
    let stood = |doc: &Document| doc.query_all_in(at, ".typing-row:not(.bye) .typing").ok()?.first().copied();
    let from = stood(doc).map(|it| glide::shown(doc, it, doc.box_size(it).w));
    let mut shining = None;
    ui!(retain doc, at =>
        <div>
            if let Some(says) = says {
                <div class="talk-row row-answer typing-row" exit={ExitTransition::class("bye")}><div class="bubbles" role="status" aria-label={if says.is_empty() { "Nova is writing" } else { says }}>
                    <div class="bubble typing">
                        {|doc: &mut Document, at| signs::writes(doc, at)}
                        <div class="typing-says">
                            for says in Some(says).filter(|it| !it.is_empty()), key = says.to_owned() {
                                <div class="typing-words" class:comes={from.is_some()} exit={ExitTransition::class("bye")}><span ref={&mut shining} class="talk-says fades">{says}</span></div>
                            }
                        </div>
                    </div>
                </div></div>
            }
        </div>
    );
    clock::shine(doc, shining, clock::Light::Words);
    if let Some((from, node)) = from.zip(stood(doc)).filter(|_| !doc.reduced_motion) {
        doc.rect(node);
        glide::ends(doc, node, [from, doc.box_size(node).w], glide::SLIDES);
    }
}
