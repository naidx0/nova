//! A one-line query for the palette, search and model search. Text arrives through the platform's
//! input path ([`Query::insert`], from the overlay's text sink: key presses, IME commits, Unicode
//! input); [`Query::apply`] takes the editing keys. TODO: a movable caret (it sits at the end).

use gpui::{div, App, Div, Hsla, KeyDownEvent, ParentElement, SharedString, Styled};

use crate::typeface::{label, Role};
use crate::units::{sp_1, u};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub text: String,
}

impl Query {
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into() }
    }

    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
    }

    /// Typed text (from the text sink): appended, line breaks dropped.
    pub fn insert(&mut self, text: &str) -> bool {
        let line: String = text.chars().filter(|c| !c.is_control()).collect();
        self.text.push_str(&line);
        !line.is_empty()
    }

    /// Applies one editing key. Backspace deletes a character, with the word modifier (ctrl on
    /// Windows, alt on macOS) a word, with the command modifier everything; the paste shortcut
    /// appends the clipboard's first line. Typed characters come through [`Query::insert`].
    /// Returns true when the text changed.
    pub fn apply(&mut self, ev: &KeyDownEvent, cx: &App) -> bool {
        let k = &ev.keystroke;
        let m = &k.modifiers;
        // The OS the app runs on, so a test can drive either platform's keys on any host.
        let mac = cx.platform_info().is_mac();
        if k.key == "backspace" {
            if self.text.is_empty() {
                return false;
            }
            if m.platform || (mac && m.control) {
                self.text.clear();
            } else if m.alt || (!mac && m.control) {
                let trimmed = self.text.trim_end().len();
                let cut = self.text[..trimmed].rfind(char::is_whitespace).map_or(0, |i| i + 1);
                self.text.truncate(cut);
            } else {
                self.text.pop();
            }
            return true;
        }
        if k.key == "v" && m.secondary(cx) {
            let pasted = cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default();
            let line = pasted.lines().next().unwrap_or("").to_string();
            self.text.push_str(&line);
            return !line.is_empty();
        }
        false
    }
}

/// The query line: text in `role` (placeholder in text-3 when empty) and a 1 px caret as tall as
/// the role's line box plus 2 (006: 16 tall for 15 px text, text-1).
pub fn query_line(q: &Query, placeholder: impl Into<SharedString>, role: Role, text: Hsla, muted: Hsla, caret: bool) -> Div {
    let caret_h = role.size.ceil() + 1.0;
    let mut row = div().flex().items_center();
    if q.text.is_empty() {
        if caret {
            row = row.child(div().flex_none().w(u(1.)).h(u(caret_h)).bg(text));
        }
        let ph: SharedString = placeholder.into();
        if !ph.is_empty() {
            row = row.child(label(ph, role, muted).ml(u(if caret { sp_1 } else { 0. })));
        }
        return row;
    }
    row = row.child(label(q.text.clone(), role, text));
    if caret {
        row = row.child(div().flex_none().ml(u(sp_1)).w(u(1.)).h(u(caret_h)).bg(text));
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Keystroke, OperatingSystem, TestAppContext};

    fn key(s: &'static str) -> KeyDownEvent {
        KeyDownEvent { keystroke: Keystroke::parse(s).unwrap().with_simulated_ime(), is_held: false, prefer_character_input: false }
    }

    #[gpui::test]
    fn typing_and_deleting(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let mut q = Query::default();
            for k in ["p", "r", "i", "c", "e"] {
                assert!(!q.apply(&key(k), cx), "typing comes through insert, not key presses");
            }
            assert!(q.insert("plan") && q.insert(" ") && q.insert("x"));
            assert!(!q.insert("\n"), "line breaks are dropped");
            assert_eq!(q.text, "plan x");
            assert!(q.apply(&key("backspace"), cx));
            assert_eq!(q.text, "plan ");
            let word = crate::platform::edit_keys_for(cx).delete_word_left;
            assert!(q.apply(&key(word), cx));
            assert_eq!(q.text, "");
            assert!(!q.apply(&key("backspace"), cx), "nothing left to delete");
        });
    }

    /// Both tables on any host: the word key deletes a word, Cmd+Backspace (macOS) the whole line.
    #[gpui::test]
    fn word_and_line_deletes_per_platform(cx: &mut TestAppContext) {
        for os in [OperatingSystem::Windows, OperatingSystem::Mac] {
            let mut info = cx.update(|cx| cx.platform_info());
            info.os = os;
            cx.set_platform_info(info);
            cx.update(|cx| {
                let mut q = Query::new("plan the week");
                assert!(q.apply(&key(crate::platform::edit_keys(os == OperatingSystem::Mac).delete_word_left), cx));
                assert_eq!(q.text, "plan the ", "{os:?} word delete");
                if os == OperatingSystem::Mac {
                    assert!(q.apply(&key("cmd-backspace"), cx));
                    assert_eq!(q.text, "", "Cmd+Backspace clears the line");
                }
            });
        }
    }

    #[gpui::test]
    fn chords_do_not_type(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let mut q = Query::new("a");
            assert!(!q.apply(&key("ctrl-k"), cx), "a shortcut is not text");
            assert!(!q.apply(&key("escape"), cx));
            assert!(!q.apply(&key("down"), cx));
            assert_eq!(q.text, "a");
        });
    }
}
