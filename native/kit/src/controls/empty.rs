//! COMPONENTS F "Empty state" (005): a centred column, icon text-3, label 14/400 text-1 16 below
//! it, an optional primary button 12 below that. No explainer copy. The spec names a 20 icon; the
//! 005 ink is 18.5 to 21 tall, which is a 24 box at the icon grid's 80 % ink.

use gpui::prelude::FluentBuilder;
use gpui::{div, App, Div, IntoElement, ParentElement, SharedString, Styled};

use crate::overlays::glyph;
use crate::theme::ActiveTheme;
use crate::typeface::{label, Role};
use crate::units::u;

/// The empty state's column, centred in whatever box holds it. `action` is usually
/// `Button::primary(..).icon("plus")`.
pub fn empty_state(glyph_name: &'static str, text: impl Into<SharedString>, action: Option<impl IntoElement>, cx: &App) -> Div {
    let t = cx.theme();
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .child(glyph(glyph_name, 24., t.text3))
        .child(label(text, Role::BODY, t.text1).mt(u(16.)))
        .when_some(action, |d, a| d.child(div().mt(u(12.)).child(a)))
}
