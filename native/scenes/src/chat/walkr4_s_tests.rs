//! Walk r4 lane S (owner's Nov 28 18:27 walk): Settings, the sidebar's chrome, the Pilot header, the footer's usage.
#![cfg(test)]
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_shell::Chrome;

use crate::Nova;

fn scene<'a>(id: &str, w: f32, h: f32, cx: &'a mut TestAppContext) -> &'a mut VisualTestContext {
    cx.update(nova_kit::init);
    let route = (crate::registry::find(id).expect("the scene").route)();
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(route, Chrome::Mac));
    vcx.simulate_resize(gpui::size(gpui::px(w), gpui::px(h)));
    vcx.run_until_parked();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    vcx
}

fn f(p: gpui::Pixels) -> f32 {
    f32::from(p)
}

/// "the left sidebar looks quite small compared to the whole space": it keeps 280 at the reference window and grows
/// with a larger one (a fifth of it) up to 360, until the person drags it.
#[gpui::test]
fn the_sidebar_is_wider_and_grows_with_the_window(cx: &mut TestAppContext) {
    let vcx = scene("101", nova_kit::units::WINDOW_W, nova_kit::units::WINDOW_H, cx);
    let at_ref = f(vcx.debug_bounds("sidebar-scroll").expect("the sidebar").size.width);
    assert!(at_ref >= nova_kit::units::SIDEBAR_W, "at least 280 at the reference window: {at_ref}");
    vcx.simulate_resize(gpui::size(gpui::px(1728.), gpui::px(1080.)));
    vcx.run_until_parked();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    let big = f(vcx.debug_bounds("sidebar-scroll").unwrap().size.width);
    assert!(big >= 340.0 && big <= 360.0, "a fifth of a large window: {big}");
}

/// 43, 44 ("lines around the sidebar are really tight together ... vertically and side by side"): a row stands 12 in
/// from each sidebar edge, and a thread's second line keeps air under it inside its row.
#[gpui::test]
fn sidebar_rows_have_air_on_each_side_and_under_the_second_line(cx: &mut TestAppContext) {
    let vcx = scene("201", nova_kit::units::WINDOW_W, nova_kit::units::WINDOW_H, cx);
    let side = vcx.debug_bounds("sidebar-scroll").expect("the sidebar");
    let row = vcx.debug_bounds("sb-row-signup-form").expect("a thread row");
    assert!(f(row.left() - side.left()) >= 12.0 && f(side.right() - row.right()) >= 12.0, "12 in from each edge: {row:?} in {side:?}");
    let line = vcx.debug_bounds("sb-session-line-signup-form").expect("its second line");
    assert!(f(row.bottom() - line.bottom()) >= 6.0, "air under the second line: {line:?} in {row:?}");
}

/// 14 ("I hate that little circle around the guy. Reason doesn't have that"): the disc went, the mark keeps the
/// disc's share of its box, so a Pilot's face (and the tip on it) ends before its name on the sidebar row.
#[gpui::test]
fn a_pilots_face_clears_its_name(cx: &mut TestAppContext) {
    let vcx = scene("101", nova_kit::units::WINDOW_W, nova_kit::units::WINDOW_H, cx);
    let tip = vcx.debug_bounds("pilot-tip:Lead | Leads the team").expect("Lead's face on the sidebar");
    let name = (0..12)
        .filter_map(|i| vcx.debug_bounds(Box::leak(format!("dm-name-{i}").into_boxed_str())))
        .find(|n| n.top() < tip.bottom() && tip.top() < n.bottom())
        .expect("Lead's name beside its face");
    assert!(tip.right() <= name.left(), "the face {tip:?} ends before the name {name:?}");
}

/// 13 ("At the top, the CTO kind of small"): a Pilot's name in its chat's top bar reads at the screen title's 17, its
/// face 24, larger than a room's 14 pill name.
#[gpui::test]
fn a_pilots_name_in_its_top_bar_is_the_screen_title(cx: &mut TestAppContext) {
    use crate::chat::dm::{HEAD_TITLE, PILOT_LEAD, PILOT_TITLE};
    assert!(PILOT_TITLE.size >= 17.0 && PILOT_TITLE.size > HEAD_TITLE.size && PILOT_LEAD >= 24.0, "17 and a 24 face");
    cx.update(nova_kit::init);
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(nova_shell::Route::Dm("Lead".into()), Chrome::Mac));
    vcx.run_until_parked();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    let name = vcx.debug_bounds("title-pill-clip").expect("the Pilot's name");
    assert!(f(name.size.height) >= nova_kit::typeface::line_of(PILOT_TITLE) - 0.5, "drawn at the title's line: {name:?}");
}

/// 13 (bottom-left usage: "not a fan whatsoever", the side panel's is clean): the footer's usage is Details' quiet
/// meters, not a card per product. Contract change (Max, Nov 30: "one row per provider... each limit window the provider
/// reports (5-hour, weekly) as a thin bar with 38% used and resets 3:40 PM; a provider with no window says No limit
/// reported"; was one line per product with its share left, Cursor left out): a provider's row is its product over one
/// quiet line per window, and Cursor says it reports none. Contract change (Max, Nov 30 00:41: each window one row of
/// its label, the bar and "just the percentage"; was the share used over its bar): the percent on the bar's line.
#[gpui::test]
fn the_footer_usage_is_one_quiet_line_per_product(cx: &mut TestAppContext) {
    use nova_kit::overlays::place::Rect;
    cx.update(nova_kit::init);
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(nova_shell::Route::NewThread, Chrome::Mac));
    vcx.run_until_parked();
    vcx.update(|w, cx| crate::pages::foundations::usage_corner::open(Rect { x: 20., y: 600., w: 176., h: 40. }, w, cx));
    vcx.run_until_parked();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    let name = vcx.debug_bounds("usage-product-acc_claude_work:Claude Code").expect("the product");
    let window = vcx.debug_bounds("usage-window-acc_claude_work-session").expect("Claude's session");
    let used = vcx.debug_bounds("usage-pct-acc_claude_work-session:71%").expect("its share used");
    let bar = vcx.debug_bounds("usage-bar-acc_claude_work-session").expect("its bar");
    assert!(window.top() >= name.bottom() && f32::from(window.size.height) <= 28.0, "one line under the product: {window:?}");
    assert!(used.left() >= bar.right() && used.top() < bar.bottom() && bar.top() < used.bottom(), "the percent on the bar's line, after it: {used:?} {bar:?}");
    assert!(vcx.debug_bounds("usage-reset-acc_claude_work").is_none(), "no old reset line");
    // Walk 23:21: "drop the extra 'In use'".
    assert!(vcx.debug_bounds("usage-in-use-acc_claude_work").is_none(), "no In use on the footer's rows");
    // Walk r6 (Max: "I don't like this Cursor 4 runs, 61k tokens"): still no runs or tokens; Cursor now says only that it
    // reports no limit.
    assert!(vcx.debug_bounds("usage-nolimit-acc_cursor_personal").is_some() && vcx.debug_bounds("usage-none-acc_cursor_personal").is_none(), "Cursor: No limit reported");
    let _ = Modifiers::none();
}

/// 45 ("I'd love to edit the coding thread by just opening the details on the right and just touching it there"): a
/// coding thread's Details opens on a Thread block whose name is pressed into a field (Enter saves), whose model row
/// opens the model menu (model and effort) and whose project row opens Move to project.
#[gpui::test]
fn a_coding_threads_details_edit_its_name_model_and_project(cx: &mut TestAppContext) {
    let vcx = scene("201", nova_kit::units::WINDOW_W, nova_kit::units::WINDOW_H, cx);
    let key = crate::pages::surfaces::SAMPLE_THREAD;
    let view = vcx.update(|_, cx| crate::chat::thread(key, cx));
    // The pane slides in and menus grow: wait the motion out before aiming or reading (as the Pilot's Details tests do).
    let settle = |vcx: &mut VisualTestContext| {
        for _ in 0..3 {
            vcx.update(|w, cx| w.draw(cx).clear(cx));
        }
        nova_kit::motion::run_out();
        vcx.update(|w, cx| w.simulate_next_frame(cx));
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
    };
    view.update(vcx, |v, cx| v.toggle_details(cx));
    settle(vcx);
    let at = |vcx: &mut VisualTestContext, sel: &'static str| vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn")).center();
    let open_id = |vcx: &mut VisualTestContext| vcx.update(|_, cx| nova_kit::overlays::open_id(cx).map(|s| s.to_string()));
    let p = at(vcx, "details-thread-model");
    vcx.simulate_click(p, Modifiers::none());
    settle(vcx);
    assert_eq!(open_id(vcx).as_deref(), Some(crate::pages::foundations::composer::SELECTOR_ID), "the model row opens the box's model menu (model and effort)");
    vcx.update(|w, cx| nova_kit::overlays::close(w, cx));
    settle(vcx);
    let p = at(vcx, "details-thread-project");
    vcx.simulate_click(p, Modifiers::none());
    settle(vcx);
    assert_eq!(open_id(vcx).as_deref(), Some(crate::pages::foundations::sidebar_menu::MOVE_MENU), "the project row opens Move to project");
    vcx.update(|w, cx| nova_kit::overlays::close(w, cx));
    settle(vcx);
    let p = at(vcx, "details-thread-name");
    vcx.simulate_click(p, Modifiers::none());
    settle(vcx);
    assert!(vcx.debug_bounds("details-thread-name-field").is_some(), "the name becomes a field");
    vcx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" });
    vcx.simulate_input("Checkout form");
    vcx.simulate_keystrokes("enter");
    settle(vcx);
    assert_eq!(view.read_with(vcx, |v, _| v.model.name.to_string()), "Checkout form", "Enter saves the new name");
    assert!(vcx.debug_bounds("details-thread-name-field").is_none(), "and the row reads again");
}

/// Owner, Nov 28 20:49 (01.png, Large text): "Just some overlapping elements." The sidebar's rows scroll under the pinned
/// head, so their scroller starts at the head's foot: what clips a row, a working Pilot's moving face drawn on the motion
/// stage included, ends there instead of letting the face land over the workspace switcher.
#[gpui::test]
fn the_sidebar_rows_are_clipped_at_the_pinned_head(cx: &mut TestAppContext) {
    let vcx = scene("101", nova_kit::units::WINDOW_W, nova_kit::units::WINDOW_H, cx);
    let head = vcx.debug_bounds("sb-head").expect("the pinned head");
    let scroll = vcx.debug_bounds("sidebar-scroll").expect("the rows' scroller");
    assert!((f(scroll.top()) - f(head.bottom())).abs() < 0.5, "the scroller starts under the head: {scroll:?} vs {head:?}");
}

/// Owner, Nov 28 20:49 (01.png): on a two-line channel row "the '#' glyph lands on the second line ('# Working') instead
/// of beside the name". The glyph heads the name's line; the second line is the newest message (lane C).
#[gpui::test]
fn a_two_line_channels_glyph_sits_beside_its_name(cx: &mut TestAppContext) {
    let vcx = scene("101", nova_kit::units::WINDOW_W, nova_kit::units::WINDOW_H, cx);
    let glyph = vcx.debug_bounds("sb-meta-place-site-launch").expect("site-launch's glyph");
    let name = vcx.debug_bounds("ch-site-launch-label").expect("its name");
    let line = vcx.debug_bounds("sb-session-line-site-launch").expect("its second line");
    let mid = |b: gpui::Bounds<gpui::Pixels>| f(b.top()) + f(b.size.height) / 2.;
    assert!((mid(glyph) - mid(name)).abs() < 2.0, "on the name's line: {glyph:?} vs {name:?}");
    assert!(glyph.right() <= name.left(), "before the name: {glyph:?} vs {name:?}");
    assert!(glyph.bottom() <= line.top(), "not on the second line: {glyph:?} vs {line:?}");
}

/// Owner, Nov 28 20:49 (01.png, Large text): "a tooltip must not cover the list it labels". A channel whose project tag
/// does not fit shows no hover tooltip (one drawn under the pointer covered the next row's name).
#[gpui::test]
fn a_sidebar_rows_hover_draws_no_tooltip_over_the_list(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_kit::theme::set_text_size(nova_kit::typeface::TextSize::Large, cx);
    });
    let route = (crate::registry::find("101").expect("the scene").route)();
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(route, Chrome::Mac));
    vcx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_MIN_W), gpui::px(nova_kit::units::WINDOW_H)));
    vcx.run_until_parked();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    let tag_left_off = vcx.debug_bounds("sb-project-site-launch").is_none();
    vcx.simulate_mouse_move(gpui::point(gpui::px(1.), gpui::px(1.)), None, Modifiers::none());
    vcx.executor().advance_clock(std::time::Duration::from_millis(600));
    vcx.run_until_parked();
    let at = vcx.debug_bounds("ch-site-launch-label").expect("site-launch's name").center();
    vcx.simulate_mouse_move(at, None, Modifiers::none());
    vcx.executor().advance_clock(std::time::Duration::from_millis(600));
    vcx.run_until_parked();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    let tip = vcx.debug_bounds("tooltip-Website launch");
    vcx.update(|_, cx| nova_kit::theme::set_text_size(nova_kit::typeface::TextSize::Default, cx));
    assert!(tag_left_off, "control: at Large in the smallest window the project tag is left off the row");
    assert!(tip.is_none(), "no tooltip over the list: {tip:?}");
}

/// Lane C's shots (Nov 28, 102): the last Threads row was cut in half by the "2 working" footer, so the list met it
/// through a fade, which was then made short and low (owner: "I'd love to hug the bottom left a little
/// more"). Contract change (owner: "a bunch of random jitter stuff bottom left": the
/// fade let a cut row's top show through): the list ends on a whole row, with no fade, as low as a whole row allows:
/// what shows of it ends above the footer's top, less than a row over it.
#[gpui::test]
fn the_list_ends_on_a_whole_row_low_over_the_footer(cx: &mut TestAppContext) {
    let vcx = scene("102", nova_kit::units::WINDOW_W, nova_kit::units::WINDOW_H, cx);
    let floor = vcx.update(|w, _| f(w.viewport_size().height));
    let foot_top = floor - nova_shell::sidebar::foot_h(vcx.debug_bounds("sb-working").is_some());
    let drawn = vcx.debug_selectors();
    assert!(drawn.iter().any(|(n, b)| n.starts_with("sb-") && f(b.bottom()) > foot_top && f(b.top()) < foot_top), "control: rows run under the footer");
    assert!(vcx.debug_bounds("sb-foot-fade").is_none(), "no fade over the footer");
    let end = vcx.debug_selectors_visible().into_iter().filter(|(n, v)| (n.starts_with("sb-row-") || n.starts_with("sb-dm-")) && v.size.height > gpui::px(0.)).map(|(_, v)| f(v.bottom())).fold(0.0_f32, f32::max);
    assert!(end <= foot_top + 0.5 && foot_top - end < nova_shell::sidebar::ROW_H * 2.0, "the list ends low and whole: at {end} over the footer at {foot_top}");
}

/// The lowest row the sidebar's scroller paints (what lies between it and its end mark), the fade over the foot, and
/// the foot's top edge. A drop zone is a target, not a row.
fn sidebar_end(vcx: &mut VisualTestContext) -> (String, gpui::Bounds<gpui::Pixels>, Option<gpui::Bounds<gpui::Pixels>>, f32) {
    let drawn = vcx.debug_selectors();
    let at = |name: &str| drawn.iter().position(|(n, _)| n == name).unwrap_or_else(|| panic!("{name} is drawn"));
    let (a, z) = (at("sidebar-scroll"), at("sidebar-scroll-end"));
    let (name, last) = drawn[a + 1..z].iter().filter(|(n, b)| n != "sb-end" && b.size.height > gpui::px(2.)).max_by(|x, y| f(x.1.bottom()).total_cmp(&f(y.1.bottom()))).cloned().expect("the list paints rows");
    let fade = drawn.iter().find(|(n, _)| n == "sb-foot-fade").map(|(_, b)| *b);
    let busy = drawn.iter().any(|(n, _)| n == "sb-working");
    let floor = vcx.update(|w, _| f(w.viewport_size().height));
    (name, last, fade, floor - nova_shell::sidebar::foot_h(busy))
}

/// Whether the list, scrolled to its end, leaves its last row whole above the foot with no fade drawn over it, and
/// stops there: its end pad above the foot, not more.
fn ends_above_the_foot(last: gpui::Bounds<gpui::Pixels>, fade: Option<gpui::Bounds<gpui::Pixels>>, foot_top: f32) -> bool {
    let gap = foot_top - f(last.bottom());
    (-0.5..=nova_shell::sidebar::LIST_END + 0.5).contains(&gap) && fade.is_none_or(|fade| fade.top() >= last.bottom())
}

/// Walk r5 (scene 213 at 720): the People list's last row ("Alex Kim") was cut in half by the "2 working" footer, before
/// and after a lane's fix. That cut was the list's scrolling edge at rest; scrolled to its end, the list stopped a whole
/// head's height (about 100) above the foot, as the scroller counted its rows' head offset as content. At every width and
/// text size, scrolled to its end, the last row lies wholly above the foot's top edge, the list stops at its end pad,
/// and the fade softens only a scrolling edge, never a row at rest.
#[gpui::test]
fn scrolled_to_its_end_the_sidebars_last_row_is_whole_above_the_foot(cx: &mut TestAppContext) {
    use nova_kit::typeface::TextSize;
    // Control: a row ending inside the foot, or under the fade, is caught.
    let b = |top: f32, h: f32| gpui::Bounds::new(gpui::point(gpui::px(12.), gpui::px(top)), gpui::size(gpui::px(200.), gpui::px(h)));
    assert!(!ends_above_the_foot(b(770., 52.), None, 794.), "a row cut by the foot is caught");
    assert!(!ends_above_the_foot(b(700., 52.), Some(b(740., 24.)), 794.), "a fade over a whole row is caught");
    assert!(!ends_above_the_foot(b(598., 52.), None, 794.), "a list that stops a head's height short of the foot is caught");
    assert!(ends_above_the_foot(b(702., 52.), None, 794.), "a whole row at its end pad clears");
    let mut bad = Vec::new();
    for w in [nova_kit::units::WINDOW_MIN_W, nova_kit::units::WINDOW_W] {
        for size in [TextSize::Small, TextSize::Default, TextSize::Large] {
            cx.update(|cx| {
                nova_kit::init(cx);
                nova_kit::theme::set_text_size(size, cx);
                cx.set_reduce_motion(true);
            });
            let route = (crate::registry::find("213").expect("the scene").route)();
            let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(route, Chrome::Mac));
            vcx.simulate_resize(gpui::size(gpui::px(w), gpui::px(nova_kit::units::WINDOW_H)));
            vcx.run_until_parked();
            vcx.update(|w, cx| w.draw(cx).clear(cx));
            let over = vcx.debug_bounds("sidebar-scroll").expect("the list").center();
            for _ in 0..3 {
                vcx.simulate_event(gpui::ScrollEvent { position: over, delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-20000.))), ..Default::default() });
                vcx.run_until_parked();
                vcx.update(|w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx)
                });
            }
            let (name, last, fade, foot_top) = sidebar_end(vcx);
            if !ends_above_the_foot(last, fade, foot_top) {
                bad.push(format!("{w} {size:?}: {name} ends at {:?}, the foot starts at {foot_top}, fade {fade:?}", last.bottom()));
            }
            vcx.update(|w, cx| {
                nova_kit::overlays::reset(w, cx);
                w.remove_window()
            });
            cx.update(|cx| nova_kit::theme::set_text_size(TextSize::Default, cx));
        }
    }
    assert!(bad.is_empty(), "the list's end does not meet the foot:\n{}", bad.join("\n"));
}

/// Walk 23:21 ("I opened the settings and it got smaller, but it's so ridiculously hyper small now. It looks almost
/// unusable."): the card is a desktop settings window, held inside the window by its margin, and still readable on a
/// 720 window. Contract change (owner, walk Nov 29: "Settings is okay, but I'd like it a little bit bigger", then
/// "Settings, I can't really tell if it got bigger"; the coordinator's call: about 88% of the window, capped near
/// 1600): on a 1728 x 1080 window the card takes 88% of it each way (was 860 to 960 by 600 to 720). Bigger never
/// means smaller: on the 720 window the card still reaches its margin, as it did (88% there left it 38 narrower).
#[gpui::test]
fn settings_is_a_desktop_sized_window(cx: &mut TestAppContext) {
    use crate::pages::settings::sheet::{EDGE, MAX_H, MAX_W, SHARE};
    let vcx = scene("101", 1728., 1080., cx);
    vcx.simulate_keystrokes("secondary-,");
    vcx.run_until_parked();
    // Walk r6 (owner: "very important how screens should open up"): the card now rises 16 px into place over
    // SHEET_IN, so its size and margins are read once that entrance has run out.
    nova_kit::motion::run_out();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    let big = vcx.debug_bounds("settings-sheet").expect("the Settings card");
    let (w, h) = (f(big.size.width), f(big.size.height));
    let want = ((1728. * SHARE).min(MAX_W), (1080. * SHARE).min(MAX_H));
    assert!((w - want.0).abs() <= 1. && (h - want.1).abs() <= 1., "88% of the window each way, {want:?}: {big:?}");
    assert!(w > 960. && h > 720., "bigger than the 960 x 720 card it was: {big:?}");
    vcx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_MIN_W), gpui::px(720.)));
    vcx.run_until_parked();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    let small = vcx.debug_bounds("settings-sheet").expect("the Settings card at 720");
    assert!(f(small.left()) >= EDGE - 0.5 && f(small.right()) <= nova_kit::units::WINDOW_MIN_W - EDGE + 0.5, "inside the margin: {small:?}");
    assert!(f(small.top()) >= EDGE - 0.5 && f(small.bottom()) <= 720. - EDGE + 0.5, "inside the margin: {small:?}");
    assert!(f(small.size.height) >= 600., "readable at 720: {small:?}");
    let reach = nova_kit::units::WINDOW_MIN_W - 2. * EDGE;
    assert!(f(small.size.width) >= reach - 0.5 && f(small.size.height) >= 720. - 2. * EDGE - 0.5, "out to the margin at 720: {small:?}");
}

/// Walk 23:21 ("The pilots still look small... Look how big theirs was... make sure that's actually consistent";
/// "Make the Pilot face fill the two-line row (about 32 px at Default text, scaling with text size), same size in
/// every list that shows a Pilot"): the drawn face on a sidebar Pilot row is 32, inside its row and clear of its name,
/// and Home's Needs you deck wears the same face.
#[gpui::test]
fn a_pilots_face_fills_its_two_line_row_in_every_list(cx: &mut TestAppContext) {
    let _ = crate::pages::home::scene(crate::pages::home::Preset::Waiting);
    let vcx = scene("101", nova_kit::units::WINDOW_W, 1100., cx);
    // The Pilots block's row (Lead's face also stands, small, in a group's stack under People).
    let tip = vcx.debug_bounds("sb-bot-mark-Lead").expect("Lead's face on the sidebar");
    // Contract change, walk r5 (owner, Nov 29, 02.png: "that's how big the pilots thing should be"): the sidebar's box
    // is 40, so its mark inks a person's 32 disc (was 32). Contract change, walk r5 lane M1's flat tile (orchestrator,
    // Nov 29: "Size the Pilot and People rows with the new marks in place"): the box that inks 32 is 36 (was 40).
    assert!((f(tip.size.height) - 36.).abs() <= 0.5 && (f(tip.size.width) - 36.).abs() <= 0.5, "a 36 face: {tip:?}");
    assert_eq!(nova_shell::sidebar::mark_ink(f(tip.size.width)), 32., "its mark inks the 32 face");
    let row = vcx.debug_bounds("sb-dm-0").expect("Lead's row");
    assert!(tip.top() >= row.top() && tip.bottom() <= row.bottom(), "the face {tip:?} sits inside its row {row:?}");
    let name = vcx.debug_bounds("dm-name-0").expect("Lead's name");
    assert!(tip.right() <= name.left(), "the face {tip:?} ends before the name {name:?}");
    vcx.update(|w, cx| {
        nova_shell::navigate(nova_shell::Route::Home, w, cx);
    });
    vcx.run_until_parked();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    let deck = vcx.debug_bounds("home-deck-face").expect("the asker's face on Home");
    assert!((f(deck.size.height) - 32.).abs() <= 0.5, "Home's deck wears the same face: {deck:?}");
}

/// Walk r4 call (orchestrator, Nov 28): when the page is too narrow for both panes, the split surface shows one pane at a
/// time with a switch, never a squeezed chat column. At the 720 window with Large text the code pane covers the page
/// from its left edge, no divider stands under the sidebar's edge, and its back arrow switches to the chat.
#[gpui::test]
fn a_narrow_split_surface_shows_one_pane_at_a_time(cx: &mut TestAppContext) {
    let vcx = scene("216", nova_kit::units::WINDOW_MIN_W, 720., cx);
    vcx.update(|w, cx| {
        nova_kit::theme::set_text_size(nova_kit::typeface::TextSize::Large, cx);
        w.refresh();
    });
    vcx.run_until_parked();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    let side = vcx.debug_bounds("sb-head").expect("the sidebar");
    assert!(vcx.debug_bounds("pane-divider").is_none(), "no divider beside a chat with no room");
    assert!(vcx.debug_bounds("pane-chat").is_none(), "no squeezed chat column");
    let back = vcx.debug_bounds("pane-close").expect("the pane's back arrow");
    assert!(back.left() >= side.right(), "the switch is on the page: {back:?}");
    vcx.simulate_click(back.center(), Modifiers::none());
    vcx.run_until_parked();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    assert!(vcx.debug_bounds("pane-close").is_none(), "the switch shows the chat");
    vcx.update(|_, cx| nova_kit::theme::set_text_size(nova_kit::typeface::TextSize::Default, cx));
}

/// Walk r4 (orchestrator, Nov 29: "add a dim backdrop behind the Settings card: right now the sidebar's cut text shows
/// at the card's edge"; then "a pale wash in light, keep the black dim in dark"): Settings stands on the deep backdrop
/// over the whole window. In light it washes what it covers towards the page (a black dim left black text as sharp);
/// in dark it dims, deeper than a dialog's scrim.
#[gpui::test]
fn settings_stands_on_a_deep_backdrop(cx: &mut TestAppContext) {
    let (light, dark) = (nova_kit::theme::Theme::light(), nova_kit::theme::Theme::dark());
    // Black text under the wash: what shows is the wash over it, so its contrast with the washed ground is small.
    let text_under = (1. - light.scrim_deep.a) * 0. + light.scrim_deep.a * light.scrim_deep.l;
    assert!(light.scrim_deep.l >= 0.85 && text_under >= 0.7, "light washes pale: {:?} leaves black text at {text_under}", light.scrim_deep);
    assert!(dark.scrim_deep.l <= 0.05 && dark.scrim_deep.a >= 0.6 && dark.scrim_deep.a > dark.scrim.a, "dark dims, deeper than a dialog's: {:?}", dark.scrim_deep);
    let vcx = scene("101", nova_kit::units::WINDOW_W, nova_kit::units::WINDOW_H, cx);
    vcx.simulate_keystrokes("secondary-,");
    vcx.run_until_parked();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    let back = vcx.debug_bounds("modal-scrim-deep").expect("Settings' backdrop");
    assert!(f(back.left()) <= 0.5 && f(back.top()) <= 0.5, "from the window's corner: {back:?}");
    assert!(f(back.right()) >= nova_kit::units::WINDOW_W - 0.5 && f(back.bottom()) >= nova_kit::units::WINDOW_H - 0.5, "over the whole window: {back:?}");
    assert!(vcx.debug_bounds("modal-scrim").is_none(), "not a dialog's lighter scrim");
}
