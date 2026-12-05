//! The Customize sheet over the app (A9, Reason's): the Plugins and Skills pages as pill tabs in one card. People and
//! Team open on the same sheet on their own, with no tabs: who a person works with is no customisation (team screens
//! teardown). The pages left `Route::Page` for it ([`settings::navigate`] opens the sheet on their rows) and their
//! bodies are reused untouched. X, Escape and the scrim all close it.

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

/// The sheet's width (Reason's 800), narrower in a window that has not the room: the pages' own insets live inside it.
const W: f32 = 800.;
/// The sheet's least inset from the window's sides.
const SIDE: f32 = nova_kit::units::sp_8;
/// A page alone starts below the sheet's x.
const ALONE_TOP: f32 = dialog::CLOSE_INSET + dialog::CLOSE + nova_kit::units::sp_4;
/// The sheet's inset from the window's top and bottom edges (Reason's sheet floats, not edge to edge).
const EDGE: f32 = 60.;

/// The tabs: the page's `Route::Page` slug, then its label, in the sheet's order (Reason's Plugins, Skills, Memory,
/// Policies; ours keeps the first two).
const TABS: &[(&str, &str)] = &[("plugins", "Plugins"), ("skills", "Skills")];

/// The pages the sheet opens on their own, by slug and title.
const ALONE: &[(&str, &str)] = &[("people", "People"), ("team", "Team")];

/// What the sheet shows: a tab, or a page alone.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Shown {
    Tab(usize),
    Alone(&'static str),
}

/// What the sheet shows and its page's arg (a "people/asks" sub-path), a global as the other sheets keep theirs (see
/// `AddDialog` in providers).
struct Tab(Shown, String);
impl Global for Tab {}
impl Default for Tab {
    fn default() -> Self {
        Tab(Shown::Tab(0), String::new())
    }
}

/// What `slug` shows and its arg when it is a Customize page ("people/asks" → People, "asks").
fn entry(slug: &str) -> Option<(Shown, &str)> {
    let (head, arg) = slug.split_once('/').unwrap_or((slug, ""));
    let tab = TABS.iter().position(|(s, _)| *s == head).map(Shown::Tab);
    tab.or_else(|| ALONE.iter().find(|(s, _)| *s == head).map(|(s, _)| Shown::Alone(s))).map(|t| (t, arg))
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

/// Opens the sheet on `slug`'s page ("people/asks" opens People on its asks; "team/invite" opens Team with its
/// Invite's picker).
pub fn open(slug: &str, window: &mut Window, cx: &mut App) {
    let (shown, mut arg) = entry(slug).unwrap_or((Shown::Tab(0), ""));
    if shown == Shown::Alone("team") {
        settings::team::opened(cx);
        if arg == settings::team::INVITE_ARG {
            settings::team::invite_next();
            arg = "";
        }
    }
    let t = cx.default_global::<Tab>();
    t.0 = shown;
    t.1 = arg.to_string();
    let o = modal::overlay_sized(|window, cx| sheet(window, cx).into_any_element());
    overlays::open(o, window, cx);
}

fn sheet(window: &mut Window, cx: &mut App) -> Div {
    let (shown, arg) = {
        let t = cx.default_global::<Tab>();
        (t.0, t.1.clone())
    };
    let (ww, wh) = root_size();
    let h = (wh - EDGE * 2.).max(360.);
    let card = dialog::surface(cx).debug_selector(|| "customize-sheet".into()).w(u(W.min(ww - SIDE * 2.))).h(u(h));
    let tab = match shown {
        Shown::Tab(i) => i,
        // A page alone has no head: its own title row starts under the sheet's x, so the row's action stands clear of it.
        Shown::Alone(slug) => return card.child(body(page(slug, &arg, window, cx).pt(u(ALONE_TOP)))).child(dialog::close("customize-close")),
    };
    card.child(dialog::head("customize", TITLE, Some("Plugins and skills for every session in this workspace".into()), cx))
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
                            cx.default_global::<Tab>().0 = Shown::Tab(i);
                            cx.refresh_windows();
                        }),
                ),
        )
        .child(body(page(TABS[tab].0, &arg, window, cx)))
        .child(dialog::close("customize-close"))
}

/// The sheet's scrolling body round a page.
fn body(page: Div) -> impl IntoElement {
    div().id("customize-body").flex_1().min_h_0().overflow_y_scroll().child(div().px(u(dialog::PAD)).pb(u(dialog::PAD)).child(page))
}

/// The page body, the same `Div` the routed page draws (`arg` is its sub-path, as in the route).
fn page(slug: &str, arg: &str, window: &mut Window, cx: &mut App) -> Div {
    match slug {
        "plugins" => settings::tools::plugins(window, cx),
        "skills" => settings::skills::page(window, cx),
        "people" => settings::ui::column(ALONE[0].1, None, cx).child(settings::people::page(arg, window, cx)),
        _ => settings::team::page(arg, window, cx),
    }
}
