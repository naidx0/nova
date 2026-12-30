//! What the agent thinks now: at the end of its talk, where its words will stand. One place serves a whole stretch of thoughts and
//! steps: each thought comes from below, what is older goes up and out, and the place itself stands still. With the first word of
//! the answer it rolls up into the line of its work, or into one line in its place.

use nova_desk::{Now, Part, Piece, RowId, Show, Thinks, words};
use nova_model::{ItemId, ThingId};
use stencil_ui::{Document, Event, ExitTransition, NodeId, input, ui};

use super::rows;
use crate::nova::{Nova, now};
use crate::press::hand;

/// So high is a line of it, and so many of them stand there.
const LINE: f32 = 22.0;
const LINES: f32 = 5.0 * LINE;
/// Between two of them.
const APART: f32 = 6.0;
/// What stands in the place or can still be on its way out of it.
const PIECES: usize = 5;
/// When a long one was there at once, and how many milliseconds it is measured from then on.
struct Came(f64);
const SETTLES: f64 = 200.0;
/// One that is over sooner does not open, in milliseconds: it would only flicker.
const OPENS: f64 = 250.0;
/// So long after the last thought it closes.
const CLOSES: f64 = 2_000.0;

#[cfg(test)]
thread_local! { pub static WAY: std::cell::Cell<u8> = const { std::cell::Cell::new(1) }; }

fn way() -> u8 {
    #[cfg(test)]
    return WAY.get();
    #[cfg(not(test))]
    1
}

/// Which one is the newest, and from when on it is there.
struct Newest(ItemId, f64);
/// Which one is over, and until when it stands.
struct Over(ItemId, f64);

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
    if it.live || way() == 2 {
        return doc.now >= from;
    }
    let until = match doc.state::<Over>(at) {
        Some(had) if had.0 == it.id => had.1,
        _ => {
            doc.set_state(at, Over(it.id, doc.now + CLOSES));
            doc.after_for(at, CLOSES + 1.0, move |doc| hand(doc, move |n| n.changed(Show::Thinks(thing))));
            doc.now + CLOSES
        }
    };
    doc.now >= from && doc.now < until
}

/// All that stands there, the newest last.
pub fn pieces(nova: &Nova, thing: ThingId) -> Vec<Piece<'_>> {
    let mut all = nova.desk.pieces(thing, 4 * PIECES);
    if way() != 2 {
        all.retain(|it| matches!(it, Piece::Thought(_)));
    }
    let gone = all.len().saturating_sub(if way() == 2 { 8 } else { PIECES });
    all.split_off(gone)
}

/// Its sentences.
fn sentences(text: &str) -> Vec<&str> {
    let mut all = vec![];
    let mut from = 0;
    let at: Vec<_> = text.char_indices().collect();
    for w in at.windows(2) {
        if matches!(w[0].1, '.' | '?' | '!' | ':') && w[1].1.is_whitespace() {
            all.push(text[from..w[1].0].trim());
            from = w[1].0;
        }
    }
    all.push(text[from..].trim());
    all.retain(|it| !it.is_empty());
    all
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, it: &Thinks, all: &[Piece]) -> NodeId {
    let id = RowId { item: it.id, part: Part::Item };
    enum One<'a> {
        Words(ItemId, &'a str, bool),
        Step(&'a Now),
    }
    let mut each: Vec<((ItemId, usize), One)> = vec![];
    for piece in all {
        match piece {
            Piece::Thought(it) if way() == 3 => {
                for (n, says) in sentences(it.text).into_iter().enumerate() {
                    each.push(((it.id, n), One::Words(it.id, says, it.live)));
                }
            }
            Piece::Thought(it) => each.push(((it.id, 0), One::Words(it.id, it.text, it.live))),
            Piece::Step(it) => each.push(((it.id, 0), One::Step(it))),
        }
    }
    if way() == 3 {
        each = each.split_off(each.len().saturating_sub(4));
    }
    let newest = each.len().saturating_sub(1);
    ui!(retain doc, at =>
        <div class="talk-row thinks-row" exit={ExitTransition::class("bye")}><div class={format!("thinks-now way-{}", way())} class:open={it.open} role="button" aria-label="All of the thought" on:click={move |doc: &mut Document, _: &mut Event| {
            if input::selection_text(doc).is_empty() {
                hand(doc, move |n| {
                    n.act(|d| d.unfold(thing, id));
                    n.changed(Show::Thinks(thing));
                });
            }
        }}>
            <div class="thinks-clip"><div class="thinks-moves">
                for (n, (key, one)) in each.iter().enumerate(), key = *key {
                    <div class="thinks-words" class:newest={n == newest}><div class="thinks-in">{|doc: &mut Document, at| {
                        let node = match one {
                            One::Words(id, text, live) => says(doc, at, nova, thing, text, (*live && n == newest).then_some(*id)),
                            One::Step(it) => super::opened::one(doc, at, it, n == newest),
                        };
                        let has = doc.text_content(node).contains(char::is_alphanumeric);
                        doc.toggle_class(at, "has-words", has);
                        node
                    }}</div></div>
                }
            </div></div>
        </div></div>
    )
}

/// A thought as an answer is written, in its own size and grey.
pub fn says(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, text: &str, live: Option<ItemId>) -> NodeId {
    let text = words::citations(text, live.is_some());
    rows::write(doc, at, &nova.desk.by_name(thing, &text), live.map(|id| nova.flow.waits(id)), false)
}

/// Its place is as high as it will be from the first word on. What is in it goes up as it grows. Whether it is there.
pub fn fit(doc: &mut Document, end: NodeId, part: f32) -> bool {
    let all = |doc: &Document, what| doc.query_all_in(end, what).unwrap_or_default();
    let one = |doc: &Document, what| all(doc, what).first().copied();
    let [Some(place), Some(clip), Some(moves)] =
        [".thinks-now", ".thinks-clip", ".thinks-moves"].map(|it| one(doc, it))
    else {
        return false;
    };
    let each = all(doc, ".thinks-words");
    let highs: Vec<f32> = each.iter().map(|it| doc.rect(*it).raw().h / part).collect();
    let small = |n: usize| if way() == 3 && n + 1 < each.len() { 0.8 } else { 1.0 };
    let apart = if way() == 2 { 2.0 } else { APART };
    let gaps = each.len().saturating_sub(1) as f32 * apart;
    let whole = highs.iter().enumerate().map(|(n, it)| it * small(n)).sum::<f32>() + gaps;
    // Its place opens with the first word that one can see: blanks and marks have a height, too.
    let has = !all(doc, ".thinks-in.has-words").is_empty();
    doc.toggle_class(place, "has-words", has);
    let most = if way() == 2 { 6.0 * LINE } else { LINES };
    let high = if !has {
        0.0
    } else if doc.has_class(place, "open") {
        whole.max(most)
    } else {
        most
    };
    if doc.state::<f32>(clip) != Some(&high) {
        doc.set_state(clip, high);
        doc.style(clip).var("--high", &format!("{high}px"));
    }
    // The pieces hang at the lower edge of what moves, so the newest line always has the same light, and that stands higher as long
    // as there are few of them.
    let up = (high - whole).max(0.0);
    let settled = doc.state::<Came>(clip).map(|it| it.0);
    let came = settled.unwrap_or(doc.now);
    if settled.is_none() {
        doc.set_state(clip, Came(came));
    }
    let on = doc.now - came > SETTLES;
    let set = |doc: &mut Document, node: NodeId, to: f32, on: bool| {
        if doc.state::<f32>(node) != Some(&to) {
            doc.toggle_class(node, "thinks-on", on);
            doc.set_state(node, to);
            doc.style(node).var("--up", &format!("{to}px"));
        }
    };
    set(doc, moves, -up, on);
    let mut y = high;
    for (n, node) in each.iter().enumerate().rev() {
        y -= highs[n] * small(n);
        let new = doc.state::<f32>(*node).is_none();
        if new && on {
            doc.style(*node).var("--from", &format!("{}px", highs[n] * small(n) + apart));
            doc.add_class(*node, "comes");
        }
        set(doc, *node, y, on && !new);
        y -= apart;
    }
    true
}
