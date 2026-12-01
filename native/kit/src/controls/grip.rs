//! Plan section 13, M3 (owner, Nov 20 2026: "everything in general should also be draggable, moveable ... make sure we
//! can communicate that clearly"): the grip a row that reorders shows under the pointer, the queue's six dots, so a drag
//! reads before it starts. Every list that reorders (the queue, the sidebar's rows, routines, the board's cards) draws
//! this one grip; the dragged row lifts and a line shows where it lands, as each list already did.

use gpui::{div, Div, InteractiveElement, ParentElement, SharedString, Styled};

use crate::icons::icon;
use crate::theme::Theme;
use crate::units::u;

/// The grip's glyph, the queue's.
pub const GRIP: f32 = 12.0;
/// Under this share of the row's hover the grip is not drawn at all: a row at rest has none.
const SHOWN: f32 = 0.01;

thread_local! {
    /// The `i-grips` stages: every grip drawn as its row hovered, to look at where each one sits.
    static ALL_SHOWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// For the `i-grips` stages only: draws every grip as if its row were under the pointer.
pub fn show_all_grips(on: bool) {
    ALL_SHOWN.with(|s| s.set(on));
}

/// The grip of a row hovered by `k` (0 at rest, 1 under the pointer): the six dots in the third ink, fading in and out
/// with the row's own hover; `None` at rest. `sel` names it.
pub fn grip(sel: impl Into<SharedString>, k: f32, t: &Theme) -> Option<Div> {
    let k = if ALL_SHOWN.with(|s| s.get()) { 1.0 } else { k };
    if k <= SHOWN {
        return None;
    }
    let sel: SharedString = sel.into();
    Some(div().debug_selector(move || sel.to_string()).flex_none().size(u(GRIP)).opacity(k.min(1.0)).child(icon("grip", GRIP, t.text3)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Context, IntoElement, Render, TestAppContext, VisualTestContext, Window};

    struct Rows;
    impl Render for Rows {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let t = crate::ActiveTheme::theme(&**cx).clone();
            div().flex().gap(u(8.)).children(grip("rest", 0.0, &t)).children(grip("fading", 0.4, &t)).children(grip("hovered", 1.0, &t))
        }
    }

    /// A row at rest draws no grip; a hovered one draws the 12 glyph, and so does one fading in or out.
    #[gpui::test]
    fn a_grip_shows_only_while_its_row_is_hovered(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        let (_v, cx): (_, &mut VisualTestContext) = cx.add_window_view(|_, _| Rows);
        cx.run_until_parked();
        assert!(cx.debug_bounds("rest").is_none(), "at rest: none");
        for sel in ["fading", "hovered"] {
            let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel}: drawn"));
            assert_eq!((f32::from(b.size.width), f32::from(b.size.height)), (GRIP, GRIP), "{sel}: the 12 glyph");
        }
    }
}
