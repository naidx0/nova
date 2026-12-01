//! Settings and workspace flows through the real root view: the theme's three choices (System stays
//! chosen and follows the OS), where an entry into Settings opens, and New workspace (it makes a
//! workspace and opens it, never Settings > General).

use gpui::{point, px, Modifiers, TestAppContext, VisualTestContext, WindowAppearance};
use nova_kit::{overlays, ActiveTheme, Mode};
use nova_shell::{Chrome, Route};

use super::settings::{follow_system, theme_choice, watching, ThemeChoice};
use super::{data, workspace};
use crate::Nova;

fn app(cx: &mut TestAppContext, route: Route) -> (gpui::Entity<Nova>, &mut VisualTestContext) {
    cx.update(nova_kit::init);
    let (view, cx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    cx.run_until_parked();
    (view, cx)
}

fn click(cx: &mut VisualTestContext, sel: &'static str) {
    cx.run_until_parked();
    let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is not drawn"));
    // The pointer moves there first, as a person's does, and clicks where the row is drawn then.
    cx.simulate_mouse_move(b.center(), None, Modifiers::none());
    cx.run_until_parked();
    let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is not drawn"));
    cx.simulate_click(b.center(), Modifiers::none());
    cx.run_until_parked();
    // A pane slides and a dialog fades (round 2, lane M): wait out the motion the click started.
    nova_kit::motion::run_out();
    cx.update(|w, cx| { w.simulate_next_frame(cx); });
    cx.run_until_parked();
}

fn mode(cx: &mut VisualTestContext) -> Mode {
    cx.update(|_, cx| cx.theme().mode)
}

fn open_id(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| overlays::open_id(cx).map(|s| s.to_string()))
}

#[gpui::test]
fn light_dark_and_system_are_each_chosen_and_system_follows_the_os(cx: &mut TestAppContext) {
    // The Theme control is three skeleton cards: Light, Dark, System are cards 0, 1, 2.
    // The cards moved from General to Appearance (Good Company BRAND.md 18).
    let (_view, cx) = app(cx, Route::SettingsPage("appearance".into()));
    assert!(cx.update(|_, cx| watching(cx)), "the app follows the OS look from its first frame");
    click(cx, "theme-card-2");
    assert_eq!(cx.update(|_, cx| theme_choice(cx)), ThemeChoice::System, "System stays chosen");
    assert_eq!(mode(cx), Mode::Light, "the test window looks light");
    cx.update(|_, cx| follow_system(WindowAppearance::Dark, cx));
    assert_eq!(mode(cx), Mode::Dark, "the OS turning dark turns the app dark at once");
    cx.update(|_, cx| follow_system(WindowAppearance::Light, cx));
    assert_eq!(mode(cx), Mode::Light);
    click(cx, "theme-card-1");
    assert_eq!((cx.update(|_, cx| theme_choice(cx)), mode(cx)), (ThemeChoice::Dark, Mode::Dark));
    cx.update(|_, cx| follow_system(WindowAppearance::Light, cx));
    assert_eq!(mode(cx), Mode::Dark, "a fixed choice ignores the OS");
    click(cx, "theme-card-0");
    assert_eq!((cx.update(|_, cx| theme_choice(cx)), mode(cx)), (ThemeChoice::Light, Mode::Light));
}

/// New thread focuses its composer; once the page changes, that focus must not leave the app deaf
/// to its shortcuts.
#[gpui::test]
fn shortcuts_keep_working_after_the_focused_page_goes_away(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Route::NewThread);
    cx.simulate_keystrokes("secondary-,");
    // A9b: Ctrl+, opens the Settings sheet over the page; the route stays.
    assert_eq!(view.read_with(cx, |v, _| v.route.clone()), Route::NewThread);
    assert!(cx.debug_bounds("settings-sheet").is_some(), "Ctrl+, opens the Settings sheet");
    cx.simulate_keystrokes("escape");
    view.update(cx, |v, cx| {
        v.route = Route::Home;
        cx.notify();
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("secondary-,");
    assert_eq!(view.read_with(cx, |v, _| v.route.clone()), Route::Home);
    assert!(cx.debug_bounds("settings-sheet").is_some(), "Ctrl+, still opens Settings from Home");
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes("secondary-k");
    assert_eq!(open_id(cx).as_deref(), Some(super::palette::ID), "and Ctrl+K the palette");
}

#[gpui::test]
fn an_entry_into_settings_opens_the_page_used_last_or_the_first(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Route::NewThread);
    cx.simulate_keystrokes("secondary-,");
    // A9b: the sheet opens on the page used last — the first page the first time — and the route stays (#613).
    assert_eq!(view.read_with(cx, |v, _| v.route.clone()), Route::NewThread);
    assert!(cx.debug_bounds("settings-sheet").is_some(), "the Settings sheet");
    // Contract change (walk-r2 lane L, Reason 06): Settings opens on Overview, the first row (was General).
    assert!(cx.debug_bounds("settings-nav-selected").unwrap().contains(&cx.debug_bounds("settings-nav-overview-label").unwrap().center()), "on Overview");
    assert_eq!(cx.update(|_, cx| crate::pages::settings::entry(cx)).as_ref(), "overview", "the first time: the first page");
    cx.simulate_keystrokes("escape");
    // Contract change (ui-w20): Memory left Settings for a page of its own, so the page used last here is Tools.
    view.update(cx, |v, cx| {
        v.route = Route::SettingsPage("tools".into());
        cx.notify();
    });
    cx.run_until_parked();
    view.update(cx, |v, cx| {
        v.route = Route::Home;
        cx.notify();
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("secondary-,");
    assert_eq!(view.read_with(cx, |v, _| v.route.clone()), Route::Home, "the sheet keeps the route underneath");
    assert!(cx.debug_bounds("settings-nav-selected").unwrap().contains(&cx.debug_bounds("settings-nav-tools-label").unwrap().center()), "the sheet opens on Tools");
    assert_eq!(cx.update(|_, cx| crate::pages::settings::entry(cx)).as_ref(), "tools", "after that: the page used last");
}

#[gpui::test]
fn new_workspace_makes_a_workspace_with_its_folder_and_opens_it(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Route::Home);
    // The switcher sits in the title row (owner, Nov 5); the kit helper says where on this chrome.
    let row = nova_kit::platform::title_row_on(true);
    cx.simulate_click(point(px(row.x + 40.), px(row.centre_y)), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(open_id(cx).as_deref(), Some(super::switcher::ID));
    click(cx, "ws-row-3");
    assert_eq!(open_id(cx).as_deref(), Some(workspace::ID), "New workspace opens its sheet");
    assert_eq!(view.read_with(cx, |v, _| v.route.clone()), Route::Home, "and never Settings");
    cx.simulate_input("Moonshot");
    click(cx, "workspace-new-folder");
    assert!(cx.did_prompt_for_paths(), "Choose folder asks the OS for a folder");
    let dir = std::env::temp_dir();
    let pick = dir.clone();
    cx.simulate_path_prompt_response(move |_| Some(vec![pick]));
    cx.run_until_parked();
    click(cx, "workspace-new-create");
    assert_eq!(open_id(cx), None);
    assert_eq!(view.read_with(cx, |v, _| (v.route.clone(), v.model.workspace.to_string())), (Route::NewThread, "Moonshot".to_string()), "it opens");
    let made = data::workspaces().into_iter().find(|w| w.name.as_ref() == "Moonshot").expect("the switcher lists it");
    assert_eq!(made.role.as_ref(), "1 project");
}

#[gpui::test]
fn escape_closes_a_sheet_after_a_control_in_it_took_focus(cx: &mut TestAppContext) {
    let (_view, cx) = app(cx, Route::Home);
    cx.update(|w, cx| workspace::open(_view.downgrade(), w, cx));
    cx.run_until_parked();
    click(cx, "workspace-new-folder");
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    assert_eq!(open_id(cx).as_deref(), Some(workspace::ID));
    cx.simulate_keystrokes("escape");
    assert_eq!(open_id(cx), None, "Escape closes it although the button has focus");
}

#[gpui::test]
fn settings_new_workspace_opens_the_sheet_from_workspaces_not_account(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Route::SettingsPage("workspaces".into()));
    click(cx, "ws-new");
    assert_eq!(open_id(cx).as_deref(), Some(workspace::ID), "the Workspaces page's New workspace opens the sheet");
    cx.simulate_keystrokes("escape");
    view.update(cx, |v, cx| {
        v.route = Route::SettingsPage("account".into());
        cx.notify();
    });
    cx.run_until_parked();
    // Contract change (#772, owner: "less is more"): Account no longer repeats the workspace tiles or their New
    // workspace tile; New workspace lives on Workspaces (above) and in the sidebar's workspace menu.
    assert!(cx.debug_bounds("ws-card-new").is_none(), "Account draws no New workspace tile");
    assert_eq!(view.read_with(cx, |v, _| v.route.clone()), Route::SettingsPage("account".into()));
}

/// Every three-dot (more) button opens a menu: built with a click handler (a Dropdown is a menu by
/// construction). The conversation lane's chat header and DM more buttons are listed apart until it
/// wires them (`sidebar_menu::open` serves a thread's menu).
#[test]
fn every_more_button_has_something_to_open() {
    /// Lines where a more button is built (a kit Button with the dots icon, or the settings `more`
    /// helper) with no click on that line or the next.
    fn dead(src: &str) -> Vec<usize> {
        let lines: Vec<&str> = src.lines().collect();
        let mut out = Vec::new();
        for (n, l) in lines.iter().enumerate() {
            let built = (l.contains("Button::") && l.contains("\"dots\")")) || l.contains("more(ElementId");
            if !built || l.contains("Dropdown") || l.trim_start().starts_with("//") {
                continue;
            }
            let next = lines.get(n + 1).copied().unwrap_or("");
            if !l.contains(".on_click(") && !next.trim_start().starts_with(".on_click(") {
                out.push(n + 1);
            }
        }
        out
    }
    assert_eq!(dead("let b = Button::icon_only(\"x-more\", \"dots\");"), [1], "the scan finds a planted dead one");
    assert!(dead("Button::icon_only(\"x-more\", \"dots\").on_click(|_, _, _| {})").is_empty());
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                let rel = p.strip_prefix(&root).unwrap().to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/");
                let src = std::fs::read_to_string(&p).unwrap();
                for line in dead(&src) {
                    found.push(format!("{rel}:{line}"));
                }
            }
        }
    }
    found.sort();
    // Test files plant examples; the settings `more` helper builds the button and its callers attach the click.
    found.retain(|f| !f.contains("test"));
    found.retain(|f| !f.starts_with("pages/settings/ui.rs"));
    // The DM's more button went with the owner's header review and the chat header's opens the channel menu
    // (Turn into tickets, Nov 5 2026): every more button opens something.
    assert!(found.is_empty(), "more buttons with nothing to open: {found:?}");
}

#[gpui::test]
fn the_goal_editor_takes_a_goal_and_its_steps_one_at_a_time(cx: &mut TestAppContext) {
    use std::cell::RefCell;
    use std::rc::Rc;
    let (_view, cx) = app(cx, Route::NewThread);
    let got: Rc<RefCell<Option<super::goal::Saved>>> = Rc::default();
    let sink = got.clone();
    cx.update(|w, cx| {
        super::goal::open(super::goal::Target::Sample, "Ship the signup page", Some(Rc::new(move |s, _, _| *sink.borrow_mut() = Some(s.clone()))), w, cx);
    });
    cx.run_until_parked();
    assert_eq!(open_id(cx).as_deref(), Some(super::goal::ID));
    // The first step field has focus after a Tab from the goal; type it, then Add step for the next.
    cx.simulate_keystrokes("tab");
    cx.simulate_input("Draft the copy");
    click(cx, "goal-add-step");
    cx.simulate_input("Publish");
    click(cx, "goal-save");
    assert_eq!(open_id(cx), None, "saved and closed");
    let saved = got.borrow().clone().expect("the goal went to the asker");
    assert_eq!(saved.title, "Ship the signup page");
    assert_eq!(saved.steps, ["Draft the copy", "Publish"]);
}

#[gpui::test]
fn on_new_thread_set_a_goal_makes_the_thread_saves_the_goal_and_opens_it(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_data::install(nova_data::testing::boot_temp("goal-new"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let (view, cx) = cx.add_window_view(|_, _| Nova::new(Route::NewThread, Chrome::Mac));
    cx.run_until_parked();
    cx.update(|w, cx| {
        super::goal::open_for_window("Launch the site", None, w, cx);
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("tab");
    cx.simulate_input("Write the copy");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let route = view.read_with(cx, |v, _| v.route.clone());
    let Route::Channel(key) = route else { panic!("New thread opened the thread it made: {route:?}") };
    let id = crate::real::thread_id(&key).expect("a stored thread");
    let goal = api.goal_get(id).unwrap().expect("the goal is stored");
    assert_eq!(goal.title, "Launch the site");
    assert_eq!(goal.steps.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(), ["Write the copy"]);
    // On that thread, Set a goal writes to it again (no second thread).
    let before = api.list_threads().unwrap().len();
    cx.update(|w, cx| {
        super::goal::open_for_window("Launch the site this week", None, w, cx);
    });
    cx.run_until_parked();
    click(cx, "goal-save");
    assert_eq!(api.list_threads().unwrap().len(), before);
    assert_eq!(api.goal_get(id).unwrap().unwrap().title, "Launch the site this week");
}

/// T5 (owner: "where do you add a project ... how do we pull them back"): Settings > Workspaces lists the workspace's
/// folders with Add project and Remove; a removed one waits under Removed with Add back, and the sidebar follows the
/// list. Contract change (BRAND 10, Nov 19): a project is not a sidebar section any more; what follows the list is the
/// project's threads, each a row of Threads that says its project.
#[gpui::test]
fn workspace_projects_add_remove_and_add_back_drive_the_sidebar(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_data::install(nova_data::testing::boot_temp("workspace-projects"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let ws = api.workspaces_create("Alpha".into(), "me".into()).unwrap();
    // Changed contract (spaces slice 2): with none kept the sidebar opens on Personal, so Alpha is kept current.
    crate::pages::foundations::workspace::keep_current(&api, &ws.id).unwrap();
    let root = std::env::temp_dir().join(format!("workspace-projects-{}", std::process::id()));
    let (a, b) = (root.join("alpha-app"), root.join("alpha-site"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let (_view, cx) = cx.add_window_view(move |_, _| Nova::new(Route::SettingsPage(format!("workspaces/{}", ws.id).into()), Chrome::Mac));
    cx.run_until_parked();
    let in_app = api.create_thread("In alpha-app".into(), "claude".into(), None, Some(a.to_string_lossy().into_owned()), None).unwrap();
    // The projects the sidebar's rows say.
    let titles = |api: &nova_data::Api| crate::real::sidebar(api).sections.iter().flat_map(|s| &s.channels).filter_map(|c| c.project.as_ref().map(|p| p.to_string())).collect::<Vec<_>>();
    assert!(titles(&api).is_empty(), "its folder is not Alpha's yet: the thread is not listed ({in_app})");
    let linked = |api: &nova_data::Api| api.workspaces_list(None).unwrap().into_iter().find(|w| w.name == "Alpha").unwrap().projects.len();
    // Contract change (plan section 16, Q2): Add project opens a menu (a folder, a clone, a new project); Choose a
    // folder is the OS picker it opened before.
    click(cx, "ws-add-project");
    cx.update(|_, cx| nova_kit::overlays::settle(cx));
    cx.update(|w, cx| w.draw(cx).clear(cx));
    click(cx, "ws-add-menu-folder");
    let picks = vec![a.clone(), b.clone()];
    cx.simulate_path_prompt_response(move |_| Some(picks));
    cx.run_until_parked();
    assert_eq!(linked(&api), 2, "both folders are its projects");
    assert!(cx.debug_bounds("ws-remove-1").is_some(), "each is listed with Remove");
    assert!(titles(&api).contains(&"alpha-app".to_string()), "its thread lists in the sidebar and says the project");
    click(cx, "ws-remove-0");
    assert_eq!(linked(&api), 1);
    assert!(cx.debug_bounds("ws-add-back-0").is_some(), "the removed folder shows under Removed");
    assert!(!titles(&api).contains(&"alpha-app".to_string()), "and leaves the sidebar");
    click(cx, "ws-add-back-0");
    assert_eq!(linked(&api), 2, "Add back links it again");
    assert!(cx.debug_bounds("ws-add-back-0").is_none());
    assert!(titles(&api).contains(&"alpha-app".to_string()), "and its thread returns");
}

/// T43 (owner: "Invite doesn't work at all"): Invite makes a join link through the core and copies it; the link waits
/// in Members as Invited, and once someone joins with it the core counts them in and the row goes.
#[gpui::test]
fn invite_copies_a_core_link_that_waits_as_invited_until_used(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_data::install(nova_data::testing::boot_temp("access-invite"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let ws = api.workspaces_create("Alpha".into(), "me".into()).unwrap();
    let (_view, cx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("access".into()), Chrome::Mac));
    cx.run_until_parked();
    assert!(cx.debug_bounds("invited-0").is_none());
    click(cx, "invite");
    let link = cx.read_from_clipboard().and_then(|c| c.text()).expect("Invite copies a link");
    assert!(cx.debug_bounds("invited-0").is_some(), "the invitee waits in Members as Invited");
    let open = api.workspace_links(ws.id.clone()).unwrap();
    assert_eq!(open.len(), 1);
    assert_eq!(open[0]["url"].as_str(), Some(link.as_str()), "the copied link is the core's");
    let code = link.rsplit('#').next().unwrap().to_string();
    api.workspace_join(code, "pat".into(), "Pat".into()).expect("the link admits someone");
    assert!(api.workspace_teammates(ws.id.clone(), "me".into()).unwrap().iter().any(|m| m.member_id == "pat"));
    cx.update(|w, _| w.refresh());
    cx.run_until_parked();
    assert!(cx.debug_bounds("invited-0").is_none(), "an accepted invite is no longer pending");
}

/// Cancel on a waiting link closes it in the core: the row leaves Members and the code admits nobody.
#[gpui::test]
fn cancel_closes_a_waiting_invite_link_for_good(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_data::install(nova_data::testing::boot_temp("access-cancel"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let ws = api.workspaces_create("Alpha".into(), "me".into()).unwrap();
    let (_view, cx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("access".into()), Chrome::Mac));
    cx.run_until_parked();
    click(cx, "invite");
    let link = cx.read_from_clipboard().and_then(|c| c.text()).expect("Invite copies a link");
    assert!(cx.debug_bounds("cancel-invite-0").is_some(), "a waiting link has Cancel");
    click(cx, "cancel-invite-0");
    assert!(cx.debug_bounds("invited-0").is_none(), "the row leaves Members");
    let links = api.workspace_links(ws.id.clone()).unwrap();
    assert_eq!(links[0]["state"], "revoked", "the core closed it: {links:?}");
    let code = link.rsplit('#').next().unwrap().to_string();
    assert!(api.workspace_join(code, "pat".into(), "Pat".into()).is_err(), "the cancelled code admits nobody");
    assert!(!api.workspace_teammates(ws.id, "me".into()).unwrap().iter().any(|m| m.member_id == "pat"));
}

/// T42 (owner: "the creation format doesn't look clean, it should feel like a macOS product"): New workspace is one
/// kit card (header, body, pill footer) where one Choose folder takes several folders, and Create links them all.
#[gpui::test]
fn new_workspace_is_one_card_and_creates_with_several_folders(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_data::install(nova_data::testing::boot_temp("workspace-card"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let (view, cx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
    cx.run_until_parked();
    let root = std::env::temp_dir().join(format!("workspace-card-{}", std::process::id()));
    let (a, b) = (root.join("site"), root.join("app"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    cx.update(|w, cx| workspace::open(view.downgrade(), w, cx));
    cx.run_until_parked();
    for part in ["workspace-new-head", "workspace-new-body", "workspace-new-foot"] {
        assert!(cx.debug_bounds(part).is_some(), "{part} is drawn");
    }
    cx.simulate_input("Two folders");
    click(cx, "workspace-new-folder");
    let picks = vec![a.clone(), b.clone()];
    cx.simulate_path_prompt_response(move |_| Some(picks));
    cx.run_until_parked();
    assert!(cx.debug_bounds("workspace-new-folder-0").is_some() && cx.debug_bounds("workspace-new-folder-1").is_some(), "both folders are listed");
    click(cx, "workspace-new-create");
    let ws = api.workspaces_list(None).unwrap().into_iter().find(|w| w.name == "Two folders").expect("the store has it");
    let mut want = vec![a.to_string_lossy().into_owned(), b.to_string_lossy().into_owned()];
    want.sort();
    assert_eq!(ws.projects, want, "both folders are its projects");
}

#[gpui::test]
fn on_the_persons_data_new_workspace_writes_the_store_and_stays_open_after_a_rebuild(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_data::install(nova_data::testing::boot_temp("workspace-new"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let (view, cx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
    cx.run_until_parked();
    let dir = std::env::temp_dir().join(format!("workspace-new-folder-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // The switcher sits in the title row (owner, Nov 5); the kit helper says where on this chrome.
    let row = nova_kit::platform::title_row_on(true);
    cx.simulate_click(point(px(row.x + 40.), px(row.centre_y)), Modifiers::none());
    cx.run_until_parked();
    let n = data::workspaces().len();
    let sel: &'static str = Box::leak(format!("ws-row-{n}").into_boxed_str());
    click(cx, sel);
    cx.simulate_input("Moonshot");
    click(cx, "workspace-new-folder");
    let pick = dir.clone();
    cx.simulate_path_prompt_response(move |_| Some(vec![pick]));
    cx.run_until_parked();
    click(cx, "workspace-new-create");
    let ws = api.workspaces_list(None).unwrap().into_iter().find(|w| w.name == "Moonshot").expect("the store has it");
    assert_eq!(ws.projects, vec![dir.to_string_lossy().into_owned()], "its folder is linked");
    assert_eq!(view.read_with(cx, |v, _| v.model.workspace.to_string()), "Moonshot");
    // The store changes: the sidebar is read again and still names the workspace the person opened.
    cx.update(|_, cx| {
        let bus = nova_data::bus(cx).unwrap();
        bus.update(cx, |_, cx| cx.emit(nova_data::AppEvent { topic: "thread://unread".into(), payload: nova_data::serde_json::json!({}) }));
    });
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.model.workspace.to_string()), "Moonshot");
}
