//! Card, popover surface and tooltip.

use gpui::prelude::FluentBuilder;
use gpui::{canvas, div, App, Bounds, Corners, Div, InteractiveElement, IntoElement, ParentElement, Pixels, SharedString, Styled};

use crate::icons::icon;
use crate::theme::ActiveTheme;
use crate::typeface::{label, Role};
use crate::units::{radius, u};

/// A group of rows (Good Company BRAND 16): corners 16, one 1 px hairline, no fill and no shadow. It paints a mark
/// before its children, so a row's [`edge_wash`] knows which corners it shares with the card.
pub fn card(cx: &App) -> Div {
    let t = cx.theme();
    div().relative().rounded(u(radius::GROUP)).border(crate::units::hair(1.)).border_color(t.border_card).overflow_hidden().child(card_mark())
}

thread_local! {
    /// The card being painted: its mark paints before its rows and leaves its bounds here.
    static CARD_AT: std::cell::Cell<Option<Bounds<Pixels>>> = const { std::cell::Cell::new(None) };
    /// Debug builds only: the corners each named wash was painted with, so a test reads what was drawn.
    static WASHED: std::cell::RefCell<std::collections::HashMap<String, Corners<Pixels>>> = Default::default();
    /// Debug builds only: the colour each named wash was painted with.
    static WASH_FILL: std::cell::RefCell<std::collections::HashMap<String, gpui::Hsla>> = Default::default();
}

/// The mark a card paints first (absolute, its whole padding box): later washes round against it. A surface that is
/// a card by look but not built with [`card`] (a settings section's backdrop) paints one too.
pub fn card_mark() -> impl IntoElement {
    canvas(|_, _, _| (), |b, _, _, _| CARD_AT.set(Some(b))).absolute().top_0().left_0().size_full()
}

/// The radii of a row's fill on `card`: the card's radius at each corner the two share, square elsewhere, so a hovered,
/// selected or tinted first or last row stays inside the card's rounded shape (#956; Max's walk Nov 22 2026, 01.png:
/// the Providers list's selected first row had a square corner in the rounded card). GPUI clips to rectangles, so the
/// fill itself must carry the corners.
pub fn fill_corners(row: Bounds<Pixels>, card: Bounds<Pixels>) -> Corners<Pixels> {
    let near = |a: Pixels, b: Pixels| (a - b).abs() < u(1.);
    let (l, r, t, b) = (near(row.left(), card.left()), near(row.right(), card.right()), near(row.top(), card.top()), near(row.bottom(), card.bottom()));
    let at = |shared: bool| u(if shared { radius::GROUP } else { 0. });
    Corners { top_left: at(l && t), top_right: at(r && t), bottom_right: at(r && b), bottom_left: at(l && b) }
}

/// A row's hover, selection or tint as an absolute fill of the row (the row must be relative) that rounds the corners
/// it shares with the card it sits on. `name` records what was painted in debug builds ([`washed`]).
pub fn edge_wash(name: impl Into<String>, wash: gpui::Hsla) -> impl IntoElement {
    let name = name.into();
    canvas(|_, _, _| (), move |b, _, w, _| {
        let c = CARD_AT.get().map(|card| fill_corners(b, card)).unwrap_or_default();
        #[cfg(debug_assertions)]
        {
            WASHED.with(|m| m.borrow_mut().insert(name.clone(), c));
            WASH_FILL.with(|m| m.borrow_mut().insert(name.clone(), wash));
        }
        let _ = &name;
        if wash.a > 0.0 {
            w.paint_quad(gpui::fill(b, wash).corner_radii(c));
        }
    })
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The colour the wash `name` was last painted with (debug builds): a fade reads as its alpha moving.
pub fn washed_fill(name: &str) -> Option<gpui::Hsla> {
    WASH_FILL.with(|m| m.borrow().get(name).copied())
}

/// The corners the wash `name` was last painted with (debug builds; a release build records nothing).
pub fn washed(name: &str) -> Option<Corners<Pixels>> {
    WASHED.with(|m| m.borrow().get(name).copied())
}

/// A mark (BRAND 8 and 16): the grey pill a decision leaves, 30 high, 12 in, words in 13/600 ink. No dot, no colour,
/// no number; only the one that waits for a person starts with the needs-you glyph (16, second text). Who and when go
/// in a tooltip, never on the pill.
pub const MARK_H: f32 = 30.0;
pub fn mark(words: impl Into<SharedString>, waits_for_you: bool, cx: &App) -> Div {
    let t = cx.theme();
    div()
        .flex_none()
        .h(u(MARK_H))
        .px(u(12.))
        .rounded_full()
        .bg(t.selected)
        .flex()
        .items_center()
        .gap(u(6.))
        .when_some(waits_for_you.then_some(()), |d, _| d.child(icon(crate::icons::NEEDS_YOU, 16., t.text2)))
        .child(label(words.into(), Role::MARK, t.text1))
}

/// The icon beside a card's section head (Waiting on you, Pilots, Sandboxes) is this many px square (council run 3, 401).
pub const CARD_HEAD_ICON: f32 = 20.0;

/// The ink of a section head's icon: text-2 in both themes.
pub fn card_head_ink(t: &crate::Theme) -> gpui::Hsla {
    t.text2
}

/// A card header row: 45 tall plus a 1 px hairline; optional icon 20 text-2 at inset 14 with the
/// title 14/500 at inset 40 (else at 14); right slot at inset 14.
pub fn card_header(title: impl Into<SharedString>, glyph: Option<&'static str>, right: Option<gpui::AnyElement>, cx: &App) -> Div {
    card_header_role(title, glyph, right, Role::NAME, cx)
}

/// [`card_header`] with the title in another type role (a Settings section head is 18/600).
pub fn card_header_role(title: impl Into<SharedString>, glyph: Option<&'static str>, right: Option<gpui::AnyElement>, role: Role, cx: &App) -> Div {
    card_header_at(title, glyph, right, role, 14., 26., cx)
}

/// [`card_header_role`] with its own side inset and icon slot (Home: 20 and 34, so its title sits where its rows' text does).
pub fn card_header_at(title: impl Into<SharedString>, glyph: Option<&'static str>, right: Option<gpui::AnyElement>, role: Role, pad: f32, slot: f32, cx: &App) -> Div {
    let t = cx.theme();
    let title: SharedString = title.into();
    div()
        .h(u(46.))
        .px(u(pad))
        .flex()
        .items_center()
        .justify_between()
        .border_b(u(1.))
        .border_color(t.hairline)
        .child(
            div()
                .flex()
                .items_center()
                .children(glyph.map(|g| {
                    let sel = format!("card-head-icon-{title}");
                    div().w(u(slot)).child(div().flex_none().size(u(CARD_HEAD_ICON)).debug_selector(move || sel).child(icon(g, CARD_HEAD_ICON, card_head_ink(t))))
                }))
                .child(label(title, role, t.text1).debug_selector(|| "card-head-title".into())),
        )
        .children(right)
}

/// COMPONENTS D "Popover menu" surface: radius 12, raised fill, 0.5 px outline, popover shadow
/// `0 10px 24px rgba(0,0,0,.086)`, padding 6.
pub fn popover(cx: &App) -> Div {
    let t = cx.theme();
    div()
        .rounded(u(radius::POPOVER))
        .bg(t.raised)
        .border(crate::units::hair(0.5))
        .border_color(t.border_popover)
        .shadow(t.shadow_popover())
}

/// COMPONENTS C "Tooltip" (113b): 27 tall, padding 10, radius 6, surface fill, 0.5 px hairline
/// outline, 12 text-2, and no shadow (README). Unlike the other surfaces over a page it does not take the pointer: GPUI
/// draws it 1 px down-right of the pointer, over its own control, and a click there belongs to that control (PR 861
/// round 3). Whatever it is drawn over still counts as covered: `Hitbox::is_covered` reads the window's tooltip (849).
pub fn tooltip(text: impl Into<SharedString>, cx: &App) -> impl IntoElement {
    let t = cx.theme();
    div()
        .flex_none()
        .h(u(27.))
        .px(u(10.))
        .flex()
        .items_center()
        .rounded(u(radius::TOOLTIP))
        .bg(t.bg)
        .border(crate::units::hair(0.5))
        .border_color(t.border_tooltip)
        .child(label(text, Role::META, t.text2))
}
