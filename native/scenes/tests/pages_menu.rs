//! ui-w20: Settings keeps only settings. People, Team and Skills live in the Customize sheet, over the screen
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
    // A pane slides and a dialog fades: wait out the motion the click started.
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
    // The Tools page's own first row (its audience line is gone: minimal friction).
    assert!(vcx.debug_bounds("connector-github").is_some(), "the Tools page draws in the sheet");
    assert_eq!(vcx.update(|_, cx| nova.read(cx).route.clone()), Route::Home);
    click(vcx, "settings-back");
    assert!(vcx.debug_bounds("settings-sheet").is_none(), "Back to app closes the sheet");
}

/// Contract change (people manage memory from Home, beside Docs and Usage, not in Settings): Memory is the fourth view
/// of Home's switch, so Settings, Memory opens it by any path: a launch on it, a link inside the Settings sheet (a
/// Pilot's Memory row), a sub-path of the old page, a saved route. The name is kept from when Memory was a Settings
/// page beside Pilots; Settings, Memory is now the old page.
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

fn settled(vcx: &mut VisualTestContext) {
    frame(vcx);
    nova_kit::motion::run_out();
    vcx.update(|w, cx| { w.simulate_next_frame(cx); });
    frame(vcx);
}

fn home(cx: &mut TestAppContext) -> (gpui::Entity<Nova>, &mut VisualTestContext) {
    cx.update(nova_kit::theme::init);
    let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
    vcx.update(|window, _| window.activate_window());
    settled(vcx);
    settled(vcx);
    (nova, vcx)
}

fn go(vcx: &mut VisualTestContext, route: Route) {
    vcx.update(|w, cx| nova_scenes::pages::settings::navigate(route, w, cx));
    settled(vcx);
}

fn escape(vcx: &mut VisualTestContext) {
    vcx.simulate_keystrokes("escape");
    settled(vcx);
    assert!(vcx.debug_bounds("customize-sheet").is_none(), "Escape closes the sheet");
}

/// Contract change (team screens teardown): who a person works with is no customisation. People and Team open on the
/// same sheet on their own, with no tabs, over the route they were opened from; Customise keeps Plugins and Skills.
/// Each body is the page's own, and Escape closes each. (Memory left the sheet earlier for Home's switch.)
#[gpui::test]
fn people_and_team_open_on_their_own_sheet_and_customise_keeps_two_tabs(cx: &mut TestAppContext) {
    let (nova, vcx) = home(cx);
    go(vcx, Route::Page("people".into()));
    assert!(vcx.debug_bounds("customize-sheet").is_some(), "navigate opens the sheet");
    assert_eq!(vcx.update(|_, cx| nova.read(cx).route.clone()), Route::Home, "route stays Home");
    // the relay waits behind Advanced, so the People body is its Friends card.
    assert!(vcx.debug_bounds("people-friends").is_some(), "People body");
    assert!(vcx.debug_bounds("customize-tabs-seg0").is_none(), "People has no tabs");
    escape(vcx);
    go(vcx, Route::Page("team".into()));
    assert!(vcx.debug_bounds("team-members").is_some(), "Team body");
    assert!(vcx.debug_bounds("customize-tabs-seg0").is_none() && vcx.debug_bounds("people-friends").is_none(), "Team alone");
    escape(vcx);
    go(vcx, Route::Page("plugins".into()));
    assert!(vcx.debug_bounds("customize-tabs-seg1").is_some(), "Plugins and Skills");
    assert!(vcx.debug_bounds("customize-tabs-seg2").is_none(), "no People or Team tab");
    escape(vcx);
    assert_eq!(vcx.update(|_, cx| nova.read(cx).route.clone()), Route::Home);
}

/// Team is reached from the workspace the person is in: the switcher's head opens it, and Invite people opens it with
/// its Invite's picker already open (no Settings page between).
#[gpui::test]
fn the_switcher_opens_team_from_its_head_and_invite_people_opens_the_picker(cx: &mut TestAppContext) {
    let (_nova, vcx) = home(cx);
    click(vcx, "sb-workspace");
    click(vcx, "ws-team");
    assert!(vcx.debug_bounds("team-members").is_some(), "the head opens Team");
    assert!(vcx.debug_bounds("settings-sheet").is_none(), "not Settings");
    escape(vcx);
    click(vcx, "sb-workspace");
    // The sample's three workspaces, then New workspace, then Invite people.
    click(vcx, "ws-row-4");
    settled(vcx);
    assert!(vcx.debug_bounds("team-members").is_some(), "Invite people opens Team");
    assert!(vcx.debug_bounds("team-invite-menu-add").is_some(), "with its picker open");
    assert!(vcx.debug_bounds("settings-sheet").is_none(), "not Settings, Members");
}

/// The switcher's head says who is in the workspace, not the person's name again (the sidebar's footer says that):
/// the sample's Harbor has four members, and on Personal it is the person alone.
#[gpui::test]
fn the_switchers_head_says_how_many_are_in_the_workspace(cx: &mut TestAppContext) {
    let (_nova, vcx) = home(cx);
    let head = |vcx: &mut VisualTestContext| vcx.update(|w, cx| nova_kit::typeface::words_in(|| w.draw(cx).clear(cx)).1);
    click(vcx, "sb-workspace");
    let words = head(vcx);
    assert!(words.iter().any(|w| w == "4 members"), "Harbor's head: {words:?}");
    vcx.simulate_keystrokes("escape");
    settled(vcx);
    click(vcx, "sb-workspace");
    click(vcx, "ws-row-2");
    click(vcx, "sb-workspace");
    let words = head(vcx);
    // Personal's own row says it too, so the head is the second.
    assert_eq!(words.iter().filter(|w| *w == "Just you").count(), 2, "Personal's head and row: {words:?}");
}

/// The sheet fits the smallest window: an 800 wide card was cut off on the left of a 720 one.
#[gpui::test]
fn the_sheet_fits_the_smallest_window(cx: &mut TestAppContext) {
    let (_nova, vcx) = home(cx);
    vcx.simulate_resize(gpui::size(gpui::px(720.), gpui::px(720.)));
    settled(vcx);
    for page in ["team", "plugins"] {
        go(vcx, Route::Page(page.into()));
        let sheet = vcx.debug_bounds("customize-sheet").expect("the sheet");
        assert!(sheet.left() >= gpui::px(0.) && sheet.right() <= gpui::px(720.), "{page}: {sheet:?}");
        if page == "team" {
            // Its title row's Invite stands clear of the sheet's x (it ran under it).
            let (x, invite) = (vcx.debug_bounds("customize-close").expect("the x"), vcx.debug_bounds("team-invite").expect("Invite"));
            assert!(!x.intersects(&invite), "{x:?} over {invite:?}");
        }
        escape(vcx);
    }
}

#[test]
fn the_settings_nav_lists_none_of_the_menu_pages() {
    let slugs: Vec<&str> = nova_scenes::pages::settings::GROUPS.iter().flat_map(|(_, rows)| rows.iter().map(|r| r.0)).collect();
    for (page, ..) in nova_shell::sidebar::PAGES {
        assert!(!slugs.contains(page), "{page} left Settings");
    }
    // Contract change: Metrics is part of Settings, Usage, not a page of its own. Contract change (memory is managed
    // from Home, beside Docs and Usage): Memory left Settings for Home's switch; it sat beside Pilots.
    assert_eq!(nova_shell::sidebar::PAGES.iter().map(|p| p.0).collect::<Vec<_>>(), ["people", "team", "skills"]);
    assert!(slugs.contains(&"pilots") && slugs.contains(&"tools"), "Pilots and Tools stay: {slugs:?}");
    assert!(!slugs.contains(&"memory"), "Memory is Home's, not a setting: {slugs:?}");
}
