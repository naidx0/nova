//! COMPONENTS F "Empty state" (005): a centred column with an icon 20 text-3, a label 14/400
//! text-1 16 below it, and an optional primary button 12 below that. No explainer copy.

use gpui::prelude::FluentBuilder;
use gpui::{div, App, IntoElement, ParentElement, Styled};
use nova_kit::controls::Button;
use nova_kit::icons::icon;
use nova_kit::typeface::{label, Role};
use nova_kit::{u, ActiveTheme};
use nova_shell::HeaderTitle;

use super::Page;

pub fn page(title: &'static str, glyph: &'static str, text: &'static str, action: Option<&'static str>, cx: &mut App) -> Page {
    let t = cx.theme().clone();
    let body = div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .child(icon(glyph, 20., t.text3))
        .child(label(text, Role::BODY, t.text1).mt(u(16.)))
        .when_some(action, |d, a| d.child(div().mt(u(12.)).child(Button::primary(format!("empty-{a}"), a).icon("plus"))));
    Page { title: HeaderTitle::Plain(title.into()), right: None, body: body.into_any_element() }
}
