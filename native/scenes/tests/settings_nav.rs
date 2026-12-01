//! Settings navigation driven through GPUI's test app: the settings nav and a list row route the
//! window's root view, and a toggle row writes the settings store.

use gpui::{point, px, Modifiers, TestAppContext, VisualTestContext};
use nova_scenes::pages::settings::state::Ui;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

/// The header's height (zoom 1); the nav and the page column are aimed from where they are drawn.
const BODY_Y: f32 = 52.0;

fn open(cx: &mut TestAppContext, route: Route) -> (gpui::Entity<Nova>, &mut VisualTestContext) {
    cx.update(nova_kit::theme::init);
    let (view, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    vcx.run_until_parked();
    (view, vcx)
}

/// The page column as drawn: its inset and its width are the page's to choose (48 a side, at most 880 and centred, the
/// spacing direction), so a click is aimed from the column, never from the old fixed inset.
fn column_x(cx: &mut VisualTestContext) -> f32 {
    f32::from(cx.debug_bounds("settings-column").expect("the page column").left())
}

fn column_w(cx: &mut VisualTestContext) -> f32 {
    f32::from(cx.debug_bounds("settings-column").expect("the page column").size.width)
}

/// Where a control is drawn, and a check that the aimed point is on it.
fn aim(cx: &mut VisualTestContext, sel: &'static str, at: gpui::Point<gpui::Pixels>) -> gpui::Point<gpui::Pixels> {
    let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drawn"));
    assert!(b.contains(&at), "the click at {at:?} is on {sel} {b:?}");
    at
}

#[gpui::test]
fn the_settings_nav_opens_each_page(cx: &mut TestAppContext) {
    let (nova, cx) = open(cx, Route::Settings);
    // Contract change (owner, 22:51Z: a bigger nav rail): group label centre 32, first row centre 26 under it, rows
    // NAV_ROW apart, the next label 32 under the last row. Good Company BRAND.md 18 regrouped the nav into You and
    // Workspace: "Appearance" is the second row of You; "Pilots" opens the group after it.
    // Contract change (walk-r2 lane L, Reason 06): Settings opens on Overview, the first row of a first group drawn with no label: its first row's centre is FIRST_ROW_C under the top, so
    // Appearance is two rows under it.
    // Contract change (owner, Nov 28 2026: "Settings opens up really large now", "a little thinner and smaller"): the
    // sheet is a capped card centred in the window, so the rows are aimed from the nav rail as drawn, not from the
    // sidebar's edge and the header.
    let nav = cx.debug_bounds("settings-nav").expect("the nav rail");
    let (nav_x, nav_y) = (f32::from(nav.left()), f32::from(nav.top()));
    let row = nova_scenes::pages::settings::NAV_ROW;
    let first = nova_scenes::pages::settings::FIRST_ROW_C;
    cx.simulate_click(point(px(nav_x + 100.0), px(nav_y + first + 2.0 * row)), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| nova.read(cx).route.clone()), Route::SettingsPage("appearance".into()));
    // The last row of You is its row count less one under the first (derived: Chats joined You, B4).
    let you = nova_scenes::pages::settings::GROUPS[0].1.len() as f32;
    let pilots = first + row * (you - 1.0) + 32.0 + 26.0;
    cx.simulate_click(point(px(nav_x + 100.0), px(nav_y + pilots)), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| nova.read(cx).route.clone()), Route::SettingsPage("pilots".into()));
}

#[gpui::test]
fn a_pilot_row_opens_that_pilot(cx: &mut TestAppContext) {
    let (nova, cx) = open(cx, Route::SettingsPage("pilots".into()));
    let x = column_x(cx);
    // The second row, Scout, aimed at where it is drawn: the summed offsets went stale when the group card's padding
    // became Reason's 8 (Nov 27 walk); the click still lands 300 into the column, on that row.
    let scout = cx.debug_bounds("pilot-scout").expect("Scout's row");
    let at = aim(cx, "pilot-scout", point(px(x + 300.0), scout.center().y));
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| nova.read(cx).route.clone()), Route::SettingsPage("pilots/scout".into()));
}

#[gpui::test]
fn a_settings_switch_writes_the_store(cx: &mut TestAppContext) {
    let (_nova, cx) = open(cx, Route::SettingsPage("appearance".into()));
    // Appearance, "Bigger Pilot rows" (Good Company BRAND.md 18; it was General's "Compact sidebar", turned around):
    // its toggle ends the row's right slot. On by default, so a press turns the compact sidebar on in the store.
    let slot = cx.debug_bounds("bigger-pilot-rows-right").expect("the Bigger Pilot rows row's controls");
    let at = aim(cx, "bigger-pilot-rows", point(slot.right() - px(15.0), slot.center().y));
    let before = cx.update(|_, cx| cx.global::<Ui>().store.app("compact_sidebar").on());
    assert!(!before);
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    let after = cx.update(|_, cx| cx.global::<Ui>().store.app("compact_sidebar").on());
    assert!(after, "turning Bigger Pilot rows off turned the compact sidebar on in the store");
}

#[gpui::test]
fn a_choice_opens_its_menu_and_picks(cx: &mut TestAppContext) {
    // Contract change (walk-r2 lane L, Reason 06): Settings opens on Overview, the first row; General is its own page.
    let (_nova, cx) = open(cx, Route::SettingsPage("general".into()));
    // 601 "Language" is the third Startup row (Text size is a segmented control now, T41); its select is 28 tall and
    // ends the row's right slot.
    let slot = cx.debug_bounds("language-right").expect("the Language row's controls");
    let (right, row_centre) = (f32::from(slot.right()), f32::from(slot.center().y));
    aim(cx, "language", point(px(right - 20.0), px(row_centre)));
    let before = cx.update(|_, cx| cx.global::<Ui>().store.app("language").text());
    cx.simulate_click(point(px(right - 20.0), px(row_centre)), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.update(|_, cx| cx.global::<Ui>().menu.is_some()), "the menu opened");
    assert!(cx.update(|_, cx| nova_kit::overlays::open_id(cx).is_some()), "in the overlay layer");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.update(|_, cx| cx.global::<Ui>().menu.is_none()), "Escape closes the menu");
    cx.simulate_click(point(px(right - 20.0), px(row_centre)), Modifiers::none());
    cx.run_until_parked();
    // The current option is highlighted; Down moves to the next and Enter picks it.
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    let (value, open) = cx.update(|_, cx| (cx.global::<Ui>().store.app("language").text(), cx.global::<Ui>().menu.clone()));
    assert_eq!(value.as_ref(), "English", "Enter picked the (only) language, was {before}");
    assert_eq!(open, None, "picking closes the menu");
}

#[gpui::test]
fn reset_to_main_drops_a_workspaces_overrides(cx: &mut TestAppContext) {
    let (_nova, cx) = open(cx, Route::SettingsPage("workspaces".into()));
    let (x, cw) = (column_x(cx), column_w(cx));
    let count = |cx: &mut VisualTestContext| cx.update(|_, cx| cx.global::<Ui>().store.override_count("harbor"));
    assert_eq!(count(cx), 3);
    // 604: the panel head (28 tall) sits 24 below the title; "Reset to Main" ends at the column edge.
    cx.simulate_click(point(px(x + cw - 40.0), px(BODY_Y + 30.0 + 34.0 + 24.0 + 14.0)), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(count(cx), 0, "every row is From Main again");
}

#[gpui::test]
fn new_pilot_steps_through_its_questions_and_create_adds_the_pilot(cx: &mut TestAppContext) {
    // Contract change (owner, Nov 5, B5): New Pilot is one choice per step, no longer the mark editor alone.
    // The motion clock is the test's own: the closed card's 80 ms fade takes every click under a catcher, so on the
    // real clock a fast machine's first Next landed on it and a loaded one's did not (Nov 29 2026).
    nova_kit::motion::set_virtual_now(Some(std::time::Instant::now()));
    let (nova, cx) = open(cx, Route::SettingsPage("pilots".into()));
    // 605: New Pilot sits in the "Your Pilots" head, outside its card (spacing direction), at the column's right edge.
    let new = cx.debug_bounds("new-pilot").expect("New Pilot");
    let (x, cw) = (column_x(cx), column_w(cx));
    assert!((f32::from(new.right()) - (x + cw)).abs() <= 1.0, "New Pilot ends at the column's edge");
    cx.simulate_click(new.center(), Modifiers::none());
    cx.run_until_parked();
    let route = |cx: &mut VisualTestContext| cx.update(|_, cx| nova.read(cx).route.clone());
    // Contract change (T10): New Pilot opens as a card over the list and the route stays; the page route is still
    // the same flow, so the steps below run on it.
    assert_eq!(route(cx), Route::SettingsPage("pilots".into()));
    assert!(cx.debug_bounds("modal-card").is_some(), "New Pilot is a card over the screen");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    nova_kit::motion::run_out();
    cx.update(|_, cx| {
        nova.update(cx, |v, cx| {
            v.route = Route::SettingsPage("pilots/new".into());
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert_eq!(route(cx), Route::SettingsPage("pilots/new".into()));
    // Contract change (owner, Nov 29: chat-style setup is dropped): New Pilot is the first run's "Make it yours" form;
    // the name is typed and Create Pilot makes it.
    let name = cx.debug_bounds("describe-pilot-name").expect("the name field");
    cx.simulate_click(name.center(), Modifiers::none());
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" });
    cx.simulate_input("Marlow");
    cx.run_until_parked();
    assert!(cx.debug_bounds("describe-foot").is_some(), "the form has its foot");
    assert_eq!(route(cx), Route::SettingsPage("pilots/new".into()), "nothing is made before Create");
    let create = cx.debug_bounds("describe-create:on").expect("Create Pilot");
    cx.simulate_click(create.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(route(cx), Route::Dm("Marlow".into()), "Create Pilot made it and opened its DM");
    nova_kit::motion::set_virtual_now(None);
}

#[gpui::test]
fn escape_cancels_the_mark_editor(cx: &mut TestAppContext) {
    let (nova, cx) = open(cx, Route::SettingsPage("pilots/scout/mark".into()));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| nova.read(cx).route.clone()), Route::SettingsPage("pilots/scout".into()));
}

/// Contract change (coordinator relay, Nov 29: "Preselect the first option so Next is never greyed out on arrival"):
/// the talk's optional steps and their Skip are gone with the talk; New Pilot arrives with every choice filled, so Create
/// Pilot is live at once and makes the Pilot as drafted.
#[gpui::test]
fn new_pilot_arrives_filled_and_creates_at_once(cx: &mut TestAppContext) {
    let (nova, cx) = open(cx, Route::SettingsPage("pilots/new".into()));
    let route = |cx: &mut VisualTestContext| cx.update(|_, cx| nova.read(cx).route.clone());
    assert!(cx.debug_bounds("describe-skip").is_none(), "nothing to skip");
    let name = cx.update(|_, cx| nova_scenes::pages::settings::describe::state(cx).draft.clone()).expect("a draft").name;
    assert!(!name.is_empty(), "a free name arrives filled");
    let create = cx.debug_bounds("describe-create:on").expect("Create Pilot is live");
    cx.simulate_click(create.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(route(cx), Route::Dm(name.into()), "Create Pilot made it as drafted");
}

#[gpui::test]
fn agent_rows_are_one_line_and_add_agent_opens_the_local_agent_form(cx: &mut TestAppContext) {
    // Owner 22:51Z: provider rows on the Agents screen can condense; Add agent did nothing. Contract change (review 9,
    // Nov 20 2026: "give them enough spacing"): one line still, 52 tall instead of 40.
    let (nova, cx) = open(cx, Route::SettingsPage("agents".into()));
    let route = |cx: &mut VisualTestContext| cx.update(|_, cx| nova.read(cx).route.clone());
    let first = cx.debug_bounds("agent-row-0").expect("the first agent row");
    assert_eq!(f32::from(first.size.height), nova_scenes::pages::settings::developer::AGENT_ROW, "one line");
    // Contract change: every Settings list shares the kit's row height (was 52 here).
    assert_eq!(nova_scenes::pages::settings::developer::AGENT_ROW, nova_kit::controls::ITEM_H);
    let add = cx.debug_bounds("add-agent").expect("Add agent");
    cx.simulate_click(add.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(route(cx), Route::SettingsPage("agents/new".into()));
    // Contract change (review 8, Nov 20 2026, T3 Code's Add provider > Local ACP command): Add agent is the form for
    // an agent of the person's own (name, program, arguments); the agents Sequence knows are already listed, one click
    // each. It was a provider, model and effort picked into a preset row.
    assert!(cx.debug_bounds("agent-new-local").is_some(), "the local agent form");
    for sel in ["local-agent-name", "local-agent-command", "local-agent-args"] {
        assert!(cx.debug_bounds(sel).is_some(), "{sel}");
    }
    assert!(cx.debug_bounds("agent-new-provider").is_none(), "no preset picker");
    let done = cx.debug_bounds("agent-new-done").expect("Done");
    // Contract change (owner 02:03Z): the kit's large button is the card's pill (36; it was 44).
    assert_eq!(f32::from(done.size.height), nova_kit::controls::card::PILL_H, "the kit's large button");
    cx.simulate_click(done.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(route(cx), Route::SettingsPage("agents".into()));
}

/// Review 8 (Nov 20 2026, "every provider T3 Code offers ... adding an agent is one click: sign in, install the CLI,
/// or update it"): the sample's Agents list is every agent program the registry knows, in its order, each with its one
/// click (Install, Get it, Connect or the update pill naming its version), local models are on the page, and Hermes is
/// not listed as an agent.
#[gpui::test]
fn every_known_agent_is_listed_with_its_one_click_action(cx: &mut TestAppContext) {
    use nova_scenes::pages::settings::{clis, developer};
    let (_nova, cx) = open(cx, Route::SettingsPage("agents".into()));
    let (list, latest) = developer::sample_agents();
    let kinds = |l: &[clis::Cli]| l.iter().map(|c| c.kind.clone()).collect::<Vec<_>>();
    assert_eq!(kinds(&list), kinds(&clis::known()), "every known agent, in the registry's order");
    let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    let (mut install, mut get, mut connect, mut update) = (0, 0, 0, 0);
    for (i, c) in list.iter().enumerate() {
        assert!(cx.debug_bounds(leak(format!("agent-row-{i}"))).is_some(), "{} has its row", c.name);
        let mut has = |sel: &str| cx.debug_bounds(leak(format!("{sel}-{i}"))).is_some();
        if !c.installed() {
            assert!(has("agent-install") || has("agent-get"), "{}: not installed, one click to install or get it", c.name);
        }
        install += usize::from(has("agent-install"));
        get += usize::from(has("agent-get"));
        connect += usize::from(has("agent-connect"));
        update += usize::from(has("agent-update"));
        assert!(!c.name.to_lowercase().contains("hermes"), "Hermes is not an agent program here");
    }
    assert!(install >= 1 && get >= 1 && connect >= 1 && update >= 1, "control: every one-click state is drawn: {install} {get} {connect} {update}");
    // Contract change (review 12, Nov 24): Gemini CLI is listed nowhere, so the CLI behind its latest release is Grok's.
    assert!(!list.iter().any(|c| c.kind == "gemini"), "Gemini CLI is not a known agent");
    let grok = list.iter().find(|c| c.kind == "grok").expect("Grok");
    let line = clis::provider_line(grok, latest.iter().find(|(k, _)| k == "grok").map(|(_, v)| v.as_str()));
    assert_eq!(developer::update_words(&line), "Update to 0.5.0", "the tooltip names the version it moves to");
    // Settings condensation, slice 4: Agents is a tab of Models, and local models are set up once, on Providers.
    assert!(cx.debug_bounds("agents-local-models").is_none(), "no second Local models card on the Agents tab");
    // Contract change (Nov 23): the tab count follows MODELS_TABS (Modes left it), not a hand number.
    // Contract change (walk r6, one look to switch a view): the tabs are the kit's view switch, its segments
    // `models-tabs-seg<i>`.
    for i in 0..developer::MODELS_TABS.len() {
        assert!(cx.debug_bounds(Box::leak(format!("models-tabs-seg{i}").into_boxed_str())).is_some(), "the Models tab row is drawn ({i})");
    }
    assert!(cx.debug_bounds(Box::leak(format!("models-tabs-seg{}", developer::MODELS_TABS.len()).into_boxed_str())).is_none(), "no tab past the list");
    assert!(cx.debug_bounds("local-agent-name").is_none(), "an agent of your own is added from Add agent");
}

#[gpui::test]
fn import_is_one_click_with_one_line_of_result(cx: &mut TestAppContext) {
    // Owner 22:51Z: "Import one click".
    let (_nova, cx) = open(cx, Route::SettingsPage("import".into()));
    let all = cx.debug_bounds("import-all").expect("Import everything");
    let before = cx.update(|_, cx| cx.global::<Ui>().imported.clone());
    cx.simulate_click(all.center(), Modifiers::none());
    cx.run_until_parked();
    let (imported, line) = cx.update(|_, cx| (cx.global::<Ui>().imported.clone(), cx.global::<Ui>().import_line.clone()));
    // 1039: the sample reads no agent's files, and says so instead of pretending something came in.
    assert_eq!(imported, before, "no history is said to have come in");
    assert_eq!(line.as_deref(), Some("Sample data: import needs your real profile"));
}

/// 1038 (owner, walk Nov 12: "you don't have any of them installed. Why are these buttons so small"): a missing agent
/// shows Install, the settings-row pill, when `clis::install_spec` found an installer; none where it found none, and
/// none on an installed one. The click goes to the install; the seeded command names a program that is on no PATH, so
/// the install fails closed (nothing runs) and says so.
#[gpui::test]
fn a_missing_agent_offers_install_at_the_row_pill_size(cx: &mut TestAppContext) {
    use nova_scenes::pages::settings::clis::{self, Cli, Install, SignIn};
    let cli = |kind: &str, name: &str, path: Option<&str>, install: Option<Install>| Cli {
        kind: kind.into(),
        name: name.to_string().into(),
        path: path.map(Into::into),
        version: None,
        sign_in: SignIn::SignedIn,
        account: None,
        env: vec![],
        cwd: None,
        install,
    };
    let fake = Install::Command { argv: vec!["seq-no-such-installer-1038".into(), "install".into(), "codex".into()], method: "npm" };
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        clis::set(cx, vec![cli("claude", "Claude Code", Some("/x/claude"), None), cli("codex", "Codex", None, Some(fake)), cli("grok", "Grok", None, None)]);
    });
    let (_nova, cx) = open(cx, Route::SettingsPage("agents".into()));
    assert!(cx.debug_bounds("agent-install-0").is_none(), "an installed agent has no Install");
    assert!(cx.debug_bounds("agent-install-2").is_none(), "no installer found: no Install");
    let pill = cx.debug_bounds("agent-install-1").expect("a missing agent with an installer shows Install");
    assert_eq!(f32::from(pill.size.height), nova_kit::controls::PillSize::Small.height(), "the settings-row pill");
    let row = cx.debug_bounds("agent-row-1").expect("its row");
    assert!((f32::from(pill.center().y) - f32::from(row.center().y)).abs() < 1.0, "centred in its row");
    cx.simulate_click(pill.center(), Modifiers::none());
    cx.run_until_parked();
    let toasts: Vec<String> = cx.update(|_, cx| nova_kit::overlays::layer(cx).read(cx).toast_texts().into_iter().map(|t| t.to_string()).collect());
    assert!(toasts.iter().any(|t| t.contains("install did not finish")), "the click ran the install, which failed closed: {toasts:?}");
}

/// 1038 (owner, walk Nov 12: "the other computer's code button looks way too big compared to the box it's in"): the
/// code field and its Connect share one height and one vertical centre.
/// Contract change (617 Add sheet): the field is in the Add sheet and Connect leads the decision row under it, so the
/// two no longer share a row: Connect is never taller than the field it sends, and starts at the field's left edge.
#[gpui::test]
fn the_pairing_code_connect_is_no_bigger_than_its_field(cx: &mut TestAppContext) {
    let (_nova, cx) = open(cx, Route::SettingsPage("devices/add_computer".into()));
    for _ in 0..3 {
        cx.update(|w, cx| w.draw(cx).clear(cx));
        cx.run_until_parked();
    }
    let field = cx.debug_bounds("pair-code-field").expect("the code field");
    let go = cx.debug_bounds("pair-code-connect").expect("its Connect");
    assert!(go.size.height <= field.size.height, "no taller than the field: {go:?} {field:?}");
    assert!((f32::from(field.left()) - f32::from(go.left())).abs() < 0.5, "one left edge: {go:?} {field:?}");
}

/// 1037 (owner: "since we're not really logging into things, it should be more of a profile"): the nav says Profile,
/// never Account. (The Profile row's second line is gone, Nov 23: settings_account asserts the name stands alone.)
#[test]
fn the_settings_nav_says_profile_and_never_account() {
    let labels: Vec<&str> = nova_scenes::pages::settings::GROUPS.iter().flat_map(|(_, rows)| rows.iter().map(|r| r.3)).collect();
    assert!(labels.contains(&"Profile"), "the nav lists Profile: {labels:?}");
    assert!(!labels.iter().any(|l| l.contains("Account")), "the nav lists no Account: {labels:?}");
}

/// Review of PR 1266: while the shortcut recorder listens, the app-wide keys are recorded, not run: Cmd+[ becomes the
/// shortcut and the page stays.
#[gpui::test]
fn the_recorder_records_global_keys_instead_of_running_them(cx: &mut TestAppContext) {
    let at = Route::SettingsPage("shortcuts".into());
    let (nova, cx) = open(cx, at.clone());
    cx.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
    });
    let names: Vec<&str> = nova_scenes::pages::settings::data::SHORTCUTS.iter().flat_map(|(_, items)| items.iter().map(|(n, _)| *n)).collect();
    for n in ["Back", "Forward", "Next row", "Previous row"] {
        assert!(names.contains(&n), "{n} is listed in {names:?}");
    }
    // Go somewhere first, so Back has a page to run to.
    cx.update(|_, cx| nova.update(cx, |v, cx| { v.route = Route::Home; cx.notify(); }));
    cx.run_until_parked();
    cx.update(|w, cx| { w.refresh(); w.draw(cx).clear(cx); });
    cx.update(|_, cx| nova.update(cx, |v, cx| { v.route = at.clone(); cx.notify(); }));
    cx.run_until_parked();
    cx.update(|w, cx| { w.refresh(); w.draw(cx).clear(cx); });
    for k in ["cmd-[", "cmd-]", "alt-down", "cmd-k"] {
        let row = cx.debug_bounds("shortcut-0").expect("the first shortcut row is drawn");
        cx.simulate_click(row.center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| cx.global::<Ui>().shortcuts.recording), Some(0), "recording");
        cx.simulate_keystrokes(k);
        cx.run_until_parked();
        cx.update(|w, cx| { w.refresh(); w.draw(cx).clear(cx); });
        assert_eq!(cx.update(|_, cx| nova.read(cx).route.clone()), at, "{k} while recording keeps the page");
        assert!(cx.update(|_, cx| nova_kit::overlays::open_id(cx)).is_none(), "{k} opened nothing");
        assert_eq!(cx.update(|_, cx| cx.global::<Ui>().shortcuts.keys[0].clone()), k, "{k} is recorded");
    }
}
