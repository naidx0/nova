//! Typed text through the platform's text input path (interaction review 9): a control that keeps
//! its own text (the palette's query, the model search, the terminal) registers a sink while it has
//! focus, so characters from IME commits, the emoji panel and Unicode input (VK_PACKET) arrive as
//! well as ordinary key presses. Its key handlers then leave printable keys alone (they come here);
//! named keys and chords stay with the key handlers.
//!
//! IME composition is accepted on commit; the composing text itself is not drawn yet (TODO).

use std::ops::Range;
use std::rc::Rc;

use gpui::{canvas, App, Bounds, FocusHandle, InputHandler, IntoElement, KeyDownEvent, Pixels, Point, Styled, UTF16Selection, Window};

/// Gets each committed piece of text.
pub type OnText = Rc<dyn Fn(&str, &mut Window, &mut App)>;

struct Sink {
    on_text: OnText,
    bounds: Bounds<Pixels>,
}

impl InputHandler for Sink {
    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut App) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: 0..0, reversed: false })
    }
    fn marked_text_range(&mut self, _: &mut Window, _: &mut App) -> Option<Range<usize>> {
        None
    }
    fn text_for_range(&mut self, _: Range<usize>, _: &mut Option<Range<usize>>, _: &mut Window, _: &mut App) -> Option<String> {
        None
    }
    fn replace_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, window: &mut Window, cx: &mut App) {
        if !text.is_empty() && !text.chars().any(char::is_control) {
            (self.on_text)(text, window, cx);
        }
    }
    fn replace_and_mark_text_in_range(&mut self, _: Option<Range<usize>>, _: &str, _: Option<Range<usize>>, _: &mut Window, _: &mut App) {}
    fn unmark_text(&mut self, _: &mut Window, _: &mut App) {}
    fn bounds_for_range(&mut self, _: Range<usize>, _: &mut Window, _: &mut App) -> Option<Bounds<Pixels>> {
        Some(self.bounds)
    }
    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut App) -> Option<usize> {
        None
    }
}

/// An empty element covering its parent that hands text typed while `focus` is focused to
/// `on_text` (put it inside the control; the IME window opens at the control).
pub fn text_sink(focus: FocusHandle, on_text: OnText) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            if focus.is_focused(window) {
                window.handle_input(&focus, Sink { on_text: on_text.clone(), bounds }, cx);
            }
        },
    )
    .absolute()
    .size_full()
}

/// True for a key press the sink will receive as text (a printable key without Ctrl, Alt or Cmd):
/// key handlers leave these alone.
pub fn is_typing(ev: &KeyDownEvent) -> bool {
    let k = &ev.keystroke;
    let m = &k.modifiers;
    if m.control || m.platform || (m.alt && !cfg!(target_os = "macos")) {
        return false;
    }
    k.key_char.as_deref().is_some_and(|c| !c.is_empty() && !c.chars().any(char::is_control))
}
