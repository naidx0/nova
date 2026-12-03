//! The Web search row on Tools, in each state a person meets it, always one line under its name: not connected
//! (Connect), waiting for its sign-in (Sign in, Advanced for a key), connected (Manage) and out of credits (the one
//! sentence that names the day they come back, and only what can end it: Sign in, a key under Advanced).
//! Contract change: the row said a search's cost on a second line before connecting; it has no second line now.

use gpui::{TestAppContext, VisualTestContext};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn scene(cx: &mut TestAppContext, id: &'static str) -> VisualTestContext {
    cx.update(nova_kit::theme::init);
    let route = match id {
        "614" => Route::SettingsPage("tools".into()),
        _ => nova_scenes::registry::SCENES.iter().find(|s| s.id == id).map(|s| (s.route)()).unwrap_or_else(|| panic!("scene {id}")),
    };
    let (_, vcx) = cx.add_window_view(move |_, _| Nova::new(route.clone(), Chrome::Mac));
    let vcx = vcx.clone();
    vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1400.)));
    vcx.run_until_parked();
    vcx
}

fn drawn(vcx: &mut VisualTestContext, sel: &'static str) -> bool {
    vcx.debug_bounds(sel).is_some()
}

/// The Web search row is as high as a plain catalogue row (Linear: its name and one line under it), so nothing under
/// its one line made it taller.
fn one_line(vcx: &mut VisualTestContext) {
    let row = vcx.debug_bounds("connector-web-search").expect("the Web search row");
    let plain = vcx.debug_bounds("connector-linear").expect("a plain one-line row");
    assert_eq!(row.size.height, plain.size.height, "the Web search row is one line under its name: {row:?} {plain:?}");
}

#[gpui::test]
fn not_connected_offers_connect_and_says_nothing_else(cx: &mut TestAppContext) {
    let mut v = scene(cx, "614");
    assert!(drawn(&mut v, "connector-web-search"), "the row is in the catalogue");
    assert!(drawn(&mut v, "connector-connect-web-search"));
    one_line(&mut v);
    assert!(!drawn(&mut v, "connector-manage-web-search"));
}

#[gpui::test]
fn waiting_for_its_sign_in_offers_sign_in_and_a_key_under_advanced(cx: &mut TestAppContext) {
    let mut v = scene(cx, "614ws");
    assert!(drawn(&mut v, "connector-web-search-sign-in"));
    assert!(drawn(&mut v, "connector-web-search-advanced"), "a pasted key is the fallback, folded");
    one_line(&mut v);
}

#[gpui::test]
fn connected_shows_manage_and_no_cost_line(cx: &mut TestAppContext) {
    let mut v = scene(cx, "614wc");
    assert!(drawn(&mut v, "connector-manage-web-search"));
    assert!(drawn(&mut v, "connector-web-search-state"));
    one_line(&mut v);
    assert!(!drawn(&mut v, "connector-connect-web-search"));
}

#[gpui::test]
fn out_of_credits_offers_only_what_can_end_it_in_one_sentence(cx: &mut TestAppContext) {
    let mut v = scene(cx, "614wx");
    // Try again only lists the tools, which costs nothing and so can never clear it.
    assert!(!drawn(&mut v, "connector-web-search-retry"), "no Try again: it cannot end out of credits");
    assert!(drawn(&mut v, "connector-web-search-sign-in"), "signing in ends it");
    assert!(drawn(&mut v, "connector-web-search-advanced"), "another key ends it, folded under Advanced");
    assert!(drawn(&mut v, "connector-manage-web-search"), "still set up");
    // The row's one sentence says when; no second line.
    one_line(&mut v);
}
