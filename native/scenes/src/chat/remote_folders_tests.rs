//! New on another computer: the folder line opens that computer's folders, one step per screen (its projects first,
//! then its folders a level at a time); a folder shows its name and its full path only on hover; the folder picked
//! is the new thread's folder there. The computer list names an offline computer and does not let it be picked.
use super::*;
use gpui::{px, size, Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext};
use nova_kit::overlays::Rect;
use nova_shell::{Chrome, Route};

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
}

fn settle(vcx: &mut VisualTestContext) {
    for _ in 0..4 {
        vcx.run_until_parked();
        vcx.update(|w, cx| {
            nova_kit::overlays::settle(cx);
            w.refresh();
            w.draw(cx).clear(cx);
        });
    }
}

fn at(vcx: &mut VisualTestContext, sel: &str) -> Option<Bounds<Pixels>> {
    vcx.debug_bounds(Box::leak(sel.to_string().into_boxed_str()))
}

fn click(vcx: &mut VisualTestContext, sel: &str) {
    let b = at(vcx, sel).unwrap_or_else(|| panic!("{sel} is drawn"));
    vcx.simulate_click(b.center(), Modifiers::none());
    settle(vcx);
}

fn window(cx: &mut TestAppContext, route: Route, w: f32, h: f32) -> &mut VisualTestContext {
    init(cx);
    let (_nova, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route.clone(), Chrome::Mac));
    vcx.simulate_resize(size(px(w), px(h)));
    settle(vcx);
    vcx
}

fn scene<'a>(cx: &'a mut TestAppContext, id: &str) -> &'a mut VisualTestContext {
    let s = crate::registry::find(id).expect("the scene is registered");
    window(cx, (s.route)(), s.width, s.height)
}

fn new_view(vcx: &mut VisualTestContext) -> Entity<ThreadView> {
    vcx.update(|_, cx| crate::chat::thread("new", cx))
}

fn open_sheet(vcx: &mut VisualTestContext) -> bool {
    vcx.update(|_, cx| nova_kit::overlays::is_open(SHEET, cx))
}

/// Scene 101r: Studio's projects by name, then the way to browse; each path waits for a hover.
#[gpui::test]
fn the_sheet_lists_the_computers_projects_by_name_with_the_path_on_hover(cx: &mut TestAppContext) {
    let vcx = scene(cx, "101r");
    assert!(open_sheet(vcx), "the sheet opens on New");
    for sel in ["remote-folders-title", "remote-folders-row-0", "remote-folders-row-1", "remote-folders-browse"] {
        assert!(at(vcx, sel).is_some(), "{sel} is drawn");
    }
    assert!(at(vcx, "remote-folders-row-2").is_none(), "two projects, two rows");
    assert!(at(vcx, "remote-folders-use").is_none(), "a project is picked by its row");
    let tip = "tooltip-/Users/ana/code/site";
    assert!(at(vcx, tip).is_none(), "no path at rest");
    let row = at(vcx, "remote-folders-row-0").unwrap();
    vcx.simulate_mouse_move(row.center(), None, Modifiers::none());
    for _ in 0..4 {
        vcx.executor().advance_clock(std::time::Duration::from_millis(200));
        settle(vcx);
    }
    assert!(at(vcx, tip).is_some(), "the full path on hover");
}

/// A project row makes that folder the new thread's folder on Studio, and the sheet closes.
#[gpui::test]
fn picking_a_project_makes_it_the_new_threads_folder_there(cx: &mut TestAppContext) {
    let vcx = scene(cx, "101r");
    click(vcx, "remote-folders-row-1");
    assert!(!open_sheet(vcx), "the sheet closes");
    let view = new_view(vcx);
    let (folder, computer) = view.read_with(vcx, |v, _| (v.new_folder.clone(), v.new_computer.clone()));
    assert_eq!(folder, Some(("api".into(), "/Users/ana/code/api".into())));
    assert_eq!(computer.map(|c| c.0), Some("studio".into()), "still on Studio");
}

/// Browse folders goes one level per screen: the roots, the home, a folder in it; Back goes up; Use this folder
/// picks the folder on screen.
#[gpui::test]
fn browsing_goes_one_folder_at_a_time_and_uses_the_one_on_screen(cx: &mut TestAppContext) {
    let vcx = scene(cx, "101r");
    click(vcx, "remote-folders-browse");
    assert!(at(vcx, "remote-folders-row-0").is_some() && at(vcx, "remote-folders-row-1").is_none(), "the roots: the home");
    assert!(at(vcx, "remote-folders-use").is_none(), "the roots are no folder to use");
    click(vcx, "remote-folders-row-0");
    assert!(at(vcx, "remote-folders-row-1").is_some(), "the home: code and Documents");
    click(vcx, "remote-folders-row-0");
    assert!(at(vcx, "remote-folders-use").is_some(), "a folder can be used");
    click(vcx, "remote-folders-back");
    click(vcx, "remote-folders-row-0");
    click(vcx, "remote-folders-use");
    assert!(!open_sheet(vcx), "the sheet closes");
    let view = new_view(vcx);
    let folder = view.read_with(vcx, |v, _| v.new_folder.clone());
    assert_eq!(folder, Some(("code".into(), "/Users/ana/code".into())));
}

/// Scene 101rb: the browse screen in a folder, its folders, Use this folder and Back.
#[gpui::test]
fn the_browse_scene_shows_one_folder(cx: &mut TestAppContext) {
    let vcx = scene(cx, "101rb");
    for sel in ["remote-folders-row-0", "remote-folders-row-1", "remote-folders-use", "remote-folders-back"] {
        assert!(at(vcx, sel).is_some(), "{sel} is drawn");
    }
}

/// With a linked computer picked on New, the folder line opens that computer's folders, not this computer's menu.
#[gpui::test]
fn on_a_linked_computer_the_folder_line_opens_its_folders(cx: &mut TestAppContext) {
    let vcx = window(cx, Route::NewThread, 1200., 800.);
    let view = new_view(vcx);
    view.update(vcx, |v, cx| v.set_new_computer(Some(("studio".into(), "Studio".into())), cx));
    settle(vcx);
    click(vcx, "strip-folder");
    assert!(open_sheet(vcx), "Studio's folders open");
    assert!(at(vcx, "remote-folders-row-0").is_some(), "its projects are listed");
}

/// The computer list names an offline computer and does not let it be picked; an online one is picked.
#[gpui::test]
fn an_offline_computer_is_listed_and_cannot_be_picked(cx: &mut TestAppContext) {
    let vcx = window(cx, Route::NewThread, 1200., 800.);
    let view = new_view(vcx);
    let v2 = view.clone();
    vcx.update(|w, cx| super::super::add::open_computers(Rect::new(40., 40., 28., 28.), &v2, w, cx));
    settle(vcx);
    click(vcx, "new-computer-menu-computer-2");
    assert_eq!(view.read_with(vcx, |v, _| v.new_computer.clone()), None, "Home PC is offline: not picked");
    let v2 = view.clone();
    vcx.update(|w, cx| super::super::add::open_computers(Rect::new(40., 40., 28., 28.), &v2, w, cx));
    settle(vcx);
    click(vcx, "new-computer-menu-computer-1");
    assert_eq!(view.read_with(vcx, |v, _| v.new_computer.clone().map(|c| c.0)), Some("studio".into()));
}

/// Scene 101rc: the first step, New's computer list: this computer, Studio, Home PC (offline, named but no pick) and
/// the way to link another.
#[gpui::test]
fn the_computer_scene_lists_every_computer_first(cx: &mut TestAppContext) {
    let vcx = scene(cx, "101rc");
    for sel in ["new-computer-menu-computer-0", "new-computer-menu-computer-1", "new-computer-menu-computer-2", "new-computer-menu-computer-link"] {
        assert!(at(vcx, sel).is_some(), "{sel} is drawn");
    }
    assert!(!open_sheet(vcx), "no folders before a computer is picked");
    click(vcx, "new-computer-menu-computer-2");
    assert_eq!(new_view(vcx).read_with(vcx, |v, _| v.new_computer.clone()), None, "Home PC is offline: not picked");
}

/// The view left the sheet's computer while the sheet was open (a folder's remembered computer came back on New): a
/// pick there closes the sheet and changes nothing, so a path of that computer never becomes a folder on another.
#[gpui::test]
fn a_pick_after_new_left_the_sheets_computer_changes_nothing(cx: &mut TestAppContext) {
    let vcx = scene(cx, "101r");
    let view = new_view(vcx);
    let before = view.read_with(vcx, |v, _| v.new_folder.clone());
    view.update(vcx, |v, _| v.new_computer = None);
    click(vcx, "remote-folders-row-1");
    assert!(!open_sheet(vcx), "the sheet closes");
    let after = view.read_with(vcx, |v, _| (v.new_folder.clone(), v.new_folder_there, v.new_computer.clone()));
    assert_eq!(after, (before, false, None));
}

/// An answer past any real one is cut to size: at most as many folders as `dir_list` gives, each path once, and a hover
/// that names at most what a path can be.
#[gpui::test]
fn an_oversized_answer_is_cut_to_size(cx: &mut TestAppContext) {
    use nova_data::sequence_core::envapi::DIR_MAX;
    let vcx = window(cx, Route::NewThread, 1200., 800.);
    let view = new_view(vcx).downgrade();
    let long = format!("/{}", "a".repeat(3 * PATH_MAX));
    let projects: Vec<Value> = (0..DIR_MAX + 100).map(|i| json!({ "name": format!("p{i}"), "path": format!("{long}/p{}", i % (DIR_MAX + 50)), "remote": null })).collect();
    let entries: Vec<Value> = (0..DIR_MAX + 100).map(|i| json!({ "name": format!("d{i}"), "path": format!("/d/{i}"), "dir": true })).collect();
    let mut f = Folders { key: "studio".into(), name: "Studio".into(), view, step: Step::Start, answer: Answer::Asking, asked: 0 };
    let rows = |a: Answer| match a {
        Answer::Here { folders, .. } => folders,
        other => panic!("{other:?}"),
    };
    let start = rows(vcx.update(|_, cx| f.read(Ok(json!({ "projects": projects })), cx)));
    assert_eq!(start.len(), DIR_MAX, "the projects, cut");
    let paths: std::collections::HashSet<&str> = start.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths.len(), start.len(), "each path once");
    f.step = Step::Browse(Some("/d".into()));
    let browse = rows(vcx.update(|_, cx| f.read(Ok(json!({ "path": "/d", "parent": null, "entries": entries, "more": true })), cx)));
    assert_eq!(browse.len(), DIR_MAX, "the folders, cut");
    assert_eq!(tip(&long).chars().count(), PATH_MAX, "the hover, cut");
    assert_eq!(tip("/Users/ana/code"), "/Users/ana/code");
}

/// Picking a linked computer that told no work folder, with a folder of this computer on New's line, clears it: the
/// line asks for a project there, and the thread stays a coding thread.
#[gpui::test]
fn a_linked_computer_with_no_work_folder_drops_this_computers_folder(cx: &mut TestAppContext) {
    use super::super::add::NewKind;
    let vcx = window(cx, Route::NewThread, 1200., 800.);
    let view = new_view(vcx);
    view.update(vcx, |v, _| {
        v.new_kind = NewKind::Code;
        v.new_folder = Some(("site".into(), "/work/site".into()));
    });
    view.update(vcx, |v, cx| v.set_new_computer(Some(("studio".into(), "Studio".into())), cx));
    settle(vcx);
    let (folder, kind) = view.read_with(vcx, |v, _| (v.new_folder.clone(), v.new_kind));
    assert_eq!(folder, None, "no folder of this computer on Studio");
    assert_eq!(kind, NewKind::Code, "still a coding thread");
}
