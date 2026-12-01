//! Select, text input and a field's well.

use gpui::prelude::FluentBuilder;
use gpui::{div, App, Div, InteractiveElement, ParentElement, SharedString, StatefulInteractiveElement, Styled};

use crate::icons::icon;
use crate::theme::ActiveTheme;
use crate::typeface::{label, Role};
use crate::units::{radius, u};

/// A select's edge, open or shut: its hairline in the control's border colour, and, open, the quiet hover fill (the
/// kit's pressed-in look). Owner, Nov 28 2026 (Settings' font select): the 1.5 px strong outline an open select drew
/// was "too heavy"; keyboard focus keeps its own ring (`focus::KeyRing`).
pub fn select_edge(open: bool, t: &crate::theme::Theme) -> (gpui::Pixels, gpui::Hsla, Option<gpui::Hsla>) {
    (crate::units::hair(0.5), t.border_control, open.then_some(t.hover))
}

/// COMPONENTS E "Select" (001: 28 tall, padding 10 / 11, chevron box 8 six after the label):
/// radius 6.5, 0.5 px outline, label 13 text-1, optional leading icon 12. `focused` (its menu open) holds the hover
/// fill on its hairline ([`select_edge`]); `borderless` is the header and composer picker variant.
pub fn select(text: impl Into<SharedString>, leading: Option<Div>, borderless: bool, focused: bool, cx: &App) -> Div {
    let t = cx.theme();
    div()
        .flex_none()
        .h(u(28.))
        .pl(u(10.))
        .pr(u(10.))
        .gap(u(6.))
        .flex()
        .items_center()
        .rounded(u(radius::CHIP))
        .cursor_pointer()
        .map(|d| {
            let (w, c, fill) = select_edge(focused, t);
            d.when(!borderless, |d| d.border(w).border_color(c)).when_some(fill, |d, f| d.bg(f))
        })
        .children(leading)
        .child(label(text, Role::SECONDARY, t.text1))
        .child(crate::center::centered(8., 8.).child(icon("chevron-down", 12., t.text1)))
}

/// The select with the 150 ms hover fade (every clickable fades its hover): `select` in a keyed
/// hover wrapper.
pub fn select_hover(
    id: impl Into<gpui::ElementId>,
    text: impl Into<SharedString>,
    leading: Option<Div>,
    borderless: bool,
    focused: bool,
    window: &mut gpui::Window,
    cx: &mut App,
) -> gpui::Stateful<Div> {
    let id = id.into();
    let hs = super::hover::hover_state(id.clone(), window, cx);
    let h = super::hover::hover_mix(&hs, window, cx);
    let t = cx.theme().clone();
    select(text, leading, borderless, focused, cx)
        .id(id)
        .bg(super::hover::mix(gpui::transparent_black(), t.hover, h))
        .on_hover(super::hover::fade_listener(hs))
}

/// COMPONENTS E "Text input": 30 tall, radius 8, 0.5 px outline, search icon 12 text-3 at
/// inset 12, placeholder 13 text-3, optional right meta 12 text-3.
pub fn text_input(placeholder: impl Into<SharedString>, leading_icon: Option<&'static str>, meta: Option<SharedString>, cx: &App) -> Div {
    let t = cx.theme();
    div()
        .h(u(30.))
        .pl(u(12.))
        .pr(u(12.))
        .gap(u(8.))
        .flex()
        .items_center()
        .rounded(u(radius::INPUT))
        .bg(t.input_bg)
        .border(crate::units::hair(0.5))
        .border_color(t.border_input)
        .children(leading_icon.map(|n| icon(n, 12., t.text3)))
        .child(label(placeholder, Role::SECONDARY, t.text3))
        .child(div().flex_1())
        .children(meta.map(|m| label(m, Role::META, t.text3)))
}

/// A one-line field's well (walk r4, owner Nov 28: "instead of our hard-coded boxes ... use pills"): the input fill
/// and hairline as [`text_input`], a pill, items centred. The caller sets its height, padding and width.
pub fn field_well(t: &crate::theme::Theme) -> Div {
    div().flex().items_center().rounded(u(radius::INPUT)).bg(t.input_bg).border(crate::units::hair(0.5)).border_color(t.border_input)
}

#[cfg(test)]
mod select_tests {
    /// Owner, Nov 28 2026 (Settings' font select, shot 05): an open select drew a 1.5 px strong outline, "too heavy".
    /// Open, it keeps its hairline and holds the quiet hover fill.
    #[gpui::test]
    fn an_open_select_keeps_its_hairline(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            crate::theme::init(cx);
            let t = crate::theme::ActiveTheme::theme(cx).clone();
            let (open, shut) = (super::select_edge(true, &t), super::select_edge(false, &t));
            assert_eq!(open.0, shut.0, "the same hairline open and shut");
            assert_eq!(open.1, t.border_control, "in the control's own border colour");
            assert_eq!(open.2, Some(t.hover), "open, it holds the hover fill");
            assert_eq!(shut.2, None);
        });
    }
}
