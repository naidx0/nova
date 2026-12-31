//! Every number that changes because something happened, while somebody looks at it, in one way, that of the numbers under the window: the digit that
//! changes goes up when the number grows and down when it falls. The others stand still, and nothing beside them moves. Each
//! number is a box of its own, so that one as wide as before is drawn without a new layout.
//! What goes on by itself, a time, never rolls: see `clock`.
use stencil_effects::{glyph::DocumentGlyphEffects, props};
use stencil_ui::{
    Document, NodeId,
    anim::{AnimId, Keyframe, Timing},
    css::{Property, TimingFunction, Value},
    ui,
};

#[cfg(test)]
mod tests;

/// So long a digit is on its way.
pub const ROLLS: f64 = 210.0;

struct Move(AnimId);

/// Until then a number is on its way.
struct Rolls(f64);

/// Whether a number is on its way now. The kit gives each picture its own pace, which would be 30 a second for this.
pub fn rolling(doc: &Document) -> bool {
    doc.state::<Rolls>(doc.root()).is_some_and(|it| doc.now < it.0)
}

pub fn draw(doc: &mut Document, at: NodeId, words: &str) -> NodeId {
    says(doc, at, words, true, room(words))
}

/// Where it stands in a sentence or has a place of its own: no more room than it needs.
pub fn bare(doc: &mut Document, at: NodeId, words: &str) -> NodeId {
    says(doc, at, words, true, "0")
}

/// A roll is many pictures, and a number that changes for ever would keep a window at work that nobody touches.
pub fn awake(doc: &mut Document, at: NodeId, words: &str) -> NodeId {
    let rests = crate::pace::rests(doc);
    says(doc, at, words, !rests, room(words))
}

fn room(words: &str) -> &'static str {
    match &parts(words)[..] {
        [(sign, _), ..] if !sign.is_empty() => "5ch",
        [_, (_, second), ..] if !second.is_empty() => "11ch",
        [_, ("%", _)] => "4.5ch",
        [_, (" GB", _)] => "7ch",
        _ => "3ch",
    }
}

fn says(doc: &mut Document, at: NodeId, words: &str, rolls: bool, room: &str) -> NodeId {
    let parts = parts(words);
    let label = ui!(retain doc, at =>
        <span class="digits rolling" style:--room={room}>
            for (i, (before, number)) in parts.iter().enumerate(), key = i {
                <span>{*before}if !number.is_empty() { <span class="rolling-value"></span> }</span>
            }
        </span>
    );
    let places: Vec<_> = doc
        .children(label)
        .iter()
        .filter_map(|&part| doc.children(part).iter().copied().find(|&it| doc.has_class(it, "rolling-value")))
        .collect();
    for (node, (_, number)) in places.into_iter().zip(parts) {
        change(doc, node, number, rolls);
    }
    label
}

/// Each number with what stands before it, and at the end what stands behind the last one.
fn parts(mut words: &str) -> Vec<(&str, &str)> {
    let mut all = vec![];
    while let Some(from) = words.find(|c: char| c.is_ascii_digit()) {
        let (before, rest) = words.split_at(from);
        // A point belongs to it only before another digit, and not at the end of a sentence.
        let end = rest
            .char_indices()
            .find(|&(i, c)| {
                !c.is_ascii_digit() && !(c == '.' && rest[i + 1..].starts_with(|c: char| c.is_ascii_digit()))
            })
            .map_or(rest.len(), |it| it.0);
        all.push((before, &rest[..end]));
        words = &rest[end..];
    }
    if !words.is_empty() || all.is_empty() {
        all.push((words, ""));
    }
    all
}

fn change(doc: &mut Document, node: NodeId, value: &str, rolls: bool) {
    let same = doc.text_content(node) == value;
    if same && !doc.glyph_effects_active(node) {
        return;
    }
    let seen = rolls
        && !crate::pace::at_once(doc)
        && !doc.occluded()
        && doc.visible(node)
        && doc.visible_part(node).is_some_and(|[a, b]| b > a)
        && !doc
            .inclusive_ancestors(node)
            .any(|id| doc.node(id).style().computed.number(Property::Opacity) == Some(0.0));
    if same && seen {
        return;
    }
    let was = doc.take_state::<Move>(node);
    if seen {
        doc.set_text(node, value);
    } else {
        doc.clear_glyph_effects(node);
        doc.commit_text(node, value);
    }
    if let Some(Move(id)) = was {
        doc.anim_cancel(id);
    }
    if seen && doc.glyph_effects_active(node) {
        let frames = [0.0, 1.0].map(|n| Keyframe::new().set(props::progress(), Value::Number(n)));
        let timing =
            Timing { duration: ROLLS, easing: TimingFunction::CubicBezier(0.23, 1.0, 0.32, 1.0), ..Timing::default() };
        let id = doc.animate(node, frames.into(), timing);
        doc.set_state(node, Move(id));
        let until = doc.now + ROLLS;
        doc.set_state(doc.root(), Rolls(until));
    }
}
