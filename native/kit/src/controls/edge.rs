//! Drag and move, M1 (owner, Nov 20 2026: "everything in general should also be draggable, moveable ... make sure we
//! can communicate that clearly"): one grab strip for every divider. It takes the resize cursor, and while it is
//! pointed at or held a 2 px line in the signal colour runs down its middle, so a divider says it moves before it is
//! pressed. Its tooltip names the gestures. The caller places the strip and runs the drag.

use gpui::{div, prelude::FluentBuilder, App, Div, ElementId, InteractiveElement, ParentElement, Stateful, StatefulInteractiveElement, Styled, Window};

use super::hover::{hover_mix, hover_state, row_fade_listener};
use crate::{u, ActiveTheme};

/// The strip a pointer can catch, centred on the divider's hairline.
pub const EDGE_HIT: f32 = 6.0;
/// The line it shows while pointed at or held.
pub const EDGE_LINE: f32 = 2.0;
/// What its tooltip says.
pub const EDGE_TIP: &str = "Drag to resize. Double-click to reset.";

/// The strip for the divider `id` (also its debug selector; the line is `{id}-line`). `held`: a drag is under way, so
/// the line stays at full strength wherever the pointer has gone.
pub fn resize_edge(id: &'static str, held: bool, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let hs = hover_state(ElementId::Name(format!("{id}-hover").into()), window, cx);
    let shown = if held { 1.0 } else { hover_mix(&hs, window, cx) };
    let ink = cx.theme().signal;
    div()
        .id(id)
        .debug_selector(move || id.into())
        .w(u(EDGE_HIT))
        .h_full()
        .flex()
        .justify_center()
        .cursor_col_resize()
        .on_hover(row_fade_listener(hs))
        .when(!held, |d| d.tooltip(crate::overlays::Tooltip::text(EDGE_TIP)))
        .when(shown > 0.0, |d| d.child(div().debug_selector(move || format!("{id}-line")).w(u(EDGE_LINE)).h_full().bg(ink.opacity(shown))))
}
