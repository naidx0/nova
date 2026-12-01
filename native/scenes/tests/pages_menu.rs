//! ui-w20 (owner): Settings keeps only settings. People, Team and Skills live in the Customize sheet, over the screen
//! they were clicked on. UX batch 3 removes the footer's Customize palette as visual bloat: in-app routes still open the
//! sheet, and an old route to one of them (`Route::SettingsPage("people")`, a deep link, a toast's action) still draws
//! the standalone page. Memory is not a Settings page: it is the fourth view of Home's switch.

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

fn click(cx: &mut VisualTestContext, s: &'static str) {
    let at = cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} drawn")).center();
    cx.simulate_click(at, Modifiers::none());
    frame(cx);
    frame(cx);
    // A pane slides and a dialog fades (round 2, lane M): wait out the motion the click started.
    nova_kit::motion::run_out();
    cx.update(|w, cx| { w.simulate_next_frame(cx); });
    cx.run_until_parked();
}

#[gpui::test]
fn customize_leaves_the_footer_and_settings_stays_on_the_gear(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
    vcx.update(|window, _| window.activate_window());
    frame(vcx);
    nova_kit::motion::run_out();
    vcx.update(|w, cx| { w.simulate_next_frame(cx); });
    frame(vcx);
    frame(vcx);
    nova_kit::motion::run_out();
    vcx.update(|w, cx| { w.simulate_next_frame(cx); });
    frame(vcx);
    // UX batch 3 contract change: the palette button was footer bloat. Customize still opens through its routes; it no
    // longer takes room from the person's name beside the Settings gear.
    assert!(vcx.debug_bounds("sb-pages").is_none(), "no Customize button in the footer");
    assert!(vcx.debug_bounds("sb-pages-menu-settings").is_none(), "no second way to Settings beside the gear");
    vcx.update(|w, cx| nova_scenes::pages::settings::navigate(Route::Page("plugins".into()), w, cx));
    frame(vcx);
    nova_kit::motion::run_out();
    vcx.update(|w, cx| { w.simulate_next_frame(cx); });
    frame(vcx);
    assert!(vcx.debug_bounds("customize-sheet").is_some(), "a Customize route opens its sheet");
    assert_eq!(vcx.update(|_, cx| nova.read(cx).route.clone()), Route::Home, "the sheet keeps the route it opened over");
    assert!(vcx.debug_bounds("plugin-add").is_some(), "the Plugins body draws on the sheet's first tab");
    assert!(vcx.debug_bounds("settings-nav").is_none(), "no Settings rail");
    assert!(vcx.debug_bounds("settings-close").is_none(), "no Settings X");
    click(vcx, "customize-close");
    assert!(vcx.debug_bounds("customize-sheet").is_none(), "the sheet's X closes it");

    // Settings is the gear beside it: A9b opens it as the Settings sheet over the app.
    click(vcx, "sb-glyph-settings");
    let r = vcx.update(|_, cx| nova.read(cx).route.clone());
    assert_eq!(r, Route::Home, "the Settings sheet keeps the route underneath: {r:?}");
    assert!(vcx.debug_bounds("settings-sheet").is_some(), "Settings opens its sheet");
    assert!(vcx.debug_bounds("settings-nav").is_some(), "with its rail");
    assert!(vcx.debug_bounds("settings-back").is_some(), "with Back to app");
    // A rail row swaps the page inside the sheet; the route still does not move.
    click(vcx, "settings-nav-tools-label");
    // The Tools page's own first row (its audience line is gone: Max's rule, walk r6, "minimal friction").
    assert!(vcx.debug_bounds("connector-github").is_some(), "the Tools page draws in the sheet");
    assert_eq!(vcx.update(|_, cx| nova.read(cx).route.clone()), Route::Home);
    click(vcx, "settings-back");
    assert!(vcx.debug_bounds("settings-sheet").is_none(), "Back to app closes the sheet");
}

/// Contract change (owner: "we talked about the new memory system unless he's in settings. I want people to manage it
/// I think for home, you know we have Home docs usage one of those should be memory"): Memory is the fourth view of
/// Home's switch, so Settings, Memory opens it by any path: a launch on it, a link inside the Settings sheet (a Pilot's
/// Memory row), a sub-path of the old page, a saved route. The name is kept from when Memory was a Settings page beside
/// Pilots; Settings, Memory is now the old page.
#[gpui::test]
fn memorys_old_page_opens_settings_memory(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("memory".into()), Chrome::Mac));
    frame(vcx);
    assert_eq!(vcx.update(|_, cx| nova.read(cx).route.clone()), nova_shell::sidebar::memory(), "a launch on Settings, Memory");
    assert!(vcx.debug_bounds("memory-part").is_some(), "draws Memory");
    assert!(vcx.debug_bounds("home-view-seg3").is_some(), "under Home's switch");
    assert!(vcx.debug_bounds("settings-nav").is_none(), "no Settings rail");
    // A link inside the Settings sheet that still names Settings, Memory: the sheet closes over Memory.
    vcx.update(|_, cx| {
        nova.update(cx, |n, cx| {
            n.route = Route::Home;
            cx.notify();
        })
    });
    frame(vcx);
    vcx.update(|w, cx| nova_scenes::pages::settings::navigate(Route::SettingsPage("pilots".into()), w, cx));
    frame(vcx);
    nova_kit::motion::run_out();
    vcx.update(|w, cx| { w.simulate_next_frame(cx); });
    frame(vcx);
    assert!(vcx.debug_bounds("settings-sheet").is_some(), "the Settings sheet, on Pilots");
    vcx.update(|w, cx| nova_scenes::pages::settings::navigate(Route::SettingsPage("memory".into()), w, cx));
    frame(vcx);
    nova_kit::motion::run_out();
    vcx.update(|w, cx| { w.simulate_next_frame(cx); });
    frame(vcx);
    assert_eq!(vcx.update(|_, cx| nova.read(cx).route.clone()), nova_shell::sidebar::memory(), "the link moves the route to Memory");
    assert!(vcx.debug_bounds("settings-sheet").is_none(), "and the sheet closes over it");
    assert!(vcx.debug_bounds("memory-part").is_some(), "on Memory");
    vcx.update(|_, cx| {
        nova.update(cx, |n, cx| {
            n.route = Route::SettingsPage("people/asks".into());
            cx.notify();
        })
    });
    frame(vcx);
    assert_eq!(vcx.update(|_, cx| nova.read(cx).route.clone()), Route::Page("people/asks".into()), "a sub-path keeps its path");
    assert_eq!(Route::SettingsPage("team".into()).moved(), Some(Route::Page("team".into())));
    assert_eq!(Route::SettingsPage("tools".into()).moved(), None, "a real setting stays in Settings");
    assert_eq!(Route::SettingsPage("memory".into()).moved(), Some(nova_shell::sidebar::memory()), "Memory left Settings");
    assert_eq!(Route::Page("memory/ann".into()).moved(), Some(nova_shell::sidebar::memory()), "the old page's sub-path");
    assert_eq!(nova_shell::sidebar::memory().moved(), None, "Memory stays");
    assert_eq!(nova_scenes::decode_route(&nova_scenes::encode_route(&Route::SettingsPage("memory".into())).unwrap()), Some(nova_shell::sidebar::memory()), "restored as Memory");
    assert_eq!(nova_scenes::decode_route(&nova_scenes::encode_route(&nova_shell::sidebar::memory()).unwrap()), Some(nova_shell::sidebar::memory()), "Memory reopens on Memory");
}

#[gpui::test]
fn the_customize_sheet_swaps_pages_on_its_tabs_and_escape_closes(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
    vcx.update(|window, _| window.activate_window());
    frame(vcx);
    nova_kit::motion::run_out();
    vcx.update(|w, cx| { w.simulate_next_frame(cx); });
    frame(vcx);
    frame(vcx);
    nova_kit::motion::run_out();
    vcx.update(|w, cx| { w.simulate_next_frame(cx); });
    frame(vcx);
    // A9: the sheet is one card with the four pill tabs; each tab reuses the page's own body. Contract change (owner:
    // "I didn't really see it in play anywhere"): Memory left the sheet, where it was the third tab; it is now a view of
    // Home's switch.
    vcx.update(|w, cx| nova_scenes::pages::settings::navigate(Route::Page("people".into()), w, cx));
    frame(vcx);
    nova_kit::motion::run_out();
    vcx.update(|w, cx| { w.simulate_next_frame(cx); });
    frame(vcx);
    assert!(vcx.debug_bounds("customize-sheet").is_some(), "navigate opens the sheet");
    assert_eq!(vcx.update(|_, cx| nova.read(cx).route.clone()), Route::Home, "route stays Home");
    // Walk Dec 1: the relay waits behind Advanced, so the People body is its Friends card.
    assert!(vcx.debug_bounds("people-friends").is_some(), "People body");
    assert!(vcx.debug_bounds("customize-tabs-seg3").is_some(), "four pill tabs drawn");
    assert!(vcx.debug_bounds("customize-tabs-seg4").is_none(), "no fifth, Memory, tab");
    // Tab Team swaps the body in place — the sheet does not close, the route does not move.
    click(vcx, "customize-tabs-seg3");
    assert!(vcx.debug_bounds("team-members").is_some(), "Team body under the Team tab");
    assert!(vcx.debug_bounds("people-relay").is_none(), "People body swapped out");
    assert_eq!(vcx.update(|_, cx| nova.read(cx).route.clone()), Route::Home);
    // Escape closes, the app is still on Home.
    vcx.simulate_keystrokes("escape");
    frame(vcx);
    nova_kit::motion::run_out();
    vcx.update(|w, cx| { w.simulate_next_frame(cx); });
    frame(vcx);
    assert!(vcx.debug_bounds("customize-sheet").is_none(), "Escape closes the sheet");
    assert_eq!(vcx.update(|_, cx| nova.read(cx).route.clone()), Route::Home);
}

#[test]
fn the_settings_nav_lists_none_of_the_menu_pages() {
    let slugs: Vec<&str> = nova_scenes::pages::settings::GROUPS.iter().flat_map(|(_, rows)| rows.iter().map(|r| r.0)).collect();
    for (page, ..) in nova_shell::sidebar::PAGES {
        assert!(!slugs.contains(page), "{page} left Settings");
    }
    // Contract change (review 9): Metrics is part of Settings, Usage, not a page of its own. Contract change (owner: "I
    // want people to manage it I think for home, you know we have Home docs usage one of those should be memory"):
    // Memory left Settings for Home's switch; it sat beside Pilots.
    assert_eq!(nova_shell::sidebar::PAGES.iter().map(|p| p.0).collect::<Vec<_>>(), ["people", "team", "skills"]);
    assert!(slugs.contains(&"pilots") && slugs.contains(&"tools"), "Pilots and Tools stay: {slugs:?}");
    assert!(!slugs.contains(&"memory"), "Memory is Home's, not a setting: {slugs:?}");
}
