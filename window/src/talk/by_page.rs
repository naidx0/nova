//! Page Up, Page Down, Home and End in a talk. Neither the kit nor a box takes them to what lies above it.

use std::rc::Rc;

use stencil_ui::input::ScrollBehavior;
use stencil_ui::{Document, Event, Key, NodeId};

use super::Eye;
use crate::press::{drawn, drawn_in};

/// So much of what one sees goes by with a page. The last lines of one are the first of the next.
const PAGE: f32 = 0.85;

/// At what scrolls: where one looks in this talk.
struct Looks(Rc<Eye>);

pub(super) fn listen(doc: &mut Document, scroll: NodeId, eye: Rc<Eye>) {
    doc.set_state(scroll, Looks(eye));
}

/// To the end, and with it as it grows.
pub(super) fn to_end(doc: &mut Document, eye: &Eye) {
    eye.follows.set(true);
    eye.clear_box.set(true);
    eye.opened.set(None);
    doc.wake_at(doc.now);
}

/// Whether the talk in front took this key.
pub fn key(doc: &mut Document, ev: &Event) -> bool {
    let Some(key @ (Key::PageUp | Key::PageDown | Key::Home | Key::End)) = ev.key else { return false };
    if ev.mods.primary || ev.mods.secondary || ev.mods.alt || ev.mods.shift {
        return false;
    }
    let Some(talk) = drawn(doc, ".pane.on .talk") else { return false };
    if let Some(at) = doc.focused() {
        // A box that scrolls itself needs them, and Home and End are those of a line that is not empty.
        let writes = doc.matches(at, "textarea, input");
        let line = matches!(key, Key::Home | Key::End) && !doc.node(at).input().value().is_empty();
        if !doc.inclusive_ancestors(at).any(|it| it == talk) || writes && (line || doc.max_scroll(at).y > 0.5) {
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
        // All that lies between would go by.
        Key::Home => doc.scroll_to(scroll, 0.0, 0.0, ScrollBehavior::Instant),
        _ => {
            let by = if key == Key::PageUp { -page } else { page };
            let way = if doc.reduced_motion { ScrollBehavior::Instant } else { ScrollBehavior::Smooth };
            doc.scroll_to(scroll, 0.0, from + by, way);
        }
    }
    true
}
