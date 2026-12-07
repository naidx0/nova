//! The coding surfaces driven through the real root view (`Nova`) with simulated clicks and keys:
//! the pane tabs, closing the pane, opening a file from the transcript, the terminal prompt,
//! the canvas, and the sidebar's child thread row.

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_scenes::pages::surfaces::scene_route;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn open(cx: &mut TestAppContext, route: Route) -> &mut VisualTestContext {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
    });
    let (_, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    vcx.run_until_parked();
    vcx
}

/// [`open`], the pane widened to the room it first had before Nov 30 (`widen_pane`).
fn open_wide(cx: &mut TestAppContext, route: Route) -> &mut VisualTestContext {
    let vcx = open(cx, route);
    vcx.update(nova_scenes::pages::surfaces::widen_pane);
    for _ in 0..3 {
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
    }
    vcx
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let b = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is drawn"));
    cx.simulate_click(b.center(), Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn pane_tabs_switch_the_surface_and_close_hides_the_pane(cx: &mut TestAppContext) {
    // Contract change (the pane usually takes up about 60 of the page): the pane first opens at
    // 40% of the page, where the tabs short of room go under More; this test is about the tab row with the room the pane
    // had, so the pane is widened to it first.
    let cx = open_wide(cx, scene_route("changes"));
    // BRAND 10 (contract change, Nov 19): the coding thread is a row of Threads, lit while it is open.
    assert!(cx.debug_bounds("thread-row-open").is_some(), "the open coding thread's row is lit in Threads");
    assert!(cx.debug_bounds("md-read").is_none());
    click(cx, "pane-tab-Files");
    assert!(cx.debug_bounds("md-read").is_some(), "Files opens on docs/launch-plan.md in the reader");
    // Contract change (Good Company BRAND.md 16): Terminal is a tab of its own, third in the row.
    click(cx, "pane-tab-Terminal");
    assert!(cx.debug_bounds("terminal").is_some());
    assert!(cx.debug_bounds("md-read").is_none());
    click(cx, "pane-close");
    // Contract change (B1 fluid motion): closing slides the pane out on the drawer token, where it was cut in one
    // frame; the slide runs out before the shut page is read.
    nova_kit::motion::run_out();
    cx.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
    });
    assert!(cx.debug_bounds("pane-tabs").is_none(), "closing the pane removes its tabs");
    assert!(cx.debug_bounds("terminal").is_none());
}

#[gpui::test]
fn an_edit_row_opens_its_diff_and_a_read_row_its_file(cx: &mut TestAppContext) {
    let cx = open(cx, scene_route("file/docs/launch-plan.md"));
    // Contract change (DECISIONS, Coding thread: "'Worked for Xs' collapsed"): a coding thread's finished runs
    // start closed (they stood open), so the person opens the first by its line, then (as T3 Code's work
    // log) its five steps in a row by their group row. Contract change (while working it may stay open, as in
    // T3 Code): the run still working stands open, so its line is not pressed.
    assert!(cx.debug_bounds("step-open-Edited src/signup/useSignup.ts").is_none(), "control: the run starts closed");
    // Each opens on the kit's size motion: one frame starts it, then it runs out.
    let settle = |cx: &mut VisualTestContext| {
        let frame = |cx: &mut VisualTestContext| {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        };
        frame(cx);
        nova_kit::motion::run_out();
        frame(cx);
        frame(cx);
    };
    click(cx, "work-row-1");
    settle(cx);
    click(cx, "step-group-1-0");
    settle(cx);
    assert!(cx.debug_bounds("file-tree").is_none());
    // Contract change (Nov 23, T3 Code's work log): an edit row opens that file's diff in Changes, in the diff style
    // Settings chose; a read row still opens the file in the editor.
    click(cx, "step-open-Edited src/signup/useSignup.ts");
    assert!(cx.debug_bounds("change-on-src/signup/useSignup.ts").is_some(), "Edited src/signup/useSignup.ts opens its diff in Changes");
    assert!(cx.debug_bounds("diff-lines:unified").is_some() && cx.debug_bounds("file-tree").is_none(), "the diff in the default unified style, not the editor");
    // Contract change (a group opens only on a press, never as its step runs): the working run's group,
    // where the read is, is opened by its row.
    click(cx, "step-group-3-0");
    settle(cx);
    click(cx, "step-open-Read src/signup/SignupForm.tsx");
    assert!(cx.debug_bounds("file-tree").is_some(), "Read src/signup/SignupForm.tsx opens the code editor with the tree");
    assert!(cx.debug_bounds("step-open-Ran npm test").is_none() && cx.debug_bounds("step-open-Searched for signup").is_none(), "a command and a search open nothing");
}

#[cfg(not(feature = "terminal"))]
#[gpui::test]
fn the_terminal_prompt_runs_what_is_typed(cx: &mut TestAppContext) {
    let cx = open(cx, scene_route("terminal"));
    assert!(cx.debug_bounds("term-block-1").is_some());
    assert!(cx.debug_bounds("term-block-2").is_none());
    click(cx, "terminal");
    cx.simulate_keystrokes("l s enter");
    cx.run_until_parked();
    assert!(cx.debug_bounds("term-block-2").is_some(), "Enter records the typed command as a block");
}

#[gpui::test]
fn the_canvas_and_the_dm_browser_render_on_their_hosts(cx: &mut TestAppContext) {
    let cx = open(cx, scene_route("canvas"));
    assert!(cx.debug_bounds("canvas-doc").is_some());
    assert!(cx.debug_bounds("thread-row-open").is_none(), "a channel surface does not open a coding thread");
    click(cx, "canvas-doc");
    cx.simulate_keystrokes("a b backspace");
    cx.run_until_parked();
    assert!(cx.debug_bounds("canvas-doc").is_some());
}

/// With the live shell built in, a click starts a real shell and its screen replaces the
/// fixture blocks; another tab hides it (the shell keeps running until the page goes away).
#[cfg(feature = "terminal")]
#[gpui::test]
fn a_click_starts_a_live_shell(cx: &mut TestAppContext) {
    // The pane first opens at 40%, where the other tabs fold under "..."; this test clicks a tab.
    let cx = open_wide(cx, scene_route("terminal"));
    assert!(cx.debug_bounds("term-live").is_none());
    click(cx, "terminal");
    assert!(cx.debug_bounds("term-live").is_some(), "the live screen shows");
    assert!(cx.debug_bounds("term-block-0").is_none(), "and replaces the fixture blocks");
    click(cx, "pane-tab-Files");
    assert!(cx.debug_bounds("term-live").is_none());
}

#[gpui::test]
fn the_path_lists_the_workspace_files_and_opens_one(cx: &mut TestAppContext) {
    let cx = open(cx, scene_route("file/docs/launch-plan.md"));
    assert!(cx.debug_bounds("file-picker").is_none());
    click(cx, "file-path");
    assert!(cx.debug_bounds("file-picker").is_some(), "the path opens the file list");
    assert!(cx.debug_bounds("md-read").is_some());
    // assets/hero.png is the first file (folders sorted, depth first).
    click(cx, "pick-0");
    assert!(cx.debug_bounds("file-picker").is_none(), "choosing closes the list");
    assert!(cx.debug_bounds("md-read").is_none(), "and shows the chosen file");
}

#[gpui::test]
fn links_move_between_hosts(cx: &mut TestAppContext) {
    let cx = open(cx, scene_route("canvas"));
    click(cx, "canvas-embed");
    // The selection glides to the thread's row (it is a row of Threads now) and lights it when it lands.
    std::thread::sleep(std::time::Duration::from_millis(350));
    cx.update(|w, _| w.refresh());
    cx.run_until_parked();
    assert!(cx.debug_bounds("thread-row-open").is_some(), "the embedded sheet opens in the coding thread");
    assert!(cx.debug_bounds("canvas-doc").is_none());
    click(cx, "pane-tab-Files");
    // Contract change (new-thread plan): the line under the chat box no longer carries the channel's "#"; the channel
    // a thread came from is named in the header's pill, and its sidebar row is the way back.
    assert!(cx.debug_bounds("origin-from").is_none(), "no bare # under the chat box");
}

/// T91, then contract changes: LAYOUT.md call 6 (icons alone looked too condensed) made a tab its word alone; then
/// icons with their text were what was meant, so a tab is its 16 icon and its word. Tabs short of room go to More.
#[gpui::test]
fn the_files_tab_shows_the_folder_icon(cx: &mut TestAppContext) {
    // Contract change (the pane usually takes up about 60 of the page): the pane first opens at
    // 40% of the page, where the tabs short of room go under More; this test is about the tab row with the room the pane
    // had, so the pane is widened to it first.
    let cx = open_wide(cx, scene_route("preview"));
    let mut shown = 0;
    for name in ["Changes", "Files", "Terminal", "Preview"] {
        let Some(tab) = cx.debug_bounds(format!("pane-tab-{name}").leak()) else { continue };
        shown += 1;
        let icon = cx.debug_bounds(format!("pane-tab-{name}-icon").leak()).unwrap_or_else(|| panic!("{name} wears its icon"));
        assert_eq!((f32::from(icon.size.width), f32::from(icon.size.height)), (16., 16.), "{name}: 16 px");
        assert!(icon.left() >= tab.left() && icon.center().y == tab.center().y, "{name}: inside its tab, centred");
        assert!(tab.right() - icon.right() > gpui::px(24.), "{name}: its word follows the icon: {tab:?} {icon:?}");
    }
    assert!(shown >= 2 && cx.debug_bounds("pane-tab-Files").is_some(), "the row shows its tabs, Files among them: {shown}");
    // The row ends clear of the pane's own buttons.
    let open_in = cx.debug_bounds("pane-open-in").expect("Open in");
    let last = cx.debug_bounds("pane-tab-More").or_else(|| cx.debug_bounds("pane-tab-Browser")).expect("the row's last tab");
    assert!(last.right() < open_in.left(), "the tabs stop before Open in: {last:?} {open_in:?}");
}

/// B11, then the same contract changes: Terminal is picked by its tab, which wears its icon and its word; the More
/// button keeps its dots.
#[gpui::test]
fn the_terminal_and_browser_tabs_show_their_icons(cx: &mut TestAppContext) {
    // Contract change (the pane usually takes up about 60 of the page): the pane first opens at
    // 40% of the page, where the tabs short of room go under More; this test is about the tab row with the room the pane
    // had, so the pane is widened to it first.
    let cx = open_wide(cx, scene_route("preview"));
    click(cx, "pane-tab-Terminal");
    let (tab, icon) = (cx.debug_bounds("pane-tab-Terminal").expect("Terminal"), cx.debug_bounds("pane-tab-Terminal-icon").expect("Terminal wears its icon"));
    assert!(icon.left() >= tab.left() && tab.right() - icon.right() > gpui::px(24.), "its icon, then its word");
    if cx.debug_bounds("pane-tab-More").is_some() {
        assert!(cx.debug_bounds("pane-tab-More-icon").is_some(), "More is its three dots");
    }
}

/// B11: the Open menu lists the apps found on this machine with their icons, and File Explorer is always there.
#[gpui::test]
fn the_open_menu_lists_the_detected_apps_with_their_icons(cx: &mut TestAppContext) {
    use nova_kit::overlays::{Lead, MenuEntry};
    use nova_scenes::pages::surfaces::open_in::{detect_with, entries, Detected};
    let found = |p: &std::path::Path| p.ends_with("Code.exe") || p.ends_with("Cursor.exe");
    let env = |v: &str| Some(format!("C:/Fake/{v}"));
    let apps = detect_with(&env, &found);
    assert_eq!(apps.iter().map(|a| a.id).collect::<Vec<_>>(), ["vscode", "cursor", "files"], "two found, Explorer always");
    assert!(detect_with(&env, &|_| false).iter().map(|a| a.id).eq(["files"]), "nothing found: Explorer alone");
    let leads: Vec<Lead> = entries(&apps, None).into_iter().filter_map(|e| if let MenuEntry::Item(i) = e { Some(i.lead) } else { None }).collect();
    assert_eq!(leads, [Lead::Icon("code"), Lead::Icon("logo-cursor"), Lead::Icon("folder")], "each row carries its icon");
    cx.update(|cx| cx.set_global(Detected(apps.clone())));
    let cx = open(cx, scene_route("preview"));
    click(cx, "pane-open-in");
    for a in &apps {
        let id: &'static str = Box::leak(format!("pane-open-in-menu-{}", a.id).into_boxed_str());
        assert!(cx.debug_bounds(id).is_some(), "{} is a row of the menu", a.name);
    }
    assert!(cx.debug_bounds("pane-open-in-menu-terminal").is_none(), "an app that is not installed is not listed");
}

/// Settings > Appearance > Diffs on 201: unified draws one column, split draws the old and the new side
/// by side, and compact rows are shorter than comfortable ones.
#[gpui::test]
fn the_diff_draws_as_the_diffs_setting_chose(cx: &mut TestAppContext) {
    use nova_scenes::pages::surfaces::diff_view::{force_for_this_thread, DiffStyle};
    force_for_this_thread(Some(DiffStyle::default()));
    let cx = open(cx, scene_route("changes"));
    assert!(cx.debug_bounds("diff-lines:unified").is_some() && cx.debug_bounds("diff-left-0").is_none(), "unified by default");
    let comfortable = cx.debug_bounds("diff-line-0").expect("a diff row").size.height;
    force_for_this_thread(Some(DiffStyle { compact: true, ..DiffStyle::default() }));
    cx.update(|w, _| w.refresh());
    cx.run_until_parked();
    let compact = cx.debug_bounds("diff-line-0").expect("a diff row").size.height;
    assert!(compact < comfortable, "compact rows are shorter ({compact:?} < {comfortable:?})");
    force_for_this_thread(Some(DiffStyle { split: true, ..DiffStyle::default() }));
    cx.update(|w, _| w.refresh());
    cx.run_until_parked();
    assert!(cx.debug_bounds("diff-lines:split").is_some(), "split");
    let (l, r) = (cx.debug_bounds("diff-left-0").expect("the old side"), cx.debug_bounds("diff-right-0").expect("the new side"));
    assert!(l.right() <= r.left(), "old on the left, new on the right");
    force_for_this_thread(None);
}

/// Appearance carries the Diffs card: layout, wrap, changed words and line height.
#[gpui::test]
fn appearance_holds_the_four_diff_choices(cx: &mut TestAppContext) {
    let cx = open(cx, Route::SettingsPage("appearance".into()));
    for part in ["diffs", "diff-layout-row", "diff-wrap", "diff-words", "diff-line-height-row"] {
        assert!(cx.debug_bounds(part).is_some(), "{part} is drawn");
    }
}

/// The diff layout shows its previews the same way Appearance shows the theme's.
/// Layout is two preview tiles, Unified then Split, each the theme tiles' height, side by side.
#[gpui::test]
fn diff_layout_is_picked_from_two_preview_tiles_like_the_theme(cx: &mut TestAppContext) {
    let cx = open(cx, Route::SettingsPage("appearance".into()));
    let (unified, split) = (cx.debug_bounds("diff-layout-0").expect("the Unified tile"), cx.debug_bounds("diff-layout-1").expect("the Split tile"));
    let theme = cx.debug_bounds("theme-card-0").expect("a theme tile");
    assert!(unified.right() <= split.left(), "Unified, then Split: {unified:?} {split:?}");
    assert_eq!((unified.size.height, split.size.height), (theme.size.height, theme.size.height), "the theme tiles' height");
}

/// Audit ui-r3 #13 (no cut words in the header): at every window width, on the Mac and under the
/// Windows caption, every pane tab, with its words or as its icon, ends before the first of the header's buttons,
/// "Open in" with its words included, so no button paints over a tab's label ("Previe").
#[gpui::test]
fn no_pane_tab_runs_under_the_header_buttons_at_any_width(cx: &mut TestAppContext) {
    use gpui::{px, size};
    cx.update(nova_kit::theme::init);
    let mut bad: Vec<String> = Vec::new();
    for chrome in [Chrome::Mac, Chrome::Win] {
        let (_, vcx) = cx.add_window_view(move |_, _| Nova::new(scene_route("changes"), chrome));
        let mut w = 720.0;
        while w <= 1920.0 {
            vcx.simulate_resize(size(px(w), px(nova_kit::units::WINDOW_H)));
            for _ in 0..4 {
                vcx.update(|window, cx| window.draw(cx).clear(cx));
                vcx.run_until_parked();
            }
            let first = vcx.debug_bounds("pane-open-in").unwrap_or_else(|| panic!("{chrome:?} at {w}: Open in is drawn"));
            let mut seen = 0;
            for name in ["PR #42", "Changes", "Files", "Terminal", "Preview", "Browser", "More"] {
                if let Some(tab) = vcx.debug_bounds(Box::leak(format!("pane-tab-{name}").into_boxed_str())) {
                    seen += 1;
                    if tab.right() > first.left() {
                        bad.push(format!("{chrome:?} at {w}: {name} ends {} past Open in's left {} (viewport {:?})", f32::from(tab.right()), f32::from(first.left()), vcx.update(|win, _| win.viewport_size())));
                    }
                }
            }
            assert!(seen >= 2, "{chrome:?} at {w}: the row is drawn");
            w += 40.0;
        }
    }
    assert!(bad.is_empty(), "tabs under the header's buttons:\n{}", bad.join("\n"));
    // The redraw fires only on a change (the #2225 hang was a per-frame re-render): from a settled window, one resize
    // lays the tabs out at most three times, and a settled window lays them out no more.
    let (_, vcx) = cx.add_window_view(move |_, _| Nova::new(scene_route("changes"), Chrome::Mac));
    for _ in 0..6 {
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        vcx.run_until_parked();
    }
    for w in [720.0, 1440.0, 900.0] {
        let before = nova_scenes::pages::surfaces::tabs_renders();
        vcx.simulate_resize(size(px(w), px(nova_kit::units::WINDOW_H)));
        for _ in 0..8 {
            vcx.update(|window, cx| window.draw(cx).clear(cx));
            vcx.run_until_parked();
        }
        // The resize draws with the last fit, "Open in" goes to its icon on the next, the tabs settle beside it on the
        // third; then nothing more however many frames follow.
        let n = nova_scenes::pages::surfaces::tabs_renders() - before;
        assert!((1..=3).contains(&n), "one resize to {w} laid the tabs out {n} times");
        let settled = nova_scenes::pages::surfaces::tabs_renders();
        for _ in 0..8 {
            vcx.update(|window, cx| window.draw(cx).clear(cx));
            vcx.run_until_parked();
        }
        assert_eq!(nova_scenes::pages::surfaces::tabs_renders(), settled, "settled at {w}: no render loop");
    }
}

/// Audit ui-r4 #8 (the PC's shots): the shot draws a 1404 canvas through a window only 702 wide. The page lays out by
/// the canvas the root draws, not the window's viewport, so the pane sits beside the chat as it does at 1404; read as
/// 702, the pane covered the chat. A canvas narrower than its window (the 720 pass) still lays out at the canvas.
#[gpui::test]
fn a_canvas_wider_than_its_window_lays_out_at_the_canvas(cx: &mut TestAppContext) {
    use gpui::{px, size};
    cx.update(nova_kit::theme::init);
    let (nova, vcx) = cx.add_window_view(move |_, _| Nova::new(scene_route("changes"), Chrome::Mac));
    let lay = |canvas: f32, window: f32, vcx: &mut VisualTestContext| {
        vcx.update(|_, cx| nova.update(cx, |v, _| v.canvas = Some(size(px(canvas), px(nova_kit::units::WINDOW_H)))));
        vcx.simulate_resize(size(px(window), px(nova_kit::units::WINDOW_H)));
        for _ in 0..4 {
            vcx.update(|window, cx| window.draw(cx).clear(cx));
            vcx.run_until_parked();
        }
        let w = vcx.update(|window, _| nova_scenes::chat::side::window_w(window));
        let tabs = vcx.debug_bounds("pane-tabs").map(|b| f32::from(b.left()));
        (w, tabs)
    };
    let (w, beside) = lay(1404.0, 702.0, vcx);
    assert_eq!(w, 1404.0, "a 1404 canvas in a 702 window lays out at 1404");
    let (_, wide) = lay(1404.0, 1404.0, vcx);
    assert_eq!(beside, wide, "the pane sits where it does in a 1404 window, beside the chat");
    let (w, _) = lay(720.0, 1404.0, vcx);
    assert_eq!(w, 720.0, "a 720 canvas in a wider window lays out at 720");
}

/// What the canvas doc paints (between `canvas-doc` and its end mark) that is not inside the room right of the
/// sidebar's edge and left of the doc's own right edge, by name.
fn outside_the_canvas_column(drawn: &[(String, gpui::Bounds<gpui::Pixels>)]) -> Vec<String> {
    let at = |n: &str| drawn.iter().position(|(m, _)| m == n);
    let (Some(a), Some(z), Some(sb)) = (at("canvas-doc"), at("canvas-doc-end"), at("sidebar-scroll")) else {
        return vec!["no canvas-doc, canvas-doc-end or sidebar-scroll drawn".into()];
    };
    let (edge, right) = (drawn[sb].1.right(), drawn[a].1.right());
    drawn[a + 1..z]
        .iter()
        .filter(|(_, b)| b.left() < edge || b.right() > right)
        .map(|(n, b)| format!("{n} spans {:?}..{:?}, room {edge:?}..{right:?}", b.left(), b.right()))
        .collect()
}

/// The canvas page (213) laid its 680 doc column centred in the room beside the sidebar; at the smallest
/// window that room is narrower than the column, so the column spilled left under the sidebar (its embed card began at
/// x 169, under the 280 sidebar, and at Large crossed the sidebar's rows). At Default and Large, at the smallest window
/// and the scene's own, everything the doc draws, the embed card too, lies right of the sidebar's edge.
#[gpui::test]
fn the_canvas_doc_stays_right_of_the_sidebar_at_every_width_and_size(cx: &mut TestAppContext) {
    use nova_kit::typeface::TextSize;
    cx.update(nova_kit::theme::init);
    let scene = nova_scenes::registry::find("213").expect("213");
    let mut bad = Vec::new();
    for w in [nova_kit::units::WINDOW_MIN_W, scene.width] {
        for text in [TextSize::Default, TextSize::Large] {
            cx.update(|cx| nova_kit::theme::set_text_size(text, cx));
            let (_, vcx) = cx.add_window_view(move |_, _| Nova::new((scene.route)(), Chrome::Mac));
            vcx.simulate_resize(gpui::size(gpui::px(w), gpui::px(scene.height)));
            for _ in 0..3 {
                vcx.run_until_parked();
                vcx.update(|w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx);
                });
            }
            let drawn: Vec<(String, gpui::Bounds<gpui::Pixels>)> = vcx.debug_selectors().into_iter().map(|(n, b)| (n.to_string(), b)).collect();
            for name in ["canvas-lead", "canvas-block-0", "canvas-embed", "canvas-tail"] {
                assert!(drawn.iter().any(|(n, _)| n == name), "{w} at {text:?}: the doc draws {name}");
            }
            bad.extend(outside_the_canvas_column(&drawn).into_iter().map(|f| format!("{w} at {text:?}: {f}")));
            vcx.update(|w, _| w.remove_window());
            vcx.run_until_parked();
        }
    }
    cx.update(|cx| nova_kit::theme::set_text_size(TextSize::Default, cx));
    assert!(bad.is_empty(), "the canvas doc spills past its room:\n{}", bad.join("\n"));
}

/// Controls: a planted embed card starting under the sidebar is caught, one past the doc's right edge is caught, a doc
/// laid inside its room passes, and a frame without the end mark is a finding, not a pass.
#[test]
fn the_canvas_measure_finds_a_planted_card_under_the_sidebar() {
    let b = |x: f32, w: f32| gpui::Bounds { origin: gpui::point(gpui::px(x), gpui::px(100.)), size: gpui::size(gpui::px(w), gpui::px(46.)) };
    let doc = |card: gpui::Bounds<gpui::Pixels>| {
        vec![
            ("sidebar-scroll".to_string(), b(0., 280.)),
            ("canvas-doc".to_string(), b(281., 439.)),
            ("canvas-block-0".to_string(), b(305., 391.)),
            ("canvas-embed".to_string(), card),
            ("canvas-doc-end".to_string(), b(305., 0.)),
        ]
    };
    let under = outside_the_canvas_column(&doc(b(169., 680.)));
    assert!(under.len() == 1 && under[0].starts_with("canvas-embed"), "{under:?}");
    let past = outside_the_canvas_column(&doc(b(305., 500.)));
    assert!(past.len() == 1 && past[0].starts_with("canvas-embed"), "{past:?}");
    assert!(outside_the_canvas_column(&doc(b(305., 391.))).is_empty(), "inside its room");
    let unmarked: Vec<_> = doc(b(305., 391.)).into_iter().filter(|(n, _)| n != "canvas-doc-end").collect();
    assert!(!outside_the_canvas_column(&unmarked).is_empty(), "no end mark is a finding, not a pass");
}
