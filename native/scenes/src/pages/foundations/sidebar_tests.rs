//! The sidebar's right-click menus and drag and drop, through the real root view: a right press on
//! macOS and a right release on Windows open the row's menu at the pointer, its items change the
//! sample model (and the store on the person's data), and drags reorder rows and sections.

use gpui::{point, px, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext};
use nova_kit::overlays;
use nova_shell::{Chrome, Route};

use super::sidebar_menu::{lay, Held, DM_MENU, MOVE_MENU, PIN_MENU, SECTION_MENU, THREAD_MENU};
use crate::Nova;

fn app(cx: &mut TestAppContext, chrome: Chrome) -> (gpui::Entity<Nova>, &mut VisualTestContext) {
    cx.update(nova_kit::init);
    let (view, cx) = cx.add_window_view(move |_, _| Nova::new(Route::NewThread, chrome));
    cx.run_until_parked();
    (view, cx)
}

fn open_id(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| overlays::open_id(cx).map(|s| s.to_string()))
}

fn at(cx: &mut VisualTestContext, sel: &str) -> Point<Pixels> {
    cx.run_until_parked();
    // A dialog fades out and a menu grows (round 2, lane M): wait out the motion before reading the frame.
    nova_kit::motion::run_out();
    cx.update(|w, cx| { w.simulate_next_frame(cx); });
    cx.run_until_parked();
    let sel: &'static str = Box::leak(sel.to_string().into_boxed_str());
    cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is not drawn")).center()
}

fn right_click(cx: &mut VisualTestContext, sel: &str) {
    let p = at(cx, sel);
    cx.simulate_mouse_down(p, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(p, MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
}

fn click(cx: &mut VisualTestContext, sel: &str) {
    let p = at(cx, sel);
    cx.simulate_click(p, Modifiers::none());
    cx.run_until_parked();
}

fn drag(cx: &mut VisualTestContext, from: &str, to: &str) {
    let (a, b) = (at(cx, from), at(cx, to));
    cx.simulate_mouse_down(a, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(point(a.x, a.y + px(4.)), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(point(a.x, a.y + px(12.)), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(b, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    cx.simulate_mouse_up(b, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

/// Lets a closed menu finish leaving (it still takes the pointer while it fades), so the next press reaches the row.
fn settle(cx: &mut VisualTestContext) {
    std::thread::sleep(std::time::Duration::from_millis(300));
    cx.run_until_parked();
    cx.update(|w, _| w.refresh());
}

fn sections(view: &gpui::Entity<Nova>, cx: &mut VisualTestContext) -> Vec<(String, Vec<String>)> {
    view.read_with(cx, |v, _| v.model.sections.iter().map(|s| (s.title.to_string(), s.channels.iter().map(|c| c.name.to_string()).collect())).collect())
}

#[gpui::test]
fn a_right_click_on_a_thread_opens_its_menu_at_the_pointer_and_its_items_work(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    let p = at(cx, "ch-launch-film-label");
    cx.simulate_mouse_down(p, MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(open_id(cx).as_deref(), Some(THREAD_MENU), "macOS opens the menu on the right press");
    cx.simulate_mouse_up(p, MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    let menu = cx.debug_bounds("sidebar-thread-menu-rename").expect("Rename is the first item");
    assert!((menu.origin.x - p.x).abs() < px(20.) && menu.origin.y > p.y && menu.origin.y - p.y < px(20.), "the menu sits at the pointer: {menu:?} for {p:?}");
    assert!(cx.debug_bounds("sidebar-thread-menu-read").is_some(), "launch-film has an unread reply");
    cx.simulate_keystrokes("escape");
    assert_eq!(open_id(cx), None, "Escape closes it");

    right_click(cx, "ch-launch-film-label");
    click(cx, "sidebar-thread-menu-read");
    assert_eq!(open_id(cx), None, "picking closes the menu");
    let unread = view.read_with(cx, |v, _| v.model.sections[0].channels[1].unread);
    assert_eq!(unread, None, "Mark as read cleared the count");
    right_click(cx, "ch-launch-film-label");
    assert!(cx.debug_bounds("sidebar-thread-menu-read").is_none(), "a read thread offers no Mark as read");

    // Keys drive it: down to Rename, Enter opens the name sheet; typing and Enter rename the row.
    cx.simulate_keystrokes("down enter");
    assert_eq!(open_id(cx).as_deref(), Some("sidebar-rename"));
    cx.simulate_input("-cut");
    cx.simulate_keystrokes("enter");
    assert_eq!(open_id(cx), None, "the sheet closes once saved");
    assert_eq!(sections(&view, cx)[0].1, ["site-launch", "launch-film-cut", "factory-rules", "release-notes"]);

    // Pin moves the row into the Pinned block under the nav, with the pin glyph (owner, 23:32Z; the home-factory lane's
    // bug: no glyph and no way back); Unpin puts it back where it was in its section.
    right_click(cx, "ch-launch-film-label");
    click(cx, "sidebar-thread-menu-pin");
    assert_eq!(view.read_with(cx, |v, _| v.model.pinned.clone()), [Route::Channel("launch-film".into())]);
    let (title, row) = (at(cx, "pinned-title"), at(cx, "pinned-0"));
    assert!(title.y < row.y && row.y < at(cx, "section-title-0").y, "the block sits under the nav, above the sections");
    // Contract change (walk-r2 lane L, owner Nov 28: Reason's rows show recent activity under their sections): the pinned channel is two lines, its title on the row's first line.
    let pinned_row = cx.debug_bounds("pinned-0").expect("the pinned row");
    assert!(pinned_row.contains(&cx.debug_bounds("ch-launch-film-label").expect("its title").center()), "the row is drawn in the block");
    assert!(pinned_row.contains(&cx.debug_bounds("pin-glyph-0").expect("the pin").center()), "with the pin glyph on it");
    right_click(cx, "ch-launch-film-label");
    assert!(cx.debug_bounds("sidebar-thread-menu-pin").is_some());
    click(cx, "sidebar-thread-menu-pin");
    assert!(cx.debug_bounds("pinned-title").is_none(), "nothing pinned: no block");
    assert!(at(cx, "ch-launch-film-label").y > at(cx, "ch-site-launch-label").y, "back under site-launch, where it was");
    assert_eq!(sections(&view, cx)[0].1, ["site-launch", "launch-film-cut", "factory-rules", "release-notes"]);
    settle(cx);

    // Archive takes it out of the sidebar.
    right_click(cx, "ch-launch-film-label");
    click(cx, "sidebar-thread-menu-archive");
    assert_eq!(sections(&view, cx)[0].1, ["site-launch", "factory-rules", "release-notes"]);
}

#[gpui::test]
fn windows_opens_the_menu_on_the_right_release(cx: &mut TestAppContext) {
    let (_view, cx) = app(cx, Chrome::Win);
    let p = at(cx, "ch-site-launch-label");
    cx.simulate_mouse_down(p, MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(open_id(cx), None, "not on the press");
    cx.simulate_mouse_up(p, MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(open_id(cx).as_deref(), Some(THREAD_MENU), "on the release, as Windows menus do");
    // A right-click elsewhere moves the menu there.
    // The Channels header, over the row: the open menu hangs under the pointer and would cover the Threads header.
    right_click(cx, "section-title-0");
    assert_eq!(open_id(cx).as_deref(), Some(SECTION_MENU));
}

/// BRAND 10 (contract change, Nov 19): channels and threads are flat lists, so Move to no longer moves a row between
/// project folders. It changes the project the row works in: the row keeps its place and says the new project.
#[gpui::test]
fn move_to_changes_a_rows_project_and_leaves_it_in_its_list(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    let before = sections(&view, cx);
    let project = |view: &gpui::Entity<Nova>, cx: &mut VisualTestContext| view.read_with(cx, |v, _| v.model.sections[0].channels[0].project.as_ref().map(|p| p.to_string()));
    assert_eq!(project(&view, cx).as_deref(), Some("Website launch"));
    right_click(cx, "ch-site-launch-label");
    click(cx, "sidebar-thread-menu-move");
    assert_eq!(open_id(cx).as_deref(), Some(MOVE_MENU), "Move to project opens the list of projects");
    click(cx, "sidebar-move-menu-move-0");
    assert_eq!(project(&view, cx).as_deref(), Some("Mobile app"), "the other project; its own is not offered");
    assert_eq!(sections(&view, cx), before, "no row changed its list or its place");
    if cx.debug_bounds("sb-project-site-launch").is_some() {
        assert!(cx.update(|w, _| nova_shell::sidebar::tag_fits("Mobile app", w)), "the row says its project only when it fits whole");
    }
    // The last row takes it out of every project.
    settle(cx);
    right_click(cx, "ch-site-launch-label");
    click(cx, "sidebar-thread-menu-move");
    click(cx, "sidebar-move-menu-move-1");
    assert_eq!(project(&view, cx), None, "No project");
    cx.run_until_parked();
    assert!(cx.debug_bounds("sb-project-site-launch").is_none(), "and the row says none");
}

/// Max, Nov 19 ("allow people to change the icons, and just have a default local computer thread icon for this
/// computer"): a coding thread draws the laptop until the person picks another from its menu; Default gives the
/// laptop back. The choice is the row's, so a channel can take one too, and the menu offers brand icons only.
#[gpui::test]
fn a_rows_icon_is_its_kinds_until_the_person_changes_it(cx: &mut TestAppContext) {
    use super::sidebar_menu::{icon_of, ICON_CHOICES, ICON_MENU};
    let (view, cx) = app(cx, Chrome::Mac);
    let icon = |view: &gpui::Entity<Nova>, cx: &mut VisualTestContext, key: &str| view.read_with(cx, |v, _| v.model.sections.iter().flat_map(|s| &s.channels).find(|c| c.key.as_ref() == key).map(|c| (c.kind.icon(), c.icon)).unwrap());
    assert_eq!(icon(&view, cx, "signup-form"), ("laptop", None), "a coding thread on this computer: the laptop, nothing chosen");
    right_click(cx, "ch-signup-form-label");
    click(cx, "sidebar-thread-menu-icon");
    assert_eq!(open_id(cx).as_deref(), Some(ICON_MENU), "Change icon opens the list");
    for (name, _) in ICON_CHOICES {
        assert!(nova_kit::icons::path(name).is_some(), "{name} is drawn");
        assert!(cx.debug_bounds(Box::leak(format!("sidebar-icon-menu-icon-{name}").into_boxed_str())).is_some(), "{name} is offered");
    }
    click(cx, "sidebar-icon-menu-icon-globe");
    assert_eq!(icon(&view, cx, "signup-form"), ("laptop", Some("globe")), "the row draws the chosen icon; its kind is unchanged");
    assert_eq!(cx.update(|_, cx| icon_of("signup-form", cx)), Some("globe"), "the thread's top bar reads the same choice");
    assert_eq!(icon(&view, cx, "launch-email"), ("chat", None), "no other row changed");
    settle(cx);
    right_click(cx, "ch-signup-form-label");
    click(cx, "sidebar-thread-menu-icon");
    click(cx, "sidebar-icon-menu-icon-default");
    assert_eq!(icon(&view, cx, "signup-form"), ("laptop", None), "Default: the laptop again");
    assert_eq!(cx.update(|_, cx| icon_of("signup-form", cx)), None);
}

#[gpui::test]
fn a_section_menu_collapses_and_marks_its_threads_read(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    right_click(cx, "section-title-0");
    assert_eq!(open_id(cx).as_deref(), Some(SECTION_MENU));
    click(cx, "sidebar-section-menu-read-all");
    assert!(view.read_with(cx, |v, _| v.model.sections[0].channels.iter().all(|c| c.unread.is_none())));
    right_click(cx, "section-title-0");
    click(cx, "sidebar-section-menu-collapse");
    assert_eq!(view.read_with(cx, |v, _| v.collapsed[0]), true);
    // Contract change (Max: "sizing"): the rows fold away on the section's spring, gone once it has run.
    nova_kit::motion::run_out();
    cx.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx)
    });
    assert!(cx.debug_bounds("ch-site-launch-label").is_none(), "its rows are folded away");
}

/// Max ("sizing"): every head folds its rows on the kit's size spring, Pilots and People as the sections do. Part way
/// through, the head under it is part way up and the rows still draw, cut to what shows; once the spring rests the rows
/// are gone and the head under sits where the fold puts it. The control: open, the head under sits lower still.
#[gpui::test]
fn every_head_folds_its_rows_on_the_size_spring(cx: &mut TestAppContext) {
    let (_view, cx) = app(cx, Chrome::Mac);
    settle(cx);
    let leak = |s: &str| -> &'static str { Box::leak(s.to_string().into_boxed_str()) };
    let frame = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx)
        });
    };
    let top = |cx: &mut VisualTestContext, sel: &str| f32::from(cx.debug_bounds(leak(sel)).unwrap_or_else(|| panic!("{sel} is not drawn")).top());
    let heads = [("pilots-head", "sb-bot-mark-Lead"), ("section-0", "sb-row-site-launch"), ("sb-direct", "sb-face-Priya Shah"), ("section-1", "sb-row-signup-form")];
    let t0 = std::time::Instant::now();
    nova_kit::motion::set_virtual_now(Some(t0));
    frame(cx);
    let mut order: Vec<(&str, &str, f32)> = heads.iter().map(|&(h, r)| (h, r, top(cx, h))).collect();
    order.sort_by(|a, b| a.2.total_cmp(&b.2));
    let mut now = t0;
    for pair in order.windows(2) {
        let ((head, row, _), (under, _, _)) = (pair[0], pair[1]);
        let p = at(cx, head);
        now += std::time::Duration::from_secs(5);
        nova_kit::motion::set_virtual_now(Some(now));
        frame(cx);
        let open = top(cx, under);
        cx.simulate_click(p, Modifiers::none());
        frame(cx);
        nova_kit::motion::set_virtual_now(Some(now + std::time::Duration::from_millis(60)));
        frame(cx);
        let mid = top(cx, under);
        assert!(cx.debug_bounds(leak(row)).is_some(), "{head}: part way through its fold its rows still draw");
        nova_kit::motion::set_virtual_now(Some(now + std::time::Duration::from_millis(1000)));
        frame(cx);
        let shut = top(cx, under);
        assert!(cx.debug_bounds(leak(row)).is_none(), "{head}: folded, its rows are gone");
        assert!(open - shut > 20.0, "the control: {under} sits lower under the open {head} ({open} vs {shut})");
        assert!(mid < open - 1.0 && mid > shut + 1.0, "{head}: part way, {under} is part way up: {mid} between {open} and {shut}");
        cx.simulate_click(p, Modifiers::none());
        now += std::time::Duration::from_secs(5);
        nova_kit::motion::set_virtual_now(Some(now));
        frame(cx);
        assert!((top(cx, under) - open).abs() < 0.5, "{head}: open again, {under} is back");
    }
    nova_kit::motion::set_virtual_now(None);
}

/// Review 8 (Nov 20 2026, "the sidebar's sessions can be minimised even while running"): a section folds by its head
/// with a session in it at work, and opens again with that session still working.
#[gpui::test]
fn a_section_folds_while_a_session_in_it_is_working(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    settle(cx);
    // Contract change (Max, Nov 26 walk): a working thread keeps its mark; its shimmering line says it is at work.
    assert!(cx.debug_bounds("sb-code-live").is_some(), "control: the session is at work");
    let si = view.read_with(cx, |v, _| v.model.sections.iter().position(|s| s.channels.iter().any(|c| c.key.as_ref() == "signup-form"))).expect("its section");
    let head: &'static str = Box::leak(format!("section-title-{si}").into_boxed_str());
    click(cx, head);
    settle(cx);
    assert!(view.read_with(cx, |v, _| v.collapsed[si]), "the section folded");
    assert!(cx.debug_bounds("ch-signup-form-label").is_none() && cx.debug_bounds("sb-code-live").is_none(), "the working session folds away with it");
    assert!(cx.debug_bounds(head).is_some(), "its head stays to open it again");
    click(cx, head);
    settle(cx);
    assert!(!view.read_with(cx, |v, _| v.collapsed[si]));
    assert!(cx.debug_bounds("sb-code-live").is_some(), "open again, still working");
}

#[gpui::test]
fn a_pilot_row_pauses_opens_its_settings_and_is_removed_after_a_confirm(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    right_click(cx, "dm-name-1");
    assert_eq!(open_id(cx).as_deref(), Some(DM_MENU));
    click(cx, "sidebar-dm-menu-pause");
    assert_eq!(view.read_with(cx, |v, _| v.model.direct[1].status.to_string()), "Paused");
    right_click(cx, "dm-name-1");
    assert!(cx.debug_bounds("sidebar-dm-menu-pause").is_some());
    let was = view.read_with(cx, |v, _| v.route.clone());
    click(cx, "sidebar-dm-menu-settings");
    // A9b: the pilot's Settings open in the sheet over the app; the route stays.
    assert_eq!(view.read_with(cx, |v, _| v.route.clone()), was);
    assert!(cx.debug_bounds("settings-sheet").is_some(), "the pilot's Settings open in the sheet");
    cx.simulate_keystrokes("escape");
    right_click(cx, "dm-name-1");
    click(cx, "sidebar-dm-menu-remove");
    assert_eq!(open_id(cx).as_deref(), Some("sidebar-remove-pilot"), "Remove asks first");
    cx.simulate_keystrokes("escape");
    // Contract change (walk-r2 lane L, owner's third walk Nov 28: People shows a second person and a group chat): six rows.
    assert_eq!(view.read_with(cx, |v, _| v.model.direct.len()), 6, "Cancel keeps it");
    right_click(cx, "dm-name-1");
    click(cx, "sidebar-dm-menu-remove");
    click(cx, "sidebar-remove-pilot-ok");
    let names: Vec<String> = view.read_with(cx, |v, _| v.model.direct.iter().map(|d| d.name.to_string()).collect());
    // Contract change: the sample group has one name in every scene, "Launch crew" (it was "launch crew" here).
    assert_eq!(names, ["Lead", "Shipper", "Priya Shah", "Alex Kim", "Launch crew"]);
    // A person's row offers Pin only (every row kind pins, owner 23:32Z), never the Pilot's items.
    right_click(cx, "dm-name-2");
    assert_eq!(open_id(cx).as_deref(), Some(DM_MENU));
    assert!(cx.debug_bounds("sidebar-dm-menu-pin").is_some() && cx.debug_bounds("sidebar-dm-menu-pause").is_none(), "no pilot items");
}

#[gpui::test]
fn dragging_reorders_threads_and_sections_and_keeps_the_order(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    // While a row is dragged the targets draw their drop lines (the sidebar is a cached part keyed on it).
    let (a, b) = (at(cx, "ch-factory-rules-label"), at(cx, "ch-site-launch-label"));
    assert!(cx.debug_bounds("sb-drop-line").is_none(), "no drop line at rest");
    cx.simulate_mouse_down(a, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(point(a.x, a.y + px(12.)), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(b, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("sb-drop-line").is_some(), "the drop lines are drawn during the drag");
    cx.simulate_mouse_up(a, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    let channels = |view: &gpui::Entity<Nova>, cx: &mut VisualTestContext| sections(view, cx).into_iter().find(|s| s.0 == "Channels").unwrap().1;
    assert_eq!(channels(&view, cx), ["site-launch", "launch-film", "factory-rules", "release-notes"], "dropped back where it started: nothing moved");
    drag(cx, "ch-factory-rules-label", "ch-release-notes-label");
    assert_eq!(channels(&view, cx), ["site-launch", "launch-film", "release-notes", "factory-rules"], "moving down lands after the row dropped on");
    drag(cx, "section-title-1", "section-title-0");
    let s = sections(&view, cx);
    assert_eq!(s.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), ["Threads", "Channels"]);
    // BRAND 10 (contract change, Nov 19): a row never changes its list by a drag; a channel is not a thread.
    let before = sections(&view, cx);
    drag(cx, "ch-site-launch-label", "ch-launch-email-label");
    assert_eq!(sections(&view, cx), before, "a channel dropped on a thread stays a channel, where it was");
    let saved = cx.update(|_, cx| cx.global::<Held>().0.clone());
    assert_eq!(saved.sections, ["Threads", "Channels", "@direct"], "Direct is one of the blocks, last");
    // The kept order survives a rebuild of the sidebar.
    let mut fresh = crate::fixtures::sidebar();
    lay(&saved, &mut fresh);
    assert_eq!(fresh.sections[0].title.as_ref(), "Threads");
    assert_eq!(fresh.sections[1].channels.iter().map(|c| c.key.as_ref()).collect::<Vec<_>>(), ["site-launch", "launch-film", "release-notes", "factory-rules"]);
}

/// The same menus on a throwaway store: every item goes through the store.
#[gpui::test]
fn on_the_persons_data_the_items_write_the_store(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_data::install(nova_data::testing::boot_temp("sidebar-menu"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let dir = std::env::temp_dir().join(format!("sidebar-menu-proj-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let a = api.create_thread("Fix login".into(), "claude".into(), None, Some(dir.to_string_lossy().into_owned()), None).unwrap();
    let b = api.create_thread("Loose ends".into(), "codex".into(), None, None, None).unwrap();
    let (view, cx) = cx.add_window_view(|_, _| Nova::new(Route::NewThread, Chrome::Mac));
    cx.run_until_parked();
    let thread = |api: &nova_data::Api, id: i64| api.list_threads().unwrap().into_iter().find(|t| t.id == id).unwrap();
    let row = |id: i64| format!("ch-t{id}-label");

    right_click(cx, &row(b));
    click(cx, "sidebar-thread-menu-rename");
    cx.simulate_input(" today");
    cx.simulate_keystrokes("enter");
    assert_eq!(thread(&api, b).title, "Loose ends today");
    right_click(cx, &row(b));
    click(cx, "sidebar-thread-menu-pin");
    assert!(thread(&api, b).pinned);
    let ws = api.workspaces_list(None).unwrap().first().map(|w| w.id.clone());
    let layout = api.sidebar_layout_get(ws, "me".into()).unwrap();
    assert_eq!(layout.pinned, [format!("channel:t{b}")], "the pin is in the person's layout in the store");
    assert!(cx.debug_bounds("pinned-0").is_some(), "drawn in the Pinned block after the store's rebuild");
    right_click(cx, &row(b));
    assert!(cx.debug_bounds("sidebar-thread-menu-pin").is_some());
    cx.simulate_keystrokes("escape");

    // Move to project: the other thread's folder.
    right_click(cx, &row(b));
    click(cx, "sidebar-thread-menu-move");
    click(cx, "sidebar-move-menu-move-0");
    assert_eq!(thread(&api, b).project.as_deref(), thread(&api, a).project.as_deref(), "it now works in the project's folder");
    let titles: Vec<String> = view.read_with(cx, |v, _| v.model.sections.iter().map(|s| s.title.to_string()).collect());
    assert_eq!(titles, ["Threads"], "both rows are threads, in the one flat list");

    // Contract change (owner: "right click, settle the thread... you can just settle it and it auto archives"): Settle
    // is the thread menu's archive and the store marks it settled; it pressed Archive before.
    right_click(cx, &row(a));
    click(cx, "sidebar-thread-menu-settle");
    assert!(api.thread_marks().unwrap().get(&a).is_some_and(|m| m.settled_at.is_some()), "the store holds it settled");
    assert!(cx.debug_bounds(Box::leak(row(a).into_boxed_str())).is_none(), "a settled thread leaves the sidebar");
}

/// Every row kind pins from its right-click (a thread, a Pilot, a person, a page) and lands in the Pinned block in
/// that order, drawn there only; Unpin from the block's row takes it out.
#[gpui::test]
fn every_row_kind_pins_into_the_block(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    let pinned = |view: &gpui::Entity<Nova>, cx: &mut VisualTestContext| view.read_with(cx, |v, _| v.model.pinned.clone());
    right_click(cx, "ch-site-launch-label");
    click(cx, "sidebar-thread-menu-pin");
    right_click(cx, "dm-name-1");
    click(cx, "sidebar-dm-menu-pin");
    right_click(cx, "dm-name-3");
    click(cx, "sidebar-dm-menu-pin");
    // Home, the nav's page row (Contract change, docs/sidebar-clean-plan.md slice 3: the nav is New and Home, so the
    // page row pinned here is Home, not Mission Control).
    // Contract change (owner, Nov 27: Search is a row under New), Home is nav 2.
    right_click(cx, "nav-2-label");
    assert_eq!(open_id(cx).as_deref(), Some(PIN_MENU), "a page's row has its Pin menu");
    click(cx, "sidebar-pin-menu-pin");
    let want = [Route::Channel("site-launch".into()), Route::Dm("Scout".into()), Route::Dm("Priya Shah".into()), Route::Home];
    assert_eq!(pinned(&view, cx), want);
    for i in 0..4 {
        assert!(cx.debug_bounds(Box::leak(format!("pin-glyph-{i}").into_boxed_str())).is_some(), "row {i} shows the pin glyph");
    }
    assert!(cx.debug_bounds("pin-name-Scout").is_some() && cx.debug_bounds("dm-name-1").is_none(), "Scout is drawn in the block only");
    let marks: Vec<f32> = ["pin-name-Scout", "dm-name-0"].iter().map(|s| f32::from(cx.debug_bounds(s).unwrap().left())).collect();
    assert_eq!(marks[0], marks[1], "a pinned Pilot's name sits where Direct's do (same mark size before it)");
    // Unpin from the block's own row.
    right_click(cx, "pin-name-Scout");
    click(cx, "sidebar-dm-menu-pin");
    assert_eq!(pinned(&view, cx), [want[0].clone(), want[2].clone(), want[3].clone()]);
    assert!(cx.debug_bounds("dm-name-1").is_some(), "Scout is back in Direct");
    // 1048: Home's Pilot rows went with the Overview; Direct's rows pin a Pilot.
}

/// Drags arrange it: Direct above a project's chats, Direct's rows reordered, a row dropped on a pinned row joins the
/// block there, and a pinned row dropped on a section leaves the block; the layout keeps all of it.
#[gpui::test]
fn dragging_moves_direct_reorders_its_rows_and_pins_and_unpins(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    right_click(cx, "ch-launch-film-label");
    click(cx, "sidebar-thread-menu-pin");
    settle(cx);
    drag(cx, "ch-factory-rules-label", "pinned-0");
    assert_eq!(view.read_with(cx, |v, _| v.model.pinned.clone()), [Route::Channel("factory-rules".into()), Route::Channel("launch-film".into())]);
    drag(cx, "pinned-1", "section-title-0");
    assert_eq!(view.read_with(cx, |v, _| v.model.pinned.clone()), [Route::Channel("factory-rules".into())], "dropped out of the block: unpinned");
    drag(cx, "direct-title", "section-title-0");
    assert_eq!(view.read_with(cx, |v, _| v.model.blocks()), [None, Some(0), Some(1)], "Direct first");
    assert!(at(cx, "direct-title").y < at(cx, "section-title-0").y, "drawn above the projects");
    assert!(at(cx, "dm-name-3").y < at(cx, "section-title-0").y, "with its rows");
    drag(cx, "dm-name-0", "dm-name-2");
    let names: Vec<String> = view.read_with(cx, |v, _| v.model.direct.iter().map(|d| d.key.to_string()).collect());
    // Contract change (walk-r2 lane L, owner's third walk Nov 28): the sample's People adds Alex Kim and a group chat.
    assert_eq!(names, ["Scout", "Shipper", "Lead", "Priya Shah", "Alex Kim", "group-launch"], "moving down lands after the row dropped on");
    let saved = cx.update(|_, cx| cx.global::<Held>().0.clone());
    assert_eq!(saved.sections[0], "@direct");
    assert_eq!(saved.pinned, ["channel:factory-rules"]);
    let mut fresh = crate::fixtures::sidebar();
    lay(&saved, &mut fresh);
    assert_eq!((fresh.blocks()[0], fresh.direct[0].key.as_ref()), (None, "Scout"), "a rebuild draws the person's layout");
}


/// T3: Delete is in the thread menu, asks first (Cancel keeps it), and once confirmed the row is gone and the store no
/// longer lists the thread.
#[gpui::test]
fn delete_asks_then_removes_the_thread_from_the_list_and_the_store(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_data::install(nova_data::testing::boot_temp("sidebar-delete"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let a = api.create_thread("Fix login".into(), "claude".into(), None, None, None).unwrap();
    let b = api.create_thread("Loose ends".into(), "codex".into(), None, None, None).unwrap();
    let (_view, cx) = cx.add_window_view(|_, _| Nova::new(Route::NewThread, Chrome::Mac));
    cx.run_until_parked();
    let listed = |api: &nova_data::Api, id: i64| api.list_threads().unwrap().iter().any(|t| t.id == id);
    let row = |id: i64| format!("ch-t{id}-label");

    right_click(cx, &row(b));
    click(cx, "sidebar-thread-menu-delete");
    assert_eq!(open_id(cx).as_deref(), Some("sidebar-delete-thread"), "Delete asks first");
    cx.simulate_keystrokes("escape");
    assert!(listed(&api, b) && cx.debug_bounds(Box::leak(row(b).into_boxed_str())).is_some(), "Cancel keeps the thread");
    settle(cx);

    right_click(cx, &row(b));
    click(cx, "sidebar-thread-menu-delete");
    click(cx, "sidebar-delete-thread-ok");
    assert!(!listed(&api, b), "the store no longer lists it");
    assert!(cx.debug_bounds(Box::leak(row(b).into_boxed_str())).is_none(), "the row is gone");
    assert!(listed(&api, a) && cx.debug_bounds(Box::leak(row(a).into_boxed_str())).is_some(), "the other thread stays");
}

/// A channel ("launch", in a project folder), the coding thread it started (its own worktree) and a reply in it, on the
/// person's data, with the coding thread open: (api, root view, its window, channel, coding thread, reply).
fn channel_with_coding_thread<'a>(cx: &'a mut TestAppContext, tag: &str) -> (std::sync::Arc<nova_data::Api>, gpui::Entity<Nova>, &'a mut VisualTestContext, i64, i64, i64) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_data::install(nova_data::testing::boot_temp(tag), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let dir = std::env::temp_dir().join(format!("{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let folder = dir.to_string_lossy().into_owned();
    let lead = api.create_thread("launch".into(), "claude".into(), Some("project".into()), Some(folder.clone()), None).unwrap();
    let (code, reply) = {
        let s = api.store.lock().unwrap();
        let code = s.create_thread("Signup form", "claude", Some(lead)).unwrap();
        assert!(s.set_thread_worktree(code, Some((&folder, &folder))).unwrap());
        (code, s.create_thread("A quick question", "claude", Some(lead)).unwrap())
    };
    let _ = std::fs::remove_dir_all(&dir);
    let route = Route::Thread(crate::real::thread_key(lead).into(), crate::real::thread_key(code).into());
    let (view, cx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    cx.simulate_resize(gpui::size(px(1280.), px(800.)));
    cx.run_until_parked();
    (api, view, cx, lead, code, reply)
}

/// The channel a coding thread was started from reads "#name" after its title, and one press on it opens that
/// channel, on the route its sidebar row opens; the title itself still renames.
#[gpui::test]
fn the_channel_after_a_coding_threads_title_opens_that_channel(cx: &mut TestAppContext) {
    let (_api, view, cx, lead, _code, _reply) = channel_with_coding_thread(cx, "sidebar-from-opens");
    let named = cx.update(|w, cx| crate::pages::surfaces::frame::shown_pane(w).and_then(|st| st.read(cx).real.as_ref().map(|r| r.channel.to_string())));
    assert_eq!(named.as_deref(), Some("#launch"), "it names the channel as the channel names itself");
    click(cx, "header-session-from");
    assert_eq!(view.read_with(cx, |v, _| v.route.clone()), Route::Channel(crate::real::thread_key(lead).into()), "the channel opens");
}

/// Deleting the channel with its coding thread open: the channel and its reply go, the coding thread stays open on its
/// own row and its title names no channel. Before, the delete was refused (the coding thread still named the channel).
#[gpui::test]
fn deleting_a_channel_keeps_its_coding_thread_open_with_no_channel_after_its_title(cx: &mut TestAppContext) {
    let (api, view, cx, lead, code, reply) = channel_with_coding_thread(cx, "sidebar-from-deleted");
    let key = crate::real::thread_key;
    assert!(cx.debug_bounds("header-session-title").is_some(), "control: the coding thread is open under its title");
    right_click(cx, &format!("ch-{}-label", key(lead)));
    click(cx, "sidebar-thread-menu-delete");
    click(cx, "sidebar-delete-thread-ok");
    let threads = api.list_threads().unwrap();
    assert!(!threads.iter().any(|t| t.id == lead || t.id == reply), "the channel and its reply are gone");
    assert_eq!(threads.iter().find(|t| t.id == code).map(|t| t.parent_id), Some(None), "the coding thread stays, on its own");
    assert_eq!(view.read_with(cx, |v, _| v.route.clone()), Route::Channel(key(code).into()), "and stays open, on its own row's route");
    at(cx, &format!("ch-{}-label", key(code)));
    // The press the last test makes on the same thread is the positive control for this absence.
    assert!(cx.debug_bounds("channel-title").is_some(), "control: its title is drawn");
    assert!(cx.debug_bounds("header-session-from").is_none(), "and names no channel");
}

/// Confirmations (T3 Code's General settings): Settle, the thread's archive, goes at once by default and asks once the
/// archive switch is on; with Delete's switch off, Delete goes at once. Each switch is a real setting the core keeps.
/// Contract change (owner: "right click, settle the thread... could also delete"): the thread menu's Archive is
/// Settle, so the archive switch asks before a settle.
#[gpui::test]
fn the_confirmation_switches_decide_whether_settle_and_delete_ask(cx: &mut TestAppContext) {
    use super::sidebar_menu::{ARCHIVE_ASK, CONFIRM_ARCHIVE, CONFIRM_DELETE, DELETE_ASK};
    use crate::pages::settings::{data::{Val, MAIN}, state};
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_data::install(nova_data::testing::boot_temp("sidebar-confirmations"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let a = api.create_thread("Fix login".into(), "claude".into(), None, None, None).unwrap();
    let b = api.create_thread("Loose ends".into(), "codex".into(), None, None, None).unwrap();
    let c = api.create_thread("Old notes".into(), "codex".into(), None, None, None).unwrap();
    let (_view, cx) = cx.add_window_view(|_, _| Nova::new(Route::NewThread, Chrome::Mac));
    cx.run_until_parked();
    let settled = |api: &nova_data::Api, id: i64| api.thread_marks().unwrap().get(&id).is_some_and(|m| m.settled_at.is_some());
    let row = |id: i64| format!("ch-t{id}-label");
    assert!(cx.update(|_, cx| super::sidebar_menu::asks(CONFIRM_DELETE, cx)), "Delete asks by default");
    assert!(!cx.update(|_, cx| super::sidebar_menu::asks(CONFIRM_ARCHIVE, cx)), "Settle does not");

    right_click(cx, &row(a));
    click(cx, "sidebar-thread-menu-settle");
    assert_ne!(open_id(cx).as_deref(), Some(ARCHIVE_ASK), "Settle goes at once by default");
    assert!(settled(&api, a), "and the thread is settled");
    settle(cx);

    cx.update(|w, cx| state::set_value(MAIN, CONFIRM_ARCHIVE, Val::On(true), w, cx));
    cx.update(|w, cx| state::set_value(MAIN, CONFIRM_DELETE, Val::On(false), w, cx));
    let kept = api.store.lock().unwrap().kv("settings.main").unwrap().unwrap_or_default();
    assert!(kept.contains("\"confirm_thread_archive\":true") && kept.contains("\"confirm_thread_delete\":false"), "the core keeps both: {kept}");
    settle(cx);

    right_click(cx, &row(b));
    click(cx, "sidebar-thread-menu-settle");
    assert_eq!(open_id(cx).as_deref(), Some(ARCHIVE_ASK), "Settle asks once the switch is on");
    assert!(!settled(&api, b), "nothing settled before the answer");
    click(cx, &format!("{ARCHIVE_ASK}-ok"));
    assert!(settled(&api, b), "settled after Settle");
    settle(cx);

    right_click(cx, &row(c));
    click(cx, "sidebar-thread-menu-delete");
    assert_ne!(open_id(cx).as_deref(), Some(DELETE_ASK), "Delete goes at once with its switch off");
    assert!(!api.list_threads().unwrap().iter().any(|t| t.id == c), "the store no longer lists it");
}

/// T4: a hidden section is listed under "Hidden" in a section's menu, and one click shows it again.
#[gpui::test]
fn a_hidden_section_is_listed_in_the_menu_and_one_click_shows_it(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    right_click(cx, "section-title-1");
    click(cx, "sidebar-section-menu-hide");
    assert_eq!(view.read_with(cx, |v, _| v.model.sections.len()), 1, "Mobile app is hidden");
    settle(cx);
    right_click(cx, "section-title-0");
    click(cx, "sidebar-section-menu-hidden-0");
    assert_eq!(view.read_with(cx, |v, _| v.model.sections.len()), 2, "the section is back");
    settle(cx);
    right_click(cx, "section-title-0");
    assert!(cx.debug_bounds("sidebar-section-menu-hidden-0").is_none(), "nothing hidden: no Hidden list");
}

/// T15, rewritten for the Slack rail (owner, Nov 15): a channel row's one count is its mentions, an ink pill; plain
/// unread draws no count and reads in the name instead (weight 600, full ink), a read row muted. No pill at zero.
#[gpui::test]
fn an_unread_channel_reads_bold_and_only_a_mention_shows_a_count(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    view.update(cx, |v, cx| {
        let s = &mut v.model.sections[1];
        for i in 0..3 {
            s.channels.push(nova_shell::Channel { key: format!("extra-{i}").into(), name: format!("extra-{i}").into(), live: false, unread: None, mentions: None, needs: false, failed: false, draft: false, ..Default::default() });
        }
        let n = s.channels.len();
        // Read (a zero count is read), plain unread, unread with two mentions.
        s.channels[n - 3].unread = Some(0);
        s.channels[n - 2].unread = Some(4);
        (s.channels[n - 1].unread, s.channels[n - 1].mentions) = (Some(5), Some(2));
        cx.notify();
    });
    cx.run_until_parked();
    let drawn = |cx: &mut VisualTestContext, sel: String| cx.debug_bounds(Box::leak(sel.into_boxed_str())).is_some();
    for (key, unread, pill) in [("extra-0", false, false), ("extra-1", true, false), ("extra-2", true, true)] {
        assert_eq!(drawn(cx, format!("sb-unread-{key}")), unread, "{key}: drawn as unread");
        assert_eq!(drawn(cx, format!("sb-read-{key}")), !unread, "{key}: drawn as read");
        assert_eq!(drawn(cx, format!("sb-mention-{key}")), pill, "{key}: the mention pill");
        assert!(!drawn(cx, format!("sb-badge-{key}")), "{key}: no plain unread count any more");
    }
    let t = cx.update(|_, cx| nova_kit::ActiveTheme::theme(cx).clone());
    let (bold, ink) = nova_shell::sidebar::name_style(true, false, &t);
    // Contract change (UX batch 3): unread is 500 weight in full ink.
    assert_eq!((bold.weight, ink), (gpui::FontWeight::MEDIUM, t.text1), "unread: weight 500, full ink");
    let (plain, muted) = nova_shell::sidebar::name_style(false, false, &t);
    assert_eq!((plain, muted), (nova_shell::sidebar::SB_ROW, t.text2), "read: the plain row, muted ink");
    assert_eq!(bold.size, plain.size, "weight changes, size does not");
    assert_ne!(t.text1, t.text2, "the two inks differ");
    assert_eq!(nova_shell::sidebar::threads_tip(5), "5 threads");
    assert_eq!(nova_shell::sidebar::threads_tip(1), "1 thread");
}

/// Good Company BRAND 2 (contract change from the Nov 17 icons): a row that waits for you, or failed, carries the
/// signal dot (8 in a 3 px halo, 14 across); a working row carries no dot at all.
#[gpui::test]
fn waiting_and_failed_rows_wear_icons_and_working_keeps_its_dot(cx: &mut TestAppContext) {
    let (_view, cx) = app(cx, Chrome::Mac);
    let mut size = |sel: &'static str| f32::from(cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drawn")).size.width);
    assert_eq!(size("sb-dot-needs-factory-rules"), 14., "waiting: the signal dot");
    assert_eq!(size("sb-dot-failed-release-notes"), 14., "failed: the signal dot");
    assert!(cx.debug_bounds("sb-dot-live-site-launch").is_none(), "working: no status dot");
}

/// Good Company BRAND 2 (contract change from the Nov 17 icons): a Pilot row says its state in words; working and
/// done draw no mark, and only waiting or a stop on an error carries the signal dot.
#[gpui::test]
fn a_pilot_rows_state_is_a_dot_while_working_and_a_check_when_done(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    let mut size = |cx: &mut VisualTestContext, sel: &'static str| cx.debug_bounds(sel).map(|b| f32::from(b.size.width));
    assert_eq!(size(cx, "sb-pilot-live-Lead"), None, "working: no dot, the words say it");
    assert_eq!(size(cx, "sb-pilot-done-Shipper"), None, "done: no check, the words say it");
    assert_eq!(size(cx, "sb-pilot-live-Scout"), None, "idle: no mark");
    view.update(cx, |v, cx| {
        let dms = &mut v.model.direct;
        let scout = dms.iter_mut().find(|d| d.key.as_ref() == "Scout").expect("Scout");
        scout.live = nova_kit::MarkState::Waiting;
        let atlas = dms.iter_mut().find(|d| d.key.as_ref() == "Shipper").expect("Shipper");
        atlas.live = nova_kit::MarkState::Error;
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(size(cx, "sb-pilot-needs-Scout"), Some(14.), "waiting: the signal dot");
    assert_eq!(size(cx, "sb-pilot-failed-Shipper"), Some(14.), "error: the signal dot");
    assert_eq!(size(cx, "sb-pilot-done-Shipper"), None, "the check leaves");
}

/// 1235: a thread row draws one state dot: needs you over working over failed. The dot is run state, never unread, so
/// a mention's pill sits beside it.
/// The edit flips `needs` only, on a settled sidebar, as `real::sidebar` gives it when a running run asks.
#[gpui::test]
fn a_thread_row_draws_its_state_dot(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    // Contract change (BRAND 2): a live run draws no dot; needs you and failed carry the signal.
    for (sel, drawn) in [("sb-dot-live-site-launch", false), ("sb-dot-needs-factory-rules", true), ("sb-dot-failed-release-notes", true), ("sb-mention-launch-film", true), ("sb-unread-launch-film", true), ("sb-dot-live-launch-film", false)] {
        assert_eq!(cx.debug_bounds(sel).is_some(), drawn, "{sel}");
    }
    settle_frames(&view, cx);
    view.update(cx, |v, cx| {
        v.model.sections[0].channels[0].needs = true;
        cx.notify();
    });
    cx.run_until_parked();
    for (sel, drawn) in [("sb-dot-needs-site-launch", true), ("sb-dot-live-site-launch", false)] {
        assert_eq!(cx.debug_bounds(sel).is_some(), drawn, "needs you outranks live: {sel}");
    }
}

/// Draws a few frames with nothing changed, so the sidebar's cached still part is past its first frames, as it is in
/// the running app long before an approval arrives (PR 1246 review).
fn settle_frames(view: &gpui::Entity<Nova>, cx: &mut VisualTestContext) {
    for _ in 0..3 {
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
    }
}

/// PR 1246 review, settled: a working row (site-launch) that starts asking gains the signal dot; only `needs` flips.
#[gpui::test]
fn rev_settled_working_row_that_starts_asking_turns_amber(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    settle_frames(&view, cx);
    assert!(cx.debug_bounds("sb-dot-needs-site-launch").is_none(), "control: site-launch is working, no dot");
    view.update(cx, |v, cx| {
        v.model.sections[0].channels[0].needs = true;
        cx.notify();
    });
    cx.run_until_parked();
    settle_frames(&view, cx);
    assert!(cx.debug_bounds("sb-dot-needs-site-launch").is_some(), "asked while working: amber");
    assert!(cx.debug_bounds("sb-dot-live-site-launch").is_none(), "asked while working: not green");
}

/// Control for the settle helper: a change that was always in the sidebar key (`live`) still draws after settling.
#[gpui::test]
fn rev_settled_control_a_keyed_change_draws(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    settle_frames(&view, cx);
    // BRAND 2: a live run has no dot, so the keyed change this control watches is the failure clearing.
    assert!(cx.debug_bounds("sb-dot-failed-release-notes").is_some(), "control: failed draws its dot");
    view.update(cx, |v, cx| {
        let c = &mut v.model.sections[0].channels[3];
        (c.live, c.failed) = (true, false);
        cx.notify();
    });
    cx.run_until_parked();
    settle_frames(&view, cx);
    assert!(cx.debug_bounds("sb-dot-failed-release-notes").is_none(), "keyed change after settling: drawn");
}

/// PR 1246 review, settled: answering clears the amber dot on a working row (needs flips back, live stays true).
#[gpui::test]
fn rev_settled_answer_clears_amber_on_a_working_row(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    view.update(cx, |v, cx| {
        v.model.sections[0].channels[2].live = true; // factory-rules: working and asking
        cx.notify();
    });
    cx.run_until_parked();
    settle_frames(&view, cx);
    assert!(cx.debug_bounds("sb-dot-needs-factory-rules").is_some(), "control: the signal");
    view.update(cx, |v, cx| {
        v.model.sections[0].channels[2].needs = false;
        cx.notify();
    });
    cx.run_until_parked();
    settle_frames(&view, cx);
    assert!(cx.debug_bounds("sb-dot-needs-factory-rules").is_none(), "answered: the signal is gone");
    assert!(cx.debug_bounds("sb-dot-live-factory-rules").is_none(), "answered: a working row has no dot (BRAND 2)");
}

/// B17 (owner, Nov 6 2026: "you can't really see what's active"): the open Direct row is filled like an open channel
/// row and its name is weight 600; a closed one is neither.
#[gpui::test]
fn the_open_direct_row_is_the_active_one(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let t = cx.update(|cx| nova_kit::ActiveTheme::theme(cx).clone());
    assert_eq!(nova_shell::dm_fill(&t), t.selected_dm);
    assert_ne!(nova_shell::dm_fill(&t), t.sidebar, "a fill you can see on the sidebar");
    // Contract change (UX batch 3): unread names use Medium so they do not shout over Pilots.
    assert_eq!(nova_shell::dm_name_role(true).weight, gpui::FontWeight::MEDIUM, "an unread name at 500");
    assert_eq!(nova_shell::dm_name_role(false), nova_shell::sidebar::SB_ROW, "a read Direct row is a plain row");
    assert_eq!(nova_shell::dm_name_role(true).size, nova_shell::sidebar::SB_ROW.size);
    // UX batch 3 (Max's Reason comparison): a sidebar row is 13 in the regular weight; unread alone rises to Medium.
    assert_eq!((nova_shell::sidebar::SB_ROW.size, nova_shell::sidebar::SB_ROW.weight), (13.0, gpui::FontWeight::NORMAL));
}

/// Max, Nov 26 walk (03.png): Signup form wore the sky working eyes in the sidebar and its project's WE in the header.
/// A thread has one mark: at work or at rest its row leads with the tile its header's pill wears, the same letters at
/// each tile's own size, and the row says it is working on its second line.
#[gpui::test]
fn a_working_thread_wears_one_mark_in_the_sidebar_and_the_header(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let route = crate::pages::surfaces::scene_route("changes");
    let (view, cx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    cx.run_until_parked();
    let b = |cx: &mut VisualTestContext, sel: &'static str| cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is not drawn"));
    let (working, row) = view.read_with(cx, |v, _| (v.model.session_line("signup-form").0, v.model.sections.iter().flat_map(|s| &s.channels).find(|c| c.key.as_ref() == "signup-form").and_then(|c| c.tile.clone())));
    assert_eq!(working, Some(nova_shell::SessionStatus::Working), "control: the thread is at work");
    assert_eq!(row, crate::fixtures::sample_tile("signup-form"), "the row's tile is the one the header is given");
    // Contract change (owner, Nov 27 23:32, Reason's sessions: no leading icon): the header's pill keeps the thread's
    // one mark; its sidebar row carries none, so the two never disagree.
    let (pill, row, name) = (b(cx, "header-tile"), b(cx, "sb-row-signup-form"), b(cx, "ch-signup-form-label"));
    // Contract change (walk-r2 lane L, Reason 03): the session title's mark is 16 (was the pill's 20).
    assert_eq!(f32::from(pill.size.width), nova_shell::header::SESSION_GLYPH, "the header wears the tile");
    assert!(cx.debug_bounds("sb-tile-signup-form").is_none() && name.left() - row.left() < px(12.), "the row leads with its title: {name:?} in {row:?}");
    assert!(cx.debug_bounds("sb-working-signup-form").is_none(), "no working eyes in the mark's place");
    assert!(cx.debug_bounds("sb-code-live").is_some(), "its second line says it is working");
}

/// Reason R2: rows 30 tall, inset 8 each side of the sidebar; the session under # site-launch (201) is a two-line row
/// (44) with its status line; a bot with its latest message is two lines (44) and a person stays one (30).
#[gpui::test]
fn reason_rows_are_30_inset_8_and_sessions_and_bots_are_two_lines(cx: &mut TestAppContext) {
    use nova_shell::sidebar::{ROW_H, ROW_X, TWO_LINE_H};
    cx.update(nova_kit::init);
    let (_view, cx) = cx.add_window_view(|_, _| Nova::new(Route::Thread("site-launch".into(), "signup-form".into()), Chrome::Mac));
    cx.run_until_parked();
    let b = |cx: &mut VisualTestContext, sel: &'static str| cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is not drawn"));
    let side = b(cx, "sb-head");
    let w = nova_kit::units::sidebar_w();
    // Contract change (walk r4 lane S, owner Nov 28, 43: "the left sidebar looks quite small compared to the whole
    // space"): at rest it is a fifth of the window, 280 to 360 (was always 280).
    assert_eq!(w, nova_kit::units::sidebar_default_w(nova_kit::overlays::root_size().0));
    assert_eq!(nova_kit::units::SIDEBAR_W, 280.0, "UX batch 3: the sidebar is 280 wide at its narrowest default");
    // Contract change (docs/sidebar-clean-plan.md slice 3): the nav is New and Home, its first and last rows.
    // Contract change (owner, Nov 27: Search is a row under New), Home is nav 2.
    for sel in ["nav-slot-0", "nav-slot-1", "nav-slot-2"] {
        let r = b(cx, sel);
        assert_eq!(f32::from(r.size.height), ROW_H, "{sel}: 30 tall");
        assert_eq!(f32::from(r.left() - side.left()), ROW_X, "{sel}: inset 8 on the left");
        assert_eq!(f32::from(side.left()) + w - f32::from(r.right()), ROW_X, "{sel}: inset 8 on the right");
    }
    // UX batch 3: section rows share the nav rail; SECTION_INSET stays as the rail contract input.
    use nova_shell::sidebar::SECTION_INSET;
    // Contract change (walk-r2 lane L, owner Nov 28: Reason's rows show recent activity under their sections): a channel is two lines, as a thread.
    for sel in ["sb-row-site-launch", "sb-row-launch-film"] {
        let r = b(cx, sel);
        assert_eq!(f32::from(r.size.height), TWO_LINE_H, "{sel}: two lines tall");
        assert_eq!(f32::from(r.left() - side.left()), ROW_X + SECTION_INSET, "{sel}: on the shared 8 px rail");
        assert_eq!(f32::from(side.left()) + w - f32::from(r.right()), ROW_X, "{sel}: inset 8 on the right");
    }
    // BRAND 10 (contract change, Nov 19): the coding thread is its own row of Threads, not a row under its channel.
    let session = b(cx, "sb-row-signup-form");
    assert!(cx.debug_bounds("thread-row-open").is_some(), "and it is the lit row");
    assert_eq!(f32::from(session.left() - side.left()), ROW_X + SECTION_INSET, "on the shared rail, not stepped in under a channel");
    assert_eq!(f32::from(session.size.height), TWO_LINE_H, "the session is a two-line row");
    let line = b(cx, "sb-session-line-signup-form");
    assert!(line.top() > b(cx, "ch-signup-form-label").bottom() - px(4.) && line.bottom() <= session.bottom(), "the status line sits under the title, inside the row");
    // Contract change (owner, Nov 29 14:07: channels and threads show "the same way Reason does under Sessions"): the
    // line is Reason's 12 / 16, a face row's second line (was an 18 slot). Its words keep their whole box inside it, so
    // the foot of "g" and "p" is never cut (owner, Nov 19).
    assert_eq!(f32::from(line.size.height), nova_kit::typeface::line_px(nova_shell::sidebar::row::SUB), "the second line is one caption line");
    let words = b(cx, "sb-code-live");
    assert!(words.top() >= line.top() && words.bottom() <= line.bottom(), "the second line's words keep room for their descenders: {words:?} in {line:?}");
    // Contract change (owner, Nov 27 23:32, Reason's sessions: "pinned left ... we don't have these like fat icons"): a
    // thread row has no leading glyph or tile; where it runs is the first small glyph of its meta line, and a working
    // thread's line still shimmers.
    assert!(cx.debug_bounds("thread-row-lead").is_none() && cx.debug_bounds("sb-tile-signup-form").is_none(), "no leading mark");
    assert!(cx.debug_bounds("sb-meta-place-signup-form").is_some() && cx.debug_bounds("sb-code-live").is_some(), "its place on the meta line, and its line says it works");
    let place = b(cx, "sb-meta-place-release-checklist");
    assert_eq!(f32::from(place.size.width), nova_shell::sidebar::STATUS_GLYPH, "the place glyph is the meta line's size");
    assert!(cx.debug_bounds("sb-meta-place-launch-email").is_some(), "a chat says it is a chat the same way");
    // Channels read lighter than Pilots: a 16 glyph and a regular name against the Pilot's 600.
    use nova_shell::sidebar::{CHANNEL_GLYPH, CHANNEL_ROLE};
    // Contract change (walk-r2 lane L, owner Nov 28: Reason's rows show recent activity): a channel is two lines; its
    // # is its activity line's place glyph, as a chat's bubble is (was a 16 # before a one-line name).
    let _ = CHANNEL_GLYPH;
    assert!(cx.debug_bounds("sb-meta-place-site-launch").is_some() && cx.debug_bounds("sb-hash-site-launch").is_none(), "a channel's # opens its second line");
    assert!(CHANNEL_ROLE.weight < nova_kit::typeface::Role::NAME.weight, "a read channel is lighter than a Pilot's name");
    // Review 3: a status line opens with its glyph (the branch, the pull request), and a channel's project is a tag
    // that never sits on the name.
    assert!(cx.debug_bounds("sb-status-git-branch-signup-form").is_some(), "a coding thread's line opens with the branch glyph");
    assert!(cx.debug_bounds("sb-status-git-pull-request-release-checklist").is_some(), "PR ready wears the pull request glyph");
    assert!(cx.debug_bounds("sb-status-git-branch-launch-email").is_none(), "a chat's line has no glyph");
    // Nov 23 (contract change): a tag is whole or absent. "Mobile app" fits the 84 cap and shows in full; "Website launch"
    // does not, so its channels carry no tag (the project shows on hover). Never "Mobile..." or "Website l...".
    for (key, project) in [("factory-rules", "Mobile app"), ("release-notes", "Mobile app"), ("site-launch", "Website launch"), ("launch-film", "Website launch")] {
        let name = b(cx, Box::leak(format!("ch-{key}-label").into_boxed_str()));
        let tag = cx.debug_bounds(Box::leak(format!("sb-project-{key}").into_boxed_str()));
        if let Some(tag) = tag {
            // A tag shows only beside the whole name, inside the row (Nov 23: "factory-r..." beside a tag was worse).
            let row = b(cx, Box::leak(format!("sb-row-{key}").into_boxed_str()));
            let role = if cx.debug_bounds(Box::leak(format!("sb-unread-{key}").into_boxed_str())).is_some() { nova_shell::sidebar::UNREAD_ROLE } else { nova_shell::sidebar::CHANNEL_ROLE };
            let whole_name = cx.update(|w, _| nova_kit::typeface::text_width(key, role, w));
            assert!(f32::from(name.size.width) + 0.5 >= whole_name, "{key}: the name is whole beside its tag: {name:?}");
            assert!(name.right() <= tag.left() && tag.right() <= row.right(), "{key}: the name, then the tag, inside the row: {name:?} {tag:?} {row:?}");
            let whole = cx.update(|w, _| nova_kit::typeface::text_width(project, nova_kit::typeface::Role::CAPTION, w)) + 14.0;
            assert!(f32::from(tag.size.width) + 0.5 >= whole, "{key}: the tag holds its whole name ({whole}): {tag:?}");
            assert!(f32::from(tag.size.width) <= nova_shell::sidebar::PROJECT_TAG_W, "{key}: the tag stops at the cap: {tag:?}");
        }
    }
    // Controls: a short project fits whole and a long one drops its tag.
    assert!(cx.update(|w, _| nova_shell::sidebar::tag_fits("App", w)), "a short project keeps its tag");
    assert!(!cx.update(|w, _| nova_shell::sidebar::tag_fits("Website launch and marketing site", w)), "planted: a long project drops its tag");
    use nova_shell::sidebar::tag_shows;
    assert!(cx.update(|w, _| tag_shows("ops", CHANNEL_ROLE, "App", true, w)), "a short name keeps a short tag");
    assert!(!cx.update(|w, _| tag_shows("a-channel-name-long-enough-to-fill-the-row", CHANNEL_ROLE, "App", true, w)), "planted: a long name drops the tag");
    // Contract change (walk r4, train 9 follow-up: every Direct row is two lines, as Pilots and channels): Lead, Scout
    // and Shipper (bots with a latest message) and Priya (a person) are all two lines; Priya's second line is her
    // presence, since she has no latest message.
    use nova_shell::sidebar::BOT_ROW_H;
    for (sel, h) in [("sb-dm-0", BOT_ROW_H), ("sb-dm-1", BOT_ROW_H), ("sb-dm-2", BOT_ROW_H), ("sb-dm-3", BOT_ROW_H)] {
        assert_eq!(f32::from(b(cx, sel).size.height), h, "{sel}");
    }
    assert!(cx.debug_bounds("sb-dm-latest-Lead").is_some(), "the bot's latest message is drawn");
    assert!(cx.debug_bounds("sb-dm-latest-Priya Shah").is_none(), "a person with no message has no latest line");
    assert!(cx.debug_bounds("sb-dm-second-Priya Shah").is_some(), "a person's second line is their presence");
    assert!(cx.debug_bounds("sb-presence-away-Priya Shah").is_some(), "the person keeps their presence");
    // The rows stack with no overlap: each Direct row starts where the one above ends.
    for (a, c) in [("sb-dm-0", "sb-dm-1"), ("sb-dm-1", "sb-dm-2")] {
        assert_eq!(b(cx, a).bottom(), b(cx, c).top(), "{a} then {c}");
    }
}

/// Owner, Nov 15 (twice): every mark on the right of a row lines up: Activity's unread pill, Mission Control's plain
/// count, site-launch's green dot and launch-film's mention pill share one centre column and sit on their row label's
/// vertical centre; a badge is an 18 ink pill at 11/500.
#[gpui::test]
fn counts_dots_and_badges_share_one_centre_column_and_their_labels_centre(cx: &mut TestAppContext) {
    let (_view, cx) = app(cx, Chrome::Mac);
    let b = |cx: &mut VisualTestContext, sel: &'static str| cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is not drawn"));
    // Contract change (owner, Nov 19 review 3: "remove the numbers ... anything that's new should be that blue little
    // light"): Activity and a mention carry the signal dot, not a figure, and Mission Control's ticket count is gone.
    // Contract change (docs/sidebar-clean-plan.md slices 1 and 3): Activity and Mission Control left the nav; Home's
    // row wears the light while Needs you holds anything, and no figure.
    // Contract change (owner, Nov 27: Search is a row under New), Home is nav 2.
    assert!(cx.debug_bounds("sb-count-nav-2").is_none(), "Home carries no figure");
    // Contract change (walk-r2 lane L, owner Nov 28: Reason's rows show recent activity under their sections): a channel is two lines, so its light centres on its row, as a thread's does.
    // Contract change (owner, Nov 30 19:28: "the status dot instead of middle is top right"): a two-line row's light
    // centres on its title line, still in the one column.
    let rows = [("sb-home-light", "nav-2-label"), ("sb-mention-launch-film", "sb-title-line-launch-film"), ("sb-dot-needs-factory-rules", "sb-title-line-factory-rules")];
    let centre = f32::from(b(cx, rows[0].0).center().x);
    for (count, name) in rows {
        let (c, l) = (b(cx, count), b(cx, name));
        assert!((f32::from(c.center().x) - centre).abs() <= 0.5, "{count} on the shared centre column: {} vs {centre}", f32::from(c.center().x));
        assert!((f32::from(c.center().y) - f32::from(l.center().y)).abs() <= 0.5, "{count} on {name}'s centre: {c:?} {l:?}");
    }
    // Every light is the one 14 signal dot: Activity's, a mention's and a waiting row's are the same size.
    let sizes: Vec<f32> = rows.iter().map(|(sel, _)| f32::from(b(cx, sel).size.height)).collect();
    assert_eq!(sizes, [14.0; 3], "one light, one size");
    assert_eq!(nova_shell::sidebar::PILL_H, 18.0, "the column the lights centre in");
}

/// Owner, Nov 15: the bots list as "Pilots" right under the nav, before the projects; Direct keeps the people. A bot
/// row is the bare 24 mark, the name and a second line, 44 tall; no weight above 500 in the sidebar.
#[gpui::test]
fn pilots_sit_under_the_nav_and_direct_keeps_the_people(cx: &mut TestAppContext) {
    let (_view, cx) = app(cx, Chrome::Mac);
    let b = |cx: &mut VisualTestContext, sel: &'static str| cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is not drawn"));
    // Contract change (docs/sidebar-clean-plan.md slice 3, then owner Nov 27: Search under New): the nav's last row is Home, nav 2.
    let (cap, nav, first_section, direct) = (b(cx, "pilots-title"), b(cx, "nav-slot-2"), b(cx, "section-title-0"), b(cx, "direct-title"));
    assert!(nav.bottom() < cap.top() && cap.bottom() < first_section.top(), "Pilots between the nav and the projects");
    for sel in ["sb-dm-0", "sb-dm-1", "sb-dm-2"] {
        let r = b(cx, sel);
        assert!(r.top() > cap.bottom() && r.bottom() < first_section.top(), "{sel} is in the Pilots block");
        assert_eq!(f32::from(r.size.height), nova_shell::sidebar::BOT_ROW_H, "{sel} is two lines");
    }
    assert!(b(cx, "sb-dm-3").top() > direct.bottom(), "the person is in Direct");
    // Owner, Nov 15 evening: the bare mark at its native size, no square tile around it.
    let tile = b(cx, "sb-bot-mark-Lead");
    // Contract change (walk 23:21: "Make the Pilot face fill the two-line row (about 32 px at Default text, scaling with
    // text size)"; was a 28 box, walk-r2 lane L). Contract change, walk r5 (owner, Nov 29, 02.png: "that's how big the
    // pilots thing should be"): the mark inks a person's 32 disc (was 32). Contract change, walk r5 lane M1's flat tile
    // (orchestrator, Nov 29: "Size the Pilot and People rows with the new marks in place"): it inks its box less a whole
    // 2 px margin each side, so the box that inks 32 is 36 (was 40, sized for the old marks' 80 % ink).
    assert_eq!((f32::from(tile.size.width), f32::from(tile.size.height)), (36.0, 36.0));
    assert_eq!(nova_shell::sidebar::pilot_face(nova_shell::sidebar::BOT_ROW_H), 36.0);
    assert_eq!(nova_shell::sidebar::mark_ink(36.0), 32.0, "the 36 box inks the 32 disc");
    assert_eq!((nova_shell::sidebar::BOT_MARK, nova_shell::sidebar::BOT_ROW_H), (32.0, nova_shell::sidebar::TWO_LINE_H));
    let row = b(cx, "sb-dm-0");
    assert_eq!(tile.center().y, row.center().y, "the mark sits centred in its row");
    // Owner, Nov 17: the mark sits inside its row's fill, one 4 px step in, never on or past the edge.
    assert!(f32::from(tile.left() - row.left()) >= nova_kit::units::sp_2 - 0.25, "the mark is inset in its row: {tile:?} {row:?}");
    let line = b(cx, "sb-dm-latest-Lead");
    assert!(line.bottom() <= row.bottom() && line.right() <= row.right(), "the second line fits inside the row");
    assert!(nova_shell::sidebar::UNREAD_ROLE.weight.0 <= 500.0 && nova_shell::dm_name_role(false).weight.0 <= 500.0, "500 to name, never heavier");
}

/// Walk r5 (owner, Nov 29, 02.png: "I like how big this people thing is, but that's how big the pilots thing should
/// be. The pilots aren't fitting that description."): a Pilot row is a People row: the same row height, the face
/// reading at the person's disc (a Pilot's mark inks [`nova_shell::sidebar::mark_ink`] of its box), one face column,
/// and the name in one type on one edge, at Default and Large text.
#[gpui::test]
fn a_pilot_row_is_the_size_of_a_people_row(cx: &mut TestAppContext) {
    let (_view, cx) = app(cx, Chrome::Mac);
    for size in [nova_kit::typeface::TextSize::Default, nova_kit::typeface::TextSize::Large] {
        cx.update(|w, cx| {
            nova_kit::theme::set_text_size(size, cx);
            w.refresh();
        });
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        let b = |cx: &mut VisualTestContext, sel: &'static str| cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is not drawn"));
        let (pilot_row, pilot, pilot_name) = (b(cx, "sb-dm-0"), b(cx, "sb-bot-mark-Lead"), b(cx, "dm-name-0"));
        let person = b(cx, "sb-face-Priya Shah");
        let rows: Vec<_> = (0..64).filter_map(|i| cx.debug_bounds(Box::leak(format!("sb-dm-{i}").into_boxed_str())).map(|r| (i, r))).collect();
        let (pi, person_row) = rows.iter().copied().find(|(_, r)| r.contains(&person.center())).expect("Priya's row");
        let person_name = b(cx, Box::leak(format!("dm-name-{pi}").into_boxed_str()));
        assert_eq!(pilot_row.size.height, person_row.size.height, "{size:?}: one row height");
        let ink = nova_shell::sidebar::mark_ink(f32::from(pilot.size.width));
        assert!((ink - f32::from(person.size.width)).abs() <= 1.0, "{size:?}: the Pilot's face reads at the person's disc: {ink} inked of {pilot:?}, disc {person:?}");
        assert!(f32::from(pilot.center().x - person.center().x).abs() <= 0.5, "{size:?}: one face column: {pilot:?} {person:?}");
        assert!(f32::from(pilot_name.left() - person_name.left()).abs() <= 0.5, "{size:?}: the names start on one edge: {pilot_name:?} {person_name:?}");
        assert_eq!(pilot_name.size.height, person_name.size.height, "{size:?}: the names in one type");
        assert!(pilot.top() >= pilot_row.top() && pilot.bottom() <= pilot_row.bottom(), "{size:?}: the face inside its row");
    }
    cx.update(|_, cx| nova_kit::theme::set_text_size(nova_kit::typeface::TextSize::Default, cx));
}

/// One row as drawn: its row, where its text starts (a face row's title, a session row's first glyph or title), its
/// face (a face row's), its title, the width its text takes in its format's title type, and its second line.
#[derive(Clone, Debug)]
struct SpecRow {
    section: &'static str,
    row: gpui::Bounds<Pixels>,
    edge: Pixels,
    face: Option<gpui::Bounds<Pixels>>,
    title: gpui::Bounds<Pixels>,
    spec_w: f32,
    sub: gpui::Bounds<Pixels>,
}

/// One format's spec, read off its drawn rows: one height, one face column, the title in the format's type (its drawn
/// width is the text's in that type) on one line, one text edge that the second line starts on, and air over and under
/// the two lines.
fn one_format(rows: &[SpecRow]) -> Result<(), String> {
    let first = &rows[0];
    let near = |a: Pixels, b: Pixels| f32::from(a - b).abs() <= 0.5;
    for r in rows {
        let s = r.section;
        if r.row.size.height != first.row.size.height {
            return Err(format!("{s}: row {:?} tall, {} {:?}", r.row.size.height, first.section, first.row.size.height));
        }
        if let (Some(f), Some(f0)) = (r.face, first.face) {
            if !near(f.center().x - r.row.left(), f0.center().x - first.row.left()) {
                return Err(format!("{s}: its face off the face column: {f:?} vs {}'s {f0:?}", first.section));
            }
        }
        if (f32::from(r.title.size.width) - r.spec_w).abs() > 1.0 {
            return Err(format!("{s}: the title is not in its format's type: drawn {:?} wide, the spec's {}", r.title.size.width, r.spec_w));
        }
        if r.title.size.height != first.title.size.height || !near(r.title.top() - r.row.top(), first.title.top() - first.row.top()) {
            return Err(format!("{s}: the title's line {:?} vs {}'s {:?}", r.title, first.section, first.title));
        }
        if !near(r.edge - r.row.left(), first.edge - first.row.left()) || !near(r.sub.left(), r.edge) {
            return Err(format!("{s}: off the text edge: starts {:?}, second line {:?}, {} starts {:?}", r.edge, r.sub, first.section, first.edge));
        }
        let (above, below) = (f32::from(r.title.top() - r.row.top()), f32::from(r.row.bottom() - r.sub.bottom()));
        // Contract change (Max, Nov 30: "spacing between those would be a little bit better"): the lines stand 4 apart
        // for Reason's visible gap. Contract change (Max, Nov 30 23:53: "I don't mind a little bit of space for channels
        // and threads, the same way you can kind of see the spacing for like pilots"): the row is 56, so the air over
        // and under them is 9 (was 7 in a 52 row).
        let least = nova_shell::sidebar::row::PAD_Y - 0.5;
        if above < least || below < least || r.sub.top() < r.title.bottom() + px(nova_shell::sidebar::row::LINE_GAP - 0.5) {
            return Err(format!("{s}: the lines crowd the row: {above} above, {below} below: {:?} {:?} in {:?}", r.title, r.sub, r.row));
        }
    }
    Ok(())
}

/// The owner, Nov 29 13:59: "people, channels, threads, pilots should all have the same vertical height, spacing from
/// left to right, and typography", corrected at 14:07: "Channels and threads have their own way of showing, the same
/// way Reason does under Sessions." Two formats, each one spec: Pilots and People (face rows), Channels and Threads
/// (session rows), at Default and Large text (where two-line rows nearly touched their edges). Both formats stack their
/// lines alike in one height. Contract change (owner: "Match Reason: Pilot titles are the same size as the other
/// row titles"; it kept Reason's measured 14 and 13 per format): one title type across both formats, Reason's 14 / 420,
/// its nav's and its Reason rows'. Controls: a face title one size down, and a channel's text off its edge, must each
/// fail.
#[gpui::test]
fn each_row_format_reads_from_one_spec(cx: &mut TestAppContext) {
    use nova_kit::typeface::{text_width, Role, TextSize};
    use nova_shell::sidebar::{row, LEAD_X};
    assert_eq!(row::TITLE, row::SESSION_TITLE, "one row title across the formats");
    assert_eq!(row::TITLE.size, 14.0, "Reason's 14, its nav's and its Reason rows'");
    let thirteen = nova_shell::sidebar::SB_ROW;
    let (_view, cx) = app(cx, Chrome::Mac);
    settle(cx);
    for size in [TextSize::Default, TextSize::Large] {
        cx.update(|w, cx| {
            nova_kit::theme::set_text_size(size, cx);
            w.refresh();
        });
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        let b = |cx: &mut VisualTestContext, sel: String| cx.debug_bounds(Box::leak(sel.clone().into_boxed_str())).unwrap_or_else(|| panic!("{size:?}: {sel} is not drawn"));
        let width = |cx: &mut VisualTestContext, text: &str, role: Role| cx.update(|w, _| text_width(text, role, w));
        let face = b(cx, "sb-face-Alex Kim".into());
        let pi = (0..64).find(|i| cx.debug_bounds(Box::leak(format!("sb-dm-{i}").into_boxed_str())).is_some_and(|r| r.contains(&face.center()))).expect("Alex's row");
        let (lead, alex) = (b(cx, "dm-name-0".into()), b(cx, format!("dm-name-{pi}")));
        let faces = vec![
            SpecRow { section: "Pilots", row: b(cx, "sb-dm-0".into()), edge: lead.left(), face: Some(b(cx, "sb-bot-mark-Lead".into())), title: lead, spec_w: width(cx, "Lead", row::TITLE), sub: b(cx, "sb-dm-latest-Lead".into()) },
            SpecRow { section: "People", row: b(cx, format!("sb-dm-{pi}")), edge: alex.left(), face: Some(face), title: alex, spec_w: width(cx, "Alex Kim", row::TITLE), sub: b(cx, "sb-dm-second-Alex Kim".into()) },
        ];
        let mut sessions = Vec::new();
        for (section, key, name) in [("Channels", "site-launch", "site-launch"), ("Threads", "signup-form", "Signup form"), ("Threads (chat)", "launch-email", "Launch email")] {
            let (row_b, title) = (b(cx, format!("sb-row-{key}")), b(cx, format!("ch-{key}-label")));
            // A channel's line starts with its "#" beside the name; a thread's with its title.
            let edge = if section == "Channels" { b(cx, format!("sb-meta-place-{key}")).left() } else { title.left() };
            sessions.push(SpecRow { section, row: row_b, edge, face: None, title, spec_w: width(cx, name, row::SESSION_TITLE), sub: b(cx, format!("sb-session-line-{key}")) });
        }
        one_format(&faces).unwrap_or_else(|e| panic!("{size:?}, face rows: {e}"));
        one_format(&sessions).unwrap_or_else(|e| panic!("{size:?}, session rows: {e}"));
        assert!((f32::from(sessions[0].edge - sessions[0].row.left()) - LEAD_X).abs() <= 0.5, "{size:?}: session rows start on the lead edge, text-led");
        // Both formats: one height, and the two lines at one place in it.
        let (f, s) = (&faces[0], &sessions[1]);
        assert_eq!(f.row.size.height, s.row.size.height, "{size:?}: one height for both formats");
        assert!(f32::from((f.title.top() - f.row.top()) - (s.title.top() - s.row.top())).abs() <= 1.0, "{size:?}: the titles at one height in their rows: {:?} {:?}", f.title, s.title);
        assert!(f32::from((f.row.bottom() - f.sub.bottom()) - (s.row.bottom() - s.sub.bottom())).abs() <= 1.0, "{size:?}: the second lines end alike: {:?} {:?}", f.sub, s.sub);
        // Controls.
        let mut planted = faces.clone();
        planted[1].title.size.width = px(width(cx, "Alex Kim", thirteen));
        assert!(one_format(&planted).is_err(), "{size:?}: planted, a 13 face title must fail");
        let mut planted = sessions.clone();
        planted[0].edge -= px(16.);
        assert!(one_format(&planted).is_err(), "{size:?}: planted, a channel off the text edge must fail");
    }
    cx.update(|_, cx| nova_kit::theme::set_text_size(TextSize::Default, cx));
}

/// Inter's vertical metrics (kit/assets/fonts/Inter.ttf: units per em 2048, hhea ascender 1984 and descender -494, OS/2
/// cap height 1490), read from the font file: the test text system draws no glyphs, so the visible gap is worked out
/// from the drawn line boxes and the face's own metrics, the way gpui places a line (half the leading over the ascent).
const INTER: (f32, f32, f32) = (1984.0 / 2048.0, 494.0 / 2048.0, 1490.0 / 2048.0);

/// Where a line of `size` text in a box `line` tall has its baseline, and where its capitals start, from the box's top.
fn baseline_and_cap(size: f32, line: f32) -> (f32, f32) {
    let (ascent, descent, cap) = (INTER.0 * size, INTER.1 * size, INTER.2 * size);
    let base = (line - ascent - descent) / 2.0 + ascent;
    (base, base - cap)
}

/// Reason's visible gap between a two-line row's title and its second line: from the title's baseline to the top of the
/// second line's capitals, 10.0 on its Reason rows (14 over 12, the type ours wears), measured on
/// reason-ref/live/03-session-thread-light.png at 2x. The same measure read our rows before this lane at 9.5, and the
/// formula below gives 9.55 for them: the pixels and the metrics agree.
const REASON_GAP: f32 = 10.0;

/// How much more than Reason's gap a row keeps between its lines, so a title and its description read apart: 3, so the
/// visible gap is 13 or more at Default (it was 11.5, inside Reason's 10 to 13).
const MORE_THAN_REASON: f32 = 3.0;

/// The visible gap of a row drawn with its title box `title` in `title_px` type over its second line box `sub` in
/// `sub_px` type, against Reason's at text scale `scale`: [`MORE_THAN_REASON`] over Reason's at least, and at most one
/// grid step and a half over that.
fn reason_gap(title: gpui::Bounds<Pixels>, title_px: f32, sub: gpui::Bounds<Pixels>, sub_px: f32, scale: f32) -> Result<f32, String> {
    let (base, _) = baseline_and_cap(title_px, f32::from(title.size.height));
    let (_, cap) = baseline_and_cap(sub_px, f32::from(sub.size.height));
    let gap = f32::from(sub.top()) + cap - (f32::from(title.top()) + base);
    let want = REASON_GAP * scale + MORE_THAN_REASON;
    if gap + 0.05 < want || gap > want + 3.0 {
        return Err(format!("visible gap {gap:.2}, wanted {want:.2} (Reason's {:.2} and {MORE_THAN_REASON})", REASON_GAP * scale));
    }
    Ok(gap)
}

/// Max, Nov 30 21:59 (2159-01.png, the #site and "Fix the typo in README" rows): "the Reason machines has better spacing
/// here between the title and kind of the subtext as well because there's just too much going on here with this like
/// title icon and description under so spacing between those would be a little bit better". The title-to-second-line
/// pitch already matched Reason's, so the measure is the gap the eye sees: the title's baseline to the second line's
/// capitals, on every two-line row kind (Pilots, People, Channels, Threads, a chat thread), at Default and Large text.
/// Control: the old gap (the second line 2 higher) must fail.
#[gpui::test]
fn every_two_line_row_keeps_reasons_gap_between_its_lines(cx: &mut TestAppContext) {
    use nova_kit::typeface::{scaled, TextSize};
    use nova_shell::sidebar::row;
    let (_view, cx) = app(cx, Chrome::Mac);
    settle(cx);
    for size in [TextSize::Default, TextSize::Large] {
        cx.update(|w, cx| {
            nova_kit::theme::set_text_size(size, cx);
            w.refresh();
        });
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        let b = |cx: &mut VisualTestContext, sel: String| cx.debug_bounds(Box::leak(sel.clone().into_boxed_str())).unwrap_or_else(|| panic!("{size:?}: {sel} is not drawn"));
        let face = b(cx, "sb-face-Alex Kim".into());
        let pi = (0..64).find(|i| cx.debug_bounds(Box::leak(format!("sb-dm-{i}").into_boxed_str())).is_some_and(|r| r.contains(&face.center()))).expect("Alex's row");
        let mut rows = vec![
            ("Pilots", b(cx, "dm-name-0".into()), b(cx, "sb-dm-latest-Lead".into())),
            ("People", b(cx, format!("dm-name-{pi}")), b(cx, "sb-dm-second-Alex Kim".into())),
        ];
        for (kind, key) in [("Channels", "site-launch"), ("Threads", "signup-form"), ("Threads (chat)", "launch-email")] {
            rows.push((kind, b(cx, format!("ch-{key}-label")), b(cx, format!("sb-session-line-{key}"))));
        }
        let scale = size.scale();
        let (title_px, sub_px) = (scaled(row::TITLE.size), scaled(row::SUB.size));
        for (kind, title, sub) in &rows {
            let gap = reason_gap(*title, title_px, *sub, sub_px, scale).unwrap_or_else(|e| panic!("{size:?}, {kind}: {e}: {title:?} over {sub:?}"));
            eprintln!("{size:?} {kind}: visible gap {gap:.2}");
            let mut old = *sub;
            old.origin.y -= px(2.);
            assert!(reason_gap(*title, title_px, old, sub_px, scale).is_err(), "{size:?}, {kind}: planted, a gap 2 tighter must fail");
        }
    }
    cx.update(|_, cx| nova_kit::theme::set_text_size(TextSize::Default, cx));
}

/// A row reads as one unit when the gap the eye sees between rows is at least twice the gap inside one.
const UNIT_RATIO: f32 = 2.0;

/// Consecutive rows as drawn, each its title's box over its second line's: the gap inside each row (the title's
/// baseline to the second line's capitals) and the gap from each row's second line (its baseline) to the next row's
/// title (its capitals). Err when a between-row gap is under [`UNIT_RATIO`] times the gap inside.
fn unit_gaps(rows: &[(gpui::Bounds<Pixels>, gpui::Bounds<Pixels>)], title_px: f32, sub_px: f32) -> Result<(f32, f32), String> {
    let marks = |b: gpui::Bounds<Pixels>, size: f32| {
        let (base, cap) = baseline_and_cap(size, f32::from(b.size.height));
        (f32::from(b.top()) + cap, f32::from(b.top()) + base)
    };
    let (mut within, mut between) = (0.0f32, f32::MAX);
    for (title, sub) in rows {
        within = within.max(marks(*sub, sub_px).0 - marks(*title, title_px).1);
    }
    for w in rows.windows(2) {
        between = between.min(marks(w[1].0, title_px).0 - marks(w[0].1, sub_px).1);
    }
    if between < UNIT_RATIO * within {
        return Err(format!("between rows {between:.2}, inside a row {within:.2}: ratio {:.2}", between / within));
    }
    Ok((within, between))
}

/// Max, Nov 30 23:53, on Reason: "much tighter on the spacing... I don't want to be as tight... I don't mind a little
/// bit of space for channels and threads, the same way you can kind of see the spacing for like pilots"; at Large it
/// "still looks a little bit tight on the threads and channels"; and at 23:55 they "absolutely have to share... it's
/// not like one universal thing they work together to make sure that's obviously consistent". Pilot rows read as units
/// because each face groups its two lines; text-only rows need the space to do it. On Pilots, Channels and Threads, at
/// Default and Large text: the gap between rows is at least twice the gap inside a row, and all three kinds share one
/// height and both gaps. Control: the next row 4 higher (the 52 row before this lane) must fail.
#[gpui::test]
fn channels_and_threads_read_as_units_like_pilots(cx: &mut TestAppContext) {
    use nova_kit::typeface::{scaled, TextSize};
    use nova_shell::sidebar::row;
    let (_view, cx) = app(cx, Chrome::Mac);
    settle(cx);
    for size in [TextSize::Default, TextSize::Large] {
        cx.update(|w, cx| {
            nova_kit::theme::set_text_size(size, cx);
            w.refresh();
        });
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        let b = |cx: &mut VisualTestContext, sel: String| cx.debug_bounds(Box::leak(sel.clone().into_boxed_str())).unwrap_or_else(|| panic!("{size:?}: {sel} is not drawn"));
        let session = |cx: &mut VisualTestContext, key: &str| (b(cx, format!("ch-{key}-label")), b(cx, format!("sb-session-line-{key}")));
        let kinds = [
            ("Pilots", b(cx, "sb-dm-0".into()), vec![(b(cx, "dm-name-0".into()), b(cx, "sb-dm-latest-Lead".into())), (b(cx, "dm-name-1".into()), b(cx, "sb-dm-latest-Scout".into()))]),
            ("Channels", b(cx, "sb-row-site-launch".into()), vec![session(cx, "site-launch"), session(cx, "launch-film")]),
            ("Threads", b(cx, "sb-row-signup-form".into()), vec![session(cx, "signup-form"), session(cx, "launch-email")]),
        ];
        let (title_px, sub_px) = (scaled(row::TITLE.size), scaled(row::SUB.size));
        let mut seen = Vec::new();
        for (kind, first, rows) in &kinds {
            let (within, between) = unit_gaps(rows, title_px, sub_px).unwrap_or_else(|e| panic!("{size:?}, {kind}: {e}"));
            eprintln!("{size:?} {kind}: row {:.1}, inside {within:.2}, between {between:.2}, ratio {:.2}", f32::from(first.size.height), between / within);
            seen.push((*kind, f32::from(first.size.height), within, between));
            let mut old = rows.clone();
            old[1].0.origin.y -= px(4.);
            old[1].1.origin.y -= px(4.);
            assert!(unit_gaps(&old, title_px, sub_px).is_err(), "{size:?}, {kind}: planted, the 52 row's spacing must fail");
        }
        for (kind, h, within, between) in &seen[1..] {
            let (_, h0, w0, b0) = seen[0];
            assert!(*h == h0 && (within - w0).abs() <= 0.5 && (between - b0).abs() <= 0.5, "{size:?}: {kind} shares the Pilots' spec: {seen:?}");
        }
    }
    cx.update(|_, cx| nova_kit::theme::set_text_size(TextSize::Default, cx));
}

/// The owner, Nov 29 14:09 (02.png, Reason's sidebar): "not just their reasons and threads are the same text size, but
/// even their actual sidebar items". Reason's nav labels are its Reason titles, 14 / 420 (computed styles, Nov 29), so
/// New, Search and Home are in a face row's title type. Control: a label measured in the old 13 must fail.
#[gpui::test]
fn the_nav_labels_are_the_row_titles_type(cx: &mut TestAppContext) {
    use nova_kit::typeface::{text_width, Role};
    use nova_shell::sidebar::row;
    let (view, cx) = app(cx, Chrome::Mac);
    settle(cx);
    let labels: Vec<String> = view.read_with(cx, |v, _| v.model.nav.iter().map(|n| n.label.to_string()).collect());
    let pilot = cx.debug_bounds("dm-name-0").expect("Lead's name");
    let fits = |drawn: f32, text: &str, role: Role, cx: &mut VisualTestContext| (drawn - cx.update(|w, _| text_width(text, role, w))).abs() <= 1.0;
    let thirteen = nova_shell::sidebar::SB_ROW;
    for (i, text) in labels.iter().enumerate() {
        let l = cx.debug_bounds(Box::leak(format!("nav-{i}-label").into_boxed_str())).unwrap_or_else(|| panic!("nav {i} label"));
        assert!(fits(f32::from(l.size.width), text, row::TITLE, cx), "{text}: drawn {:?} wide, not in the row title type ({} at 14, {} at 13)", l.size.width, cx.update(|w, _| text_width(text, row::TITLE, w)), cx.update(|w, _| text_width(text, thirteen, w)));
        assert!(!fits(f32::from(l.size.width), text, thirteen, cx), "control: {text} must not also read as 13");
    }
    assert!(fits(f32::from(pilot.size.width), "Lead", row::TITLE, cx), "and the Pilot's title is the same type");
}

/// The owner, Nov 29 14:09 (01.png, the Channels and People heads circled): they look "on different lines". Every
/// section head (Pilots, Channels, People, Threads) is one name type on one edge, as Reason's "Reasons" and "Sessions",
/// and sits the same reading distance from the text above it and the text below it. Control: a head moved 4 down fails.
#[gpui::test]
fn every_section_head_reads_on_one_line(cx: &mut TestAppContext) {
    use nova_kit::typeface::{text_width, TextSize};
    use nova_shell::sidebar::SECTION_LABEL;
    let (_view, cx) = app(cx, Chrome::Mac);
    settle(cx);
    // Owner ("Align all section headers: one left edge, one style and the same spacing above and below"): at
    // Default and at Large text.
    for size in [TextSize::Default, TextSize::Large] {
        cx.update(|w, cx| {
            nova_kit::theme::set_text_size(size, cx);
            w.refresh();
        });
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        let b = |cx: &mut VisualTestContext, sel: &str| cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).unwrap_or_else(|| panic!("{size:?}: {sel} is not drawn"));
        let dm_name = |cx: &mut VisualTestContext, face: &str| {
            let f = b(cx, face);
            (0..64).filter_map(|i| cx.debug_bounds(Box::leak(format!("dm-name-{i}").into_boxed_str()))).find(|n| (n.center().y - f.center().y).abs() < px(20.)).expect("the face's name")
        };
        // In drawn order: the head, its name, the last text line of the block above (none under the nav), its first title.
        // Contract change (owner, Nov 29: "Threads should be [above] people and people should be at the bottom"; from
        // Nov 28 walk r3 People sat between Channels and Threads): Threads under Channels, People last, under Threads.
        let priya = dm_name(cx, "sb-face-Priya Shah");
        let heads = [
            ("Pilots", b(cx, "pilots-title"), None, b(cx, "dm-name-0")),
            ("Channels", b(cx, "section-title-0"), Some(b(cx, "sb-dm-latest-Shipper")), b(cx, "ch-site-launch-label")),
            ("Threads", b(cx, "section-title-1"), Some(b(cx, "sb-session-line-release-notes")), b(cx, "ch-signup-form-label")),
            ("People", b(cx, "direct-title"), Some(b(cx, "sb-session-line-release-checklist")), priya),
        ];
        type Head = (&'static str, gpui::Bounds<Pixels>, Option<gpui::Bounds<Pixels>>, gpui::Bounds<Pixels>);
        let check = |heads: &[Head], cx: &mut VisualTestContext| -> Result<(), String> {
            let (n0, h0, _, r0) = heads[0];
            let below0 = r0.top() - h0.bottom();
            let above = heads.iter().find_map(|(_, h, a, _)| a.map(|a| h.top() - a.bottom())).expect("a head under a block");
            for (name, h, a, r) in heads {
                let w = cx.update(|win, _| text_width(name, SECTION_LABEL, win));
                if (f32::from(h.size.width) - w).abs() > 1.0 || h.size.height != h0.size.height {
                    return Err(format!("{name}: not the head type: {h:?} for {w}"));
                }
                if (h.left() - h0.left()).abs() > px(0.5) {
                    return Err(format!("{name}: off the heads' edge: {h:?} vs {n0} {h0:?}"));
                }
                if ((r.top() - h.bottom()) - below0).abs() > px(0.5) {
                    return Err(format!("{name}: {:?} to its first row, {n0} {below0:?}", r.top() - h.bottom()));
                }
                if let Some(a) = a {
                    if ((h.top() - a.bottom()) - above).abs() > px(0.5) {
                        return Err(format!("{name}: {:?} under the block above, the first {above:?}", h.top() - a.bottom()));
                    }
                }
            }
            Ok(())
        };
        check(&heads, cx).unwrap_or_else(|e| panic!("{size:?}: {e}"));
        let mut planted = heads;
        planted[2].1.origin.y += px(4.);
        assert!(check(&planted, cx).is_err(), "{size:?}: planted, a head 4 lower must fail");
    }
    cx.update(|_, cx| nova_kit::theme::set_text_size(TextSize::Default, cx));
}

/// The owner, Nov 29 14:09: "Make sure everything's condensable... if you want to minimize them, it should be an
/// option." Pilots, Channels, People and Threads each fold from their head, by a click or the keyboard (Tab to the head,
/// Enter), wear a chevron that turns, are instant under reduced motion, and the fold is saved for the next launch.
/// Control: before the click every block's rows are drawn and every chevron reads open.
#[gpui::test]
fn every_section_folds_from_its_head_and_remembers_it(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("sidebar-folds-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("SEQUENCE_DATA", &dir);
    crate::pages::foundations::settings::enable_for_this_test();
    let (view, cx) = app(cx, Chrome::Mac);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    settle(cx);
    let drawn = |cx: &mut VisualTestContext, sel: &str| cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).is_some();
    let frame = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    // (head, a row it holds, its chevron, its saved key)
    let heads = [
        ("pilots-head", "sb-bot-mark-Lead", "sb-pilots-chevron", "sidebar.collapsed.head.pilots"),
        ("section-0", "sb-row-site-launch", "sb-section-chevron-0", "sidebar.collapsed.Channels"),
        ("sb-direct", "sb-face-Priya Shah", "sb-people-chevron", "sidebar.collapsed.head.people"),
        ("section-1", "sb-row-signup-form", "sb-section-chevron-1", "sidebar.collapsed.Threads"),
    ];
    for (head, row, chevron, _) in heads {
        assert!(drawn(cx, row) && drawn(cx, &format!("{chevron}:90")), "control: {head} is open with {row} drawn");
    }
    for (head, row, chevron, key) in heads {
        click(cx, head);
        frame(cx);
        assert!(!drawn(cx, row), "{head}: a click folds it, at once under reduced motion");
        assert!(drawn(cx, &format!("{chevron}:0")), "{head}: its chevron turns shut in the same frame");
        assert_eq!(crate::pages::foundations::settings::get_in(&dir, key).as_deref(), Some("true"), "{head}: the fold is saved");
        click(cx, head);
        frame(cx);
        assert!(drawn(cx, row), "{head}: a second click opens it");
        assert_eq!(crate::pages::foundations::settings::get_in(&dir, key).as_deref(), Some("false"), "{head}: and saves that");
    }
    // Owner, Nov 29 23:58 ("the arrow for actually minimizing it"): the chevron folds and opens its section as its
    // head does, and the fold is saved.
    for (head, row, chevron, key) in heads {
        hover(cx, head);
        click(cx, &format!("{chevron}:90"));
        frame(cx);
        assert!(!drawn(cx, row), "{head}: its chevron folds it");
        assert_eq!(crate::pages::foundations::settings::get_in(&dir, key).as_deref(), Some("true"), "{head}: the chevron's fold is saved");
        click(cx, &format!("{chevron}:0"));
        frame(cx);
        assert!(drawn(cx, row), "{head}: its chevron opens it again");
        assert_eq!(crate::pages::foundations::settings::get_in(&dir, key).as_deref(), Some("false"), "{head}: and saves that");
    }
    // The saved folds come back with the next launch.
    click(cx, "section-0");
    frame(cx);
    let saved = view.read_with(cx, |v, _| crate::nova::folds(&v.model));
    assert_eq!(saved.len(), view.read_with(cx, |v, _| nova_shell::sidebar::fold_keys(&v.model).len()), "one saved fold per head");
    assert!(saved[0] && !saved[1], "Channels comes back folded, Threads open: {saved:?}");
    click(cx, "section-0");
    frame(cx);
    // The keyboard: Tab reaches each head and Enter folds it.
    for (head, row, _, _) in heads {
        let ring = format!("{head}-focus-ring");
        let mut reached = false;
        for _ in 0..80 {
            cx.simulate_keystrokes("tab");
            frame(cx);
            if drawn(cx, &ring) {
                reached = true;
                break;
            }
        }
        assert!(reached, "{head}: Tab reaches the head");
        // GPUI clicks a focused element on the key's release.
        let enter = |cx: &mut VisualTestContext| {
            cx.simulate_keystrokes("enter");
            cx.update(|w, cx| {
                w.dispatch_event(gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke: gpui::Keystroke::parse("enter").unwrap() }), cx);
            });
            frame(cx);
        };
        enter(cx);
        assert!(!drawn(cx, row), "{head}: Enter folds it");
        enter(cx);
        assert!(drawn(cx, row), "{head}: Enter opens it again");
    }
}

/// Walk r5 (owner, Nov 29, 04.png: "the fading looks like it starts quite high. I'd love to hug the bottom left a
/// little more"): the work line sits right on the profile row (was 8 over it).
/// Contract change (walk r6, owner: "the bottom... not a lot of spacing here"): the disc stands one foot, 16,
/// over the floor, as every chat box does and as far as it stands from the left edge (r5 had it 8 off the floor), so
/// the busy foot is 78 tall (was 70).
#[gpui::test]
fn the_sidebar_foot_hugs_the_bottom_left_corner(cx: &mut TestAppContext) {
    let (_view, cx) = app(cx, Chrome::Mac);
    let floor = cx.update(|w, _| w.viewport_size().height);
    let disc = cx.debug_bounds("profile-mark").expect("the profile disc");
    assert!((f32::from(floor - disc.bottom()) - nova_kit::units::sp_8).abs() <= 0.5, "the disc stands one foot over the floor: {disc:?} over {floor:?}");
    assert!((f32::from(disc.left()) - f32::from(floor - disc.bottom())).abs() <= 0.5, "as far as from the left edge: {disc:?}");
    let (profile, working) = (cx.debug_bounds("profile").expect("the profile row"), cx.debug_bounds("sb-working").expect("the work line"));
    assert!(f32::from(profile.top() - working.bottom()).abs() <= 0.5, "the work line sits on the profile row: {working:?} {profile:?}");
    assert!(f32::from(floor - working.top()) <= 78.5, "the foot is 78 tall: {working:?}");
    let gear = cx.debug_bounds("settings").expect("the gear");
    assert!(f32::from(gear.center().y - disc.center().y).abs() <= 0.5, "the gear on the disc's line");
}

/// Walk r4 (owner shot 04; train 9 review: "tiny and jumbled, a face poking above the row"): a group's face stacks its
/// members in the footprint a Pilot's face takes, the row driving the size: three faces, each whole inside the row and
/// big enough to read.
#[gpui::test]
fn a_groups_face_stacks_three_legible_faces_in_a_pilots_footprint(cx: &mut TestAppContext) {
    let (_view, cx) = app(cx, Chrome::Mac);
    let stack = cx.debug_bounds("sb-face-group-launch").expect("the group row draws its face");
    let row = (0..64)
        .filter_map(|i| cx.debug_bounds(Box::leak(format!("sb-dm-{i}").into_boxed_str())))
        .find(|r| r.contains(&stack.center()))
        .expect("the group's row");
    // Train 9 review: every Direct row is two lines like a Pilot's, so every face in the sidebar is a Pilot's 32.
    let side = nova_kit::icons::list_face(nova_shell::sidebar::BOT_ROW_H);
    assert_eq!(side, nova_kit::icons::LIST_FACE, "a Pilot's face at Default text");
    assert_eq!(f32::from(row.size.height), nova_shell::sidebar::BOT_ROW_H, "a group's row is two lines, as a Pilot's");
    let (w, h) = (f32::from(stack.size.width), f32::from(stack.size.height));
    assert!((w - side).abs() <= 0.5 && (h - side).abs() <= 0.5, "the stack takes a Pilot's {side} face: {w} x {h}");
    assert!((f32::from(stack.center().y) - f32::from(row.center().y)).abs() <= 0.5, "centred in its row: {stack:?} {row:?}");
    for i in 0..3 {
        let f = cx.debug_bounds(Box::leak(format!("face-stack-{i}").into_boxed_str())).unwrap_or_else(|| panic!("face {i} is drawn"));
        assert!(f.top() >= row.top() && f.bottom() <= row.bottom(), "face {i} stays inside its row: {f:?} {row:?}");
        assert!(f.top() >= stack.top() - px(0.25) && f.bottom() <= stack.bottom() + px(0.25) && f.left() >= stack.left() - px(0.25) && f.right() <= stack.right() + px(0.25), "face {i} inside the stack: {f:?} {stack:?}");
        assert!(f32::from(f.size.width) >= 0.6 * side, "face {i} reads: {} of {side}", f32::from(f.size.width));
    }
    assert!(cx.debug_bounds("face-stack-3").is_none(), "capped at three");
    // A person's row matches: two lines, the same 32 face, and something under the name.
    let person = cx.debug_bounds("sb-face-Priya Shah").expect("a person's face");
    assert_eq!((f32::from(person.size.width), f32::from(person.size.height)), (side, side), "a person's face is a Pilot's 32");
    assert!(cx.debug_bounds("sb-dm-second-Priya Shah").is_some(), "a person's row says something under the name");
    assert!(cx.debug_bounds("sb-dm-second-group-launch").is_some(), "and so does a group's");
    // The two lines sit together, centred in the row as a Pilot's (the shot at 3bcc83d57 had the name at the row's top
    // and the second line at its bottom).
    let second = cx.debug_bounds("sb-dm-second-Priya Shah").expect("Priya's second line");
    let prow = (0..64)
        .filter_map(|i| cx.debug_bounds(Box::leak(format!("sb-dm-{i}").into_boxed_str())))
        .find(|r| r.contains(&person.center()))
        .expect("Priya's row");
    let name = (0..64)
        .filter_map(|i| cx.debug_bounds(Box::leak(format!("dm-name-{i}").into_boxed_str())))
        .find(|n| prow.contains(&n.center()))
        .expect("Priya's name");
    let line = nova_kit::typeface::line_px(nova_kit::typeface::Role::CAPTION);
    assert!(f32::from(second.size.height) <= line + 2.0, "the second line is one line tall ({line}), not grown down the row: {second:?}");
    assert!(f32::from(second.top() - name.bottom()).abs() <= nova_shell::sidebar::row::LINE_GAP, "the second line sits under the name: {name:?} {second:?}");
    let (above, below) = (f32::from(name.top() - prow.top()), f32::from(prow.bottom() - second.bottom()));
    assert!((above - below).abs() <= 2.0, "the two lines centre in the row: {above} above, {below} below");
}

/// Owner, Nov 16: "their initials icon isn't even centred". Every row's leading icon centres on its column: the nav
/// and the profile share one x, and every row under a section header shares one x a `SECTION_INSET` further right
/// (Max, Nov 16: headers flush left, their rows one level under). A spread over half a pixel fails.
#[gpui::test]
fn every_leading_icon_sits_on_one_centre_column(cx: &mut TestAppContext) {
    let (_view, cx) = app(cx, Chrome::Mac);
    let b = |cx: &mut VisualTestContext, sel: &'static str| cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is not drawn"));
    let top = ["sb-glyph-nav-0", "sb-glyph-nav-1", "sb-glyph-nav-2", "profile-mark"];
    // The Pilots' 38 marks are wider than the column allows inside their rows' fill: they sit one step in from the
    // row's edge instead (owner, Nov 17), checked in `pilots_sit_under_the_nav_and_direct_keeps_the_people`.
    // Contract change (walk-r2 lane L, owner Nov 28: Reason's rows show recent activity under their sections): a channel's # is its second line's place glyph now, on the lead edge as a thread's; Direct keeps its face.
    // Contract change (walk r4, train 9 review): a person's face is a Pilot's 32 now, set where a Pilot's sits, so it
    // leaves this column with the Pilots' (checked in `a_groups_face_stacks_three_legible_faces_in_a_pilots_footprint`).
    let nested: [&str; 0] = [];
    let xs: Vec<(&str, f32)> = top.iter().chain(&nested).map(|s| (*s, f32::from(b(cx, s).center().x))).collect();
    let row = b(cx, "sb-row-site-launch");
    let nested_x = f32::from(row.left()) + nova_shell::sidebar::LEAD_CX;
    let top_x = nested_x - nova_shell::sidebar::SECTION_INSET;
    for (i, (sel, x)) in xs.iter().enumerate() {
        let want = if i < top.len() { top_x } else { nested_x };
        assert!((x - want).abs() <= 0.5, "{sel} centres at {x}, its column is {want}: {xs:?}");
    }
}

/// BRAND 10 and the site demo (contract change, Nov 19: project folders are gone): a section is its name and its
/// count on the Pilots label's line, with no glyph before it; Channels comes before Threads, both under Pilots.
#[gpui::test]
fn a_section_is_its_name_and_count_on_the_pilots_line(cx: &mut TestAppContext) {
    let (_view, cx) = app(cx, Chrome::Mac);
    cx.run_until_parked();
    let b = |cx: &mut VisualTestContext, s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is not drawn"));
    let (pilots, channels, threads) = (b(cx, "pilots-title"), b(cx, "section-title-0"), b(cx, "section-title-1"));
    assert!((channels.left() - pilots.left()).abs() < px(0.5) && (threads.left() - pilots.left()).abs() < px(0.5), "the titles start where Pilots starts");
    assert!(pilots.top() < channels.top() && channels.top() < threads.top(), "Pilots, Channels, Threads");
    assert!(cx.debug_bounds("section-icon-0").is_none(), "no folder before a section's name");
    // Contract change (walk-r2 lane L, owner Nov 28: "section heads match Reason's"): a head is its name alone.
    let _ = (channels, threads);
    assert!(cx.debug_bounds("section-count-0").is_none() && cx.debug_bounds("section-count-1").is_none(), "no count by a section's name");
    // A channel says its project; a thread row does not carry one on the right.
    let fits = cx.update(|w, _| nova_shell::sidebar::tag_fits("Website launch", w));
    assert!((fits || cx.debug_bounds("sb-project-site-launch").is_none()) && cx.debug_bounds("sb-project-signup-form").is_none());
    // Nothing hangs under a channel: the coding thread it started is a row of Threads, below the section's title.
    assert!(b(cx, "sb-row-signup-form").top() > threads.bottom(), "the coding thread lists in Threads");
    assert!(b(cx, "sb-row-signup-form").top() > b(cx, "sb-row-release-notes").bottom(), "under every channel, never between them");
}

/// Walk-r2 lane R, Reason's sidebar: a section head at rest is its name and its count (BRAND 16 keeps the count);
/// the add and the fold chevron come in on the head's hover, and a folded section keeps its chevron.
#[gpui::test]
fn a_section_head_shows_its_tools_on_hover_only(cx: &mut TestAppContext) {
    let (_view, cx) = app(cx, Chrome::Mac);
    settle(cx);
    // Contract change (walk-r2 lane L, owner Nov 28: "section heads match Reason's"): at rest the head is its name
    // alone (was its name and count).
    assert!(cx.debug_bounds("section-count-0").is_none(), "no count");
    assert!(cx.debug_bounds("sb-section-tools-0:rest").is_some(), "at rest the head is its name");
    let head = cx.debug_bounds("section-0").expect("the Channels head");
    cx.simulate_mouse_move(head.center(), MouseButton::Left, Modifiers::none());
    settle(cx);
    cx.simulate_mouse_move(head.center() + point(px(1.), px(0.)), MouseButton::Left, Modifiers::none());
    settle(cx);
    assert!(cx.debug_bounds("sb-section-tools-0:shown").is_some(), "hovered, its add and chevron show");
}

/// Walk r5 (owner, Nov 29, on Reason Machines' sidebar: "sectioned off... sessions, pilots, people, routines or
/// automation"): every section reads as one clean group under one kind of head. Pilots and People, like Channels and
/// Threads, are their name alone at rest, their + coming in on the head's hover (they kept a + always shown).
#[gpui::test]
fn every_section_head_is_its_name_at_rest(cx: &mut TestAppContext) {
    let (_view, cx) = app(cx, Chrome::Mac);
    settle(cx);
    for (head, tools) in [("pilots-head", "pilots-tools"), ("sb-direct", "direct-tools")] {
        let rest: &'static str = Box::leak(format!("{tools}:rest").into_boxed_str());
        let shown: &'static str = Box::leak(format!("{tools}:shown").into_boxed_str());
        assert!(cx.debug_bounds(rest).is_some(), "{head}: at rest the head is its name");
        let at = cx.debug_bounds(head).unwrap_or_else(|| panic!("{head} is drawn"));
        cx.simulate_mouse_move(at.center(), MouseButton::Left, Modifiers::none());
        settle(cx);
        cx.simulate_mouse_move(at.center() + point(px(1.), px(0.)), MouseButton::Left, Modifiers::none());
        settle(cx);
        assert!(cx.debug_bounds(shown).is_some(), "{head}: hovered, its + shows");
        cx.simulate_mouse_move(point(px(900.), px(500.)), MouseButton::Left, Modifiers::none());
        settle(cx);
    }
}

/// Owner, Nov 17 ("the plus next to the pilot section, the same way Direct has a plus"): the Pilots header carries a +
/// on the same right edge as Direct's, and it opens New Pilot, Message a Pilot and Group with Pilots.
#[gpui::test]
fn the_pilots_header_has_a_plus_like_direct(cx: &mut TestAppContext) {
    let (_view, cx) = app(cx, Chrome::Mac);
    cx.run_until_parked();
    let (plus, direct, title) = (cx.debug_bounds("sb-pilots-add").expect("the Pilots +"), cx.debug_bounds("sb-direct-add").expect("Direct's +"), cx.debug_bounds("pilots-title").expect("Pilots"));
    assert_eq!(plus.size, direct.size, "the same + as Direct's");
    assert!((plus.right() - direct.right()).abs() < px(0.5), "on Direct's right edge");
    assert!((plus.center().y - title.center().y).abs() < px(1.), "on the header's line");
    cx.simulate_click(plus.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    for id in ["sb-pilots-menu-pilot-new", "sb-pilots-menu-pilot-message", "sb-pilots-menu-pilot-group"] {
        assert!(cx.debug_bounds(id).is_some(), "the menu offers {id}");
    }
}

/// Nov 23 2026 (new-thread plan slice 4): Message a Pilot lists the Pilots, and a pick opens that Pilot's DM; it used
/// to open the New page.
#[gpui::test]
fn message_a_pilot_opens_its_dm(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    cx.run_until_parked();
    click(cx, "sb-pilots-add");
    // Down to Message a Pilot, right opens its list with the first Pilot lit, Enter picks it.
    cx.simulate_keystrokes("down down right");
    cx.run_until_parked();
    cx.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
    });
    assert!(cx.debug_bounds("sb-pilot-pick-Lead").is_some(), "the list names the Pilots");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |n, _| n.route.clone()), Route::Dm("Lead".into()), "the pick opens Lead's DM");
}

/// Contract change (Max, Nov 30: "The avatar never drops. The name shows whole or hides; the full name goes in the
/// avatar tooltip"; was: the name gave way to the pill with an ellipsis). At Large text and at the sidebar's least and
/// default widths, with a short and a long name, the avatar draws clear of the pill and the name draws whole before the
/// pill or not at all; hovering the avatar names the person.
#[gpui::test]
fn at_every_width_the_avatar_stays_and_the_name_is_whole_or_hidden(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    let mut hidden = 0;
    for (name, large) in [("Al", false), ("Alexandra Whitfield", false), ("Al", true), ("Alexandra Whitfield", true)] {
        for w in [220.0, 280.0] {
            // The foot follows the kit's person each frame (main's rename at once).
            nova_kit::platform::set_me(Some(name));
            view.update(cx, |_, cx| cx.notify());
            cx.update(|_, cx| nova_kit::theme::set_text_size(if large { nova_kit::typeface::TextSize::Large } else { nova_kit::typeface::TextSize::Default }, cx));
            nova_kit::units::set_sidebar_w(w);
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            let disc = cx.debug_bounds("profile-mark").unwrap_or_else(|| panic!("{name} at {w}: the avatar draws"));
            let pill = cx.debug_bounds("sb-usage-btn").expect("the pill");
            let profile = cx.debug_bounds("profile").expect("the profile row");
            assert!(disc.right() < pill.left(), "{name} at {w}: the pill clears the avatar: {disc:?} {pill:?}");
            assert!(pill.right() <= profile.right(), "{name} at {w}: the pill ends inside the row: {pill:?} {profile:?}");
            match cx.debug_bounds("profile-name-text") {
                Some(text) => {
                    let whole = cx.update(|w, _| nova_kit::typeface::text_width(name, nova_shell::sidebar::SB_ROW, w));
                    assert!((f32::from(text.size.width) - whole).abs() <= 0.5, "{name} at {w}: the name draws whole: {text:?} {whole}");
                    assert!(text.right() < pill.left(), "{name} at {w}: the name ends before the pill: {text:?} {pill:?}");
                }
                None => hidden += 1,
            }
        }
    }
    assert!(hidden > 0 && hidden < 8, "control: some names hide and some show ({hidden} of 8 hidden)");
    // Hidden, the avatar's tooltip is the whole name; shown, it says what a click on your face does (your picture).
    for (name, large, w, tip) in [("Alexandra Whitfield", true, 220.0, "tooltip-Alexandra Whitfield"), ("Al", false, 280.0, "tooltip-Change picture")] {
        cx.simulate_mouse_move(gpui::point(px(400.), px(200.)), None, Modifiers::none());
        nova_kit::platform::set_me(Some(name));
        view.update(cx, |_, cx| cx.notify());
        cx.update(|_, cx| nova_kit::theme::set_text_size(if large { nova_kit::typeface::TextSize::Large } else { nova_kit::typeface::TextSize::Default }, cx));
        nova_kit::units::set_sidebar_w(w);
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        assert_eq!(cx.debug_bounds("profile-name-text").is_none(), large, "{name} at {w}: the name is hidden = {large}");
        let disc = cx.debug_bounds("profile-mark").unwrap().center();
        cx.simulate_mouse_move(disc, None, Modifiers::none());
        cx.executor().advance_clock(std::time::Duration::from_millis(600));
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(cx.debug_bounds(tip).is_some(), "{name} at {w}: the avatar's tooltip is {tip}");
    }
    nova_kit::platform::set_me(None);
    cx.update(|_, cx| nova_kit::theme::set_text_size(nova_kit::typeface::TextSize::Default, cx));
}

/// UX batch 3: the usage ring is its own quiet button inside the profile row's right end, with no Customize palette
/// beside it; a click opens the usage popover. Contract change (Max, Nov 30: one small ring per signed-in provider, the
/// popover "anchored to the pill"; was one ring and the plan with the least left in words): the pill holds a ring per
/// provider, each centred on its line, and the popover opens over the pill.
#[gpui::test]
fn the_usage_ring_is_its_own_button_and_opens_the_usage_popover(cx: &mut TestAppContext) {
    let (_view, cx) = app(cx, Chrome::Mac);
    let btn = cx.debug_bounds("sb-usage-btn").expect("the usage button draws when a plan is attached");
    assert_eq!(f32::from(btn.size.height), nova_shell::sidebar::USAGE_PILL_H, "the pill's height");
    for logo in ["antigravity", "claude", "codex"] {
        let sel: &'static str = Box::leak(format!("sb-usage-mark-{logo}").into_boxed_str());
        let ring = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel}"));
        assert!(ring.left() > btn.left() && ring.right() < btn.right() && (f32::from(ring.center().y - btn.center().y)).abs() <= 0.5, "{logo}'s ring sits in the pill, centred on its line: {ring:?} {btn:?}");
    }
    let first = cx.debug_bounds("sb-usage-mark-antigravity").unwrap();
    assert!((f32::from(first.center().x - btn.left()) - f32::from(btn.size.height) / 2.0).abs() <= 0.5, "the first ring is concentric with the pill's round end: {first:?} {btn:?}");
    let name = cx.debug_bounds("profile-mark").expect("the profile disc");
    assert!(name.right() < btn.left(), "the button is clear of the profile");
    assert!(cx.debug_bounds("sb-pages").is_none(), "the Customize palette left the footer");
    let (profile, gear) = (cx.debug_bounds("profile").expect("the profile row"), cx.debug_bounds("settings").expect("the settings gear"));
    assert!(profile.right() <= gear.left(), "the profile row stops before the gear: {profile:?} {gear:?}");
    if let Some(working) = cx.debug_bounds("sb-working") {
        assert!(working.bottom() <= profile.top() + px(0.5), "the work row sits above the profile row: {working:?} {profile:?}");
        assert_eq!(f32::from(working.size.width), nova_kit::units::sidebar_w() - 2.0 * nova_shell::sidebar::ROW_X, "the work row is the sidebar's full row width");
    }
    cx.simulate_click(btn.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(open_id(cx).as_deref(), Some(crate::pages::foundations::usage_corner::POPOVER), "a click opens the usage popover");
    cx.update(|w, cx| w.draw(cx).clear(cx));
    let row = cx.debug_bounds("usage-row-acc_claude_work").expect("a provider's row");
    let see = cx.debug_bounds("usage-see").expect("See usage at the foot");
    assert!(see.bottom() <= btn.top() && row.left() >= btn.left() && row.left() <= btn.left() + px(16.), "the popover opens over the pill, on its left edge: {row:?} {see:?} {btn:?}");
}

/// The footer reads as one column. Contract change (walk-r2 lane L, owner's third walk, Nov 28: the "2 working" footer
/// "definitely needs to be changed up"): the work row is a quiet line with no glyph, its words on the section heads'
/// edge (was a glyph centred on the account disc, the words on the name's edge).
#[gpui::test]
fn the_work_row_lines_up_with_the_profile_row(cx: &mut TestAppContext) {
    let (_view, cx) = app(cx, Chrome::Mac);
    assert!(cx.debug_bounds("sb-working-glyph").is_none(), "no glyph");
    let words = cx.debug_bounds("sb-working-words").expect("the work row draws on the sample");
    let head = cx.debug_bounds("pilots-title").expect("a section head");
    assert!(f32::from(words.left() - head.left()).abs() <= 0.5, "the words start on the section heads' edge: {words:?} {head:?}");
    let row = cx.debug_bounds("sb-working").expect("the work row");
    assert!(f32::from(words.center().y - row.center().y).abs() <= 1.0, "on the row's line");
}

fn clipboard(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text()))
}

/// Review 10 (Max: right-click "whatever T3 Code allows"): a thread's menu renames, pins, marks unread, forks, moves,
/// changes its icon, copies its id, archives and deletes, in that order. Mark as unread brings a reply back, Copy thread
/// ID fills the clipboard, and Fork lists the branch under the row and opens it.
#[gpui::test]
fn a_thread_menu_offers_what_t3_code_does_and_each_new_item_works(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    // Contract change (owner, Nov 28 walk r3): a channel has its own menu (Slack's), so the thread menu is read on a
    // thread, Launch email (it was read on the site-launch channel).
    right_click(cx, "ch-launch-email-label");
    // Contract change (owner, Nov 29 19:10: "right click, settle the thread... could also delete"): Settle takes the
    // thread menu's Archive place, before Delete.
    let ids = ["rename", "pin", "unread", "fork", "move", "icon", "copy-id", "settle", "delete"];
    let ys: Vec<Pixels> = ids.iter().map(|i| at(cx, &format!("sidebar-thread-menu-{i}")).y).collect();
    assert!(ys.windows(2).all(|w| w[0] < w[1]), "in this order: {ids:?}");
    assert!(cx.debug_bounds("sidebar-thread-menu-read").is_none(), "a read thread offers Mark as unread instead");
    assert!(cx.debug_bounds("sidebar-thread-menu-copy-path").is_none(), "the sample has no folder to copy");
    click(cx, "sidebar-thread-menu-unread");
    let unread = view.read_with(cx, |v, _| v.model.sections[1].channels.iter().find(|c| c.key.as_ref() == "launch-email").and_then(|c| c.unread));
    assert_eq!(unread, Some(1), "Mark as unread brings a reply back");
    settle(cx);
    right_click(cx, "ch-launch-email-label");
    assert!(cx.debug_bounds("sidebar-thread-menu-read").is_some(), "and the row offers Mark as read again");
    cx.simulate_keystrokes("escape");
    settle(cx);
    right_click(cx, "ch-launch-email-label");
    click(cx, "sidebar-thread-menu-copy-id");
    assert_eq!(clipboard(cx).as_deref(), Some("launch-email"));
    settle(cx);
    right_click(cx, "ch-launch-email-label");
    click(cx, "sidebar-thread-menu-fork");
    let names = sections(&view, cx)[1].1.clone();
    let at_row = names.iter().position(|n| n == "Launch email").expect("the row");
    assert_eq!(names[at_row + 1], "Launch email (fork)", "the branch lists under the row");
    assert_eq!(view.read_with(cx, |v, _| v.route.clone()), Route::Channel("launch-email-fork".into()), "and opens");
}

/// On the person's data the new items write the store and read it: Mark as unread (`thread_mark_unread`) makes the
/// newest reply unread there and on the row, Copy thread ID copies the store's id, Copy folder path the thread's
/// folder; a friend's chat or any row the store does not hold still pins. A group chat's Direct row renames the chat.
#[gpui::test]
fn on_the_persons_data_a_thread_marks_unread_copies_and_a_group_chat_renames(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_data::install(nova_data::testing::boot_temp("sidebar-t3"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let root = nova_data::testing::TestDir::new(format!("sidebar-t3-proj-{}", std::process::id()));
    let dir = root.join("login-app");
    std::fs::create_dir_all(&dir).unwrap();
    let id = api.create_thread("Fix login".into(), "claude".into(), None, Some(dir.to_string_lossy().into_owned()), None).unwrap();
    api.store.lock().unwrap().add_message(id, "agent", "text", "Fixed the redirect.").unwrap();
    api.thread_mark_seen(id, None).unwrap();
    api.chat_create("crew".into(), "Launch crew".into()).unwrap();
    let (view, cx) = cx.add_window_view(|_, _| Nova::new(Route::NewThread, Chrome::Mac));
    cx.run_until_parked();
    let row = format!("ch-t{id}-label");

    right_click(cx, &row);
    // Contract change (owner, Nov 29 19:10: "right click, settle the thread... could also delete"): Settle, not Archive.
    for i in ["unread", "fork", "copy-id", "copy-path", "settle", "delete"] {
        assert!(cx.debug_bounds(Box::leak(format!("sidebar-thread-menu-{i}").into_boxed_str())).is_some(), "{i} is offered on a stored thread");
    }
    click(cx, "sidebar-thread-menu-unread");
    assert_eq!(api.thread_unread(Some(&[id])).unwrap()[0].unread, 1, "the store reads one unread reply");
    let key = format!("t{id}");
    assert!(view.read_with(cx, |v, _| v.model.sections.iter().flat_map(|s| &s.channels).any(|c| c.key.as_ref() == key && c.unread == Some(1))), "and the row reads it");
    settle(cx);
    right_click(cx, &row);
    click(cx, "sidebar-thread-menu-copy-id");
    assert_eq!(clipboard(cx), Some(id.to_string()), "the store's id");
    settle(cx);
    right_click(cx, &row);
    click(cx, "sidebar-thread-menu-copy-path");
    let folder = api.list_threads().unwrap().into_iter().find(|t| t.id == id).and_then(|t| t.project);
    assert!(folder.as_deref().is_some_and(|f| f.ends_with("login-app")), "the thread works in the folder: {folder:?}");
    assert_eq!(clipboard(cx), folder, "the thread's folder");
    settle(cx);

    let i = view.read_with(cx, |v, _| v.model.direct.iter().position(|d| d.key.as_ref() == "gcrew")).expect("the group chat's Direct row");
    right_click(cx, &format!("dm-name-{i}"));
    assert_eq!(open_id(cx).as_deref(), Some(DM_MENU));
    click(cx, "sidebar-dm-menu-rename");
    cx.simulate_input(" two");
    cx.simulate_keystrokes("enter");
    let title = api.chats_list().unwrap().into_iter().find(|c| c.id == "crew").map(|c| c.title);
    assert_eq!(title.as_deref(), Some("Launch crew two"), "the chat is renamed in the store");
    assert!(view.read_with(cx, |v, _| v.model.direct.iter().any(|d| d.key.as_ref() == "gcrew" && d.name.as_ref() == "Launch crew two")), "and its row says so");
}

/// Nov 27 walk: a channel whose thread backs a chat renames the thread, not only the chat row the store keeps for its
/// members. The row, the store and the open header read the new name.
#[gpui::test]
fn on_the_persons_data_a_channel_rename_changes_the_thread(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_data::install(nova_data::testing::boot_temp("sidebar-channel-rename"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let id = api.create_thread("Launch room".into(), "claude".into(), Some("project".into()), None, None).unwrap();
    api.store.lock().unwrap().ensure_thread_chat(id).unwrap();
    let key = format!("t{id}");
    let (view, cx) = cx.add_window_view(move |_, _| Nova::new(Route::Channel(key.clone().into()), Chrome::Mac));
    cx.run_until_parked();

    right_click(cx, &format!("ch-t{id}-label"));
    click(cx, "sidebar-thread-menu-rename");
    cx.simulate_input(" updated");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    let title = api.store.lock().unwrap().thread(id).unwrap().unwrap().title;
    assert_eq!(title, "Launch room updated", "the channel's thread is renamed in the store");
    assert!(view.read_with(cx, |v, _| v.model.sections.iter().flat_map(|s| &s.channels).any(|c| c.key.as_ref() == format!("t{id}") && c.name.as_ref() == "Launch room updated")), "and its sidebar row says so");
    let header = cx.update(|_, cx| crate::chat::thread(&format!("t{id}"), cx).read(cx).model.name.to_string());
    assert_eq!(header, "Launch room updated", "and the open header says so");
}

/// Contract change (owner: "right click, settle the thread... could also delete... settle it and it auto
/// archives"; it folded behind a "Settled" row): on the person's data the row's menu offers Settle where Archive stood
/// (one model) and Delete, which asks once. Settle writes the store and the row leaves the list with no Settled row
/// behind; the Threads head's right-click lists it with Restore, which clears the store's mark and brings the row back.
/// Colour gives a thread a palette colour in the store, and its glyph wears it.
#[gpui::test]
fn on_the_persons_data_a_thread_settles_from_its_menu_and_wears_a_colour(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_data::install(nova_data::testing::boot_temp("sidebar-settle"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let done = api.create_thread("Ship the notes".into(), "claude".into(), None, None, None).unwrap();
    let other = api.create_thread("Plan the week".into(), "claude".into(), None, None, None).unwrap();
    let (view, cx) = cx.add_window_view(|_, _| Nova::new(Route::NewThread, Chrome::Mac));
    cx.run_until_parked();
    let (row, key) = (format!("ch-t{done}-label"), format!("t{done}"));
    let si = view.read_with(cx, |v, _| v.model.sections.iter().position(|s| s.channels.iter().any(|c| c.key.as_ref() == key))).expect("the thread's section");
    let drawn = |cx: &mut VisualTestContext, sel: String| cx.debug_bounds(Box::leak(sel.into_boxed_str())).is_some();

    right_click(cx, &row);
    assert!(drawn(cx, "sidebar-thread-menu-settle".into()) && drawn(cx, "sidebar-thread-menu-delete".into()), "Settle and Delete");
    assert!(!drawn(cx, "sidebar-thread-menu-archive".into()), "Settle is the one archive");
    click(cx, "sidebar-thread-menu-delete");
    assert_eq!(open_id(cx).as_deref(), Some(super::sidebar_menu::DELETE_ASK), "Delete asks once");
    cx.simulate_keystrokes("escape");
    settle(cx);

    right_click(cx, &row);
    click(cx, "sidebar-thread-menu-settle");
    settle(cx);
    assert!(api.thread_marks().unwrap()[&done].settled_at.is_some(), "the store holds it settled");
    assert!(!drawn(cx, row.clone()), "the settled row leaves the list");
    assert!(!drawn(cx, format!("sb-fold-{si}")), "with no Settled row behind it");
    // Contract change (owner, Nov 29 21:25: "I don't know where these Restore came... these individual archives...
    // that's not the cleanest view"): the head's menu lists no settled thread; its one Settled threads item opens the
    // archive box's popover.
    // Contract change (owner, Nov 30 01:05: "The archive thing on Hover looks pretty cool. She should definitely provide
    // more information there"; the coordinator's call with it: "On hover a row shows Restore. Clicking the row opens the
    // thread"): a row's hover Restore pulls it back; a click on the row opens it instead
    // (`a_thread_settles_from_its_hover_check_and_comes_back_from_the_threads_head`).
    right_click(cx, &format!("section-title-{si}"));
    assert!(!drawn(cx, format!("sidebar-section-menu-restore-{key}")), "no Restore rows in the head's menu");
    click(cx, "sidebar-section-menu-settled");
    assert_eq!(open_id(cx).as_deref(), Some(super::sidebar_menu::SETTLED_MENU), "it opens the archive box's popover");
    hover(cx, &format!("settled-row-{key}"));
    click(cx, &format!("settled-restore-{key}"));
    settle(cx);
    assert!(!api.thread_marks().unwrap().contains_key(&done), "its Restore pulls it back in the store");
    assert!(drawn(cx, row.clone()), "and the row is back");

    right_click(cx, &format!("ch-t{other}-label"));
    click(cx, "sidebar-thread-menu-icon");
    settle(cx);
    click(cx, "sidebar-icon-menu-color");
    settle(cx);
    assert_eq!(open_id(cx).as_deref(), Some(super::sidebar_menu::COLOR_MENU));
    click(cx, "sidebar-color-menu-color-teal");
    settle(cx);
    assert_eq!(api.thread_marks().unwrap()[&other].color.as_deref(), Some("teal"), "the store holds the colour");
    assert!(cx.debug_bounds(Box::leak(format!("sb-color-t{other}").into_boxed_str())).is_some(), "and the row's glyph wears it");
}

/// Contract change (owner: "you can just settle it and it auto archives... a very simple way to minimize your view...
/// hide [the] archive in the header of the threads"): a settled thread leaves its section, folded or unfolded, with no
/// Settled row behind it (the Threads head's archive box restores it); the open one stays in view; past the cap the
/// fold counts only the rows still in the list. It folded behind "Settled" before.
#[test]
fn a_settled_thread_leaves_its_section_and_the_open_one_stays() {
    use nova_shell::sidebar::{shown_channels, Fold};
    let mut model = crate::fixtures::sidebar();
    model.pinned.clear();
    model.rows_per_section = 5;
    let n = model.sections[0].channels.len();
    assert!(n >= 3 && n <= 5, "the sample's first section fits the cap: {n}");
    // Rows that are unread or wait on the person stay in view past a fold; these are plain ones.
    for c in &mut model.sections[0].channels {
        (c.unread, c.mentions, c.needs, c.failed) = (None, None, false, false);
    }
    let k0 = model.sections[0].channels[0].key.clone();
    let (shown, fold) = shown_channels(&model, 0, &Route::Home, false);
    assert!(fold.is_none() && shown.iter().any(|c| c.key == k0), "control: unsettled, it lists with no fold");
    model.sections[0].channels[0].settled_at = Some(1);
    let (shown, fold) = shown_channels(&model, 0, &Route::Home, false);
    assert_eq!(fold, None, "no Settled row");
    assert!(shown.iter().all(|c| c.key != k0), "the settled thread leaves the list");
    assert_eq!(shown.len(), n - 1);
    let (shown, _) = shown_channels(&model, 0, &Route::Home, true);
    assert!(shown.iter().all(|c| c.key != k0), "unfolded, it stays out");
    let (shown, _) = shown_channels(&model, 0, &Route::Channel(k0.clone()), false);
    assert!(shown.iter().any(|c| c.key == k0), "the open settled thread stays in view");
    model.rows_per_section = 1;
    let (shown, fold) = shown_channels(&model, 0, &Route::Home, false);
    assert!(shown.iter().all(|c| c.key != k0), "the settled thread stays out past the cap");
    assert_eq!(shown.len(), 1, "one row under a cap of one");
    assert_eq!(fold, Some(Fold::More(n - 2)), "past the cap: See all, counting only the rows in the list");
}

/// Moves the pointer onto `sel` and lets the hover fade in, so what comes in with it can be pressed.
fn hover(cx: &mut VisualTestContext, sel: &str) {
    let p = at(cx, sel);
    cx.simulate_mouse_move(p, None, Modifiers::none());
    cx.run_until_parked();
    std::thread::sleep(std::time::Duration::from_millis(250));
}

/// Owner ("on hover, it's like a check mark, top right... you can just settle it and it auto archives...
/// hide [the] archive in the header of the threads... the little archive box, and it pops over your archived threads to
/// pull it back"): on the person's data a thread row's hover check settles it in one click and it leaves the list, with
/// no Settled row left behind and the Threads head still there once every thread is settled; the head's archive box
/// lists them, the one settled last first, and Restore brings one back. Control: before the click the row is listed
/// and nothing is settled.
#[gpui::test]
fn a_thread_settles_from_its_hover_check_and_comes_back_from_the_threads_head(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_data::install(nova_data::testing::boot_temp("sidebar-settle-check"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let first = api.create_thread("Ship the notes".into(), "claude".into(), None, None, None).unwrap();
    let second = api.create_thread("Plan the week".into(), "claude".into(), None, None, None).unwrap();
    let (view, cx) = cx.add_window_view(|_, _| Nova::new(Route::NewThread, Chrome::Mac));
    cx.run_until_parked();
    let settled = |id: i64| api.thread_marks().unwrap().get(&id).is_some_and(|m| m.settled_at.is_some());
    let drawn = |cx: &mut VisualTestContext, sel: String| cx.debug_bounds(Box::leak(sel.into_boxed_str())).is_some();
    let si = view.read_with(cx, |v, _| v.model.sections.iter().position(|s| s.title.as_ref() == nova_shell::sidebar::THREADS)).expect("Threads");
    assert!(drawn(cx, format!("sb-row-t{first}")) && !settled(first), "control: listed, not settled");

    for id in [first, second] {
        hover(cx, &format!("sb-row-t{id}"));
        click(cx, &format!("sb-settle-t{id}"));
        settle(cx);
        assert!(settled(id), "one click settles t{id} in the store");
        assert!(!drawn(cx, format!("sb-row-t{id}")), "and t{id} leaves the list");
    }
    assert!(!drawn(cx, format!("sb-fold-{si}")), "no Settled row is left behind");
    assert!(drawn(cx, format!("section-title-{si}")), "the Threads head stays with every thread settled");

    hover(cx, &format!("section-{si}"));
    click(cx, "sb-threads-settled");
    assert_eq!(open_id(cx).as_deref(), Some("sidebar-settled-menu"), "the archive box pops over the settled threads");
    let (newer, older) = (at(cx, &format!("settled-row-t{second}")), at(cx, &format!("settled-row-t{first}")));
    assert!(newer.y < older.y, "the one settled last first");
    // Review of the archive-popover shot ("Anchor it to its trigger: open from the Threads header's control, below it...
    // It must not cover the rows above its trigger"): it opens under the box, from its left edge, wherever the press
    // lands on it (the press here is the box's centre).
    let b = |cx: &mut VisualTestContext, sel: String| cx.debug_bounds(Box::leak(sel.clone().into_boxed_str())).unwrap_or_else(|| panic!("{sel} is not drawn"));
    let (bx, top) = (b(cx, "sb-threads-settled".into()), b(cx, format!("settled-row-t{second}")));
    assert!(top.top() >= bx.bottom() && top.left() < bx.center().x, "under its box, from its left edge: {top:?} under {bx:?}");
    // Contract change (owner, Nov 30 01:05: "The archive thing on Hover looks pretty cool. She should definitely provide
    // more information there"; the coordinator's call with it: "On hover a row shows Restore. Clicking the row opens the
    // thread", which brings Restore back to the popover's rows, on hover only, after Nov 29 21:25 took the words out):
    // a row's title over its second line, on one edge; its hover brings Restore in at its right, and Restore pulls the
    // thread back without opening it, the popover staying for the rest; a click on a row opens its thread, left settled.
    let (row, title, line) = (b(cx, format!("settled-row-t{first}")), b(cx, format!("settled-title-t{first}")), b(cx, format!("settled-where-t{first}")));
    assert!(line.top() >= title.bottom() - px(1.) && (title.left() - line.left()).abs() < px(0.6), "a title over its second line, on one edge: {title:?} {line:?}");
    assert!(!drawn(cx, format!("settled-restore-t{first}:shown")), "no Restore at rest");
    hover(cx, &format!("settled-row-t{first}"));
    assert!(drawn(cx, format!("settled-restore-t{first}:shown")), "Restore comes in with the hover");
    let restore = b(cx, format!("settled-restore-t{first}"));
    assert!(restore.left() > row.center().x && restore.right() <= row.right(), "at the row's right: {restore:?} in {row:?}");
    let opened = |cx: &mut VisualTestContext, id: i64| view.read_with(cx, |v, _| v.route == Route::Channel(format!("t{id}").into()));
    assert!(!opened(cx, first) && !opened(cx, second), "control: neither is open yet");
    click(cx, &format!("settled-restore-t{first}"));
    settle(cx);
    assert!(!settled(first), "Restore pulls it back in the store");
    assert!(drawn(cx, format!("sb-row-t{first}")), "its row is back");
    assert!(!opened(cx, first), "Restore opens nothing");
    assert_eq!(open_id(cx).as_deref(), Some("sidebar-settled-menu"), "the popover stays for the rest");
    assert!(!drawn(cx, format!("settled-row-t{first}")) && drawn(cx, format!("settled-row-t{second}")), "listing only the one still settled");
    click(cx, &format!("settled-row-t{second}"));
    settle(cx);
    assert!(opened(cx, second), "a click on a row opens its thread");
    // Expectation fixed: the open settled thread stays in view (`a_settled_thread_leaves_its_section_and_the_open_one_
    // stays`), so the opened row is drawn while it is open; what the click must not do is pull it back.
    assert!(settled(second), "and leaves it settled in the store");
    assert!(drawn(cx, format!("sb-row-t{second}")), "in view while it is open, as an open settled thread stays");
}

/// Owner ("that header should always stay there, even if you don't have any open at the moment") and his
/// sidebar call after it (no "no threads present" line: "people can tell if there's something under it"): on the
/// person's data with no thread at all the Threads head still draws, and nothing is drawn under it: no row, no fold, no
/// words.
#[gpui::test]
fn the_threads_head_shows_with_no_threads_and_nothing_under_it(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_data::install(nova_data::testing::boot_temp("sidebar-no-threads"), cx);
    });
    let (view, cx) = cx.add_window_view(|_, _| Nova::new(Route::NewThread, Chrome::Mac));
    cx.run_until_parked();
    let threads = view.read_with(cx, |v, _| v.model.sections.iter().position(|s| s.title.as_ref() == nova_shell::sidebar::THREADS).map(|i| (i, v.model.sections[i].channels.len())));
    let (si, n) = threads.expect("a Threads section with no thread in it");
    assert_eq!(n, 0, "nothing in it");
    cx.update(|w, cx| w.draw(cx).clear(cx));
    let head = cx.debug_bounds(Box::leak(format!("section-title-{si}").into_boxed_str())).expect("the Threads head is drawn");
    let under: Vec<String> = cx
        .debug_selectors_visible()
        .into_iter()
        .filter(|(sel, b)| b.top() >= head.bottom() && b.top() < head.bottom() + px(32.) && b.left() < px(nova_kit::units::sidebar_open_w()) && (sel.starts_with("sb-row-") || sel.starts_with("sb-fold-") || sel.ends_with("-label") || sel.ends_with("-text")))
        .map(|(sel, _)| sel.to_string())
        .collect();
    assert!(under.is_empty(), "nothing under the empty head: {under:?}");
}

/// Review of the settle shots ("Max: no empty header. Hide a section's header when it has no rows; a collapsed section
/// keeps its header and shows its notification dot"), with the owner's Threads call ("that header should always stay
/// there, even if you don't have any open"): Channels with no row draws no head, Threads and People keep their heads
/// empty, and a folded section with rows keeps its head and its light. Control: with their rows, every head is drawn.
#[gpui::test]
fn an_empty_section_draws_no_head_but_threads_and_a_folded_one_do(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    settle(cx);
    let drawn = |cx: &mut VisualTestContext, sel: &str| cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).is_some();
    let threads = view.read_with(cx, |v, _| v.model.sections.iter().position(|s| s.title.as_ref() == nova_shell::sidebar::THREADS)).expect("a Threads section");
    let head = format!("section-{threads}");
    for sel in ["pilots-head", "section-0", "sb-direct", head.as_str()] {
        assert!(drawn(cx, sel), "control: {sel} is drawn over its rows");
    }
    click(cx, "section-0");
    cx.simulate_mouse_move(point(px(700.), px(2.)), None, Modifiers::none());
    settle(cx);
    assert!(drawn(cx, "section-0") && drawn(cx, "sb-fold-light-section-0-count"), "folded, Channels keeps its head and its light");
    view.update(cx, |v, cx| {
        v.model.sections[0].channels.clear();
        v.model.sections[threads].channels.clear();
        v.model.direct.retain(|d| d.is_pilot());
        cx.notify();
    });
    settle(cx);
    cx.update(|w, cx| w.draw(cx).clear(cx));
    assert!(!drawn(cx, "section-0"), "Channels with no channel draws no head");
    // People keeps its head with nobody in it, as Threads does: its + is Add friend.
    assert!(drawn(cx, "sb-direct"), "People keeps its head with no person in it");
    assert!(drawn(cx, &head), "Threads keeps its head with nothing in it");
    assert!(drawn(cx, "pilots-head"), "and Pilots, with its rows, keeps its own");
}

/// A shot draws a scene taller than its window on a canvas (`--shot` tiles a FINAL_H-tall scene through a 1404 x 864
/// window): the sidebar's list ends at that page's foot, not the window's, so the final sidebar shows its last block's
/// head (owner, Nov 29 21:25: Pilots, Channels, People and Threads populated; review of final-archive: the Threads
/// head and its box under the open popover). Control: drawn as the window alone, the list ends at the window's foot,
/// above that head.
#[gpui::test]
fn the_sidebar_list_ends_at_the_pages_foot_on_a_tall_canvas(cx: &mut TestAppContext) {
    use nova_kit::units::{WINDOW_H, WINDOW_W};
    let (view, cx) = app(cx, Chrome::Mac);
    cx.simulate_resize(gpui::size(px(WINDOW_W), px(WINDOW_H)));
    settle(cx);
    let head = match view.read_with(cx, |v, _| v.model.blocks().last().copied().flatten()) {
        Some(si) => format!("section-title-{si}"),
        None => "direct-title".to_string(),
    };
    // Read off the list's own box, not the test window's clip: the window stays 864 while the canvas is taller, and a
    // head under 864 clips there in the test though a shot draws it (the 60 rows put it at 889).
    let shows = |cx: &mut VisualTestContext| {
        cx.update(|w, cx| w.draw(cx).clear(cx));
        let list = cx.debug_bounds("sidebar-scroll").expect("the sidebar's list");
        cx.debug_bounds(Box::leak(head.clone().into_boxed_str())).is_some_and(|h| h.size.height > px(0.) && h.bottom() <= list.bottom())
    };
    assert!(!shows(cx), "control: in the window alone the list ends at its foot, above the last head ({head})");
    view.update(cx, |v, cx| {
        v.canvas = Some(gpui::size(px(WINDOW_W), px(super::stages::FINAL_H)));
        cx.notify();
    });
    settle(cx);
    assert!(shows(cx), "on the taller page the last head ({head}) shows");
}

/// Reason's sidebar section name (its demo, read in the page: ~/dev/lanes/reason-ref/live/NOTES.md): 13 on an 18 line
/// at 420, its ink at 40% in light and dark; on 03-session-thread-light.png a head's centre stands 16 under the block
/// above it (14.5 under the nav) and its first row 14 under that centre.
const REASON_SECTION: (f32, f32, f32) = (13.0, 18.0, 420.0);
/// Reason's section name read as it renders: its ink at 40% (`#19191966` light, `#ffffff66` dark) over its sidebar
/// (`#fcfcfc`, `#141414`), as a contrast ratio (measured on reason-ref live 02 and 07: 2.47:1 and 3.74:1).
const REASON_HEAD_INK: [(&str, u32, u32); 2] = [("light", 0x191919, 0xfcfcfc), ("dark", 0xffffff, 0x141414)];
/// How far over Reason's contrast our head may read: as Reason's, never raised toward AA (owner, Nov 30: "follow
/// reason machines").
const REASON_HEAD_OVER: f32 = 0.15;
const REASON_HEAD_GAPS: (f32, f32) = (16.0, 14.0);

/// What the head check reads off the drawn sidebar and the theme.
#[derive(Clone, Debug)]
struct HeadType {
    /// Each head's drawn name: its left (window x), its line, the air from the row above to its centre and from its
    /// centre to the row below.
    heads: Vec<(String, f32, f32, f32, f32)>,
    /// The heads' role: size, line, weight.
    role: (f32, f32, f32),
    /// Per theme: the heads' ink and the sidebar it is drawn on.
    inks: Vec<(String, gpui::Hsla, gpui::Hsla)>,
}

/// One x for every head, Reason's section name for its type, ink and air.
fn reasons_section_name(h: &HeadType) -> Result<(), String> {
    let (size, line, weight) = REASON_SECTION;
    let (above, below) = REASON_HEAD_GAPS;
    let x0 = h.heads[0].1;
    for (n, x, tall, up, down) in &h.heads {
        if (x - x0).abs() > 0.5 {
            return Err(format!("the {n} head starts at {x}, {} at {x0}", h.heads[0].0));
        }
        if (tall - line).abs() > 0.5 {
            return Err(format!("the {n} head stands on a {tall} line, Reason's {line}"));
        }
        if (up - above).abs() > 1.0 || (down - below).abs() > 1.0 {
            return Err(format!("the {n} head's centre is {up} under the row above and {down} over the row below, Reason's {above} and {below}"));
        }
    }
    if h.role != (size, line, weight) {
        return Err(format!("the heads are {:?}, Reason's {size} / {line} / {weight}", h.role));
    }
    for (mode, got, ground) in &h.inks {
        let (_, ink, reason_ground) = REASON_HEAD_INK.iter().find(|(m, ..)| m == mode).copied().unwrap_or_else(|| panic!("{mode}"));
        let rgb = |v: u32| gpui::Rgba { r: ((v >> 16) & 0xff) as f32 / 255.0, g: ((v >> 8) & 0xff) as f32 / 255.0, b: (v & 0xff) as f32 / 255.0, a: 1.0 };
        let reason = contrast(over(gpui::Rgba { a: 0.40, ..rgb(ink) }, rgb(reason_ground)), rgb(reason_ground));
        let g = gpui::Rgba::from(*ground);
        let ours = contrast(over(gpui::Rgba::from(*got), g), g);
        if ours < reason - 0.02 || ours > reason + REASON_HEAD_OVER {
            return Err(format!("{mode}: the heads read at {ours:.2}:1 on the sidebar, Reason's section name at {reason:.2}:1"));
        }
    }
    Ok(())
}

/// `top` laid over an opaque `under`.
fn over(top: gpui::Rgba, under: gpui::Rgba) -> gpui::Rgba {
    let k = top.a;
    gpui::Rgba { r: top.r * k + under.r * (1.0 - k), g: top.g * k + under.g * (1.0 - k), b: top.b * k + under.b * (1.0 - k), a: 1.0 }
}

/// WCAG contrast of two opaque colours.
fn contrast(a: gpui::Rgba, b: gpui::Rgba) -> f32 {
    let lum = |c: gpui::Rgba| {
        let f = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Owner, relayed Nov 29 ("Headers: Pilots, Channels, People and Threads start at one shared left x, and their type
/// matches Reason's section name exactly... 13/18 at 40% ink; check against 03-session-thread-light.png for weight and
/// the gap above and below"): the four heads start on one x, on Reason's 18 line, in the section role at 13 / 420, each
/// centred 16 under the row above it with its first row 14 under. Contract change (owner, Nov 30: "follow reason
/// machines and go from there"): the ink reads on our sidebar as Reason's 40% reads on its own, light and dark; 40% of
/// our ink on our darker sidebar read 3.52:1 in dark against Reason's 3.74:1 (SH lane's measure). Controls: a head 4
/// off, a 19 line, a 12 size, 5 points more ink and a head 6 lower each fail.
#[gpui::test]
fn every_head_shares_one_x_and_wears_reasons_section_name(cx: &mut TestAppContext) {
    use nova_kit::theme::Theme;
    use nova_shell::sidebar::{head_ink, SECTION_LABEL};
    let (view, cx) = app(cx, Chrome::Mac);
    view.update(cx, |v, cx| {
        v.canvas = Some(gpui::size(px(nova_kit::units::WINDOW_W), px(1240.)));
        cx.notify();
    });
    settle(cx);
    let threads = view.read_with(cx, |v, _| v.model.sections.iter().position(|s| s.title.as_ref() == nova_shell::sidebar::THREADS)).expect("a Threads section");
    cx.update(|w, cx| w.draw(cx).clear(cx));
    // The rows a head stands between: the nav's slots, the Pilots' and people's rows, the sections' rows.
    let rows: Vec<gpui::Bounds<Pixels>> = cx
        .debug_selectors_visible()
        .into_iter()
        .filter(|(n, _)| n.starts_with("nav-slot-") || n.starts_with("sb-row-") || n.strip_prefix("sb-dm-").is_some_and(|i| i.parse::<usize>().is_ok()))
        .map(|(_, b)| b)
        .collect();
    let mut h = HeadType { heads: Vec::new(), role: (SECTION_LABEL.size, nova_kit::typeface::line_px(SECTION_LABEL), SECTION_LABEL.weight.0), inks: Vec::new() };
    for (n, sel) in [("Pilots", "pilots-title".to_string()), ("Channels", "section-title-0".into()), ("People", "direct-title".into()), ("Threads", format!("section-title-{threads}"))] {
        let b = cx.debug_bounds(Box::leak(sel.clone().into_boxed_str())).unwrap_or_else(|| panic!("{sel} is not drawn"));
        let c = b.center().y;
        let up = rows.iter().filter(|r| r.bottom() <= b.top()).map(|r| r.bottom()).max().unwrap_or_else(|| panic!("a row above {n}"));
        let down = rows.iter().filter(|r| r.top() >= b.bottom()).map(|r| r.top()).min().unwrap_or_else(|| panic!("a row under {n}"));
        h.heads.push((n.into(), f32::from(b.left()), f32::from(b.size.height), f32::from(c - up), f32::from(down - c)));
    }
    for (mode, t) in [("light", Theme::light()), ("dark", Theme::dark())] {
        h.inks.push((mode.into(), head_ink(&t), t.sidebar));
    }
    reasons_section_name(&h).unwrap_or_else(|e| panic!("{e}"));
    for plant in 0..5 {
        let mut p = h.clone();
        match plant {
            0 => p.heads[2].1 += 4.0,
            1 => p.heads[1].2 = 19.0,
            2 => p.role.0 = 12.0,
            3 => p.inks[1].1.a += 0.05,
            _ => p.heads[3].3 += 6.0,
        }
        assert!(reasons_section_name(&p).is_err(), "planted case {plant} must fail");
    }
}

/// One icon column: every footprint on the first's centre x and the first's size.
fn one_icon_column(boxes: &[(String, gpui::Bounds<Pixels>)]) -> Result<(), String> {
    let (n0, b0) = &boxes[0];
    for (n, b) in boxes {
        if (b.center().x - b0.center().x).abs() > px(0.5) || (b.size.width - b0.size.width).abs() > px(0.5) || (b.size.height - b0.size.height).abs() > px(0.5) {
            return Err(format!("{n} is {b:?}, {n0} {b0:?}"));
        }
    }
    Ok(())
}

/// Owner, relayed Nov 29 ("Pilot marks and people avatars share one icon column. Every Pilot mark and every person
/// avatar is centred on the same x in the same square footprint... Scout's z badge shouldn't move its centre. Test: the
/// icon centres for every Pilot and person row are equal, and a badge or status dot doesn't change the centre"): the
/// Pilots' marks (Lead working, Scout asleep, Shipper done) and the people's faces (Priya with her presence dot, Alex)
/// ink one square on one centre (a Pilot's box is a little bigger so its mark, inside the kit's margin, inks a person's
/// disc: walk r5, owner, Nov 29: "that's how big the pilots thing should be"), and a light on Scout's and Alex's rows
/// leaves every centre where it was. Inside that square the body keeps its place in every state, its note a badge (the
/// kit's `a_held_body_keeps_its_rest_square_in_every_state_and_wears_its_note_as_a_badge`). Controls: a footprint 2 off
/// or 2 wider fails.
#[gpui::test]
fn pilot_marks_and_people_faces_share_one_icon_column(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    settle(cx);
    let sels = ["sb-bot-mark-Lead", "sb-bot-mark-Scout", "sb-bot-mark-Shipper", "sb-face-Priya Shah", "sb-face-Alex Kim"];
    // What each one inks: a person's disc fills its box; a Pilot's mark is its box inside the kit's margin.
    let read = |cx: &mut VisualTestContext| -> Vec<(String, gpui::Bounds<Pixels>)> {
        cx.update(|w, cx| w.draw(cx).clear(cx));
        sels.iter()
            .map(|s| {
                let b = cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is not drawn"));
                let ink = if s.starts_with("sb-bot-mark-") { px(nova_shell::sidebar::mark_ink(f32::from(b.size.width))) } else { b.size.width };
                (s.to_string(), gpui::Bounds::centered_at(b.center(), gpui::size(ink, ink)))
            })
            .collect()
    };
    let quiet = read(cx);
    one_icon_column(&quiet).unwrap_or_else(|e| panic!("{e}"));
    view.update(cx, |v, cx| {
        for d in v.model.direct.iter_mut() {
            if matches!(d.key.as_ref(), "Scout" | "Alex Kim") {
                d.unread = Some(2);
            }
        }
        cx.notify();
    });
    settle(cx);
    let lit = read(cx);
    one_icon_column(&lit).unwrap_or_else(|e| panic!("with lights: {e}"));
    for ((n, a), (_, b)) in quiet.iter().zip(&lit) {
        assert!((a.center().x - b.center().x).abs() <= px(0.5), "{n}: a light moved its centre from {a:?} to {b:?}");
    }
    for plant in 0..2 {
        let mut p = quiet.clone();
        match plant {
            0 => p[2].1.origin.x += px(2.),
            _ => p[4].1.size.width += px(2.),
        }
        assert!(one_icon_column(&p).is_err(), "planted case {plant} must fail");
    }
}

/// Owner, Nov 29 21:25 ("hide [the] archive in the header of the threads... the little archive box, and it pops over
/// your archived threads"), and the review of final-archive ("if there are archived threads, the Threads header shows,
/// with just its archive box, even when there are 0 active threads... The popover must anchor to that box"): with every
/// thread settled the Threads head stays; opened from the head's menu with the pointer off the head, the archive
/// popover hangs under the box, from its left edge, and the box shows while its popover is open. Control: at rest,
/// before it opens, the box is hidden.
#[gpui::test]
fn the_archive_box_shows_under_its_open_popover_with_every_thread_settled(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_data::install(nova_data::testing::boot_temp("sidebar-archive-anchor"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let id = api.create_thread("Ship the notes".into(), "claude".into(), None, None, None).unwrap();
    let (view, cx) = cx.add_window_view(|_, _| Nova::new(Route::NewThread, Chrome::Mac));
    cx.run_until_parked();
    let drawn = |cx: &mut VisualTestContext, sel: &str| cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).is_some();
    let si = view.read_with(cx, |v, _| v.model.sections.iter().position(|s| s.title.as_ref() == nova_shell::sidebar::THREADS)).expect("Threads");
    hover(cx, &format!("sb-row-t{id}"));
    click(cx, &format!("sb-settle-t{id}"));
    settle(cx);
    assert!(!drawn(cx, &format!("sb-row-t{id}")), "no thread is left in the list");
    assert!(drawn(cx, &format!("section-title-{si}")), "the Threads head stays with an archived thread");
    let away = |cx: &mut VisualTestContext| {
        cx.simulate_mouse_move(point(px(700.), px(2.)), None, Modifiers::none());
        settle(cx);
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    away(cx);
    assert!(!drawn(cx, "sb-threads-settled:shown"), "control: at rest the box is hidden");
    right_click(cx, &format!("section-title-{si}"));
    click(cx, "sidebar-section-menu-settled");
    assert_eq!(open_id(cx).as_deref(), Some(super::sidebar_menu::SETTLED_MENU), "the archive popover is open");
    away(cx);
    assert_eq!(open_id(cx).as_deref(), Some(super::sidebar_menu::SETTLED_MENU), "and stays open with the pointer away");
    assert!(drawn(cx, "sb-threads-settled:shown"), "the box shows while its popover is open");
    let b = |cx: &mut VisualTestContext, sel: String| cx.debug_bounds(Box::leak(sel.clone().into_boxed_str())).unwrap_or_else(|| panic!("{sel} is not drawn"));
    let (bx, top) = (b(cx, "sb-threads-settled".into()), b(cx, format!("settled-row-t{id}")));
    assert!(top.top() >= bx.bottom() && top.left() < bx.center().x, "the popover hangs under its box, from its left edge: {top:?} under {bx:?}");
    // Owner, Nov 29 23:58 ("you click that threads thing, and I don't see the arrow next, like the archive thing,
    // archive icon"), as Reason's group actions stay in while their menu is open: the head's whole cluster shows with
    // its popover, the chevron at the head's end after the box.
    assert!(drawn(cx, &format!("sb-section-chevron-{si}:shown")), "the chevron shows while the popover is open");
    assert!(drawn(cx, &format!("sb-section-tools-{si}:shown")), "and the head's tools with it");
    let chevron = b(cx, format!("sb-section-chevron-{si}:90"));
    assert!(chevron.left() >= bx.right(), "the chevron at the head's end, after the box: {chevron:?} after {bx:?}");
}

/// Opens the Threads head's archive popover from the head's menu, on the person's data.
fn open_archive(view: &gpui::Entity<Nova>, cx: &mut VisualTestContext) {
    let si = view.read_with(cx, |v, _| v.model.sections.iter().position(|s| s.title.as_ref() == nova_shell::sidebar::THREADS)).expect("Threads");
    right_click(cx, &format!("section-title-{si}"));
    click(cx, "sidebar-section-menu-settled");
    assert_eq!(open_id(cx).as_deref(), Some(super::sidebar_menu::SETTLED_MENU), "the archive popover is open");
}

/// Now, in ms, as the store keeps a settled time.
fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Owner, Nov 30 01:05 ("The archive thing on Hover looks pretty cool. She should definitely provide more information
/// there"), with the coordinator's list: each row of the archive popover says, on the person's data, its title, the
/// agent or Pilot that ran it (its mark), where it ran (this computer, another computer or the cloud) with its branch,
/// how it ended (PR merged, PR open, draft, stopped) and when it was archived ("2d ago"); the mark stands in the
/// place glyph's column and the title on its second line's edge. Control: a thread with no PR and a plain end says no
/// end of its own.
#[gpui::test]
fn each_archived_row_says_who_ran_it_where_how_it_ended_and_when(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_data::install(nova_data::testing::boot_temp("sidebar-archive-rows"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let root = nova_data::testing::TestDir::new(format!("sidebar-archive-rows-proj-{}", std::process::id()));
    let (dir, wt) = (root.join("login-app"), root.join("login-redirect"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(&wt).unwrap();
    let project = Some(dir.to_string_lossy().into_owned());
    // The agent's, here, on its own branch, its PR merged; one with a draft PR; one with nothing of its own to say.
    let merged = api.create_thread("Fix the login redirect".into(), "claude".into(), None, project.clone(), None).unwrap();
    let draft = api.create_thread("Landing page copy".into(), "claude".into(), None, project, None).unwrap();
    let plain = api.create_thread("Plan the week".into(), "claude".into(), None, None, None).unwrap();
    let scout: nova_data::sequence_core::teammates::Teammate = serde_json::from_value(serde_json::json!({ "id": "scout", "name": "Scout", "agent": "claude" })).unwrap();
    let stopped = {
        let s = api.store.lock().unwrap();
        s.put_teammate(&scout).unwrap();
        let (wt, dir) = (wt.to_string_lossy().into_owned(), dir.to_string_lossy().into_owned());
        s.set_thread_worktree(merged, Some((wt.as_str(), dir.as_str()))).unwrap();
        s.set_session_pr_state(merged, Some("merged")).unwrap();
        s.set_session_pr_state(draft, Some("draft")).unwrap();
        // A Pilot's: a thread Scout started from its DM, stopped.
        let dm = nova_data::seq_shell::dm::open(&s, &scout, None).unwrap();
        let stopped = s.create_thread("Compare plans", "claude", Some(dm)).unwrap();
        s.set_status(stopped, "stopped").unwrap();
        let (now, h) = (now_ms(), 3_600_000);
        for (id, ago) in [(merged, 48 * h), (stopped, 26 * h), (draft, 3 * h), (plain, 5 * 60_000)] {
            s.set_thread_settled(id, true, now - ago).unwrap();
        }
        stopped
    };
    let branch = api.list_threads().unwrap().into_iter().find(|t| t.id == merged).and_then(|t| t.worktree).map(|w| w.branch).expect("the merged thread's branch");
    let (view, cx) = cx.add_window_view(|_, _| Nova::new(Route::NewThread, Chrome::Mac));
    cx.run_until_parked();
    open_archive(&view, cx);
    let drawn = |cx: &mut VisualTestContext, sel: String| cx.debug_bounds(Box::leak(sel.into_boxed_str())).is_some();
    let b = |cx: &mut VisualTestContext, sel: String| cx.debug_bounds(Box::leak(sel.clone().into_boxed_str())).unwrap_or_else(|| panic!("{sel} is not drawn"));
    for (id, title, by, place, end, ago) in [
        // Contract change: the place and the branch are parted by SEP, drawn a gap apart, not a comma.
        (merged, "Fix the login redirect", "Claude", format!("This computer{}{branch}", nova_kit::typeface::SEP), Some("PR merged"), "2d ago"),
        (stopped, "Compare plans", "Scout", "This computer".to_string(), Some("Stopped"), "Yesterday"),
        (draft, "Landing page copy", "Claude", "This computer".to_string(), Some("Draft PR"), "3h ago"),
        (plain, "Plan the week", "Claude", "This computer".to_string(), None, "5m ago"),
    ] {
        let k = format!("t{id}");
        assert!(drawn(cx, format!("settled-title-{k}:{title}")), "{title}: its title");
        assert!(drawn(cx, format!("settled-by-{k}:{by}")), "{title}: the mark of {by}, who ran it");
        assert!(drawn(cx, format!("settled-where-{k}:{place}")), "{title}: where it ran, {place}");
        match end {
            Some(end) => assert!(drawn(cx, format!("settled-end-{k}:{end}")), "{title}: how it ended, {end}"),
            None => assert!(!drawn(cx, format!("settled-end-{k}")), "control: {title} says no end of its own"),
        }
        assert!(drawn(cx, format!("settled-ago-{k}:{ago}")), "{title}: archived {ago}");
        let (mark, glyph, name, line) = (b(cx, format!("settled-by-{k}")), b(cx, format!("settled-place-{k}")), b(cx, format!("settled-title-{k}")), b(cx, format!("settled-where-{k}")));
        assert!((mark.center().x - glyph.center().x).abs() < px(0.6), "{title}: the mark over the place glyph, one column: {mark:?} {glyph:?}");
        assert!((name.left() - line.left()).abs() < px(0.6) && line.top() >= name.bottom() - px(1.), "{title}: the title over its second line, one edge: {name:?} {line:?}");
    }
    assert!(!drawn(cx, "settled-fade".into()), "control: a list that fits draws no fade");
    hover(cx, "settled-list");
    assert!(!drawn(cx, "settled-bar:shown".into()), "control: nor a bar on hover");
}

/// The coordinator's call with the owner's 01:05 note: past 8 settled threads the archive popover keeps 8 rows tall and
/// its list scrolls inside it. Control: the 12th row starts out of sight under the list's end, and a scroll brings it in.
#[gpui::test]
fn past_eight_the_archive_popover_scrolls_inside_a_bounded_height(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_data::install(nova_data::testing::boot_temp("sidebar-archive-scroll"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let ids: Vec<i64> = (0..12).map(|i| api.create_thread(format!("Finished task {i}"), "claude".into(), None, None, None).unwrap()).collect();
    {
        let (s, now) = (api.store.lock().unwrap(), now_ms());
        for (i, id) in ids.iter().enumerate() {
            s.set_thread_settled(*id, true, now - (i as i64 + 1) * 60_000).unwrap();
        }
    }
    let (view, cx) = cx.add_window_view(|_, _| Nova::new(Route::NewThread, Chrome::Mac));
    cx.run_until_parked();
    open_archive(&view, cx);
    let b = |cx: &mut VisualTestContext, sel: String| cx.debug_bounds(Box::leak(sel.clone().into_boxed_str())).unwrap_or_else(|| panic!("{sel} is not drawn"));
    let list = b(cx, "settled-list".into());
    let h = nova_shell::sidebar::row::h();
    assert!((f32::from(list.size.height) - 8.0 * h).abs() < 1.0, "8 rows tall: {list:?}");
    let first = b(cx, format!("settled-row-t{}", ids[0]));
    assert!((first.top() - list.top()).abs() < px(0.6), "the one settled last at the top: {first:?} in {list:?}");
    let last = |cx: &mut VisualTestContext| cx.debug_bounds(Box::leak(format!("settled-row-t{}", ids[11]).into_boxed_str()));
    assert!(last(cx).is_none_or(|r| r.top() >= list.bottom() - px(0.6)), "control: the 12th starts out of sight");
    // Coordinator, Nov 30 ("The 12-row popover gives no sign there are 4 more. Add a soft fade on the last row's bottom
    // edge while there's more below, and a thin overlay scrollbar while scrolling or hovering, matching the sidebar's.
    // The fade goes once you reach the end"): the fade lies along the list's bottom edge while more is below; hovered,
    // a thin bar stands at the list's right, as tall as the share of the list in view.
    let drawn = |cx: &mut VisualTestContext, sel: &str| cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).is_some();
    let fade = b(cx, "settled-fade".into());
    assert!((fade.bottom() - list.bottom()).abs() < px(0.6) && fade.left() <= list.left() + px(0.6) && fade.right() >= list.right() - px(0.6), "the fade along the list's bottom edge: {fade:?} in {list:?}");
    assert!(!drawn(cx, "settled-bar:shown"), "control: no bar before the pointer comes");
    hover(cx, "settled-list");
    assert!(drawn(cx, "settled-bar:shown"), "hovered, the thin bar shows");
    let bar = b(cx, "settled-bar".into());
    let share = f32::from(list.size.height) * 8.0 / 12.0;
    assert!(bar.right() <= list.right() && bar.left() > list.center().x && f32::from(bar.size.width) <= 4.0, "a thin bar at the list's right: {bar:?} in {list:?}");
    assert!((f32::from(bar.size.height) - share).abs() < 1.0 && (bar.top() - list.top()).abs() < px(0.6), "as tall as the share in view, at the top: {bar:?}");
    cx.simulate_event(gpui::ScrollEvent { position: list.center(), delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-2000.))), ..Default::default() });
    cx.run_until_parked();
    cx.update(|w, cx| w.draw(cx).clear(cx));
    let end = last(cx).expect("the 12th row is drawn");
    assert!(end.top() >= list.top() - px(0.6) && end.bottom() <= list.bottom() + px(0.6), "a scroll brings it in: {end:?} in {list:?}");
    assert!(!drawn(cx, "settled-fade"), "at the end the fade goes");
    let bar = b(cx, "settled-bar".into());
    assert!((bar.bottom() - list.bottom()).abs() < px(0.6), "and the bar sits at the list's end: {bar:?} in {list:?}");
}

/// What the edge check reads off the drawn sidebar.
#[derive(Clone, Debug, Default)]
struct Edges {
    /// Each head's left, window x.
    heads: Vec<(String, f32)>,
    /// A session row's first mark (a channel's #, a thread's title) and its second line's left, window x.
    starts: Vec<(String, f32, f32)>,
    /// An end mark's centre, in from its row's right edge.
    ends: Vec<(String, f32)>,
    /// How far in from its row's right edge a session row's title line ends.
    room: Vec<(String, f32)>,
    /// How far in from its row's right edge a session row's second line ends.
    lines: Vec<(String, f32)>,
}

/// One edge for the heads and the session rows; every end mark centred `c` in from its row's right edge; no line runs
/// into that column.
fn one_edge_and_end_column(e: &Edges, c: f32) -> Result<(), String> {
    let x0 = e.heads[0].1;
    for (n, x) in &e.heads {
        if (x - x0).abs() > 0.5 {
            return Err(format!("the {n} head starts at {x}, {} at {x0}", e.heads[0].0));
        }
    }
    for (n, first, line) in &e.starts {
        if (first - x0).abs() > 0.5 || (line - x0).abs() > 0.5 {
            return Err(format!("{n} starts at {first}, its second line at {line}, the heads at {x0}"));
        }
    }
    for (n, from_right) in &e.ends {
        if (from_right - c).abs() > 0.5 {
            return Err(format!("{n}: centred {from_right} in from the right, the channel mark {c} in from the left"));
        }
    }
    let column = c + nova_shell::sidebar::PILL_H / 2.0;
    for (n, room) in &e.room {
        if *room < column - 0.5 {
            return Err(format!("{n}: a line ends {room} in from the right, inside the end column ({column})"));
        }
    }
    // Contract change (owner, Nov 30 19:28: "the status dot instead of middle is top right", Reason's rows): the light
    // and the time sit on the title line, so the second line runs under them to the row's text edge, never past it.
    for (n, room) in &e.lines {
        if *room < nova_shell::sidebar::LEAD_X - 0.5 {
            return Err(format!("{n}: a line ends {room} in from the right, past the row's text edge ({})", nova_shell::sidebar::LEAD_X));
        }
    }
    Ok(())
}

/// Owner, Nov 29 21:25: "When I was saying the same column, I just meant the actual titles, a.k.a. headers, like
/// Pilots, Channels, People, Threads... For channels and threads, they should be the same. Pilots run their own life",
/// "the blue dots for activity... overlap sometimes some of the text over channels"; and 20:25: "the spacing between
/// the hashtag... left side... and the 3 dots... should be uniform". The four heads start on one x; a channel and a
/// thread are one row, Reason's session row (no leading slot: a channel's # inline before its name, a thread's title,
/// and the second line, all on the heads' x); every end mark (a light, the "...") centres as far in from its row's
/// right edge as the # does from the left; a session row's title line ends before that column, light or not, and its
/// second line at the row's text edge. At Default and Large text. Controls: a head, a start or a light 4 off, a title
/// run into the column and a second line run past the text edge, each fail.
#[gpui::test]
fn heads_and_session_rows_share_one_edge_and_end_in_one_column(cx: &mut TestAppContext) {
    use nova_kit::typeface::TextSize;
    let (view, cx) = app(cx, Chrome::Mac);
    view.update(cx, |v, cx| {
        for d in v.model.direct.iter_mut() {
            if matches!(d.key.as_ref(), "Scout" | "Alex Kim") {
                d.unread = Some(2);
            }
        }
        cx.notify();
    });
    settle(cx);
    let threads = view.read_with(cx, |v, _| v.model.sections.iter().position(|s| s.title.as_ref() == nova_shell::sidebar::THREADS)).expect("a Threads section");
    for size in [TextSize::Default, TextSize::Large] {
        cx.update(|w, cx| {
            nova_kit::theme::set_text_size(size, cx);
            w.refresh();
        });
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        let b = |cx: &mut VisualTestContext, sel: &str| cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).unwrap_or_else(|| panic!("{size:?}: {sel} is not drawn"));
        let row_of = |cx: &mut VisualTestContext, name: &str| {
            let f = b(cx, name);
            (0..64).find(|i| cx.debug_bounds(Box::leak(format!("sb-dm-{i}").into_boxed_str())).is_some_and(|r| r.contains(&f.center()))).unwrap_or_else(|| panic!("{name}'s row"))
        };
        let (scout, alex) = (row_of(cx, "sb-bot-mark-Scout"), row_of(cx, "sb-face-Alex Kim"));
        let mut e = Edges::default();
        for (n, sel) in [("Pilots", "pilots-title".to_string()), ("Channels", "section-title-0".into()), ("People", "direct-title".into()), ("Threads", format!("section-title-{threads}"))] {
            e.heads.push((n.into(), f32::from(b(cx, &sel).left())));
        }
        let hash = b(cx, "sb-meta-place-site-launch");
        let site = b(cx, "sb-row-site-launch");
        let c = f32::from(hash.center().x - site.left());
        for key in ["site-launch", "launch-film", "factory-rules", "signup-form", "launch-email"] {
            let channel = cx.debug_bounds(Box::leak(format!("sb-meta-place-{key}").into_boxed_str())).filter(|p| (p.center().y - b(cx, &format!("ch-{key}-label")).center().y).abs() < px(2.));
            let first = channel.map_or_else(|| b(cx, &format!("ch-{key}-label")).left(), |p| p.left());
            let (row, line, title) = (b(cx, &format!("sb-row-{key}")), b(cx, &format!("sb-session-line-{key}")), b(cx, &format!("sb-title-line-{key}")));
            e.starts.push((key.into(), f32::from(first), f32::from(line.left())));
            e.room.push((format!("{key}'s title"), f32::from(row.right() - title.right())));
            e.lines.push((format!("{key}'s second line"), f32::from(row.right() - line.right())));
        }
        for (n, r, m) in [
            ("launch-film's light", "sb-row-launch-film".to_string(), "sb-mention-launch-film".to_string()),
            ("site-launch's ...", "sb-row-site-launch".into(), "sb-more-site-launch".into()),
            ("signup-form's ...", "sb-row-signup-form".into(), "sb-more-signup-form".into()),
            ("Scout's light", format!("sb-dm-{scout}"), "sb-dm-badge-Scout".into()),
            ("Alex's light", format!("sb-dm-{alex}"), "sb-dm-badge-Alex Kim".into()),
            ("Home's light", "nav-slot-2".into(), "sb-home-light".into()),
        ] {
            e.ends.push((n.into(), f32::from(b(cx, &r).right() - b(cx, &m).center().x)));
        }
        one_edge_and_end_column(&e, c).unwrap_or_else(|err| panic!("{size:?}: {err}"));
        // Controls.
        for plant in 0..5 {
            let mut p = e.clone();
            match plant {
                0 => p.heads[2].1 += 4.0,
                1 => p.starts[3].1 += 4.0,
                2 => p.ends[0].1 += 4.0,
                3 => p.room[1].1 = c,
                _ => p.lines[0].1 = nova_shell::sidebar::LEAD_X - 4.0,
            }
            assert!(one_edge_and_end_column(&p, c).is_err(), "{size:?}: planted case {plant} must fail");
        }
    }
    cx.update(|_, cx| nova_kit::theme::set_text_size(TextSize::Default, cx));
}

/// Owner (Nov 29 19:10: "on hover, it's like a check mark, top right"; 21:25: "When you hover it, make sure you can
/// settle it"), after Reason's session row (12-session-hover: its actions end the title's line, the "..." last): a
/// hovered thread shows its settle check, then its "...", on its title's line; a hovered channel shows its "..." alone,
/// a channel does not settle; at rest neither shows. A thread's "..." opens its menu, Settle in it.
#[gpui::test]
fn a_hovered_session_row_shows_settle_then_more_on_its_title_line(cx: &mut TestAppContext) {
    let (_view, cx) = app(cx, Chrome::Mac);
    cx.simulate_mouse_move(point(px(700.), px(2.)), None, Modifiers::none());
    settle(cx);
    let drawn = |cx: &mut VisualTestContext, sel: &str| cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).is_some();
    for s in ["sb-settle-signup-form:shown", "sb-more-signup-form:shown", "sb-more-site-launch:shown"] {
        assert!(!drawn(cx, s), "{s}: nothing at rest");
    }
    hover(cx, "sb-row-signup-form");
    assert!(drawn(cx, "sb-settle-signup-form:shown") && drawn(cx, "sb-more-signup-form:shown"), "a hovered thread: its check and its ...");
    let b = |cx: &mut VisualTestContext, sel: &str| cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).unwrap_or_else(|| panic!("{sel} is not drawn"));
    let (check, more, title, row) = (b(cx, "sb-settle-signup-form"), b(cx, "sb-more-signup-form"), b(cx, "ch-signup-form-label"), b(cx, "sb-row-signup-form"));
    assert!(check.right() <= more.left() && more.right() <= row.right() && check.left() > row.center().x, "the check, then the ..., at the row's end: {check:?} {more:?} {row:?}");
    for (n, m) in [("check", check), ("...", more)] {
        assert!((m.center().y - title.center().y).abs() <= px(1.), "the {n} on the title's line: {m:?} {title:?}");
    }
    hover(cx, "sb-row-site-launch");
    assert!(drawn(cx, "sb-more-site-launch:shown") && !drawn(cx, "sb-settle-site-launch"), "a hovered channel: its ... alone");
    hover(cx, "sb-row-signup-form");
    click(cx, "sb-more-signup-form");
    assert_eq!(open_id(cx).as_deref(), Some(THREAD_MENU), "the thread's ... opens its menu");
    assert!(drawn(cx, "sidebar-thread-menu-settle"), "with Settle in it");
}

/// Owner ("Every section (Pilots, Channels, Threads, People) collapses from its header. A collapsed header
/// shows a notification"): a folded head lights for what it hides: Channels' mention and People's and Pilots' unread
/// as a count, Channels' unread or waiting rows as the one dot once no mention is left; Threads, with nothing new under
/// it, stays quiet. Control: nothing lights while every section is open.
#[gpui::test]
fn a_folded_head_lights_for_what_it_hides(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    view.update(cx, |v, cx| {
        for d in v.model.direct.iter_mut() {
            if matches!(d.key.as_ref(), "Scout" | "Alex Kim") {
                d.unread = Some(2);
            }
        }
        cx.notify();
    });
    settle(cx);
    let drawn = |cx: &mut VisualTestContext, sel: &str| cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).is_some();
    let heads = [("pilots-head", "sb-fold-light-pilots"), ("section-0", "sb-fold-light-section-0"), ("sb-direct", "sb-fold-light-people"), ("section-1", "sb-fold-light-section-1")];
    for (head, light) in heads {
        assert!(!drawn(cx, light), "control: {head} is open and unlit");
    }
    let column = at(cx, "sb-mention-launch-film").x;
    for (head, _) in heads {
        click(cx, head);
    }
    cx.simulate_mouse_move(point(px(700.), px(2.)), None, Modifiers::none());
    settle(cx);
    // Contract change (owner, Nov 29 23:58: "you click that threads thing, and I don't see the arrow next, like the
    // archive thing, archive icon, so, like the arrow for actually minimizing it"; it was the review's "a resting
    // collapsed header is the label plus one dot"): a resting folded head keeps its chevron, pointing right, in the
    // rows' end column, and its light rests one slot in, where the head's + comes in on hover.
    let (light, chevron, add) = (at(cx, "sb-fold-light-section-0-count").x, at(cx, "sb-section-chevron-0:0").x, at(cx, "sb-channels-add").x);
    assert!(drawn(cx, "sb-section-chevron-0:shown"), "a resting folded head shows its chevron");
    assert!((f32::from(chevron) - f32::from(column)).abs() <= 0.5, "its chevron in the rows' end column: {chevron:?} vs {column:?}");
    assert!((f32::from(light) - f32::from(add)).abs() <= 0.5, "its light one slot in, where the + comes in: {light:?} vs {add:?}");
    hover(cx, "section-0");
    assert!(drawn(cx, "sb-section-tools-0:shown"), "hovered, the + comes in over the light");
    assert!(drawn(cx, "sb-fold-light-pilots-count"), "Scout's unread counts on the folded Pilots head");
    assert!(drawn(cx, "sb-fold-light-section-0-count"), "launch-film's mention counts on the folded Channels head");
    assert!(drawn(cx, "sb-fold-light-people-count"), "Alex's unread counts on the folded People head");
    assert!(!drawn(cx, "sb-fold-light-section-1"), "nothing new under Threads: no light");
    view.update(cx, |v, cx| {
        for c in v.model.sections[0].channels.iter_mut() {
            c.mentions = None;
        }
        cx.notify();
    });
    settle(cx);
    assert!(drawn(cx, "sb-fold-light-section-0-dot"), "unread and waiting rows, no mention: the one dot");
}

/// A head's chevron as drawn: its head, its centre in from its name's left and in from the head's right edge, its
/// centre off the name's centre line, its size, and whether it is in sight.
type HeadChevron = (String, f32, f32, f32, f32, bool);

/// One chevron on every head: in sight, at one offset from its name, centred `c` in from its head's right edge (the
/// rows' end column), on its name's centre line, one size.
fn one_chevron(marks: &[HeadChevron], c: f32) -> Result<(), String> {
    let (n0, dx0, _, _, size0, _) = &marks[0];
    for (n, dx, right, dy, size, shown) in marks {
        if !shown {
            return Err(format!("the {n} head's chevron is out of sight"));
        }
        if (dx - dx0).abs() > 0.5 {
            return Err(format!("the {n} head's chevron is {dx} from its name, the {n0} head's {dx0}"));
        }
        if (right - c).abs() > 0.5 {
            return Err(format!("the {n} head's chevron centres {right} in from its right, the end column {c}"));
        }
        if dy.abs() > 0.5 {
            return Err(format!("the {n} head's chevron sits {dy} off its name's centre line"));
        }
        if (size - size0).abs() > 0.5 {
            return Err(format!("the {n} head's chevron is {size}, the {n0} head's {size0}"));
        }
    }
    Ok(())
}

/// Owner, Nov 29 23:58 ("you click that threads thing, and I don't see the arrow next, like the archive thing, archive
/// icon, so, like the arrow for actually minimizing it ... stuff like that's you know in a uniform yeah just make sure
/// we're following reason machines and how they're doing their sidebar"): Pilots, Channels, Threads and People each
/// fold from one chevron, drawn and placed alike: Reason's group actions (out of sight at rest, in on hover, at the
/// row's end), here in the rows' end column on the name's line; a folded head keeps its chevron in sight, pointing
/// right. Controls: at rest an open head shows none; a chevron 2 off, 2 lower, 2 bigger or out of sight fails.
#[gpui::test]
fn every_head_folds_from_one_chevron_in_one_place_and_a_folded_one_keeps_it(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    settle(cx);
    let threads = view.read_with(cx, |v, _| v.model.sections.iter().position(|s| s.title.as_ref() == nova_shell::sidebar::THREADS)).expect("a Threads section");
    let heads: Vec<(String, String, String)> = vec![
        ("pilots-head".into(), "pilots-title".into(), "sb-pilots-chevron".into()),
        ("section-0".into(), "section-title-0".into(), "sb-section-chevron-0".into()),
        (format!("section-{threads}"), format!("section-title-{threads}"), format!("sb-section-chevron-{threads}")),
        ("sb-direct".into(), "direct-title".into(), "sb-people-chevron".into()),
    ];
    let drawn = |cx: &mut VisualTestContext, sel: &str| cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).is_some();
    let b = |cx: &mut VisualTestContext, sel: &str| cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).unwrap_or_else(|| panic!("{sel} is not drawn"));
    let frame = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    let away = |cx: &mut VisualTestContext| {
        cx.simulate_mouse_move(point(px(700.), px(2.)), None, Modifiers::none());
        settle(cx);
        frame(cx);
    };
    let read = |cx: &mut VisualTestContext, (head, title, chevron): &(String, String, String), angle: &str| -> HeadChevron {
        let (h, name, c) = (b(cx, head), b(cx, title), b(cx, &format!("{chevron}:{angle}")));
        (head.clone(), f32::from(c.center().x - name.left()), f32::from(h.right() - c.center().x), f32::from(c.center().y - name.center().y), f32::from(c.size.width), drawn(cx, &format!("{chevron}:shown")))
    };
    let column = nova_shell::sidebar::end_c();
    away(cx);
    for (head, _, chevron) in &heads {
        assert!(!drawn(cx, &format!("{chevron}:shown")), "control: at rest the open {head} shows no chevron");
    }
    let mut open = Vec::new();
    for h in &heads {
        hover(cx, &h.0);
        frame(cx);
        open.push(read(cx, h, "90"));
    }
    one_chevron(&open, column).unwrap_or_else(|e| panic!("hovered, open: {e}"));
    for (head, _, _) in &heads {
        click(cx, head);
    }
    away(cx);
    let folded: Vec<HeadChevron> = heads.iter().map(|h| read(cx, h, "0")).collect();
    one_chevron(&folded, column).unwrap_or_else(|e| panic!("at rest, folded: {e}"));
    for (o, f) in open.iter().zip(&folded) {
        assert!((o.1 - f.1).abs() <= 0.5, "the {} head's chevron keeps its place as it folds: {} then {}", o.0, o.1, f.1);
    }
    for plant in 0..4 {
        let mut p = open.clone();
        match plant {
            0 => p[2].1 += 2.0,
            1 => p[1].3 += 2.0,
            2 => p[3].4 += 2.0,
            _ => p[0].5 = false,
        }
        assert!(one_chevron(&p, column).is_err(), "planted case {plant} must fail");
    }
}

/// A head's + as drawn: its head, its centre in from the head's right edge, its centre off the name's centre line, its
/// size, and whether the head's tools are in.
type HeadPlus = (String, f32, f32, f32, bool);

/// One + on every head: in with its head's tools, one distance in from its head's right edge, on its name's centre
/// line, one size.
fn one_plus(marks: &[HeadPlus]) -> Result<(), String> {
    let (n0, right0, _, size0, _) = &marks[0];
    for (n, right, dy, size, shown) in marks {
        if !shown {
            return Err(format!("the {n} head's + is out of sight"));
        }
        if (right - right0).abs() > 0.5 {
            return Err(format!("the {n} head's + centres {right} in from its right, the {n0} head's {right0}"));
        }
        if dy.abs() > 0.5 {
            return Err(format!("the {n} head's + sits {dy} off its name's centre line"));
        }
        if (size - size0).abs() > 0.5 {
            return Err(format!("the {n} head's + is {size}, the {n0} head's {size0}"));
        }
    }
    Ok(())
}

/// Owner, Nov 30 01:05 ("I see now the plus and like the dropdown for the arrow placement for threads. We should have
/// the same thing for channels, but these should be on hover and same thing for palettes [Pilots] as well. But once
/// again, on hover"): at rest no head draws its + or its chevron, save a folded head's chevron; hovered, Pilots,
/// Channels and Threads each bring one + and one chevron in, in the same slots and at one size, and People its
/// chevron. Controls: a + 2 off, 2 lower, 2 bigger or out of sight fails.
#[gpui::test]
fn pilots_channels_and_threads_rest_bare_and_hover_brings_one_plus_and_chevron(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    settle(cx);
    let threads = view.read_with(cx, |v, _| v.model.sections.iter().position(|s| s.title.as_ref() == nova_shell::sidebar::THREADS)).expect("a Threads section");
    let drawn = |cx: &mut VisualTestContext, sel: &str| cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).is_some();
    let b = |cx: &mut VisualTestContext, sel: &str| cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).unwrap_or_else(|| panic!("{sel} is not drawn"));
    let frame = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    let away = |cx: &mut VisualTestContext| {
        cx.simulate_mouse_move(point(px(700.), px(2.)), None, Modifiers::none());
        settle(cx);
        frame(cx);
    };
    // Each head: its box, its name, its tools' marker, its + and its chevron.
    let heads: Vec<[String; 5]> = vec![
        ["pilots-head".into(), "pilots-title".into(), "pilots-tools".into(), "sb-pilots-add".into(), "sb-pilots-chevron".into()],
        ["section-0".into(), "section-title-0".into(), "sb-section-tools-0".into(), "sb-channels-add".into(), "sb-section-chevron-0".into()],
        [format!("section-{threads}"), format!("section-title-{threads}"), format!("sb-section-tools-{threads}"), "sb-threads-add".into(), format!("sb-section-chevron-{threads}")],
    ];
    let people: [String; 5] = ["sb-direct".into(), "direct-title".into(), "direct-tools".into(), "sb-direct-add".into(), "sb-people-chevron".into()];
    away(cx);
    for h in heads.iter().chain([&people]) {
        assert!(drawn(cx, &format!("{}:rest", h[2])), "at rest the {} head draws no +", h[0]);
        assert!(!drawn(cx, &format!("{}:shown", h[4])), "at rest the open {} head draws no chevron", h[0]);
    }
    let (mut plus, mut chevrons) = (Vec::new(), Vec::new());
    for h in &heads {
        hover(cx, &h[0]);
        frame(cx);
        let (head, name, p, c) = (b(cx, &h[0]), b(cx, &h[1]), b(cx, &h[3]), b(cx, &format!("{}:90", h[4])));
        plus.push((h[0].clone(), f32::from(head.right() - p.center().x), f32::from(p.center().y - name.center().y), f32::from(p.size.width), drawn(cx, &format!("{}:shown", h[2]))));
        chevrons.push((h[0].clone(), f32::from(head.right() - c.center().x), drawn(cx, &format!("{}:shown", h[4]))));
    }
    one_plus(&plus).unwrap_or_else(|e| panic!("hovered: {e}"));
    for (n, right, shown) in &chevrons {
        assert!(*shown && (right - chevrons[0].1).abs() <= 0.5, "hovered, the {n} head's chevron is in, {right} in from its right (the first head's {})", chevrons[0].1);
    }
    hover(cx, &people[0]);
    frame(cx);
    assert!(drawn(cx, &format!("{}:shown", people[4])), "hovered, People's chevron comes in");
    // A folded head keeps its chevron at rest, and only its chevron.
    click(cx, "section-0");
    away(cx);
    assert!(drawn(cx, "sb-section-chevron-0:shown"), "a folded head keeps its chevron at rest");
    assert!(drawn(cx, "sb-section-tools-0:rest"), "and draws no + at rest");
    for plant in 0..4 {
        let mut p = plus.clone();
        match plant {
            0 => p[1].1 += 2.0,
            1 => p[2].2 += 2.0,
            2 => p[0].3 += 2.0,
            _ => p[2].4 = false,
        }
        assert!(one_plus(&p).is_err(), "planted case {plant} must fail");
    }
}

/// Owner, Nov 30 01:05 ("these should be on hover"), as Reason's group actions show on hover and while focus is within:
/// the head the keyboard holds (Tab put it there and its ring is drawn) brings its + and chevron in as a hovered head
/// does, and gives them up when Tab moves on. Control: before Tab reaches a head, it rests on its name.
#[gpui::test]
fn a_heads_tools_come_in_while_the_keyboard_holds_it(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    settle(cx);
    let threads = view.read_with(cx, |v, _| v.model.sections.iter().position(|s| s.title.as_ref() == nova_shell::sidebar::THREADS)).expect("a Threads section");
    let drawn = |cx: &mut VisualTestContext, sel: &str| cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).is_some();
    let frame = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    cx.simulate_mouse_move(point(px(700.), px(2.)), None, Modifiers::none());
    settle(cx);
    frame(cx);
    let heads = [("pilots-head".to_string(), "pilots-tools".to_string()), ("section-0".into(), "sb-section-tools-0".into()), (format!("section-{threads}"), format!("sb-section-tools-{threads}")), ("sb-direct".into(), "direct-tools".into())];
    for (ring, tools) in &heads {
        assert!(drawn(cx, &format!("{tools}:rest")), "control: before Tab reaches it the {ring} head rests on its name");
        let mut tabs = 0;
        while !drawn(cx, &format!("{ring}-focus-ring")) {
            tabs += 1;
            assert!(tabs < 200, "Tab never reached the {ring} head");
            cx.simulate_keystrokes("tab");
            frame(cx);
        }
        assert!(drawn(cx, &format!("{tools}:shown")), "the keyboard on the {ring} head brings its tools in");
        cx.simulate_keystrokes("tab");
        frame(cx);
        assert!(drawn(cx, &format!("{tools}:rest")), "Tab moves on and the {ring} head rests again");
    }
}

/// Owner ("Home, Search and New, the main nav, use the same darker primary colour, size and weight as the row
/// titles, not muted"; Reason's nav measures its titles' ink): every nav label reads in full ink, as a row title does.
#[gpui::test]
fn the_nav_reads_in_the_row_titles_ink(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    settle(cx);
    let n = view.read_with(cx, |v, _| v.model.nav.len());
    assert!(n >= 3, "New, Search and Home");
    for i in 0..n {
        assert!(cx.debug_bounds(Box::leak(format!("nav-ink-{i}:full").into_boxed_str())).is_some(), "nav {i} reads in full ink");
    }
}

/// New-thread plan slice 4: a thread names its computer only when it isn't this one. A coding thread pinned to Studio
/// says "Studio" first in its sidebar line and after its channel in the header; a thread made here names none.
#[gpui::test]
fn a_thread_on_another_computer_names_it_and_one_here_does_not(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_data::install(nova_data::testing::boot_temp("sidebar-computer"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let root = nova_data::testing::TestDir::new(format!("sidebar-computer-proj-{}", std::process::id()));
    let dir = root.join("login-app");
    std::fs::create_dir_all(&dir).unwrap();
    let key = "ab".repeat(32);
    let pilot: nova_data::sequence_core::teammates::Teammate =
        serde_json::from_value(serde_json::json!({ "id": "studio", "name": "Studio", "agent": "claude", "device": { "key": key, "name": "Studio" } })).unwrap();
    api.store.lock().unwrap().put_teammate(&pilot).unwrap();
    let project = Some(dir.to_string_lossy().into_owned());
    let there = api.create_thread_on("Fix login".into(), "claude".into(), None, project.clone(), None, Some(key)).unwrap();
    let here = api.create_thread_on("Tidy css".into(), "claude".into(), None, project, None, None).unwrap();
    for id in [there, here] {
        api.thread_set_topic(id, "code".into()).unwrap();
    }
    let (view, cx) = cx.add_window_view(|_, _| Nova::new(Route::NewThread, Chrome::Mac));
    cx.run_until_parked();
    let line = |id: i64, cx: &mut VisualTestContext| {
        let key = format!("t{id}");
        view.read_with(cx, |v, _| v.model.sections.iter().flat_map(|s| &s.channels).find(|c| c.key.as_ref() == key).and_then(|c| c.line.clone()))
    };
    let there_line = line(there, cx).expect("the pinned thread has a line");
    // Contract change: the computer and the rest of the line are parted by SEP, not a comma.
    assert!(there_line.starts_with(&format!("Studio{}", nova_kit::typeface::SEP)), "the computer leads: {there_line}");
    let here_line = line(here, cx).unwrap_or_default();
    assert!(!here_line.contains("Studio") && !here_line.contains("computer"), "this computer goes unnamed: {here_line}");
    let open = |id| crate::pages::surfaces::real::Real::open(api.clone(), id).unwrap();
    let header = |id| crate::pages::surfaces::frame::on_computer(&open(id).channel, open(id).computer.as_ref());
    assert_eq!(header(there).as_ref(), "login-app | Studio");
    assert_eq!(header(here).as_ref(), "login-app");
}

/// Audit r3 finding 18: a sample Pilot row's second line is whole at 1404 and 720. A real message still ends in "..." on
/// its one line (BRAND 16: the row is 48); the sample must not show that cut in every scene.
#[gpui::test]
fn the_sample_pilot_lines_are_whole_at_1404_and_720(cx: &mut TestAppContext) {
    let (_view, cx) = app(cx, Chrome::Mac);
    let pilots: Vec<_> = crate::fixtures::sample_sidebar().direct.into_iter().filter(|d| d.is_pilot()).collect();
    assert!(pilots.len() >= 3, "the sample has its Pilots");
    for width in [1404., 720.] {
        cx.simulate_resize(gpui::size(px(width), px(864.)));
        cx.run_until_parked();
        for d in &pilots {
            let key = d.key.to_string();
            let line = cx.debug_bounds(Box::leak(format!("sb-dm-latest-{key}").into_boxed_str())).unwrap_or_else(|| panic!("{key}: its second line is drawn"));
            let lead = cx.debug_bounds(Box::leak(format!("sb-pilot-needs-{key}").into_boxed_str())).or_else(|| cx.debug_bounds(Box::leak(format!("sb-pilot-failed-{key}").into_boxed_str())));
            let room = f32::from(line.size.width) - lead.map_or(0., |l| f32::from(l.size.width) + 6.);
            let whole = cx.update(|w, _| nova_kit::typeface::text_width(&d.second_line(), nova_kit::typeface::Role::CAPTION, w));
            assert!(whole <= room + 0.5, "{width}: {key}'s line \"{}\" ({whole}) fits its {room}", d.second_line());
        }
    }
}

/// Max (Nov 27 2026 walk, 05.png): "I'm not seeing the usage button at all in the bottom". It draws before any plan limit
/// has arrived, as a bare track, and still opens Usage.
#[gpui::test]
fn the_usage_ring_stays_when_no_limit_has_arrived(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    view.update(cx, |v, cx| {
        v.model.usage.clear();
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("sb-usage-ring").is_some(), "the bare track draws");
    click(cx, "sb-usage-btn");
    assert_eq!(open_id(cx).as_deref(), Some(crate::pages::foundations::usage_corner::POPOVER));
}

/// Max (Nov 27 2026 walk, 11.png): "The bottom left working doesn't shimmer nice". The count shimmers while work runs;
/// a thread that needs the person is plain signal text, never shimmering.
#[gpui::test]
fn the_working_count_shimmers_only_while_nothing_needs_the_person(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    let quiet = |v: &mut Nova, needs: bool| {
        v.model.sessions.clear();
        for ch in v.model.sections.iter_mut().flat_map(|s| &mut s.channels) {
            (ch.live, ch.needs) = (false, false);
        }
        for dm in &mut v.model.direct {
            (dm.live, dm.working) = (nova_kit::MarkState::Idle, false);
        }
        let first = v.model.direct.iter_mut().find(|d| matches!(d.who, nova_shell::sidebar::DmWho::Pilot(_))).expect("a Pilot DM");
        first.working = true;
        if needs {
            first.live = nova_kit::MarkState::Waiting;
        }
    };
    view.update(cx, |v, cx| {
        quiet(v, false);
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("sb-working-shimmer").is_some(), "1 working shimmers");
    assert!(cx.debug_bounds("sb-working-words").is_some());
    view.update(cx, |v, cx| {
        quiet(v, true);
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("sb-working-words").is_some() && cx.debug_bounds("sb-working-shimmer").is_none(), "needs you does not shimmer");
}

/// Max (Nov 27 2026 walk, 12.png): "Gonna pin it when I pin it gets smaller for some reason." A pinned Pilot and a
/// pinned coding thread keep their own row's height, face and second line.
#[gpui::test]
fn a_pinned_row_keeps_its_full_size(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    cx.simulate_resize(gpui::size(px(1404.), px(1400.)));
    view.update(cx, |v, cx| {
        (v.model.show_marks, v.model.small_pilots) = (true, false);
        cx.notify();
    });
    cx.run_until_parked();
    let size = |cx: &mut VisualTestContext, s: String| cx.debug_bounds(Box::leak(s.clone().into_boxed_str())).unwrap_or_else(|| panic!("{s} is drawn")).size;
    let (pilot, thread) = view.read_with(cx, |v, _| {
        let m = &v.model;
        let pilot = m.direct.iter().find(|d| d.is_pilot()).expect("a Pilot").key.clone();
        let thread = m.sections.iter().flat_map(|s| &s.channels).find(|c| c.kind.is_code() && m.row_h(c, nova_shell::sidebar::ROW_H) == nova_shell::sidebar::TWO_LINE_H).expect("a two-line thread").key.clone();
        (pilot, thread)
    });
    let face = size(cx, format!("sb-bot-mark-{pilot}"));
    let row = size(cx, format!("sb-row-{thread}"));
    view.update(cx, |v, cx| {
        v.model.pinned = vec![Route::Dm(pilot.clone()), Route::Channel(thread.clone())];
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(size(cx, format!("sb-bot-mark-{pilot}")), face, "the Pilot keeps its face");
    assert_eq!(f32::from(size(cx, "pinned-0".into()).height), nova_shell::sidebar::BOT_ROW_H, "and its two-line height");
    assert!(cx.debug_bounds(Box::leak(format!("sb-dm-latest-{pilot}").into_boxed_str())).is_some(), "and its second line");
    assert_eq!(size(cx, "pinned-1".into()).height, row.height, "the thread keeps its height");
    assert!(cx.debug_bounds(Box::leak(format!("sb-session-line-{thread}").into_boxed_str())).is_some(), "and its second line");
}

/// Walk Nov 27 1255 (S3, 14 vs 15 and 17): typing in a thread kept a draft and the row's `#` or chat glyph turned into a
/// small pencil, which read as rename. A row's glyph is its kind whatever the composer holds; the kept draft is a quiet
/// pencil where the row's state trails, right of the name.
#[gpui::test]
fn a_rows_glyph_stays_its_kind_while_a_draft_is_kept(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    view.update(cx, |v, cx| {
        for ch in v.model.sections.iter_mut().flat_map(|s| &mut s.channels) {
            if matches!(ch.key.as_ref(), "site-launch" | "launch-email") {
                ch.draft = true;
                ch.live = false;
            }
        }
        cx.notify();
    });
    cx.run_until_parked();
    for key in ["site-launch", "launch-email"] {
        // A channel's glyph leads its row; a thread's kind is the first glyph of its meta line (Nov 27 23:32 rows).
        let glyph = cx.debug_bounds(Box::leak(format!("sb-hash-{key}").into_boxed_str())).or_else(|| cx.debug_bounds(Box::leak(format!("sb-meta-place-{key}").into_boxed_str()))).unwrap_or_else(|| panic!("{key}: keeps its kind glyph"));
        let draft = cx.debug_bounds(Box::leak(format!("sb-draft-{key}").into_boxed_str())).unwrap_or_else(|| panic!("{key}: the draft shows"));
        let row = cx.debug_bounds(Box::leak(format!("sb-row-{key}").into_boxed_str())).expect("the row");
        assert!(draft.left() > row.center().x && draft.left() > glyph.right(), "{key}: the pencil trails, the glyph leads: {glyph:?} {draft:?}");
    }
}

/// Orchestrator relay of the owner's Nov 27 23:32 call (Reason's sidebar): "Search becomes a row under New". The head
/// keeps no magnifier; Search is the nav's second row, on the same edges and pitch, and it opens search.
#[gpui::test]
fn search_is_a_nav_row_under_new(cx: &mut TestAppContext) {
    for chrome in [Chrome::Mac, Chrome::Win] {
        let (_view, cx) = app(cx, chrome);
        assert!(cx.debug_bounds("sb-search").is_none(), "{chrome:?}: no search glyph in the head");
        let (new, search, home) = (cx.debug_bounds("nav-slot-0").unwrap(), cx.debug_bounds("nav-slot-1").expect("a second nav row"), cx.debug_bounds("nav-slot-2").expect("Home, third"));
        assert_eq!((search.top(), home.top()), (new.bottom(), search.bottom()), "{chrome:?}: one pitch, New, Search, Home");
        let (g0, g1) = (cx.debug_bounds("sb-glyph-nav-0").unwrap(), cx.debug_bounds("sb-glyph-nav-1").unwrap());
        let (l0, l1) = (cx.debug_bounds("nav-0-label").unwrap(), cx.debug_bounds("nav-1-label").unwrap());
        assert_eq!((g1.left(), l1.left()), (g0.left(), l0.left()), "{chrome:?}: the same two edges as New");
        // Contract change (walk r6 gap 25, owner: no key hints at rest, as Reason's sidebar; the hint shows on hover):
        // at rest Search draws no key, as New draws none.
        assert_eq!((cx.debug_bounds("sb-count-nav-0"), cx.debug_bounds("sb-count-nav-1")), (None, None), "{chrome:?}: no key at rest, as New");
        click(cx, "nav-slot-1");
        assert_eq!(open_id(cx).as_deref(), Some(super::palette::ID), "{chrome:?}: the row opens search");
        cx.update(|w, cx| overlays::close(w, cx));
    }
}

/// Owner, Nov 27 23:32 (after Reason's sidebar): "super consistent ... it's pinned left and it shows really clean. We
/// don't have these like fat icons". Every row with a leading glyph or mark puts its text on one edge, the nav
/// labels' (kit `units::nav::label_x`); glyphs, section names and a thread's title share the lead edge before it.
#[gpui::test]
fn every_sidebar_row_reads_on_two_edges(cx: &mut TestAppContext) {
    let (_view, cx) = app(cx, Chrome::Mac);
    settle(cx);
    let b = |cx: &mut VisualTestContext, s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is not drawn"));
    let text = b(cx, "nav-0-label").left();
    // Contract change (walk-r2 lane L, owner Nov 28: Reason's rows show recent activity under their sections): a channel's name is a two-line row's title, on the lead edge with the threads' titles.
    // Contract change (walk 23:21: "Make the Pilot face fill the two-line row (about 32 px at Default text)"): a Pilot's
    // name starts one icon gap after its face, past the text edge (was on it beside a 28 box).
    for (s, k) in [("dm-name-0", "sb-dm-0"), ("dm-name-1", "sb-dm-1")] {
        let row = b(cx, Box::leak(k.to_string().into_boxed_str()));
        // Contract change, walk r5 (owner, Nov 29, 02.png): the face box is the sidebar's Pilot face (40), so the name starts after it.
        let face = (row.left() + px(nova_shell::sidebar::BOT_MARK_X + nova_shell::sidebar::pilot_face(nova_shell::sidebar::BOT_ROW_H) + nova_kit::units::nav::ICON_GAP));
        assert!((b(cx, s).left() - face).abs() < px(0.6) && b(cx, s).left() >= text, "{s} starts one gap after its face {face:?}: {:?}", b(cx, s));
    }
    let lead = b(cx, "sb-glyph-nav-0").left();
    // Contract change (owner, Nov 28 20:49: a two-line channel's "#" sits "beside the name"): the channel's glyph is
    // what starts on the lead edge, its name right after it.
    for s in ["pilots-title", "section-title-0", "section-title-1", "ch-signup-form-label", "ch-launch-email-label", "sb-meta-place-site-launch"] {
        assert!((b(cx, s).left() - lead).abs() < px(0.6), "{s} starts on the lead edge {lead:?}: {:?}", b(cx, s));
    }
    assert!(b(cx, "ch-site-launch-label").left() > b(cx, "sb-meta-place-site-launch").right(), "a channel's name follows its glyph");
    // Reason's avatar size: a Pilot's mark is no wider than the gap from the lead edge to the text edge.
    let mark = cx.debug_bounds("sb-bot-mark-lead").or_else(|| cx.debug_bounds("sb-bot-mark-Lead")).expect("Lead's mark");
    // Contract change (walk 23:21, the 32 face): the mark ends an icon gap before its own name (was: a 28 mark ending a
    // 4 step before the text edge).
    let name = b(cx, "dm-name-0");
    assert!(mark.right() + px(nova_kit::units::nav::ICON_GAP) <= name.left() + px(0.5), "the mark ends a gap before its name: {mark:?} {name:?}");
}

/// Owner, Nov 27 23:32: Reason's sessions have no leading icon; under the title, a line of small glyphs and quiet words:
/// where it runs, then the pull request's state, then the changes. Only what the store has is drawn.
#[gpui::test]
fn a_thread_row_is_its_title_over_a_meta_line(cx: &mut TestAppContext) {
    let (_view, cx) = app(cx, Chrome::Mac);
    settle(cx);
    let b = |cx: &mut VisualTestContext, s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is not drawn"));
    assert!(cx.debug_bounds("thread-row-lead").is_none() && cx.debug_bounds("sb-tile-signup-form").is_none(), "no leading tile or glyph");
    // Signup form: a coding thread here, on a branch with changes: the place, the branch, then the count.
    let (place, branch, count) = (b(cx, "sb-meta-place-signup-form"), b(cx, "sb-code-live"), b(cx, "sb-code-count"));
    assert!(place.right() <= branch.left() && branch.right() <= count.left(), "place, branch, changes: {place:?} {branch:?} {count:?}");
    assert!((place.left() - b(cx, "ch-signup-form-label").left()).abs() < px(0.6), "the meta line starts under the title");
    // Release checklist: a cloud thread whose PR is ready: the place, then the PR glyph, then its words.
    let (place, pr) = (b(cx, "sb-meta-place-release-checklist"), b(cx, "sb-status-git-pull-request-release-checklist"));
    assert!(place.right() <= pr.left(), "place, then the PR: {place:?} {pr:?}");
    // Launch email: a chat with no branch, PR or changes: no status glyph and no count on its line.
    assert!(cx.debug_bounds("sb-status-git-branch-launch-email").is_none(), "nothing without data");
}

/// Owner, Nov 28 walk r3 ("channels must be easy to manage", Slack's): a channel's own menu renames, mutes (the row
/// reads quieter and loses its unread dot), moves up and down (kept in the layout) and archives; the row's quiet
/// "..." opens the same menu, and the Channels head offers New channel.
#[gpui::test]
fn a_channel_menu_renames_mutes_moves_and_archives(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    let names = |view: &gpui::Entity<Nova>, cx: &mut VisualTestContext| sections(view, cx)[0].1.clone();
    right_click(cx, "ch-launch-film-label");
    assert_eq!(open_id(cx).as_deref(), Some(THREAD_MENU));
    // Contract change (102h): "Copy channel ID" was a machine's word; a channel offers Copy link.
    for item in ["rename", "mute", "read", "pin", "up", "down", "move", "copy-link", "archive", "delete"] {
        assert!(cx.debug_bounds(Box::leak(format!("sidebar-thread-menu-{item}").into_boxed_str())).is_some(), "a channel offers {item}");
    }
    for item in ["settle", "fork", "copy-id"] {
        assert!(cx.debug_bounds(Box::leak(format!("sidebar-thread-menu-{item}").into_boxed_str())).is_none(), "a thread's {item} is not a channel's");
    }
    // Mute: no unread dot and no weight; Unmute brings them back.
    assert!(cx.debug_bounds("sb-unread-dot-launch-film").is_some() || cx.debug_bounds("sb-mention-launch-film").is_some(), "control: launch-film is unread");
    cx.simulate_keystrokes("escape");
    settle(cx);
    view.update(cx, |v, cx| {
        v.model.sections[0].channels[1].mentions = None;
        cx.notify();
    });
    // The app redraws a notified window on its next frame; the test platform draws only when asked (the menu's
    // keyboard ring used to ask, by animating), so the frame after the change is drawn here.
    cx.update(|w, cx| w.draw(cx).clear(cx));
    at(cx, "ch-launch-film-label");
    assert!(cx.debug_bounds("sb-unread-dot-launch-film").is_some(), "control: an unread channel wears the dot");
    right_click(cx, "ch-launch-film-label");
    click(cx, "sidebar-thread-menu-mute");
    assert!(view.read_with(cx, |v, _| v.model.sections[0].channels[1].muted), "muted");
    assert!(cx.debug_bounds("sb-unread-dot-launch-film").is_none(), "a muted channel wears no unread dot");
    settle(cx);
    right_click(cx, "ch-launch-film-label");
    assert!(cx.debug_bounds("sidebar-thread-menu-mute").is_some());
    click(cx, "sidebar-thread-menu-mute");
    assert!(!view.read_with(cx, |v, _| v.model.sections[0].channels[1].muted), "unmuted");
    settle(cx);

    // Move up and down: the first row offers no Move up, the order changes and the layout keeps it.
    right_click(cx, "ch-site-launch-label");
    assert!(cx.debug_bounds("sidebar-thread-menu-up").is_none(), "the first channel has nowhere up to go");
    click(cx, "sidebar-thread-menu-down");
    assert_eq!(names(&view, cx), ["launch-film", "site-launch", "factory-rules", "release-notes"]);
    settle(cx);
    right_click(cx, "ch-release-notes-label");
    assert!(cx.debug_bounds("sidebar-thread-menu-down").is_none(), "the last channel has nowhere down to go");
    click(cx, "sidebar-thread-menu-up");
    assert_eq!(names(&view, cx), ["launch-film", "site-launch", "release-notes", "factory-rules"]);
    let saved = cx.update(|_, cx| cx.global::<Held>().0.clone());
    let mut fresh = crate::fixtures::sidebar();
    lay(&saved, &mut fresh);
    assert_eq!(fresh.sections[0].channels.iter().map(|c| c.name.to_string()).collect::<Vec<_>>(), ["launch-film", "site-launch", "release-notes", "factory-rules"], "a rebuild keeps the order");
    settle(cx);

    // Rename.
    right_click(cx, "ch-factory-rules-label");
    click(cx, "sidebar-thread-menu-rename");
    assert_eq!(open_id(cx).as_deref(), Some("sidebar-rename"));
    cx.simulate_input("-v2");
    cx.simulate_keystrokes("enter");
    assert_eq!(names(&view, cx)[3], "factory-rules-v2");
    settle(cx);

    // The quiet "..." fades in with the row's hover and opens the row's menu.
    let row = at(cx, "sb-row-site-launch");
    cx.simulate_mouse_move(row, None, Modifiers::none());
    cx.run_until_parked();
    std::thread::sleep(std::time::Duration::from_millis(250));
    click(cx, "sb-more-site-launch");
    assert_eq!(open_id(cx).as_deref(), Some(THREAD_MENU), "the ... opens the channel's menu");
    assert_eq!(view.read_with(cx, |v, _| v.route.clone()), Route::NewThread, "and does not open the channel");
    click(cx, "sidebar-thread-menu-archive");
    assert_eq!(names(&view, cx), ["launch-film", "release-notes", "factory-rules-v2"], "archived");
    settle(cx);

    // The Channels head's menu starts a channel.
    right_click(cx, "section-title-0");
    assert!(cx.debug_bounds("sidebar-section-menu-new-channel").is_some(), "the Channels head offers New channel");
}

/// Contract change (owner, Nov 29: "Threads should be [above] people and people should be at the bottom"; from Nov 28
/// walk r3 People sat above Threads): the sidebar reads Pilots, Channels, Threads, People, drawn so, People last;
/// dragging People above Threads places it there and a rebuild keeps it, and dragging it back to the end keeps that.
#[gpui::test]
fn people_sit_last_and_a_drag_places_them(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    view.update(cx, |v, cx| {
        v.canvas = Some(gpui::size(px(nova_kit::units::WINDOW_W), px(1240.)));
        cx.notify();
    });
    settle(cx);
    assert_eq!(view.read_with(cx, |v, _| v.model.blocks()), [Some(0), Some(1), None], "Channels, Threads, People");
    let heads = ["pilots-title", "section-title-0", "section-title-1", "direct-title"];
    let ys: Vec<f32> = heads.iter().map(|h| f32::from(at(cx, h).y)).collect();
    assert!(ys.windows(2).all(|w| w[0] < w[1]), "drawn Pilots, Channels, Threads, People: {ys:?}");
    drag(cx, "direct-title", "section-title-1");
    assert_eq!(view.read_with(cx, |v, _| v.model.blocks()), [Some(0), None, Some(1)], "dragged above Threads");
    assert!(at(cx, "direct-title").y < at(cx, "section-title-1").y, "drawn so");
    let saved = cx.update(|_, cx| cx.global::<Held>().0.clone());
    let mut fresh = crate::fixtures::sidebar();
    lay(&saved, &mut fresh);
    assert_eq!(fresh.blocks(), [Some(0), None, Some(1)], "a People placed above Threads stays there after a rebuild");
    drag(cx, "section-title-1", "direct-title");
    assert_eq!(view.read_with(cx, |v, _| v.model.blocks()), [Some(0), Some(1), None], "dragged back to the end");
    let saved = cx.update(|_, cx| cx.global::<Held>().0.clone());
    let mut fresh = crate::fixtures::sidebar();
    lay(&saved, &mut fresh);
    assert_eq!(fresh.blocks(), [Some(0), Some(1), None], "and kept last");
}

/// Contract change (Max, Nov 30: "one small ring per signed-in provider, each ring around that provider's kit mark. Up
/// to 3 rings, then +N, ordered nearest-to-limit first. No numbers by default. A ring at 90% or more turns to the
/// warning tone, and only that provider's percent shows beside it"; was the plan with the least left in words, "Codex
/// 38%"). The sample signs in Claude (71% of its session used), Codex (33%), Cursor (no window) and Antigravity (100% of
/// its Gemini week): Antigravity, Claude and Codex draw in that order, Cursor is "+1", and only Antigravity has a number.
/// A new set of providers redraws the rings.
#[gpui::test]
fn the_pill_draws_a_ring_per_provider_nearest_the_limit_first(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    let btn = cx.debug_bounds("sb-usage-btn").unwrap();
    let ring = |cx: &mut VisualTestContext, logo: &str| {
        let sel: &'static str = Box::leak(format!("sb-usage-mark-{logo}").into_boxed_str());
        cx.debug_bounds(sel)
    };
    let (ag, claude, codex) = (ring(cx, "antigravity").expect("Antigravity"), ring(cx, "claude").expect("Claude"), ring(cx, "codex").expect("Codex"));
    assert!(ag.left() < claude.left() && claude.left() < codex.left(), "nearest the limit first: {ag:?} {claude:?} {codex:?}");
    assert!(ring(cx, "cursor").is_none(), "the fourth is counted, not drawn");
    let more = cx.debug_bounds("sb-usage-more:+1").expect("+1 for Cursor");
    assert!(more.left() > codex.right() && more.right() <= btn.right(), "+N closes the pill: {more:?} {btn:?}");
    let pct = cx.debug_bounds("sb-usage-pct-antigravity:100%").expect("Antigravity's percent, at 100%");
    assert!(pct.left() > ag.right() && pct.right() < claude.left(), "beside its ring: {pct:?} {ag:?} {claude:?}");
    let shown: Vec<String> = cx.debug_selectors().into_iter().map(|(s, _)| s).filter(|s| s.starts_with("sb-usage-pct-")).collect();
    assert_eq!(shown, ["sb-usage-pct-antigravity:100%"], "no other number: Claude's 71% and Codex's 33% stay rings");
    assert!(cx.debug_bounds("sb-usage-tone-antigravity:warn").is_some() && cx.debug_bounds("sb-usage-tone-claude:ink").is_some() && cx.debug_bounds("sb-usage-tone-codex:ink").is_some(), "only the ring at 90% or more warns");
    let mark = |logo: &str, used: Option<f32>| nova_shell::UsageMark { logo: logo.into(), name: logo.into(), used };
    view.update(cx, |v, cx| {
        v.model.usage = vec![mark("codex", Some(0.92)), mark("claude", Some(0.2))];
        cx.notify();
    });
    cx.run_until_parked();
    cx.update(|w, cx| w.draw(cx).clear(cx));
    let (codex, claude) = (ring(cx, "codex").expect("Codex"), ring(cx, "claude").expect("Claude"));
    assert!(codex.left() < claude.left(), "Codex at 92% goes first");
    assert!(ring(cx, "antigravity").is_none() && ring(cx, "cursor").is_none(), "the rings follow the signed-in providers");
    assert!(cx.debug_selectors().iter().all(|(s, _)| !s.starts_with("sb-usage-more:")), "two providers: no +N");
    assert!(cx.debug_bounds("sb-usage-pct-codex:92%").is_some() && cx.debug_bounds("sb-usage-tone-codex:warn").is_some());
}

/// Every nav row's key hint drawn now (`sb-count-nav-{i}`), by the rows of the model. The window draws as the display
/// link draws it: the animation frames a fade asked for run first, so a fade that has run out is drawn landed.
fn hints_drawn(view: &gpui::Entity<Nova>, cx: &mut VisualTestContext) -> Vec<usize> {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|w, cx| {
            w.simulate_next_frame(cx);
            w.draw(cx).clear(cx);
        });
    }
    let n = view.read_with(cx, |v, _| v.model.nav.len());
    (0..n).filter(|i| cx.debug_bounds(Box::leak(format!("sb-count-nav-{i}").into_boxed_str())).is_some()).collect()
}

/// Moves the pointer onto nav row `i` and lets its hover land.
fn hover_nav(cx: &mut VisualTestContext, i: usize) {
    let row = cx.debug_bounds(Box::leak(format!("nav-slot-{i}").into_boxed_str())).unwrap_or_else(|| panic!("nav row {i}"));
    cx.simulate_mouse_move(row.center(), None, Modifiers::none());
    cx.run_until_parked();
    cx.update(|w, cx| w.draw(cx).clear(cx));
    cx.simulate_mouse_move(row.center() + point(px(1.), px(0.)), None, Modifiers::none());
    nova_kit::motion::run_out();
}

/// Walk r6, gap 25 (Reason's sidebar, `01-session.jpg` and `12-session-hover.jpg`, shows no key hints): at rest no
/// sidebar row draws a key hint, in either chrome. Every nav row of the model is read, the keyed ones among them.
/// Control: hovered, New draws its key, so the read finds a hint that is drawn.
#[gpui::test]
fn no_sidebar_row_draws_a_key_hint_at_rest(cx: &mut TestAppContext) {
    for chrome in [Chrome::Mac, Chrome::Win] {
        let (view, cx) = app(cx, chrome);
        cx.simulate_mouse_move(point(px(900.), px(500.)), None, Modifiers::none());
        nova_kit::motion::run_out();
        let metas: Vec<Option<String>> = view.read_with(cx, |v, _| v.model.nav.iter().map(|n| n.meta.as_ref().map(|m| m.to_string())).collect());
        let keyed = metas.iter().filter(|m| m.as_ref().is_some_and(|m| m.parse::<u32>().is_err())).count();
        assert!(keyed >= 2, "{chrome:?}: the sample's nav carries its keys (New, Search): {metas:?}");
        assert_eq!(hints_drawn(&view, cx), Vec::<usize>::new(), "{chrome:?}: no nav row draws its key at rest: {metas:?}");
        hover_nav(cx, 0);
        assert_eq!(hints_drawn(&view, cx), vec![0], "{chrome:?}: control: hovered, New and only New draws its key");
    }
}

/// Walk r6, gap 25: a nav row's key comes in while the row is hovered or holds the keyboard, and nothing in the row
/// moves for it: its glyph and its label keep their x, and the key ends inside the row past the label. The row's
/// tooltip names the key. Controls: at rest the key is not drawn, and it goes once the pointer leaves.
#[gpui::test]
fn a_hovered_or_focused_nav_row_shows_its_key_and_nothing_in_it_moves(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    let b = |cx: &mut VisualTestContext, s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is not drawn"));
    let key: String = view.read_with(cx, |v, _| v.model.nav[0].meta.clone().expect("New carries its key").to_string());
    cx.simulate_mouse_move(point(px(900.), px(500.)), None, Modifiers::none());
    nova_kit::motion::run_out();
    assert_eq!(hints_drawn(&view, cx), Vec::<usize>::new(), "control: at rest New shows no key");
    let (glyph, label, row) = (b(cx, "sb-glyph-nav-0"), b(cx, "nav-0-label"), b(cx, "nav-slot-0"));
    hover_nav(cx, 0);
    assert_eq!(hints_drawn(&view, cx), vec![0], "hovered, New draws its key");
    let hint = b(cx, "sb-count-nav-0");
    assert_eq!((b(cx, "sb-glyph-nav-0").left(), b(cx, "nav-0-label").left(), b(cx, "nav-0-label").size.width), (glyph.left(), label.left(), label.size.width), "the glyph and the label keep their place");
    assert!(hint.left() > label.right() && hint.right() <= row.right() && hint.top() >= row.top() && hint.bottom() <= row.bottom(), "the key sits in the row past its label: {hint:?} {row:?}");
    // GPUI shows a tooltip after its delay, on its own clock.
    cx.executor().advance_clock(std::time::Duration::from_millis(1500));
    cx.run_until_parked();
    cx.update(|w, cx| w.draw(cx).clear(cx));
    let tip: &'static str = Box::leak(format!("tooltip-New{}{key}", nova_kit::typeface::SEP).into_boxed_str());
    assert!(cx.debug_bounds(tip).is_some(), "the tooltip names the key: {tip}");
    // The pointer leaves: the key goes.
    cx.simulate_mouse_move(point(px(900.), px(500.)), None, Modifiers::none());
    nova_kit::motion::run_out();
    assert_eq!(hints_drawn(&view, cx), Vec::<usize>::new(), "the pointer gone, the key goes");
    // The keyboard: Tab onto New brings its key in as the pointer does.
    let mut tabs = 0;
    while cx.debug_bounds("nav-0-focus-ring").is_none() {
        tabs += 1;
        assert!(tabs < 200, "Tab never reached New");
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    }
    nova_kit::motion::run_out();
    assert_eq!(hints_drawn(&view, cx), vec![0], "the keyboard on New brings its key in");
    assert_eq!((b(cx, "sb-glyph-nav-0").left(), b(cx, "nav-0-label").left()), (glyph.left(), label.left()), "focused, nothing moves either");
}

/// The ink painted on nav row `i` past the end of its label (the strongest glyph alpha there, 0 for none): where a key
/// hint draws. Home's light is a dot, not a glyph, so it is not read here.
#[cfg(target_os = "macos")]
fn ink_after_label(cx: &mut VisualTestContext, i: usize) -> f32 {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|w, cx| {
            w.simulate_next_frame(cx);
            w.draw(cx).clear(cx);
        });
    }
    let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    let row = cx.debug_bounds(sel(format!("nav-slot-{i}"))).unwrap_or_else(|| panic!("nav row {i} is drawn"));
    let label = cx.debug_bounds(sel(format!("nav-{i}-label"))).unwrap_or_else(|| panic!("nav row {i}'s label is drawn"));
    let scale = cx.update(|w, _| w.scale_factor());
    cx.update(|w, _| w.painted_glyph_bounds())
        .into_iter()
        .filter(|(b, _)| {
            let (x, y) = ((b.origin.x.0 + b.size.width.0 / 2.0) / scale, (b.origin.y.0 + b.size.height.0 / 2.0) / scale);
            x > f32::from(label.right()) + 1.0 && x < f32::from(row.right()) && y > f32::from(row.top()) && y < f32::from(row.bottom())
        })
        .map(|(_, ink)| ink.a)
        .fold(0.0, f32::max)
}

/// Walk r6, gap 25, on the Mac's text system so glyphs paint: at rest no nav row paints ink after its label; hovered,
/// New's key fades in on the kit's hover motion (part drawn 40 ms into its 120, whole once it lands). Control: the
/// labels themselves paint ink, so the read sees glyphs.
#[cfg(target_os = "macos")]
#[test]
fn at_rest_no_nav_row_paints_a_key_and_a_hovered_ones_fades_in() {
    let mut tcx = gpui::TestAppContext::build_with_text_system(gpui::TestDispatcher::new(0), None, std::sync::Arc::new(gpui_apple::AppleTextSystem::new()));
    tcx.update(nova_kit::typeface::register);
    let t0 = std::time::Instant::now();
    nova_kit::motion::set_virtual_now(Some(t0));
    let at_ms = |ms: u64| nova_kit::motion::set_virtual_now(Some(t0 + std::time::Duration::from_millis(ms)));
    let (view, cx) = app(&mut tcx, Chrome::Mac);
    cx.simulate_mouse_move(point(px(900.), px(500.)), None, Modifiers::none());
    cx.run_until_parked();
    cx.update(|w, cx| w.draw(cx).clear(cx));
    let glyphs = cx.update(|w, _| w.painted_glyph_bounds()).len();
    assert!(glyphs > 20, "control: the Mac's text system paints the sidebar's words ({glyphs} glyphs)");
    let n = view.read_with(cx, |v, _| v.model.nav.len());
    for i in 0..n {
        assert_eq!(ink_after_label(cx, i), 0.0, "nav {i} paints nothing after its label at rest");
    }
    let row = cx.debug_bounds("nav-slot-0").expect("New");
    at_ms(100);
    cx.simulate_mouse_move(row.center(), None, Modifiers::none());
    cx.run_until_parked();
    cx.update(|w, cx| w.draw(cx).clear(cx));
    cx.simulate_mouse_move(row.center() + point(px(1.), px(0.)), None, Modifiers::none());
    at_ms(140);
    let part = ink_after_label(cx, 0);
    at_ms(1000);
    let full = ink_after_label(cx, 0);
    nova_kit::motion::set_virtual_now(None);
    assert!(full > 0.5, "hovered, New paints its key after its label: {full}");
    assert!(part > 0.0 && part < full * 0.9, "the key fades in on the kit's motion: {part} of {full} 40 ms in");
}

/// Walk r6, gap 25: the hovered-New scene (`i-nav-hover`) points at New, so its shot shows the key the row draws on
/// hover. Control: before the pointer comes, the scene draws no key.
#[gpui::test]
fn the_nav_hover_scene_points_at_new(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let (view, cx) = cx.add_window_view(|_, _| Nova::new(Route::Foundation("i-nav-hover"), Chrome::Mac));
    cx.simulate_mouse_move(point(px(900.), px(500.)), None, Modifiers::none());
    assert_eq!(hints_drawn(&view, cx), Vec::<usize>::new(), "control: no key before the pointer comes");
    let (x, y) = super::stages::hover("i-nav-hover").expect("the scene names its pointer");
    let z = nova_kit::units::zoom();
    let p = point(px(x * z), px(y * z));
    assert!(cx.debug_bounds("nav-slot-0").expect("New").contains(&p), "the pointer is on New: {p:?}");
    cx.simulate_mouse_move(p, None, Modifiers::none());
    cx.run_until_parked();
    cx.update(|w, cx| w.draw(cx).clear(cx));
    cx.simulate_mouse_move(p + point(px(1.), px(0.)), None, Modifiers::none());
    nova_kit::motion::run_out();
    assert_eq!(hints_drawn(&view, cx), vec![0], "the scene shows New's key");
}

/// With the pointer resting on a thread row's settle check, the check stays drawn frame after frame, at 2x and at the
/// 1.25x and 1.5x common on Windows. Twelve frames 50 ms apart outlast the row's 150 ms leave-fade, so a check (or a
/// "...") that took the row's hover away from it would fade out and come back inside the window. Control: off the row
/// the check goes.
#[gpui::test]
fn a_settle_check_under_the_pointer_holds_still_at_every_scale(cx: &mut TestAppContext) {
    let (_view, cx) = app(cx, Chrome::Mac);
    let drawn = |cx: &mut VisualTestContext, sel: &str| cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).is_some();
    for scale in [2.0_f32, 1.25, 1.5] {
        cx.simulate_scale_factor_change(scale);
        cx.simulate_mouse_move(point(px(700.), px(2.)), None, Modifiers::none());
        settle(cx);
        hover(cx, "sb-row-signup-form");
        let check = at(cx, "sb-settle-signup-form");
        cx.simulate_mouse_move(check, None, Modifiers::none());
        cx.run_until_parked();
        let mut seen = Vec::new();
        for _ in 0..12 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            cx.update(|w, cx| w.simulate_next_frame(cx));
            cx.run_until_parked();
            seen.push(drawn(cx, "sb-settle-signup-form:shown"));
        }
        assert!(seen.iter().all(|s| *s), "{scale}x: the check under the pointer stays drawn every frame: {seen:?}");
        // The row's "..." is the same kind of control and stays the same way.
        let more = at(cx, "sb-more-signup-form");
        cx.simulate_mouse_move(more, None, Modifiers::none());
        cx.run_until_parked();
        let mut seen = Vec::new();
        for _ in 0..12 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            cx.update(|w, cx| w.simulate_next_frame(cx));
            cx.run_until_parked();
            seen.push(drawn(cx, "sb-more-signup-form:shown"));
        }
        assert!(seen.iter().all(|s| *s), "{scale}x: the ... under the pointer stays drawn every frame: {seen:?}");
        cx.simulate_mouse_move(point(px(700.), px(2.)), None, Modifiers::none());
        settle(cx);
        cx.update(|w, cx| w.simulate_next_frame(cx));
        assert!(!drawn(cx, "sb-settle-signup-form:shown"), "{scale}x control: off the row the check goes");
    }
}

/// A coding thread's line keeps its leading parts whole (the folder it works in, the computer) and lets only its last
/// part give way: a long reply after the folder ellipsizes the reply, never the folder, and the two stand a clear gap
/// apart. Control: the reply is cut.
#[gpui::test]
fn a_code_lines_folder_stays_whole_beside_a_long_reply(cx: &mut TestAppContext) {
    let (view, cx) = app(cx, Chrome::Mac);
    let sep = nova_kit::typeface::SEP;
    view.update(cx, |v, cx| {
        let row = v.model.sections.iter_mut().flat_map(|s| s.channels.iter_mut()).find(|c| c.key.as_ref() == "release-checklist").expect("the sample's cloud thread");
        row.line = Some(format!("landing-site{sep}Moved the header logo left and tightened the landing grid's gutters").into());
        cx.notify();
    });
    settle(cx);
    cx.update(|w, cx| w.draw(cx).clear(cx));
    let line = cx.debug_bounds("sb-session-line-release-checklist").expect("its second line");
    let parts: Vec<gpui::Bounds<Pixels>> = cx.debug_selectors_visible().into_iter().filter(|(n, b)| n.to_string() == "sb-code-branch" && line.contains(&b.center())).map(|(_, b)| b).collect();
    assert_eq!(parts.len(), 2, "the folder and the reply: {parts:?}");
    let whole = cx.update(|w, _| nova_kit::typeface::text_width("landing-site", nova_shell::sidebar::SUBLINE, w));
    assert!(f32::from(parts[0].size.width) + 0.5 >= whole, "the folder is whole: {} of {whole}", f32::from(parts[0].size.width));
    let reply = cx.update(|w, _| nova_kit::typeface::text_width("Moved the header logo left and tightened the landing grid's gutters", nova_shell::sidebar::SUBLINE, w));
    assert!(f32::from(parts[1].size.width) < reply, "control: the reply gives way");
    // Where it works and what it last did read as two things: 12 apart (the line's parts stood 8 apart).
    let gap = f32::from(parts[1].left() - parts[0].right());
    assert!(gap >= nova_shell::sidebar::CODE_PART_GAP - 0.5 && nova_shell::sidebar::CODE_PART_GAP >= 12.0, "the folder and the reply stand apart: {gap}");
}
