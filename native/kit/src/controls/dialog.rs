//! The one pop-up shell. Every dialog, sheet and confirm that floats over the app is drawn with these pieces, so they
//! share one surface, one title, one padding, one radius, one button row and one way out:
//!
//! - surface: the layer's sheet surface ([`surface`]): raised fill, the popover hairline and shadow, [`RADIUS`];
//! - head ([`head`]): the title in [`TITLE`] and an optional line under it in second text, kept clear of the x;
//! - the ghost x ([`close`]: [`CLOSE`], [`CLOSE_INSET`] from the top right, UI-RULES 5) that closes it, as Escape and a
//!   click outside do. It is the shell's last child, so it is the last Tab stop, after the actions;
//! - body ([`body`]): [`PAD`] in from the sides, [`GAP`] under the head, groups [`ROW_GAP`] apart;
//! - foot ([`foot`]): one decision row, the one primary first and the quiet actions after it, stretched 60:40
//!   (`card::decision_row_named`; the order of Max's approvals, "Approve, Always allow, Decline"), [`PAD`] in and under.
//!
//! The scan in `kit/tests/one_popup_shell.rs` holds every pop-up in the app to it.

use gpui::{div, App, Div, InteractiveElement, IntoElement, ParentElement, SharedString, Styled};

use super::button::Button;
use crate::theme::ActiveTheme;
use crate::typeface::{label, Role};
use crate::units::{hair, radius, sp_12, sp_2, sp_4, sp_6, sp_8, u};

/// The shell's corners: a floating surface's (BRAND 16 Menu, 12).
pub const RADIUS: f32 = radius::POPOVER;
/// The inset on every side of the shell's head, body and foot.
pub const PAD: f32 = sp_12;
/// From the head to the body.
pub const GAP: f32 = sp_8;
/// Between the groups of a body (a label and its field, one field and the next).
pub const ROW_GAP: f32 = sp_4;
/// The title: a page's head (BRAND 5, 17 / 24, 420).
pub const TITLE: Role = Role::PAGE_TITLE;
/// The ghost x and its inset from the shell's top right (UI-RULES 5).
pub const CLOSE: f32 = 28.0;
pub const CLOSE_INSET: f32 = sp_6;
/// A typed field in a pop-up: the kit input box at this height (BRAND 16 Field's corners).
pub const FIELD_H: f32 = 36.0;
/// The widths a pop-up takes: a confirm or a one-field prompt, and a form.
pub const NARROW: f32 = 400.0;
pub const WIDTH: f32 = 480.0;

/// The surface for a shell its host does not draw (a card hosted free in the layer): the same surface the overlay
/// layer draws round an `Overlay::sheet`.
pub fn surface(cx: &App) -> Div {
    let t = cx.theme();
    div().relative().flex().flex_col().rounded(u(RADIUS)).bg(t.raised).border(hair(0.5)).border_color(t.border_popover).shadow(t.shadow_popover()).overflow_hidden()
}

/// The ghost x (named `sel`) that closes the open overlay: the last child of a `relative` shell, so it sits at the top
/// right and Tab reaches it after the actions.
pub fn close(sel: &str) -> impl IntoElement {
    let sel = sel.to_string();
    let b = Button::icon_only(SharedString::from(sel.clone()), "x").on_click(|_, w, cx| crate::overlays::close(w, cx));
    div().absolute().top(u(CLOSE_INSET)).right(u(CLOSE_INSET)).size(u(CLOSE)).debug_selector(move || sel).child(b)
}

/// The head: the title (`{id}-title`) and the optional line under it (`{id}-subtitle`). The words keep clear of the x
/// and wrap, so a larger text size never runs them under it.
pub fn head(id: &str, title: impl Into<SharedString>, line: Option<SharedString>, cx: &App) -> Div {
    let t = cx.theme();
    let tsel = format!("{id}-title");
    let lsel = format!("{id}-subtitle");
    let words = div()
        .flex()
        .flex_col()
        .gap(u(sp_2))
        .child(label(title.into(), TITLE, t.text1).whitespace_normal().debug_selector(move || tsel))
        .children(line.map(|l| label(l, Role::SECONDARY, t.text2).whitespace_normal().debug_selector(move || lsel)));
    let hsel = format!("{id}-head");
    div().relative().flex_none().pt(u(PAD)).pl(u(PAD)).pr(u(CLOSE + CLOSE_INSET + sp_4)).debug_selector(move || hsel).child(words)
}

/// A typed field in the shell's body: the kit input box, [`FIELD_H`] tall, the full width.
pub fn field(field: &gpui::Entity<super::TextField>, cx: &App) -> Div {
    super::text_field::pill_host_h(field, None, FIELD_H, false, cx)
}

/// The body under the head: [`PAD`] in, [`GAP`] down, its groups [`ROW_GAP`] apart.
pub fn body() -> Div {
    div().flex().flex_col().px(u(PAD)).pt(u(GAP)).gap(u(ROW_GAP))
}

/// The foot (`{id}`, each cell its own name): the one primary first, then the quiet actions, stretched 60:40.
pub fn foot(id: &str, quiet: impl IntoIterator<Item = (String, Button)>, primary: Option<(String, Button)>) -> Div {
    div().flex_none().p(u(PAD)).child(super::card::decision_row_named(id, primary.into_iter().chain(quiet)))
}

/// A whole shell: head, body, foot and the x (`{id}-close`), named `{id}-dialog`. The layer draws the surface round an `Overlay::sheet`;
/// a free host wraps this in [`surface`].
pub fn shell(id: &str, title: impl Into<SharedString>, line: Option<SharedString>, body: impl IntoElement, foot: Div, cx: &App) -> Div {
    let sel = format!("{id}-dialog");
    div().relative().flex().flex_col().debug_selector(move || sel).child(head(id, title, line, cx)).child(body).child(foot).child(close(&format!("{id}-close")))
}
