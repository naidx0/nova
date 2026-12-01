//! 005, the empty-states sheet (a component spec page, no sidebar): the header block and four
//! dashed 430 x 220 tiles, each the empty state of the surface it names. The tile labels are the
//! one place explainer copy is allowed (SCREENS 005). Home's empty Docs and Needs you draw nothing
//! (minimal text: no line that only says a list is empty), so their tiles are empty too. The "COMPONENT SPEC" kicker is text-3, not
//! the reference's blue (owner rule: blue only for primary actions).

use gpui::{div, App, ParentElement, Styled};
use nova_kit::controls::{empty_state, Button};
use nova_kit::typeface::{label, mono, Role};
use nova_kit::{u, ActiveTheme};
use nova_kit::units::{sp_5};

// Heights and paddings by role (#1029), one name per place a design fixes a size.
const SPEC_LABEL_H: f32 = 20.;
const SPEC_TITLE_H: f32 = 22.;

const LEFT: f32 = 262.0;
const TILE_W: f32 = 430.0;
const TILE_H: f32 = 220.0;
const GAP: f32 = 20.0;

pub fn page(cx: &mut App) -> gpui::Div {
    let t = cx.theme().clone();
    let tile = |x: f32, y: f32, name: &str, note: &str, empty: Option<(&'static str, &str)>, action: Option<&str>, cx: &mut App| {
        let button = action.map(|a| Button::primary(format!("spec-{name}"), a.to_string()).icon("plus"));
        let shown = empty.map(|(glyph, text)| empty_state(glyph, text.to_string(), button, cx));
        div()
            .absolute()
            .left(u(x))
            .top(u(y - 19.0 - 10.0))
            .child(
                div()
                    .h(u(SPEC_LABEL_H))
                    .flex()
                    .items_center()
                    .child(mono(name.to_string(), 12.0, t.text1))
                    .child(label(note.to_string(), Role::META, t.text3).ml(u(14.))),
            )
            .child(
                div()
                    .mt(u(sp_5))
                    .w(u(TILE_W))
                    .h(u(TILE_H))
                    .rounded(u(nova_kit::units::radius::CARD))
                    .border(u(1.))
                    .border_dashed()
                    .border_color(t.border_card)
                    .children(shown),
            )
    };
    let x2 = LEFT + TILE_W + GAP;
    div()
        .size_full()
        .relative()
        .bg(t.bg)
        .child(div().absolute().left(u(LEFT)).top(u(44.5)).h(u(SPEC_LABEL_H)).flex().items_center().child(mono("COMPONENT SPEC", 12., t.text3)))
        .child(div().absolute().left(u(LEFT)).top(u(73.)).h(u(SPEC_TITLE_H)).flex().items_center().child(label("Empty states", Role::PAGE_TITLE, t.text1)))
        .child(
            div().absolute().left(u(LEFT)).top(u(98.)).h(u(SPEC_LABEL_H)).flex().items_center().child(label(
                "Not a screen. Each tile is the empty state of the named surface, drawn inside that surface's main area.",
                Role::SECONDARY,
                t.text3,
            )),
        )
        .child(tile(LEFT, 174., "empty/automations", "Routines list, 0 items. Centre of main area.", Some(("automation", "No routines")), Some("New routine"), cx))
        .child(tile(x2, 174., "empty/factory", "Mission Control board, 0 tickets.", Some(("mission-control", "No tickets")), Some("New ticket"), cx))
        .child(tile(LEFT, 451., "empty/docs", "Home, Docs tab, 0 docs. An empty column.", None, None, cx))
        .child(tile(x2, 451., "empty/waiting", "Home, Needs you, 0 items. Not drawn.", None, None, cx))
}
