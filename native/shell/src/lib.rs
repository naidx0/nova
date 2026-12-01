//! nova-shell: window chrome, sidebar, page header and the app frame (COMPONENTS A).
//!
//! The app fills the real OS window (owner, Nov 5): no drawn frame, backdrop or fake traffic
//! lights. macOS draws its own traffic lights over a transparent title bar, placed to match the
//! reference; on Windows the caption buttons are ours, drawn with the system's Segoe Fluent Icons
//! and hit-tested as the native minimise, maximise (snap layouts) and close areas.

pub mod chrome;
pub mod header;
pub mod sidebar;

pub use chrome::{caption_buttons, Chrome};
pub use header::{back_link, header, HeaderTitle};
pub use sidebar::{dm_fill, dm_name_role, dragging, drop_line, on_avatar, on_computer, on_profile, on_rename, rename_me, sidebar, Channel, Dm, Kind, DmWho, DropLine, NavItem, PinnedRow, Presence, Route, Section, Session, SessionStatus, SidebarDrag, SidebarEvents, SidebarModel, SidebarTarget, UsageMark};

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{div, App, Div, Global, InteractiveElement, IntoElement, MouseButton, ParentElement, StatefulInteractiveElement, Styled, Window};

/// How shell pieces outside the sidebar (header breadcrumbs, page links) change the route. The
/// root view installs it once.
#[derive(Clone)]
#[allow(clippy::type_complexity)] // one-off route callback
pub struct Navigator(pub Rc<dyn Fn(Route, &mut Window, &mut App)>);

impl Global for Navigator {}

/// Back and Forward as the app can take them now (None: nowhere to go), set each frame by the root view. The top bar
/// draws them beside the sidebar's button while the sidebar is closed (Reason's focus mode, walk-r2 lane R).
#[derive(Clone, Default)]
pub struct History {
    pub back: Option<sidebar::HistoryStep>,
    pub forward: Option<sidebar::HistoryStep>,
}

impl Global for History {}

/// The titles of the threads pages have opened, by route key ("t40"), so a child thread row never shows a raw key.
#[derive(Default)]
pub struct ThreadTitles(std::collections::HashMap<gpui::SharedString, gpui::SharedString>);

impl Global for ThreadTitles {}

/// Remembers that route key `key` reads `title` (a page calls it when it opens the thread).
pub fn note_title(key: &str, title: gpui::SharedString, cx: &mut App) {
    let titles = &mut cx.default_global::<ThreadTitles>().0;
    if titles.get(key) != Some(&title) {
        titles.insert(key.to_string().into(), title);
    }
}

/// The title noted for route key `key`.
pub fn noted_title(key: &str, cx: &App) -> Option<gpui::SharedString> {
    cx.try_global::<ThreadTitles>()?.0.get(key).cloned()
}

/// Goes to `route` through the installed [`Navigator`] (does nothing before one is installed).
pub fn navigate(route: Route, window: &mut Window, cx: &mut App) {
    if let Some(n) = cx.try_global::<Navigator>().cloned() {
        (n.0)(route, window, cx)
    }
}
use nova_kit::units::HEADER_H;
use nova_kit::{u, ActiveTheme};

/// The frame: sidebar on the left (260 by default plus a 1 px hairline), the page on the right with its
/// header (51, on the page's ground with no line under it) above the page body.
pub fn frame(sidebar: impl IntoElement, header: impl IntoElement, body: impl IntoElement, window: &mut Window, cx: &mut App) -> Div {
    frame_main(sidebar, main_column(header, body), window, cx)
}

/// Saves the sidebar's width once a drag ends or it resets (the root installs it; W8). Called with the width in logical px.
#[derive(Clone)]
pub struct SidebarWidthSaver(pub Rc<dyn Fn(f32)>);

impl Global for SidebarWidthSaver {}

thread_local! {
    /// The sidebar's edge is held (W8): the frame follows the pointer until the button is up.
    static EDGE_HELD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// How wide the strip on the sidebar's right hairline is (centred on it), the grab area for resizing.
pub const RESIZE_STRIP_W: f32 = nova_kit::controls::EDGE_HIT;

fn save_width(cx: &mut App) {
    if let Some(s) = cx.try_global::<SidebarWidthSaver>().cloned() {
        (s.0)(nova_kit::units::sidebar_w());
    }
}

fn end_edge_drag(cx: &mut App) {
    if EDGE_HELD.with(|h| h.replace(false)) {
        save_width(cx);
    }
}

/// The window with the sidebar beside `main`, the column [`main_column`] lays out (the app draws it as a view of its own).
/// The sidebar's right edge is draggable (220 to 420, a double-click puts it back to 267).
/// BRAND 10: the one sidebar button. At the top of the sidebar while it is open, in the top bar while it is closed.
/// Walk round 2 (owner: "opening up the sidebar is a little bit buggy sometimes"): it was in the sidebar's head while
/// open and in the top bar while shut, so a second click in the same place hit nothing. Now it stays in one place, as
/// macOS apps keep theirs beside the window buttons, drawn once by the frame over the sidebar and the top bar alike. It
/// toggles the state when it is pressed, never the state it was drawn in (two presses before a redraw toggle twice).
pub fn sidebar_button() -> impl IntoElement {
    let shut = nova_kit::units::sidebar_shut();
    div()
        .id("sb-toggle-tip")
        .debug_selector(|| "sb-toggle".into())
        .absolute()
        .left(u(sidebar_button_x(nova_kit::keys::is_mac())))
        .top(u(nova_kit::platform::SEARCH_CENTRE_Y - SIDEBAR_BUTTON / 2.))
        .occlude()
        .tooltip(nova_kit::overlays::Tooltip::text(if shut { "Open sidebar" } else { "Close sidebar" }))
        .child(nova_kit::controls::Button::icon_only("sb-toggle", "sidebar").icon_size(sidebar::NAV_GLYPH).on_click(move |_, window, _| toggle_sidebar(window)))
}

/// The sidebar button's side (an icon-only kit button is 28 round).
pub const SIDEBAR_BUTTON: f32 = 28.0;

/// Where the sidebar button sits in the window, open or shut: clear of the Mac's window buttons, or where it sat in the
/// sidebar's head on Windows (left of Back and Forward).
pub fn sidebar_button_x(mac: bool) -> f32 {
    if mac {
        84.0
    } else {
        nova_kit::platform::search_x() - sidebar::HISTORY_W - 32.0
    }
}

/// Opens the sidebar if it is shut, else shuts it, from the state now (the sidebar button and Cmd+B).
pub fn toggle_sidebar(window: &mut Window) {
    nova_kit::units::set_sidebar_shut(!nova_kit::units::sidebar_shut());
    window.refresh();
}

pub fn frame_main(sidebar: impl IntoElement, main: impl IntoElement, window: &mut Window, cx: &mut App) -> Div {
    // Drag and move, M1: the kit's edge, so the sidebar's edge shows it moves (the line on hover and while held).
    let strip = nova_kit::controls::resize_edge("sb-resize", EDGE_HELD.with(|h| h.get()), window, cx)
        .absolute()
        .top_0()
        .bottom_0()
        .left(u(nova_kit::units::sidebar_w() + 1. - RESIZE_STRIP_W / 2.))
        .on_mouse_down(MouseButton::Left, |ev, window, cx| {
            if ev.click_count >= 2 {
                EDGE_HELD.with(|h| h.set(false));
                nova_kit::units::set_sidebar_w(nova_kit::units::SIDEBAR_W);
                save_width(cx);
                window.refresh();
            } else {
                EDGE_HELD.with(|h| h.set(true));
            }
            cx.stop_propagation();
        });
    let t = cx.theme();
    div()
        .size_full()
        .relative()
        .flex()
        // Reversed, so the page column builds before the sidebar (as it did when the root built it inline): what a page
        // notes as it opens (a thread's title for its child row) is there when the sidebar draws.
        .flex_row_reverse()
        .when(!nova_kit::platform::vibrancy(), |d| d.bg(t.bg))
        .on_mouse_move(|ev, window, cx| {
            if !EDGE_HELD.with(|h| h.get()) {
                return;
            }
            if ev.pressed_button != Some(MouseButton::Left) {
                end_edge_drag(cx);
                return;
            }
            let before = nova_kit::units::sidebar_w();
            if nova_kit::units::set_sidebar_w(f32::from(ev.position.x) / nova_kit::zoom() - 1.) != before {
                window.refresh();
            }
        })
        .on_mouse_up(MouseButton::Left, |_, _, cx| end_edge_drag(cx))
        .child(div().flex_1().h_full().min_w(gpui::px(0.)).when(nova_kit::platform::vibrancy(), |d| d.bg(t.bg)).child(main))
        .map(|d| {
            let (k, moving, then) = sidebar_open(window, cx);
            nova_kit::units::set_sidebar_drawn(k);
            let w = nova_kit::units::sidebar_open_w() + 1.;
            if moving {
                // Sliding (it opened or closed in one frame before round 2): laid out at its full width, its right edge
                // leading, so nothing in it reflows as it moves. Motion blur: the edge is drawn as the share of the
                // shutter it covered, a ramp from the sidebar to the page across where the edge went in the last 8 ms.
                let (lo, hi) = (k.min(then), k.max(then));
                let ramp = (hi - lo) * w >= nova_kit::motion::blur::MIN_SWEEP;
                let ground = cx.theme().bg;
                let clear = gpui::Hsla { a: 0.0, ..ground };
                // The page's edge is the sidebar's edge now (`k`), never where it was a shutter ago: the page and the
                // header title move with the slide every frame (walk r4 S: a 360 sidebar's title stepped 97 px while
                // the page trailed the blur). The blur ramp is drawn over the page across the shutter's sweep.
                d.child(
                    div()
                        .flex_none()
                        .w(u(w * k))
                        .h_full()
                        .relative()
                        .overflow_hidden()
                        .child(div().absolute().top_0().h_full().w(u(w)).left(u(w * (k - 1.))).child(sidebar)),
                )
                .when(ramp, |d| {
                    d.child(
                        div()
                            .debug_selector(|| "sidebar-edge-blur".into())
                            .absolute()
                            .top_0()
                            .h_full()
                            .left(u(w * lo))
                            .w(u(w * (hi - lo)))
                            .bg(gpui::linear_gradient(90., gpui::linear_color_stop(clear, 0.), gpui::linear_color_stop(ground, 1.))),
                    )
                })
            } else if k > 0. {
                d.child(div().flex_none().w(u(w)).h_full().child(sidebar)).child(strip)
            } else {
                d
            }
        })
        .child(sidebar_button())
}

/// How far the sidebar is open (0 shut, 1 open) and whether it is moving: it slides on `ease::SIDEBAR` when the sidebar
/// button or its shortcut opens or closes it, and lands at once under reduced motion.
/// The third value is where it was a shutter ago ([`nova_kit::motion::blur::SHUTTER`]) while motion blur is on, else
/// where it is.
pub fn sidebar_open(window: &mut Window, cx: &mut App) -> (f32, bool, f32) {
    use nova_kit::motion::{dur, ease, Tween};
    let want = if nova_kit::units::sidebar_shut() { 0. } else { 1. };
    let state = window.use_keyed_state("sidebar-open", cx, move |_, _| Tween::new(want));
    if state.read(cx).target() != want {
        let d = dur(ease::SIDEBAR.dur, cx.reduce_motion());
        state.update(cx, |t, _| t.to(want, d, ease::SIDEBAR.curve));
    }
    let t = *state.read(cx);
    if t.active() {
        window.request_animation_frame();
    }
    let then = if t.active() && nova_kit::motion::blur::on(cx) { t.value_at(nova_kit::motion::now() - nova_kit::motion::blur::SHUTTER) } else { t.value() };
    (t.value(), t.active(), then)
}

/// The header over the page body, filling the space beside the sidebar.
pub fn main_column(header: impl IntoElement, body: impl IntoElement) -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .min_w(gpui::px(0.))
        .child(div().flex_none().h(u(HEADER_H + 1.)).w_full().child(header))
        .child(div().flex_1().w_full().relative().min_h(gpui::px(0.)).child(body))
}
