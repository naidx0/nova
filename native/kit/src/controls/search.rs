//! A search field that filters the list under it. One field per list, kept by its name, so the words outlive a redraw;
//! typing redraws the window and the list reads the words back with [`search_query`]. The look is COMPONENTS E's text
//! input: 30 tall, a search glyph at inset 12, one hairline.

use std::collections::HashMap;

use gpui::{div, App, AppContext, Div, Entity, Global, InteractiveElement, ParentElement, SharedString, Styled};

use super::TextField;
use crate::icons::icon;
use crate::typeface::Role;
use crate::units::{hair, radius};
use crate::{u, ActiveTheme};

#[derive(Default)]
struct Fields(HashMap<&'static str, Entity<TextField>>);
impl Global for Fields {}

thread_local! {
    /// Words a scene wants in a field the next time it is drawn ([`search_stage`]).
    static STAGED: std::cell::RefCell<HashMap<&'static str, String>> = std::cell::RefCell::new(HashMap::new());
}

/// For a scene: the field under `name` holds `text` from its next draw, as if it had been typed.
pub fn search_stage(name: &'static str, text: &str) {
    STAGED.with(|s| s.borrow_mut().insert(name, text.to_string()));
}

/// The field kept under `name`, made on first use. A placeholder that changed (a count in it) is shown as it is now.
pub fn search_field(name: &'static str, placeholder: impl Into<SharedString>, cx: &mut App) -> Entity<TextField> {
    let placeholder: SharedString = placeholder.into();
    let staged = STAGED.with(|s| s.borrow_mut().remove(name));
    let f = match cx.try_global::<Fields>().and_then(|f| f.0.get(name).cloned()) {
        Some(f) => {
            if f.read(cx).placeholder() != placeholder.as_ref() {
                f.update(cx, |f, cx| f.set_placeholder(placeholder, cx));
            }
            f
        }
        None => {
            let f = cx.new(|cx| {
                let mut f = TextField::new(placeholder, Role::SECONDARY, cx).pill();
                f.on_change(|_, _, cx| cx.refresh_windows());
                f
            });
            cx.default_global::<Fields>().0.insert(name, f.clone());
            f
        }
    };
    if let Some(text) = staged {
        f.update(cx, |f, cx| f.set_text(text, cx));
    }
    f
}

/// What is typed under `name`, trimmed and lower-cased: empty when nothing is, or the field was never drawn.
pub fn search_query(name: &'static str, cx: &App) -> String {
    cx.try_global::<Fields>().and_then(|f| f.0.get(name)).map(|f| f.read(cx).text().trim().to_lowercase()).unwrap_or_default()
}

/// Whether every word of `q` (as [`search_query`] gives it) is in one of `hay`, whatever the case. No words match all.
pub fn search_matches(q: &str, hay: &[&str]) -> bool {
    let hay: Vec<String> = hay.iter().map(|h| h.to_lowercase()).collect();
    q.split_whitespace().all(|w| hay.iter().any(|h| h.contains(w)))
}

/// The field under `name` in its box (`search-<name>`).
pub fn search_input(name: &'static str, placeholder: impl Into<SharedString>, cx: &mut App) -> Div {
    let f = search_field(name, placeholder, cx);
    let t = cx.theme();
    div()
        .debug_selector(move || format!("search-{name}"))
        .h(u(30.))
        .pl(u(12.))
        .pr(u(12.))
        .gap(u(8.))
        .flex()
        .items_center()
        .rounded(u(radius::INPUT))
        .bg(t.input_bg)
        .border(hair(0.5))
        .border_color(t.border_input)
        .child(icon("search", 12., t.text3))
        .child(div().flex_1().min_w_0().child(f))
}

#[cfg(test)]
mod tests {
    use super::search_matches;

    #[test]
    fn every_word_must_be_somewhere_and_case_does_not_count() {
        assert!(search_matches("", &["Launch brief"]), "no words: everything");
        assert!(search_matches("launch", &["Launch brief", "# site-launch"]));
        assert!(search_matches("brief site", &["Launch brief", "# site-launch"]), "words may be in different columns");
        assert!(!search_matches("brief deck", &["Launch brief", "# site-launch"]), "one word nowhere: no");
    }
}
