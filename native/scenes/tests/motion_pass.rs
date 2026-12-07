//! The motion pass (Nov 22 2026): the gaps the audit found move now. A tab's highlight glides to the picked tab
//! instead of jumping, a disclosure chevron turns instead of swapping glyphs, and the controls a model row reveals on
//! hover fade in instead of popping. Reduced motion goes through `motion::dur` and `motion::fade` (their own tests).

use std::time::{Duration, Instant};

use gpui::{point, px, Bounds, Entity, Modifiers, Pixels, TestAppContext, VisualTestContext};
use nova_kit::motion;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

fn frames(cx: &mut VisualTestContext) -> usize {
    cx.update(|window, cx| window.simulate_next_frame(cx))
}

/// A real frame: the frame the last draw asked for is delivered (a cached page draws again only then), then drawn.
fn next_frame(cx: &mut VisualTestContext) {
    frames(cx);
    cx.run_until_parked();
    draw(cx);
}

fn open(cx: &mut TestAppContext, route: Route) -> (Entity<Nova>, &mut VisualTestContext, Instant) {
    cx.update(nova_kit::theme::init);
    motion::set_virtual_now(Some(Instant::now() - Duration::from_secs(60)));
    let (nova, cx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    let mut t = Instant::now();
    settle(cx, &mut t);
    (nova, cx, t)
}

fn settle(cx: &mut VisualTestContext, t: &mut Instant) {
    motion::set_virtual_now(Some(*t));
    for _ in 0..40 {
        *t += Duration::from_millis(50);
        motion::set_virtual_now(Some(*t));
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        draw(cx);
        if frames(cx) == 0 {
            return;
        }
    }
    panic!("the page never came to rest");
}

fn bounds(cx: &mut VisualTestContext, sel: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"))
}

/// Clicks `sel` with the clock frozen at `t0`, so whatever it starts is read from its first frame.
fn click_frozen(cx: &mut VisualTestContext, t0: Instant, sel: &'static str) {
    motion::set_virtual_now(Some(t0));
    let at = bounds(cx, sel).center();
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
}

fn near(a: Pixels, b: Pixels) -> bool {
    (f32::from(a) - f32::from(b)).abs() < 1.0
}

/// Contract change (one look to switch a view, the track): the Providers page's tabs are the kit's
/// view switch, so the chosen pill glides to the picked tab where the underline did, and no underline is drawn.
#[gpui::test]
fn the_providers_tabs_chosen_pill_glides_to_the_picked_tab(cx: &mut TestAppContext) {
    let (_nova, cx, mut clk) = open(cx, Route::SettingsPage("providers".into()));
    let (tab0, tab1, pill) = (bounds(cx, "models-tabs-seg0"), bounds(cx, "models-tabs-seg1"), bounds(cx, "models-tabs-glide"));
    assert!(near(pill.left(), tab0.left()) && near(pill.size.width, tab0.size.width), "at rest the pill holds the first tab: {pill:?} vs {tab0:?}");
    assert!(cx.debug_bounds("models-tabs-underline").is_none(), "no underline under the tabs");

    let t0 = clk;
    click_frozen(cx, t0, "models-tabs-seg1");
    motion::set_virtual_now(Some(t0 + motion::ease::SELECT.dur / 2));
    next_frame(cx);
    let mid = bounds(cx, "models-tabs-glide");
    assert!(frames(cx) > 0, "the pill is still travelling halfway through");
    assert!(mid.left() > tab0.left() + px(1.) && mid.left() < tab1.left() - px(1.), "halfway, the pill is between the two tabs: {mid:?} ({tab0:?} -> {tab1:?})");

    clk = t0 + motion::ease::SELECT.dur;
    settle(cx, &mut clk);
    let (tab1, end) = (bounds(cx, "models-tabs-seg1"), bounds(cx, "models-tabs-glide"));
    assert!(near(end.left(), tab1.left()) && near(end.size.width, tab1.size.width), "it lands on the second tab: {end:?} vs {tab1:?}");
}

/// The highlight morphs like the sidebar's selection: early in the move it keeps the width of
/// the tab it leaves while it travels, and takes the picked tab's width as it lands. Contract change (one look
/// to switch a view, the track): the highlight is the view switch's chosen pill, on its own ease.
#[gpui::test]
fn the_providers_tabs_pill_morphs_holding_its_width_then_landing(cx: &mut TestAppContext) {
    let (_nova, cx, mut clk) = open(cx, Route::SettingsPage("providers".into()));
    let (tab0, tab1, pill) = (bounds(cx, "models-tabs-seg0"), bounds(cx, "models-tabs-seg1"), bounds(cx, "models-tabs-glide"));
    assert!((f32::from(tab0.size.width) - f32::from(tab1.size.width)).abs() > 2.0, "control: the two tabs differ in width");
    let t0 = clk;
    click_frozen(cx, t0, "models-tabs-seg1");
    motion::set_virtual_now(Some(t0 + motion::ease::SELECT.dur.mul_f32(0.4)));
    next_frame(cx);
    let early = bounds(cx, "models-tabs-glide");
    assert!((f32::from(early.size.width) - f32::from(pill.size.width)).abs() < 0.5, "early it keeps the first tab's width: {early:?} vs {pill:?}");
    assert!(early.center().x > pill.center().x + px(1.), "while it travels: {early:?} from {pill:?}");
    clk = t0 + motion::ease::SELECT.dur;
    settle(cx, &mut clk);
    let end = bounds(cx, "models-tabs-glide");
    assert!(near(end.left(), tab1.left()) && near(end.size.width, tab1.size.width), "it lands on the second tab: {end:?} vs {tab1:?}");
}

/// The coding pane's tab highlight jumped: one highlight travels from the open tab to the
/// picked one and morphs into its size as it lands; at rest it is the open tab's own box.
#[gpui::test]
fn the_pane_tab_highlight_morphs_to_the_picked_tab(cx: &mut TestAppContext) {
    let (_nova, cx, mut clk) = open(cx, nova_scenes::pages::surfaces::scene_route("changes"));
    // The highlight's own box: with blur on, a moving fill is drawn as its sweep, wider than the shape.
    motion::blur::set_enabled(false);
    let (changes, files) = (bounds(cx, "pane-tab-Changes"), bounds(cx, "pane-tab-Files"));
    let rest = bounds(cx, "pane-tab-glide");
    assert!(near(rest.left(), changes.left()) && near(rest.size.width, changes.size.width) && near(rest.top(), changes.top()), "at rest it is the open tab's box: {rest:?} vs {changes:?}");
    let t0 = clk;
    click_frozen(cx, t0, "pane-tab-Files");
    motion::set_virtual_now(Some(t0 + motion::ease::TAB.dur.mul_f32(0.4)));
    next_frame(cx);
    let early = bounds(cx, "pane-tab-glide");
    assert!(near(early.size.width, changes.size.width), "early it keeps the tab it leaves: {early:?} vs {changes:?}");
    assert!(early.center().x > changes.center().x + px(1.) && early.center().x < files.center().x - px(1.), "between the two: {early:?}");
    clk = t0 + motion::ease::TAB.dur;
    settle(cx, &mut clk);
    let (files, end) = (bounds(cx, "pane-tab-Files"), bounds(cx, "pane-tab-glide"));
    assert!(near(end.left(), files.left()) && near(end.size.width, files.size.width), "it lands on Files: {end:?} vs {files:?}");
    motion::blur::set_enabled(true);
}

/// A sidebar section folds with its chevron turning over TURN, as every disclosure does (it swapped glyphs in one
/// frame); under reduced motion the chevron lands on its first frame.
#[gpui::test]
fn a_sidebar_sections_chevron_turns_as_it_folds_and_lands_at_once_under_reduced_motion(cx: &mut TestAppContext) {
    let (_nova, cx, mut clk) = open(cx, Route::NewThread);
    assert!(cx.debug_bounds("sb-section-chevron-0:90").is_some(), "open, the section's chevron points down");
    let t0 = clk;
    click_frozen(cx, t0, "section-title-0");
    motion::set_virtual_now(Some(t0 + motion::ease::TURN.dur / 2));
    next_frame(cx);
    assert!(
        cx.debug_bounds("sb-section-chevron-0:0").is_none() && cx.debug_bounds("sb-section-chevron-0:90").is_none(),
        "halfway through, the chevron is part-turned, not swapped"
    );
    clk = t0 + motion::ease::TURN.dur;
    settle(cx, &mut clk);
    assert!(cx.debug_bounds("sb-section-chevron-0:0").is_some(), "folded, it points right");
    cx.update(|_, cx| cx.set_reduce_motion(true));
    click_frozen(cx, clk, "section-title-0");
    assert!(cx.debug_bounds("sb-section-chevron-0:90").is_some(), "less motion: open again on its first frame");
    cx.update(|_, cx| cx.set_reduce_motion(false));
}

#[gpui::test]
fn a_model_rows_hover_controls_fade_in_instead_of_popping(cx: &mut TestAppContext) {
    let (_nova, cx, mut clk) = open(cx, Route::SettingsPage("providers/claude".into()));
    let row = bounds(cx, "model-row-claude-claude-opus-5-5");
    motion::set_virtual_now(Some(clk));
    cx.simulate_mouse_move(row.center(), None, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    assert!(frames(cx) > 0, "the row's move, star and remove fade in over HOVER (group_hover popped them in one frame)");
    motion::set_virtual_now(Some(clk + motion::ease::HOVER.dur / 2));
    draw(cx);
    assert!(frames(cx) > 0, "still fading in halfway");
    clk += motion::ease::HOVER.dur;
    settle(cx, &mut clk);
    cx.simulate_mouse_move(point(px(4.), px(4.)), None, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    assert!(frames(cx) > 0, "and fade out when the pointer leaves");
}

/// A hover reveal written as `group_hover(.., |s| s.opacity(..))` pops in one frame: GPUI swaps the style, it cannot
/// tween it. Reveals read a hover tween instead (`hover_state` + `fade_listener`, opacity from `hover_mix`).
fn pops_in(line: &str) -> bool {
    line.contains(".group_hover(") && line.contains("opacity(")
}

#[test]
fn no_hover_reveal_pops_in_one_frame() {
    assert!(pops_in(r#"e.opacity(0.).group_hover(group.clone(), |s| s.opacity(1.))"#), "the scan catches a planted reveal");
    assert!(!pops_in(r#".group_hover(group, |s| s.bg(t.hover))"#), "a hover wash is not a reveal");
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut seen = 0;
    let mut hits = Vec::new();
    let mut stack = vec![root.join("src"), root.join("../kit/src")];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{dir:?}: {e}")) {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                seen += 1;
                let text = std::fs::read_to_string(&p).unwrap();
                for (i, l) in text.lines().enumerate() {
                    if pops_in(l) && !l.trim_start().starts_with("//") {
                        hits.push(format!("{}:{}", p.display(), i + 1));
                    }
                }
            }
        }
    }
    assert!(seen > 100, "the scan read the sources ({seen} files)");
    assert!(hits.is_empty(), "hover reveals that pop in one frame: {hits:#?}");
}

/// Walks Add provider to its Provider step's Continue (Custom picked), the clock settled.
fn add_provider_ready(cx: &mut VisualTestContext, clk: &mut Instant) {
    {
        let sel = "provider-add";
        let at = bounds(cx, sel).center();
        cx.simulate_click(at, Modifiers::none());
        cx.run_until_parked();
        settle(cx, clk);
    }
    let more = (0..20).map(|n| format!("add-more:{n}")).find(|s| cx.debug_bounds(s.clone().leak()).is_some()).expect("Show more");
    for sel in [more.leak() as &'static str, "add-custom"] {
        let at = bounds(cx, sel).center();
        cx.simulate_click(at, Modifiers::none());
        cx.run_until_parked();
        settle(cx, clk);
    }
}

/// The step body's distance under the stepper: what the rise moves (the dialog's own position follows its height).
fn under(cx: &mut VisualTestContext, stepper: &'static str) -> f32 {
    f32::from(bounds(cx, "step-body").top() - bounds(cx, stepper).top())
}

#[gpui::test]
fn a_step_dialogs_body_rises_and_fades_in_on_a_step_change(cx: &mut TestAppContext) {
    let (_nova, cx, mut clk) = open(cx, Route::SettingsPage("providers".into()));
    add_provider_ready(cx, &mut clk);
    let t0 = clk;
    click_frozen(cx, t0, "add-continue");
    let stepper = "provider-add-stepper:2of3";
    let first = under(cx, stepper);
    assert!(frames(cx) > 0, "the body is still moving on its first frame");
    motion::set_virtual_now(Some(t0 + motion::ease::STEP.dur / 2));
    draw(cx);
    let mid = under(cx, stepper);
    clk = t0 + motion::ease::STEP.dur;
    settle(cx, &mut clk);
    let rest = under(cx, stepper);
    assert!(first > mid + 0.5 && mid > rest + 0.1, "it rises into place: first {first}, halfway {mid}, at rest {rest}");
}

#[gpui::test]
fn reduced_motion_lands_a_step_change_at_once(cx: &mut TestAppContext) {
    let (_nova, cx, mut clk) = open(cx, Route::SettingsPage("providers".into()));
    add_provider_ready(cx, &mut clk);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    click_frozen(cx, clk, "add-continue");
    let at = under(cx, "provider-add-stepper:2of3");
    let mut later = clk;
    settle(cx, &mut later);
    assert!((at - under(cx, "provider-add-stepper:2of3")).abs() < 0.5, "reduced motion: the body is already where it rests ({at})");
}

#[gpui::test]
fn picking_another_provider_rises_and_fades_its_detail_in(cx: &mut TestAppContext) {
    let (_nova, cx, mut clk) = open(cx, Route::SettingsPage("providers/claude".into()));
    let list_top = |cx: &mut VisualTestContext| f32::from(bounds(cx, "providers-card-detail-body").top() - bounds(cx, "providers-card-detail").top());
    let rest = list_top(cx);
    let t0 = clk;
    click_frozen(cx, t0, "provider-codex");
    let first = list_top(cx);
    assert!(frames(cx) > 0, "the detail is still moving on its first frame");
    motion::set_virtual_now(Some(t0 + motion::ease::PAGE.dur / 2));
    draw(cx);
    let mid = list_top(cx);
    clk = t0 + motion::ease::PAGE.dur;
    settle(cx, &mut clk);
    let end = list_top(cx);
    assert!(first > end + 3.0 && mid <= first && end.abs() < 0.1, "the detail rises into place: first {first}, halfway {mid}, at rest {end} (was {rest})");
}

#[gpui::test]
fn the_picked_rows_fill_fades_in_and_the_left_rows_fades_out(cx: &mut TestAppContext) {
    let (_nova, cx, mut clk) = open(cx, Route::SettingsPage("providers/claude".into()));
    let fill = |name: &str| nova_kit::controls::washed_fill(name).map_or(0.0, |c| c.a);
    let (on, off) = (fill("provider-claude-wash"), fill("provider-codex-wash"));
    assert!(on > 0.02 && off < 0.01, "at rest the open row is filled ({on}) and the other is not ({off})");
    let t0 = clk;
    click_frozen(cx, t0, "provider-codex");
    assert!(fill("provider-codex-wash") < on * 0.5 && fill("provider-claude-wash") > off + on * 0.5, "first frame: the fills have not moved yet (codex {}, claude {}, full {on})", fill("provider-codex-wash"), fill("provider-claude-wash"));
    motion::set_virtual_now(Some(t0 + motion::ease::HIGHLIGHT.dur / 2));
    next_frame(cx);
    let (a, b) = (fill("provider-codex-wash"), fill("provider-claude-wash"));
    assert!(a > on * 0.1 && a < on * 0.9 && b > on * 0.1 && b < on * 0.9, "halfway both are part-way: codex {a}, claude {b} (full {on})");
    clk = t0 + motion::ease::HIGHLIGHT.dur;
    settle(cx, &mut clk);
    assert!((fill("provider-codex-wash") - on).abs() < 0.02 && fill("provider-claude-wash") < 0.01, "and land swapped");
}

/// A change of the diff's layout (Appearance > Diffs) fades the new layout in instead of swapping in one frame.
#[gpui::test]
fn the_diff_fades_its_new_layout_in_and_reduced_motion_lands_at_once(cx: &mut TestAppContext) {
    use nova_scenes::pages::surfaces::diff_view::{force_for_this_thread, DiffStyle};
    force_for_this_thread(Some(DiffStyle::default()));
    let (_nova, cx, mut clk) = open(cx, nova_scenes::pages::surfaces::scene_route("changes"));
    // The highlight's own box: with blur on, a moving fill is drawn as its sweep, wider than the shape.
    motion::blur::set_enabled(false);
    assert!(cx.debug_bounds("diff-lines:unified").is_some(), "unified at first");
    let t0 = clk;
    motion::set_virtual_now(Some(t0));
    force_for_this_thread(Some(DiffStyle { split: true, ..DiffStyle::default() }));
    cx.update(|w, _| w.refresh());
    cx.run_until_parked();
    draw(cx);
    assert!(cx.debug_bounds("diff-lines:split").is_some(), "split drawn");
    assert!(frames(cx) > 0, "the new layout is still fading in on its first frame");
    clk = t0 + motion::ease::PAGE.dur;
    settle(cx, &mut clk);
    assert_eq!(frames(cx), 0, "and rests");
    // Reduced motion: the next change lands at once, asking for no frame.
    cx.update(|_, cx| cx.set_reduce_motion(true));
    motion::set_virtual_now(Some(clk));
    force_for_this_thread(Some(DiffStyle { split: true, compact: true, ..DiffStyle::default() }));
    cx.update(|w, _| w.refresh());
    cx.run_until_parked();
    draw(cx);
    assert_eq!(frames(cx), 0, "reduced motion: no fade to wait for");
    force_for_this_thread(None);
}

/// Code-card copy and message copy hold their check for the one `feedback::COPIED_HOLD` duration.
#[test]
fn copy_feedback_shares_the_kits_copied_hold_duration() {
    let want = motion::feedback::COPIED_HOLD.as_millis() as u64;
    assert_eq!(nova_scenes::chat::items::CODE_COPIED_MS, want);
    assert_eq!(nova_scenes::chat::reactions::COPIED_MS, want);
}

/// Round 2 (Nov 27 motion inventory): Details appeared and vanished in one frame. It slides in from the right edge on
/// the drawer token, laid out at its full width so it moves rather than squeezes, slides out the same way, and lands
/// at once under reduced motion.
#[gpui::test]
fn the_details_pane_slides_in_and_out_on_the_drawer(cx: &mut TestAppContext) {
    let (_nova, cx, mut clk) = open(cx, Route::Dm("Lead".into()));
    assert!(cx.debug_bounds("side-details").is_none(), "shut at first");
    let half = motion::ease::DRAWER.dur / 2;
    let t0 = clk;
    click_frozen(cx, t0, "dm-title");
    motion::set_virtual_now(Some(t0 + half / 2));
    next_frame(cx);
    let mid = bounds(cx, "side-details");
    assert!(frames(cx) > 0, "still sliding halfway through");
    clk = t0 + motion::ease::DRAWER.dur;
    settle(cx, &mut clk);
    let end = bounds(cx, "side-details");
    assert!(mid.left() > end.left() + px(20.), "halfway in, it is further right than where it lands: {mid:?} vs {end:?}");
    assert!(near(mid.size.width, end.size.width), "it slides at its full width: {mid:?} vs {end:?}");

    let t1 = clk;
    click_frozen(cx, t1, "dm-title");
    motion::set_virtual_now(Some(t1 + half / 2));
    next_frame(cx);
    let leaving = cx.debug_bounds("side-details").expect("halfway out, Details is still drawn");
    assert!(leaving.left() > end.left() + px(20.), "it leaves towards the right edge: {leaving:?}");
    clk = t1 + motion::ease::DRAWER.dur;
    settle(cx, &mut clk);
    assert!(cx.debug_bounds("side-details").is_none(), "gone once it has slid out");

    cx.update(|_, cx| cx.set_reduce_motion(true));
    click_frozen(cx, clk, "dm-title");
    assert!(near(bounds(cx, "side-details").left(), end.left()), "less motion: in place on its first frame");
    cx.update(|_, cx| cx.set_reduce_motion(false));
}

/// B1: closing the coding pane cut it away in one frame. It slides out to the right edge on the drawer token at its own
/// width (it moves, it does not squeeze) as the chat widens behind it, then nothing asks for a frame. Under reduced
/// motion it is gone at once.
#[gpui::test]
fn closing_the_coding_pane_slides_it_out(cx: &mut TestAppContext) {
    let (_nova, cx, mut clk) = open(cx, Route::Thread("site-launch".into(), "signup-form".into()));
    cx.simulate_resize(gpui::size(px(1400.), px(900.)));
    settle(cx, &mut clk);
    let (tabs, chat) = (bounds(cx, "pane-tabs"), bounds(cx, "pane-chat"));
    let t0 = clk;
    click_frozen(cx, t0, "pane-close");
    motion::set_virtual_now(Some(t0 + motion::ease::DRAWER.dur / 2));
    next_frame(cx);
    let mid = cx.debug_bounds("pane-tabs").expect("halfway out, the pane is still drawn");
    assert!(frames(cx) > 0, "still sliding halfway through");
    assert!(mid.left() > tabs.left() + px(20.), "it leaves towards the right edge: {mid:?} from {tabs:?}");
    assert!(near(mid.size.width, tabs.size.width), "at its own width, it slides rather than squeezes: {mid:?} vs {tabs:?}");
    let wide = bounds(cx, "pane-chat");
    assert!(wide.size.width > chat.size.width + px(20.), "the chat widens behind it: {wide:?} from {chat:?}");
    clk = t0 + motion::ease::DRAWER.dur;
    settle(cx, &mut clk);
    assert!(cx.debug_bounds("pane-tabs").is_none() && cx.debug_bounds("pane-chat").is_none(), "gone once it has slid out");
    assert!(cx.debug_bounds("pane-closed-chat").is_some(), "the thread has the page back");

    cx.update(|_, cx| cx.set_reduce_motion(true));
    click_frozen(cx, clk, "hdr-panels");
    click_frozen(cx, clk, "panels-changes");
    settle(cx, &mut clk);
    assert!(cx.debug_bounds("pane-tabs").is_some(), "control: open again");
    click_frozen(cx, clk, "pane-close");
    assert!(cx.debug_bounds("pane-tabs").is_none() && cx.debug_bounds("pane-closed-chat").is_some(), "less motion: gone on its first frame");
    // The close button's hover wash still fades under reduced motion: the page comes to rest once it has.
    settle(cx, &mut clk);
    cx.update(|_, cx| cx.set_reduce_motion(false));
}

/// Round 2: the sidebar button shut and opened the sidebar in one frame. It slides on the drawer token, its rows laid
/// out at full width (they move, they do not reflow).
#[gpui::test]
fn the_sidebar_slides_shut_and_open(cx: &mut TestAppContext) {
    let (_nova, cx, mut clk) = open(cx, Route::NewThread);
    let rest = bounds(cx, "sidebar-scroll");
    let half = motion::ease::DRAWER.dur / 2;
    let t0 = clk;
    click_frozen(cx, t0, "sb-toggle");
    motion::set_virtual_now(Some(t0 + half));
    next_frame(cx);
    let mid = cx.debug_bounds("sidebar-scroll").expect("halfway shut, the sidebar is still drawn");
    assert!(mid.left() < rest.left() - px(20.), "it slides out to the left: {mid:?} vs {rest:?}");
    assert!(near(mid.size.width, rest.size.width), "at its full width: {mid:?} vs {rest:?}");
    // Motion blur (on by default since Nov 27 2026): mid-slide the edge is a ramp over where it went in the last 8 ms.
    motion::blur::set_enabled(true);
    next_frame(cx);
    let ramp = cx.debug_bounds("sidebar-edge-blur").expect("mid-slide, the moving edge is blurred");
    assert!(f32::from(ramp.size.width) > 2.0, "the ramp spans the edge's travel over the shutter: {ramp:?}");
    motion::blur::set_enabled(false);
    next_frame(cx);
    assert!(cx.debug_bounds("sidebar-edge-blur").is_none(), "switched off: a hard edge");
    motion::blur::set_enabled(true);
    clk = t0 + motion::ease::DRAWER.dur;
    settle(cx, &mut clk);
    assert!(cx.debug_bounds("sidebar-edge-blur").is_none(), "at rest: no blur");
    assert!(cx.debug_bounds("sidebar-scroll").is_none(), "shut");
    nova_kit::units::set_sidebar_shut(false);
    cx.update(|w, _| w.refresh());
    settle(cx, &mut clk);
    assert!(near(bounds(cx, "sidebar-scroll").left(), rest.left()), "open again where it was");
}

/// Motion blur (M3; the test switches it each way): mid-glide the selection is drawn as its sweep over the shutter, longer than
/// the row; off, it is the row's own fill; at rest there is no glide to draw.
#[gpui::test]
fn the_selection_glide_smears_only_while_it_moves_and_only_when_switched_on(cx: &mut TestAppContext) {
    let (_nova, cx, mut clk) = open(cx, Route::NewThread);
    let mut plain = px(0.);
    for on in [false, true] {
        motion::blur::set_enabled(on);
        let t0 = clk;
        motion::set_virtual_now(Some(t0));
        let to = if on { Route::NewThread } else { Route::Home };
        cx.update(|w, cx| nova_shell::navigate(to, w, cx));
        cx.run_until_parked();
        draw(cx);
        motion::set_virtual_now(Some(t0 + motion::ease::SELECT.dur / 2));
        next_frame(cx);
        let glide = bounds(cx, "sb-glide");
        if on {
            assert!(glide.size.height > plain + px(2.), "switched on, mid-glide it smears past the row ({plain:?}): {glide:?}");
        } else {
            plain = glide.size.height;
            assert!(near(plain, px(32.)), "switched off, it is the row's fill: {glide:?}");
        }
        clk = t0 + motion::ease::SELECT.dur;
        settle(cx, &mut clk);
        assert!(cx.debug_bounds("sb-glide").is_none(), "at rest nothing glides");
    }
    motion::blur::set_enabled(false);
}

/// The sidebar's open state as the tests leave it: open, at rest.
fn reopen(cx: &mut VisualTestContext, clk: &mut Instant) {
    nova_kit::units::set_sidebar_shut(false);
    cx.update(|w, _| w.refresh());
    settle(cx, clk);
}

/// Opening the sidebar was a little buggy: the header's title moved in one
/// frame when the sidebar started to slide. Shut, the header makes room for the window buttons and the sidebar
/// button; that room now opens and closes with the slide, so on the first frame of a toggle the title is where it was.
#[gpui::test]
fn the_header_title_moves_with_the_sidebar_slide_and_never_jumps(cx: &mut TestAppContext) {
    let (_nova, cx, mut clk) = open(cx, Route::NewThread);
    let title = |cx: &mut VisualTestContext| f32::from(bounds(cx, "header-title").left());
    let open_x = title(cx);
    for shut in [true, false] {
        let t0 = clk;
        let before = title(cx);
        click_frozen(cx, t0, "sb-toggle");
        assert_eq!(nova_kit::units::sidebar_shut(), shut, "the button toggled once");
        let first = title(cx);
        assert!((first - before).abs() < 4.0, "shut={shut}: first frame of the slide, the title is where it was ({before} -> {first})");
        let mut last = first;
        for i in 1..=8 {
            motion::set_virtual_now(Some(t0 + motion::ease::DRAWER.dur * i / 8));
            next_frame(cx);
            let x = title(cx);
            assert!((x - last).abs() < 60.0, "shut={shut}: step {i} moves the title smoothly ({last} -> {x})");
            last = x;
        }
        clk = t0 + motion::ease::DRAWER.dur;
        settle(cx, &mut clk);
        if !shut {
            assert!((title(cx) - open_x).abs() < 1.0, "open again, the title is back where it was");
        }
    }
    reopen(cx, &mut clk);
}

/// The sidebar's own button, pressed while the sidebar slides shut, opens it again (it toggles what is on screen, not
/// what was there when the sidebar was last built), and a sidebar built while shut closes from its button.
#[gpui::test]
fn the_sidebar_button_toggles_the_live_state_mid_slide_and_after_a_rebuild_while_shut(cx: &mut TestAppContext) {
    let (_nova, cx, mut clk) = open(cx, Route::NewThread);
    let t0 = clk;
    click_frozen(cx, t0, "sb-toggle");
    assert!(nova_kit::units::sidebar_shut());
    motion::set_virtual_now(Some(t0 + motion::ease::DRAWER.dur / 3));
    next_frame(cx);
    click_frozen(cx, t0 + motion::ease::DRAWER.dur / 3, "sb-toggle");
    assert!(!nova_kit::units::sidebar_shut(), "pressed mid-slide, the sidebar's button opens it again");
    clk = t0 + motion::ease::DRAWER.dur;
    settle(cx, &mut clk);
    assert!(near(bounds(cx, "sb-head").left(), px(0.)), "open, at rest");

    // Shut, then a route change rebuilds the sidebar while it is off screen.
    click_frozen(cx, clk, "sb-toggle");
    settle(cx, &mut clk);
    cx.update(|w, cx| nova_shell::navigate(Route::Home, w, cx));
    settle(cx, &mut clk);
    click_frozen(cx, clk, "sb-toggle");
    assert!(!nova_kit::units::sidebar_shut(), "the top bar's button opens it");
    settle(cx, &mut clk);
    click_frozen(cx, clk, "sb-toggle");
    assert!(nova_kit::units::sidebar_shut(), "and the sidebar's own button closes it");
    reopen(cx, &mut clk);
}

/// The sidebar has a shortcut (T3 Code's Mod+B): pressed fast and again mid-slide it toggles each time, from where the
/// sidebar is, and lands where the last press asked.
#[gpui::test]
fn cmd_b_toggles_the_sidebar_each_press_even_mid_slide(cx: &mut TestAppContext) {
    let (_nova, cx, mut clk) = open(cx, Route::NewThread);
    let rest = bounds(cx, "sidebar-scroll");
    let t0 = clk;
    motion::set_virtual_now(Some(t0));
    cx.simulate_keystrokes("cmd-b");
    draw(cx);
    assert!(nova_kit::units::sidebar_shut(), "Cmd+B shuts it");
    motion::set_virtual_now(Some(t0 + motion::ease::DRAWER.dur / 2));
    next_frame(cx);
    let mid = bounds(cx, "sidebar-scroll");
    assert!(mid.left() < rest.left() - px(20.), "halfway out: {mid:?}");
    cx.simulate_keystrokes("cmd-b");
    draw(cx);
    assert!(!nova_kit::units::sidebar_shut(), "pressed again mid-slide, it opens");
    let back = bounds(cx, "sidebar-scroll");
    assert!((f32::from(back.left()) - f32::from(mid.left())).abs() < 4.0, "it turns round from where it was: {back:?} vs {mid:?}");
    clk = t0 + motion::ease::DRAWER.dur * 2;
    settle(cx, &mut clk);
    assert!(near(bounds(cx, "sidebar-scroll").left(), rest.left()), "open where it was");
    reopen(cx, &mut clk);
}

/// The button sat in the sidebar's head while open and jumped to the top bar shut, so a
/// second click in the same place hit nothing. It stays in one place, beside the window buttons; two quick clicks
/// there, in either state, toggle twice.
#[gpui::test]
fn the_sidebar_button_stays_in_one_place_and_two_quick_clicks_toggle_twice(cx: &mut TestAppContext) {
    let (_nova, cx, mut clk) = open(cx, Route::NewThread);
    let open_at = bounds(cx, "sb-toggle");
    click_frozen(cx, clk, "sb-toggle");
    settle(cx, &mut clk);
    assert!(nova_kit::units::sidebar_shut());
    let shut_at = bounds(cx, "sb-toggle");
    assert_eq!(open_at, shut_at, "one place, open and shut");
    for start_shut in [true, false] {
        let at = shut_at.center();
        motion::set_virtual_now(Some(clk));
        cx.simulate_click(at, Modifiers::none());
        cx.simulate_click(at, Modifiers::none());
        cx.run_until_parked();
        draw(cx);
        assert_eq!(nova_kit::units::sidebar_shut(), start_shut, "two quick clicks in the same place toggle twice");
        click_frozen(cx, clk, "sb-toggle");
        settle(cx, &mut clk);
    }
    reopen(cx, &mut clk);
}

/// A click gives feedback, a bounce on its button. Contract changed (on this very button a ring past its edge read
/// as a big chalk wave): an
/// icon button's press stays inside its own shape, a wash of its ink at M3's pressed state layer, and sends no ring past
/// its edge (the filled buttons keep theirs). It presses in, its click still toggles the sidebar once on release, and
/// it springs back to rest.
#[gpui::test]
fn the_sidebar_button_presses_in_with_a_wash_inside_its_edge_and_still_toggles_once(cx: &mut TestAppContext) {
    let (_nova, cx, mut clk) = open(cx, Route::NewThread);
    let b = bounds(cx, "sb-toggle");
    assert!(cx.debug_bounds("sb-toggle-pressed").is_none(), "at rest: no press");
    let t0 = clk;
    motion::set_virtual_now(Some(t0));
    cx.simulate_mouse_down(b.center(), gpui::MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    motion::set_virtual_now(Some(t0 + motion::ease::PRESS.dur));
    next_frame(cx);
    let chrome = bounds(cx, "sb-toggle-pressed");
    assert!(chrome.size.width < b.size.width - px(1.), "pressed in: {chrome:?} in {b:?}");
    assert!(cx.debug_bounds("sb-toggle-wave").is_none(), "no ring goes out past its edge");
    let wash = bounds(cx, "sb-toggle-wash");
    assert!(b.contains(&wash.origin) && wash.size.width <= b.size.width && wash.size.height <= b.size.height, "the wash stays inside: {wash:?} in {b:?}");
    assert!(!nova_kit::units::sidebar_shut(), "nothing toggles on the way down");
    cx.simulate_mouse_up(b.center(), gpui::MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    assert!(nova_kit::units::sidebar_shut(), "the click toggles the sidebar on release");
    clk = t0 + motion::ease::PRESS.dur;
    settle(cx, &mut clk);
    assert!(nova_kit::units::sidebar_shut(), "once");
    assert!(cx.debug_bounds("sb-toggle-pressed").is_none() && cx.debug_bounds("sb-toggle-wash").is_none(), "back at rest");
    reopen(cx, &mut clk);
}
