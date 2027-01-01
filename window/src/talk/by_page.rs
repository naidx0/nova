//! Page Up, Page Down, Space, Home and End in a talk, and how a jump to a place in it comes there. Neither the kit nor a box
//! takes the keys to what lies above it.

use std::rc::Rc;

use nova_desk::RowId;
use stencil_ui::gfx::Vec2;
use stencil_ui::input::ScrollBehavior;
use stencil_ui::{Document, Event, Key, NodeId};

use super::Eye;
use crate::press::{drawn, drawn_in};

/// So much of what one sees goes by with a page. The last lines of one are the first of the next.
const PAGE: f32 = 0.85;

/// Where a glide goes. How high the rows on its way are is known only when they are there, and with that its end moves.
#[derive(Clone, Copy)]
pub(super) enum Heads {
    Top,
    /// To this row, and so far below where it begins.
    Row(RowId, f32),
}

/// At what scrolls: where one looks in this talk.
struct Looks(Rc<Eye>);

pub(super) fn listen(doc: &mut Document, scroll: NodeId, eye: Rc<Eye>) {
    doc.set_state(scroll, Looks(eye));
}

/// For tests: whether the talk goes on with its end for who looks here.
#[cfg(test)]
pub(super) fn follows(doc: &Document, scroll: NodeId) -> bool {
    doc.state::<Looks>(scroll).is_some_and(|it| it.0.follows.get())
}

/// To the end, and with it as it grows.
pub(super) fn to_end(doc: &mut Document, eye: &Eye) {
    eye.follows.set(true);
    eye.clear_box.set(true);
    eye.opened.set(None);
    eye.heads.set(None);
    doc.wake_at(doc.now);
}

/// It stands where it should, and came from there: one sees it come. From further away than a page only the last page of the
/// way is seen, as on the way to the end. All that lies between would only flicker, and each row of it would be built for that.
pub(super) fn comes(doc: &mut Document, scroll: NodeId, from: f32) {
    let (to, high) = (doc.node(scroll).scroll.y, doc.rect(scroll).raw().h);
    if crate::pace::at_once(doc) || (from - to).abs() < 0.5 {
        return;
    }
    doc.set_scroll(scroll, 0.0, to + (from - to).clamp(-high, high));
    doc.scroll_to(scroll, 0.0, to, ScrollBehavior::Smooth);
}

/// With each picture on the way: it ends where that row is now, and never over the first one. `top`: where a row begins.
pub(super) fn holds(
    doc: &mut Document,
    scroll: NodeId,
    eye: &Eye,
    top: impl Fn(&Document, Option<RowId>) -> Option<f32>,
) {
    let Some(to) = doc.scroll_target(scroll) else { return eye.heads.set(None) };
    let ends = match eye.heads.get() {
        Some(Heads::Top) => {
            // Older ones may come before it, and one does not go on to those.
            let first = top(doc, None).zip(eye.first.get());
            eye.heads.set(first.map(|(top, id)| Heads::Row(id, -top)));
            0.0
        }
        Some(Heads::Row(id, below)) => top(doc, Some(id)).map_or(to.y, |it| it + below),
        None => to.y,
    };
    let ends = ends.clamp(0.0, doc.max_scroll(scroll).y);
    if (ends - to.y).abs() > 0.5 {
        doc.shift_scroll_ends(scroll, Vec2::ZERO, Vec2::new(0.0, ends - to.y));
    }
}

/// Whether the talk in front took this key.
pub fn key(doc: &mut Document, ev: &Event) -> bool {
    let Some(key @ (Key::PageUp | Key::PageDown | Key::Home | Key::End | Key::Space)) = ev.key else { return false };
    let space = key == Key::Space;
    if ev.is_prevented() || ev.mods.primary || ev.mods.secondary || ev.mods.alt || ev.mods.shift && !space {
        return false;
    }
    let Some(talk) = drawn(doc, ".pane.on .talk") else { return false };
    if let Some(at) = doc.focused() {
        // A box that scrolls itself needs them, and Home and End are those of a line that is not empty.
        let writes = doc.matches(at, "textarea, input");
        let line = matches!(key, Key::Home | Key::End) && !doc.node(at).input().value().is_empty();
        // Space presses what has the keyboard, and writes in a box.
        let own = space && at != talk || writes && (line || doc.max_scroll(at).y > 0.5);
        if own || !doc.inclusive_ancestors(at).any(|it| it == talk) {
            return false;
        }
    }
    let Some(scroll) = drawn_in(doc, talk, ".talk-scroll") else { return false };
    let Some(eye) = doc.state::<Looks>(scroll).map(|it| Rc::clone(&it.0)) else { return false };
    let dock = drawn_in(doc, talk, ".dock").map_or(0.0, |it| doc.rect(it).raw().h);
    let page = (doc.rect(scroll).raw().h - dock).max(0.0) * PAGE;
    // Pressed again while it still goes, it goes on from where that ends.
    let from = doc.scroll_target(scroll).unwrap_or(doc.node(scroll).scroll).y;
    match key {
        Key::End => to_end(doc, &eye),
        Key::Home => {
            let from = doc.node(scroll).scroll.y;
            eye.follows.set(false);
            doc.scroll_to(scroll, 0.0, 0.0, ScrollBehavior::Instant);
            comes(doc, scroll, from);
            eye.heads.set(Some(Heads::Top));
        }
        _ => {
            let by = if key == Key::PageUp || space && ev.mods.shift { -page } else { page };
            let way = if crate::pace::at_once(doc) { ScrollBehavior::Instant } else { ScrollBehavior::Smooth };
            eye.heads.set(None);
            doc.scroll_to(scroll, 0.0, from + by, way);
        }
    }
    true
}
