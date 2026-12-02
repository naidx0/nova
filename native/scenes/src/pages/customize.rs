//! The Customize sheet over the app (A9, Reason's): the Plugins, Skills, People and Team pages as
//! pill tabs in one card (Memory is a Settings page, beside Pilots). The pages left `Route::Page` for it — [`settings::navigate`]
//! opens the sheet on their rows — and their bodies are reused untouched. X, Escape and the scrim
//! all close it.

use gpui::{
    div, App, Div, Global, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window,
};
use nova_kit::controls::{dialog, Segmented};
use nova_kit::overlays::{self, root_size};
use nova_kit::units::u;
use nova_shell::Route;

use super::{modal, settings};

/// The sheet's title, which a pointer to one of its pages names ("Customise > Skills"). British spelling, as the
/// project writes (DECISIONS: "colour").
pub const TITLE: &str = "Customise";

/// The sheet's width (Reason's 800): the pages' own insets live inside it.
const W: f32 = 800.;
/// The sheet's inset from the window's top and bottom edges (Reason's sheet floats, not edge to edge).
const EDGE: f32 = 60.;

/// The tabs: the page's `Route::Page` slug, then its label, in the sheet's order (Reason's Plugins,
/// Skills, Memory, Policies; ours carries People and Team instead of Memory and Policies).
const TABS: &[(&str, &str)] = &[
    ("plugins", "Plugins"),
    ("skills", "Skills"),
    ("people", "People"),
    ("team", "Team"),
];

/// The open tab and its page's arg (a "people/asks" sub-path), a global as the other sheets keep
/// theirs (see `AddDialog` in providers).
#[derive(Default)]
struct Tab(usize, String);
impl Global for Tab {}

/// `slug`'s tab and arg when it is a Customize page ("people/asks" → People, "asks").
fn entry(slug: &str) -> Option<(usize, &str)> {
    let (head, arg) = slug.split_once('/').unwrap_or((slug, ""));
    TABS.iter().position(|(s, _)| *s == head).map(|t| (t, arg))
}

/// Whether `slug` opens in the sheet, for [`settings::navigate`]'s redirect.
pub fn is_page(slug: &str) -> bool {
    entry(slug).is_some()
}

/// `route` is a Customize page: open the sheet on it and return true — the route stays. Callers
/// dispatching a `Route` (the sidebar's nav, [`settings::navigate`]) run this first.
pub fn open_for(route: &Route, window: &mut Window, cx: &mut App) -> bool {
    if let Route::Page(slug) = route {
        if is_page(slug) {
            open(slug, window, cx);
            return true;
        }
    }
    false
}

/// Opens the sheet on `slug`'s page ("people/asks" opens People on its asks).
pub fn open(slug: &str, window: &mut Window, cx: &mut App) {
    let (tab, arg) = entry(slug).unwrap_or((0, ""));
    let t = cx.default_global::<Tab>();
    t.0 = tab;
    t.1 = arg.to_string();
    let o = modal::overlay_plain(W, false, |window, cx| sheet(window, cx).into_any_element());
    overlays::open(o, window, cx);
}

fn sheet(window: &mut Window, cx: &mut App) -> Div {
    let (tab, arg) = {
        let t = cx.default_global::<Tab>();
        (t.0, t.1.clone())
    };
    let h = (root_size().1 - EDGE * 2.).max(360.);
    dialog::surface(cx)
        .debug_selector(|| "customize-sheet".into())
        .h(u(h))
        .child(dialog::head("customize", TITLE, Some("Plugins, skills, people and team for every session in this workspace".into()), cx))
        .child(
            div()
                .px(u(dialog::PAD))
                .pt(u(dialog::GAP))
                .pb(u(dialog::GAP))
                .flex()
                .flex_col()
                .child(
                    Segmented::view("customize-tabs", TABS.iter().map(|t| t.1), tab)
                        .on_change(|i, _, cx| {
                            cx.default_global::<Tab>().0 = i;
                            cx.refresh_windows();
                        }),
                ),
        )
        .child(
            div()
                .id("customize-body")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(
                    div()
                        .px(u(dialog::PAD))
                        .pb(u(dialog::PAD))
                        .child(page(tab, &arg, window, cx)),
                ),
        )
        .child(dialog::close("customize-close"))
}

/// The tab's page body, the same `Div` the routed page draws (`arg` is its sub-path, as in the route).
fn page(tab: usize, arg: &str, window: &mut Window, cx: &mut App) -> Div {
    match TABS[tab].0 {
        "plugins" => settings::tools::plugins(window, cx),
        "skills" => settings::skills::page(window, cx),
        "people" => settings::people::page(arg, window, cx),
        _ => settings::team::page(arg, window, cx),
    }
}
