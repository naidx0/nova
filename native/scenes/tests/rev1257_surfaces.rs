//! Review of PR 1257 (#1029 surfaces on kit buttons). Written from the done-when, not from the builder's tests:
//! a converted control still fires its action, and nothing moves vertically against the reference.

use gpui::{px, size, Modifiers, TestAppContext, VisualTestContext};
use nova_kit::units::{WINDOW_H, WINDOW_W};
use nova_scenes::pages::surfaces::scene_route;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

/// Fails the test process with `why` unless the returned guard is dropped within `secs`: a redraw loop never parks, so
/// without it the test hangs until nextest's five-minute limit. One process per test (nextest), so the exit is the
/// test's alone.
fn deadline(secs: u64, why: &'static str) -> impl Drop {
    struct Done(std::sync::Arc<std::sync::atomic::AtomicBool>);
    impl Drop for Done {
        fn drop(&mut self) {
            self.0.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let seen = done.clone();
    std::thread::spawn(move || {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(secs);
        while std::time::Instant::now() < end {
            if seen.load(std::sync::atomic::Ordering::SeqCst) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        eprintln!("DEADLINE: not done in {secs} s: {why}");
        std::process::exit(101);
    });
    Done(done)
}

fn open(cx: &mut TestAppContext, route: Route) -> &mut VisualTestContext {
    cx.update(|cx| nova_kit::theme::init(cx));
    let (_, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    vcx.simulate_resize(size(px(WINDOW_W), px(WINDOW_H)));
    vcx.run_until_parked();
    vcx
}

fn settle(cx: &mut VisualTestContext) {
    // The tray's drawer tween reads the motion clock: move it on past the tween, a second at a time.
    thread_local!(static NOW: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) });
    for _ in 0..4 {
        let now = NOW.with(|n| {
            let t = n.get().unwrap_or_else(std::time::Instant::now) + std::time::Duration::from_millis(400);
            n.set(Some(t));
            t
        });
        nova_kit::motion::set_virtual_now(Some(now));
        // A test window draws no animation frames: the thread draws again as a frame would ask it to.
        cx.update(|_, cx| nova_scenes::chat::thread("signup-form", cx).update(cx, |_, cx| cx.notify()));
        cx.executor().advance_clock(std::time::Duration::from_millis(40));
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }
}

/// Contract change (SURFACES, Max, Nov 23 night, after T3 Code): in a coding thread a message that waits is a ghost
/// bubble at the thread's foot, right-aligned over the chat box, with "Queued" under it; no chip, no popover. Its
/// remove shows under the pointer and takes it out. (The chip and its popover were Nov 22's; Grok's chat box.)
#[gpui::test]
fn the_queue_in_a_coding_thread_is_a_ghost_bubble_with_its_remove(cx: &mut TestAppContext) {
    let cx = open(cx, scene_route("changes"));
    settle(cx);
    assert!(cx.debug_bounds("queue-chip").is_none() && cx.debug_bounds("queue-pop").is_none(), "no chip and no popover");
    let boxed = cx.debug_bounds("composer-signup-form-box").expect("the chat box");
    let ghost = cx.debug_bounds("ghost-0").expect("the queued message is a ghost");
    let meta = cx.debug_bounds("ghost-meta-0").expect("with Queued under it");
    assert!(ghost.bottom() <= boxed.top() && f32::from(boxed.right() - ghost.right()) <= 8.0, "over the box at its right: {ghost:?} over {boxed:?}");
    assert!(meta.top() >= ghost.bottom(), "Queued under the bubble");
    assert!(cx.debug_bounds("tray-row").is_none(), "a thread with no goal draws no goal bar");
    cx.simulate_mouse_move(ghost.center(), None, Modifiers::none());
    settle(cx);
    let del = cx.debug_bounds("signup-form-g-del-0").expect("the remove");
    cx.simulate_click(del.center(), Modifiers::none());
    cx.run_until_parked();
    settle(cx);
    assert!(cx.debug_bounds("ghost-0").is_none(), "removed, and the ghost goes");
}

/// Review 13 §1: the queued ghost's Steer shows at rest, at full ink on the ghost's own line; edit and remove still
/// wait for the pointer. (The one click that steers: chat::turn's one_click_on_the_ghosts_steer_at_rest_steers.)
#[gpui::test]
fn the_ghost_steer_shows_at_rest(cx: &mut TestAppContext) {
    assert_eq!(nova_scenes::chat::ghost::steer_alpha(0.0), 1.0, "Steer is whole at rest");
    assert_eq!(nova_scenes::chat::ghost::tools_alpha(0.0), 0.0, "edit and remove come on hover");
    let cx = open(cx, scene_route("changes"));
    settle(cx);
    let meta = cx.debug_bounds("ghost-meta-0").expect("Queued under the ghost");
    let steer = cx.debug_bounds("queue-pill-Steer now").expect("its Steer");
    assert!(meta.contains(&steer.center()), "Steer sits on the ghost's own line: {steer:?} in {meta:?}");
}

/// The pane close still closes the pane; the click lands on the kit button, not on the wrapper around it.
#[gpui::test]
fn pane_close_closes_the_pane(cx: &mut TestAppContext) {
    let cx = open(cx, scene_route("changes"));
    assert!(cx.debug_bounds("pane-tabs").is_some());
    let g = cx.debug_bounds("pane-close-glyph").expect("the close glyph is drawn");
    let w = cx.debug_bounds("pane-close").expect("the close wrapper is drawn");
    assert_eq!(g.center(), w.center(), "the wrapper hugs the button: a click on the debug selector hits the glyph");
    cx.simulate_click(g.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("pane-tabs").is_none(), "closing the pane removes its tabs");
}

/// Contract change (Max, Nov 27 walk, as Reason draws it): the model is the quiet words and a chevron inside the chat
/// box, before send, at every width with the pane open or closed; where the thread runs is Details' Workspace.
#[gpui::test]
fn the_model_is_in_the_box_at_every_width(cx: &mut TestAppContext) {
    let cx = open(cx, scene_route("changes"));
    let mut widths = Vec::new();
    for (pane, w) in [true, false].into_iter().flat_map(|p| [WINDOW_W, 1100.0, 960.0, 840.0, nova_kit::units::WINDOW_MIN_W].map(|w| (p, w))) {
        if !pane && cx.debug_bounds("pane-close-glyph").is_some() {
            let g = cx.debug_bounds("pane-close-glyph").unwrap();
            cx.simulate_click(g.center(), Modifiers::none());
            cx.run_until_parked();
        }
        cx.simulate_resize(size(px(w), px(WINDOW_H)));
        cx.run_until_parked();
        for _ in 0..3 {
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx)
            });
        }
        // PC audit ui-r1 row 1 (contract change): where the chat beside the pane would be too narrow for the pane's
        // header, the pane covers the chat; there is no box to measure. With room it never does.
        // Walk r4 (orchestrator, Nov 28: one pane at a time with a switch): a covered chat is not drawn at all.
        if pane && cx.debug_bounds("pane-chat").is_none_or(|c| f32::from(c.size.width) < 1.0) {
            assert!(w < 1100.0, "{w}: the pane covers the chat only where it lacks the room");
            continue;
        }
        // Max, Nov 27 walk: the model is the box's tail, quiet words then a chevron, before send; nothing under the box.
        let mut at = |sel: &'static str| cx.debug_bounds(sel).unwrap_or_else(|| panic!("{w}: no {sel}"));
        let (model, words, boxed, send) = (at("composer-signup-form-model"), at("composer-signup-form-model-name"), at("composer-signup-form-box"), at("composer-signup-form-send-slot"));
        assert!(model.top() >= boxed.top() && model.bottom() <= boxed.bottom() && model.left() >= boxed.left(), "{w}: in the box: {model:?} in {boxed:?}");
        assert!(words.left() >= model.left() && words.right() < model.right(), "{w}: the name, then its chevron: {words:?} in {model:?}");
        assert!(model.right() <= send.left(), "{w}: before send");
        assert!(cx.debug_bounds("thread-strip").is_none() && cx.debug_bounds("strip-folder").is_none(), "{w}: nothing under the box");
        widths.push((pane, w, f32::from(model.size.width), cx.debug_bounds("composer-signup-form-model-level").is_some()));
    }
    // The level gives way first where the box is short of room; a free column shows both.
    assert!(widths.iter().any(|(pane, w, _, level)| !pane && *w >= 840.0 && *level), "control: a free column shows the model and level");
}

/// The queue chip and its popover read in light and dark: the word and Steer now's words at 4.5:1 or more on what
/// they sit on, the count and the queued mark as muted but there.
#[gpui::test]
fn the_queue_chip_reads_in_both_themes(_cx: &mut TestAppContext) {
    let hex = |c: gpui::Hsla| {
        let r = gpui::Rgba::from(c);
        let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
        b(r.r) << 16 | b(r.g) << 8 | b(r.b)
    };
    use nova_kit::marks::palette::contrast;
    use nova_scenes::chat::tray::{queued_icon_ink, queued_text_ink, steer_ink};
    for t in [nova_kit::Theme::light(), nova_kit::Theme::dark()] {
        let m = format!("{:?}", t.mode);
        let (page, pop) = (hex(t.bg), hex(t.raised));
        assert!(contrast(hex(t.text1), page) >= 7.0, "{m}: Queued reads on the page");
        assert!(contrast(hex(t.text3), page) >= 3.0, "{m}: the count is muted but there ({:.1})", contrast(hex(t.text3), page));
        assert!(contrast(hex(steer_ink(&t)), pop) >= 4.5, "{m}: Steer now's words read in the popover ({:.1})", contrast(hex(steer_ink(&t)), pop));
        assert!(contrast(hex(queued_text_ink(&t)), pop) >= 4.5, "{m}: the queued words read in the popover");
        assert!(contrast(hex(queued_icon_ink(&t)), pop) >= 3.0, "{m}: the queued mark reads as a mark ({:.1})", contrast(hex(queued_icon_ink(&t)), pop));
        assert!(contrast(hex(t.selected), pop) > 1.07, "{m}: the hovered row shows in the popover");
    }
}

/// Contract change (Max, Nov 27 walk: nothing under any box): the box's tail is its last group, right before send, and
/// the words keep their room before it. Was the_strip_under_the_box_spreads_out.
#[gpui::test]
fn the_tail_ends_the_box_before_send(cx: &mut TestAppContext) {
    let cx = open(cx, scene_route("changes"));
    settle(cx);
    for gone in ["strip-context", "thread-strip", "strip-model", "strip-branch"] {
        assert!(cx.debug_bounds(gone).is_none(), "no {gone}");
    }
    let mut at = |sel: &'static str| cx.debug_bounds(sel).unwrap_or_else(|| panic!("no {sel}"));
    // Contract change ("I said I want to migrate to the Reason Machines one where it's double lined... for every type of messaging format... except for pilots and DMs"): a coding thread's box rests as the two layers, its words over the row.
    let (model, send, text) = (at("composer-signup-form-model"), at("composer-signup-form-send-slot"), at("composer-signup-form-words"));
    let gap = f32::from(send.left()) - f32::from(model.right());
    assert!((gap - nova_kit::controls::composer::TAIL_GAP).abs() <= 0.5, "the tail stands {} before send: {gap}", nova_kit::controls::composer::TAIL_GAP);
    // Contract change (owner, Nov 29 12:50: "it's still too thick... Reason Machines and Grokbot were much thinner";
    // walk r5 had the words over the tail's row): at rest the box is Reason's one row, the words ending before the tail.
    assert!(text.bottom() <= model.top() + gpui::px(0.5), "the words stand over the tail's row: {text:?} {model:?}");
}

/// Review 12 §3 and its amendment (rewrites the 38 and 26 of Nov 22): the box is BRAND's 40 with round buttons of 32, one line, its fill
/// still lets what scrolls under it show faintly.
#[gpui::test]
// Contract change (Max, Nov 27 walk: Reason's 32 controls, no mic until dictation ships): round buttons of 32.
// Contract change (owner, Nov 27 23:32, Reason's send bar): measured, Reason's box is 46 with a 28 send circle.
// Contract change (owner's third walk, Nov 28: send "bigger if anything"): round buttons of 32 again, 7 in.
fn the_box_is_46_with_round_buttons_of_32(cx: &mut TestAppContext) {
    let cx = open(cx, scene_route("changes"));
    for _ in 0..3 {
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }
    use nova_kit::controls::composer::{FILL_ALPHA, PILL_H, SEND_D};
    let boxed = cx.debug_bounds("composer-signup-form-box").expect("the chat box");
    // Contract change (walk r5, owner Nov 29: "the Reason Machines kind of double-layered thicker chat box ...
    // universal", "it looks thick and big instead of a little bit longer"; walk r4 C had made the pill 52 high with round
    // buttons of 36): round buttons of 28 (Reason's, 09).
    // Contract change (owner, Nov 29 12:50: "it's still too thick... Reason Machines and Grokbot were much thinner"): at rest the box is Reason's one row, 46.
    // Contract change ("I prefer it in channels as well, maybe just pilots can have a different one"; "It looks OK for a pilot DM in general"): a coding thread's box rests as the two layers, one line of words over the
    // row; the one row stays 46 (a Pilot's DM). Contract change ("the circle should get bigger"): 32.
    use nova_kit::controls::composer::ONE_LINE_H;
    assert!((f32::from(boxed.size.height) - ONE_LINE_H).abs() < 0.5 && PILL_H == 46.0, "two layers, {ONE_LINE_H} high: {boxed:?}");
    assert!((0.65..0.8).contains(&FILL_ALPHA), "translucent, content shows faintly behind it: {FILL_ALPHA}");
    assert!(SEND_D == 32.0, "round buttons of 32");
    // Max, Nov 22 (Grok's box): "centred, slick, wide, send button, all the icons centred". The + and send are
    // round buttons of one size on one line, the + as far in from the left as send from the right. Contract change
    // (walk r5): that line is the row under the words, EDGE up from the box's foot (was the pill's centre line).
    use nova_kit::controls::composer::EDGE;
    let mid = f32::from(boxed.bottom()) - EDGE - SEND_D / 2.0;
    assert!(cx.debug_bounds("composer-signup-form-mic").is_none(), "no mic");
    let mut at = |sel: &'static str| cx.debug_bounds(sel).unwrap_or_else(|| panic!("no {sel}"));
    let (plus, send) = (at("composer-signup-form-add"), at("composer-signup-form-send-slot"));
    for (what, b) in [("+", plus), ("send", send)] {
        assert!((f32::from(b.center().y) - mid).abs() <= 0.5, "the {what} on the box's centre line: {b:?} in {boxed:?}");
        assert!((f32::from(b.size.width) - SEND_D).abs() < 0.5 && (f32::from(b.size.height) - SEND_D).abs() < 0.5, "the {what} is a {SEND_D} round button: {b:?}");
    }
    let (left, right) = (f32::from(plus.left() - boxed.left()), f32::from(boxed.right() - send.right()));
    assert!((left - EDGE).abs() <= 1.0 && (right - EDGE).abs() <= 1.0, "even ends: + {left} in, send {right} in");
    assert!(plus.right() < send.left(), "the + at the left, send at the right");
    // Contract change (owner, Nov 29 12:50: "it's still too thick... Reason Machines and Grokbot were much thinner"; walk r5 had the words over the row): at rest the words sit on the
    // row's centre line between the + and send, as Reason's.
    // Contract change ("I prefer it in channels as well, maybe just pilots can have a different one"; "It looks OK for a pilot DM in general"): the words stand over the row of the + and send.
    let text = at("composer-signup-form-words");
    assert!(text.bottom() <= plus.top() + gpui::px(0.5) && text.left() >= boxed.left(), "the words over the + and send: {text:?}");
}

/// Orchestrator, Nov 22 (103 light): under a goal the chip sat on the tray's bottom edge, jammed against the last step.
/// It sits in the tray's footer: a gap under the last step, inset under the goal's mark, inside the tray, and the same
/// gap over the chat box as the bare queue's in 201.
#[gpui::test]
fn under_a_goal_the_chip_sits_in_the_trays_footer(cx: &mut TestAppContext) {
    let route = nova_scenes::registry::SCENES.iter().find(|s| s.id == "103").map(|s| (s.route)()).expect("scene 103");
    let cx = open(cx, route);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    // Contract change (Max, Nov 26 walk): a channel draws no goal bar and no Queued chip; both are left on a group chat.
    cx.update(|_, cx| nova_scenes::chat::thread("site-launch", cx).update(cx, |v, cx| {
        v.model.kind = nova_scenes::chat::data::Kind::Group;
        v.model.goal = Some(nova_scenes::chat::data::launch_goal());
        cx.notify();
    }));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let chip = cx.debug_bounds("queue-chip").expect("the queue chip");
    let tray = cx.debug_bounds("tray-box").expect("the goal tray");
    let boxed = cx.debug_bounds("composer-site-launch-box").expect("the chat box");
    let last = ["site-launch-step-0", "site-launch-step-1", "site-launch-step-2", "site-launch-step-3", "site-launch-step-4"].into_iter().filter_map(|k| cx.debug_bounds(k)).last().expect("the goal's steps");
    let under = f32::from(chip.top() - last.bottom());
    let over = f32::from(boxed.top() - chip.bottom());
    assert!(under >= nova_scenes::chat::tray::FOOTER_GAP - 0.5, "a gap under the last step: {under}");
    assert!(f32::from(chip.left() - tray.left()) >= nova_scenes::chat::tray::FOOTER_X - 0.5, "inset in the tray: {chip:?} in {tray:?}");
    let bare_gap = nova_scenes::chat::tray::CHIP_ROW_H - nova_scenes::chat::tray::CHIP_H;
    assert!((over - bare_gap).abs() < 0.5, "the same gap over the box as the bare queue's: {over} against {bare_gap}");
}

/// Max (Nov 24 screenshot): the Changes pane's header had a filled Merge pill beside an outlined square "Open in", and
/// History and Ship further down in a third look. BRAND rule 20: one button family. Derived over every button the pane
/// draws: one height, full pills, at most one filled, and one gap between neighbours.
#[gpui::test]
fn the_changes_pane_buttons_are_one_family(cx: &mut TestAppContext) {
    let cx = open(cx, scene_route("changes"));
    settle(cx);
    let sels = ["pane-open-in", "pane-merge", "history-open", "pane-ship"];
    let b: Vec<_> = sels.iter().map(|s| cx.debug_bounds(s).unwrap_or_else(|| panic!("no {s}"))).collect();
    let h0 = f32::from(b[0].size.height);
    for (s, x) in sels.iter().zip(&b) {
        assert!((f32::from(x.size.height) - h0).abs() <= 0.5, "{s} is {} high, Open in {h0}", f32::from(x.size.height));
    }
    let gap = nova_scenes::pages::surfaces::BUTTON_GAP;
    for (l, r, what) in [(0, 1, "Open in to Merge"), (2, 3, "History to Ship")] {
        let g = f32::from(b[r].left() - b[l].right());
        assert!((g - gap).abs() <= 0.5, "{what}: {g}, the family's gap is {gap}");
    }
    // At most one filled button: count the ink fills the size of a pane button.
    let scale = cx.update(|w, _| w.scale_factor());
    let ink = cx.update(|_, cx| nova_kit::ActiveTheme::theme(cx).text1);
    let quads = cx.update(|w, _| w.painted_quads());
    let filled = b.iter().filter(|x| quads.iter().any(|q| {
        (q.bounds.size.height.0 / scale - f32::from(x.size.height)).abs() < 1.5
            && (q.bounds.origin.x.0 / scale - f32::from(x.origin.x)).abs() < 1.5
            && q.background == gpui::Background::from(ink)
    })).count();
    assert!(filled >= 1, "control: Merge's ink fill is found");
    assert!(filled <= 1, "{filled} filled buttons in one pane");
}

/// PC audit ui-r1 rows 1 and 2: at 1100 and 720 the pane's tabs ran under Open in and Merge, and on Windows the caption
/// buttons drew over the header's right end. At every width, on both chromes, the tabs row ends before the first
/// right-hand button, and the buttons end clear of the caption.
#[gpui::test]
fn the_pane_header_never_overlaps_at_any_width_on_either_chrome(cx: &mut TestAppContext) {
    // ui-r3 #13 follow-up: two windows sharing one header measure redrew each other and this sweep never parked. It
    // runs in about a second; a loop fails here in 15 s (room for gate load), not at nextest's five minutes.
    let _deadline = deadline(15, "the two windows' pane headers redraw without end (a header measure shared between windows?)");
    cx.update(|cx| nova_kit::theme::init(cx));
    for chrome in [Chrome::Mac, Chrome::Win] {
        let (_, vcx) = cx.add_window_view(move |_, _| Nova::new(scene_route("changes"), chrome));
        for w in [720.0, 840.0, 960.0, 1100.0, 1404.0] {
            vcx.simulate_resize(size(px(w), px(WINDOW_H)));
            vcx.run_until_parked();
            settle(vcx);
            // A test window draws no animation frames: draw the page again, as the frames the header asks for would.
            for _ in 0..3 {
                vcx.update(|window, cx| {
                    window.refresh();
                    window.draw(cx).clear(cx)
                });
            }
            let Some(tabs) = vcx.debug_bounds("pane-tabs") else { continue };
            let right: Vec<_> = ["pane-open-in", "pane-merge", "pane-close"].iter().filter_map(|s| vcx.debug_bounds(s)).collect();
            assert!(!right.is_empty(), "{chrome:?} at {w}: control, the header's buttons are drawn");
            let first = right.iter().map(|b| f32::from(b.left())).fold(f32::MAX, f32::min);
            let end = f32::from(tabs.right());
            let start = f32::from(tabs.left());
            assert!(end <= first, "{chrome:?} at {w}: the tabs {start}..{end} run under the buttons from {first}");
            let last = right.iter().map(|b| f32::from(b.right())).fold(0.0, f32::max);
            let room = w - chrome.header_right_inset() + nova_kit::theme::chrome::RIGHT_INSET_MAC;
            assert!(last <= room + 0.5, "{chrome:?} at {w}: the buttons end at {last}, into the caption past {room}");
        }
    }
}
