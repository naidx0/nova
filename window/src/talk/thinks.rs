//! What the agent thinks now: at the end of its talk, where its words will stand, and three lines of it at the most. It is
//! there as long as nothing newer is. With the next step or word it rolls up into the line of its work, or into one line in
//! its place.

use nova_desk::{Part, RowId, Show, Thinks, words};
use nova_model::{ItemId, ThingId};
use stencil_ui::{Document, Event, ExitTransition, NodeId, input, ui};

use super::rows;
use crate::nova::{Nova, now};
use crate::press::hand;
use crate::start::Icon;

const LINES: f32 = 3.0 * 22.0;
/// When a long one was there at once, and how many milliseconds it is measured from then on.
struct Came(f64);
const SETTLES: f64 = 200.0;
/// One that is over sooner does not open, in milliseconds: it would only flicker.
const OPENS: f64 = 700.0;

/// Which one is the newest, and from when on it is there.
struct Newest(ItemId, f64);

/// Whether it is there by now. If not, `at` is drawn again when it is.
pub fn opens(doc: &mut Document, at: NodeId, thing: ThingId, it: &Thinks) -> bool {
    let from = match doc.state::<Newest>(at) {
        Some(had) if had.0 == it.id => had.1,
        _ => {
            // The clock of its computer may be another one than ours.
            let left = (OPENS - (now() - it.since) as f64).clamp(0.0, OPENS);
            doc.set_state(at, Newest(it.id, doc.now + left));
            if left > 0.0 {
                doc.after_for(at, left + 1.0, move |doc| hand(doc, move |n| n.changed(Show::Thinks(thing))));
            }
            doc.now + left
        }
    };
    doc.now >= from
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, it: &Thinks) -> NodeId {
    let id = RowId { item: it.id, part: Part::Item };
    ui!(retain doc, at =>
        <div class="talk-row thinks-row" exit={ExitTransition::class("bye")}><div class="thinks-now" class:open={it.open} role="button" aria-label="All of the thought" on:click={move |doc: &mut Document, _: &mut Event| {
            if input::selection_text(doc).is_empty() {
                hand(doc, move |n| {
                    n.act(|d| d.unfold(thing, id));
                    n.changed(Show::Thinks(thing));
                });
            }
        }}>
            <i:{Icon::Brain}/>
            <div class="thinks-clip">
                for it in [it], key = it.id {
                    <div class="thinks-words" exit={ExitTransition::class("bye")}>{|doc: &mut Document, at| {
                        let node = says(doc, at, nova, thing, it.text, it.live.then_some(it.id));
                        let has = doc.text_content(node).contains(char::is_alphanumeric);
                        doc.toggle_class(at, "has-words", has);
                        node
                    }}</div>
                }
            </div>
        </div></div>
    )
}

/// A thought as an answer is written, in its own size and grey.
pub fn says(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, text: &str, live: Option<ItemId>) -> NodeId {
    let text = words::citations(text, live.is_some());
    rows::write(doc, at, &nova.desk.by_name(thing, &text), live.map(|id| nova.flow.waits(id)), false)
}

/// It grows with its words and gets no lower for a shorter thought. Its newest lines are in sight. Whether it is there.
pub fn fit(doc: &mut Document, end: NodeId, part: f32) -> bool {
    let one = |doc: &Document, what| doc.query_all_in(end, what).ok().and_then(|it: Vec<_>| it.first().copied());
    let [Some(place), Some(clip), Some(words)] =
        [".thinks-now", ".thinks-clip", ".thinks-words:not(.bye)"].map(|it| one(doc, it))
    else {
        return false;
    };
    let whole = doc.rect(words).raw().h / part;
    // It opens with the first word that one can read: blanks and marks have a height, too, and its sign stood there alone.
    let has = doc.has_class(words, "has-words");
    doc.toggle_class(place, "has-words", has);
    let was = doc.state::<f32>(clip).copied();
    let high = if !has {
        0.0
    } else if doc.has_class(place, "open") {
        whole
    } else {
        whole.max(was.unwrap_or(0.0)).min(LINES)
    };
    if was != Some(high) {
        doc.set_state(clip, high);
        doc.style(clip).var("--high", &format!("{high}px"));
    }
    let up = (whole - high).max(0.0);
    if doc.state::<f32>(words) != Some(&up) {
        // What was long when it came stands at its end at once, and so does what grew while nobody looked. Right after that the
        // lines that come in sight are measured, and it does not slide for them either.
        let near = doc.state::<f32>(words).is_some_and(|was| (up - was).abs() <= LINES);
        if !near {
            doc.set_state(words, Came(doc.now));
        }
        let on = near && doc.state::<Came>(words).is_none_or(|it| doc.now - it.0 > SETTLES);
        doc.toggle_class(words, "thinks-on", on);
        doc.set_state(words, up);
        doc.style(words).var("--up", &format!("{}px", -up));
        doc.toggle_class(clip, "goes-up", up > 0.0);
    }
    true
}
