//! The kit's rule (walk 1739 K9: "a lot of the lines can be fading on the sides... they seem very thick"): one device
//! pixel in the hairline colour, fading out over its ends. One component for every divider.

use gpui::{div, linear_color_stop, linear_gradient, relative, App, Div, ParentElement, Styled};

use crate::units::hair;
use crate::ActiveTheme;

/// The share of the rule's length each end takes to fade in.
const FADE: f32 = 0.2;

/// A horizontal rule as wide as its parent.
pub fn rule_h(cx: &App) -> Div {
    let c = cx.theme().hairline;
    div()
        .flex_none()
        .w_full()
        .h(hair(0.5))
        .flex()
        .flex_row()
        .child(div().h_full().w(relative(FADE)).bg(linear_gradient(90., linear_color_stop(c.opacity(0.), 0.), linear_color_stop(c, 1.))))
        .child(div().h_full().flex_1().bg(c))
        .child(div().h_full().w(relative(FADE)).bg(linear_gradient(90., linear_color_stop(c, 0.), linear_color_stop(c.opacity(0.), 1.))))
}

/// A vertical rule; the caller gives it its height (an absolute `top_0().bottom_0()`, or a stretched flex child).
pub fn rule_v(cx: &App) -> Div {
    let c = cx.theme().hairline;
    div()
        .flex_none()
        .w(hair(0.5))
        .flex()
        .flex_col()
        .child(div().w_full().h(relative(FADE)).bg(linear_gradient(180., linear_color_stop(c.opacity(0.), 0.), linear_color_stop(c, 1.))))
        .child(div().w_full().flex_1().bg(c))
        .child(div().w_full().h(relative(FADE)).bg(linear_gradient(180., linear_color_stop(c, 0.), linear_color_stop(c.opacity(0.), 1.))))
}
