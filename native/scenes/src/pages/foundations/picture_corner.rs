//! Your picture's popover beside your face in the sidebar's foot: a click on the disc opens it, above the profile row
//! as the usage popover opens above its pill. It holds the controls Settings > Profile shows under your name
//! (`crate::pages::settings::picture`).

use gpui::{div, AnyElement, App, InteractiveElement, IntoElement, ParentElement, Styled, Window};
use nova_kit::controls::avatar;
use nova_kit::controls::card::PILL_H;
use nova_kit::overlays::place::{Align, Placement, Rect, Side};
use nova_kit::overlays::{self, Overlay};
use nova_kit::typeface::{label, Role};
use nova_kit::units::{sp_2, sp_3, sp_6};
use nova_kit::{u, ActiveTheme};

use crate::pages::settings::picture;
use crate::people;

/// The picker's popover beside your face in the sidebar's foot.
pub const POPOVER: &str = "profile-picture";
/// The popover's width: a row of six colours and its padding.
const WIDTH: f32 = 6. * PILL_H + 5. * sp_2 + 2. * sp_6;
/// Your face at the top of the popover, at the size your picture is drawn largest.
const PREVIEW: f32 = 64.;

/// Opens the picker beside your face (`at`, the disc's box in the sidebar's foot).
pub fn open(at: Rect, window: &mut Window, cx: &mut App) {
    picture::forget_said(cx);
    overlays::open(Overlay::popover(POPOVER, at, Placement::new(Side::Top, Align::Start).gap(6.), card), window, cx);
}

/// The popover: your face as everyone sees it and your name, Choose photo (and Use initials while a photo shows), what
/// a file that was not a picture said, and the twelve colours.
fn card(_: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let me = nova_kit::platform::me();
    div()
        .debug_selector(|| "picture-card".into())
        .w(u(WIDTH))
        .p(u(sp_6))
        .flex()
        .flex_col()
        .items_center()
        .gap(u(sp_3))
        .child(div().debug_selector(|| "picture-preview".into()).child(avatar(me.initials, PREVIEW, people::fill(people::ME))))
        .child(label(me.name, Role::BODY, t.text1).debug_selector(|| "picture-name".into()))
        .child(picture::buttons(true, cx))
        .children(picture::said(cx))
        .child(picture::colours(cx))
        .into_any_element()
}
