//! A card over the current screen (walkthrough T10): Manage in Sandboxes, New Pilot and the like open here instead
//! of taking the person to another page. It rides the kit's overlay layer, so the route stays; Escape, a click on the
//! scrim and the card's x all close it.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{div, AnyElement, App, InteractiveElement, IntoElement, MouseButton, ParentElement, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::dialog;
use nova_kit::overlays::{self, Kind, Overlay};
use nova_kit::theme::ActiveTheme;
use nova_kit::u;

/// The tallest a scrolling card's body draws before it scrolls.
const SCROLL_MAX: f32 = 560.0;
/// The overlay id of the open card.
pub const ID: &str = "modal-card";
/// The card's x.
pub const CLOSE: &str = "modal-close";

/// Opens `body` (a list, or a settings page's column) `width` wide over the screen in the kit's one pop-up shell
/// (`controls::dialog`): its surface, `title` with the x, and the body at the shell's inset. `scroll` caps the body's
/// height and scrolls what does not fit.
pub fn open(title: &'static str, width: f32, scroll: bool, body: impl Fn(&mut Window, &mut App) -> AnyElement + 'static, window: &mut Window, cx: &mut App) {
    let shell = move |window: &mut Window, cx: &mut App| {
        let inner = div().id("modal-body").px(u(dialog::PAD)).pt(u(dialog::GAP)).pb(u(dialog::PAD)).child(body(window, cx));
        let inner = if scroll { inner.max_h(u(SCROLL_MAX)).overflow_y_scroll() } else { inner };
        dialog::surface(cx).child(dialog::head("modal", title, None, cx)).child(inner).child(dialog::close(CLOSE)).into_any_element()
    };
    overlays::open(overlay_with(Some(width), false, false, shell), window, cx);
}

/// A card that draws its own head with the x (the kit's `controls::dialog` shell), while Escape and the scrim still
/// close it (the uipass-2026-11-13 rule; Providers' dialogs take this).
pub fn overlay_plain(width: f32, scroll: bool, body: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Overlay {
    overlay_with(Some(width), scroll, false, body)
}

/// [`overlay_plain`] whose card takes its body's own width, for a body that sizes itself from the window as it draws
/// (Settings): a width fixed at open would keep a resized window's card off centre. A window-sized card, so it stands
/// on the deep backdrop (`Theme::scrim_deep`).
pub fn overlay_fit(body: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Overlay {
    overlay_with(None, false, true, body)
}

/// [`overlay_plain`] whose card takes its body's own width (a body that sizes itself from the window as it draws), on
/// the usual scrim: a card narrower than the window.
pub fn overlay_sized(body: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Overlay {
    overlay_with(None, false, false, body)
}

fn overlay_with(width: Option<f32>, scroll: bool, deep: bool, body: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Overlay {
    let content = Rc::new(move |window: &mut Window, cx: &mut App| {
        let t = cx.theme().clone();
        let inner = body(window, cx);
        let inner = if scroll { div().id("modal-body").max_h(u(SCROLL_MAX)).overflow_y_scroll().child(inner).into_any_element() } else { inner };
        let card = div().when_some(width, |d, w| d.w(u(w))).flex().flex_col().child(div().when(width.is_some(), |d| d.w_full()).child(inner));
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(if deep { t.scrim_deep } else { t.scrim })
            .debug_selector(move || if deep { "modal-scrim-deep".into() } else { "modal-scrim".into() })
            .on_mouse_down(MouseButton::Left, |_, w, cx| overlays::close(w, cx))
            // The card rises in and drops away on the layer's sheet pose (docs/brand/MOTION.md); the scrim stays put.
            .child(div().debug_selector(|| ID.into()).relative().top(u(overlays::presented().dy)).occlude().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(card))
            .into_any_element()
    });
    Overlay { id: ID.into(), kind: Kind::Free, content, on_key: None, on_close: None, on_gone: None, restore: None, on_text: None, follow: None, size: None }
}

/// Whether the card is open.
pub fn is_open(cx: &mut App) -> bool {
    overlays::is_open(ID, cx)
}
