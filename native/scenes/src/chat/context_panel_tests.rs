//! Context lives on the right. The chat box says nothing about it at any fill; the coding thread's card and Details
//! each draw one Context section after Usage, read as a plan window is: one bar over the whole window with a tick where
//! the thread's CLI compacts by itself, the share of the room used before then at its end, the count only on the bar's
//! hover, and Compact context on its own line. A thread's place reads the same in both: the device's icon, then its folder's path.
#![cfg(test)]
use gpui::{px, size, Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext};
use nova_kit::controls::composer::ContextUse;
use nova_shell::Chrome;

use super::data;
use super::obs;
use super::view::ThreadView;

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
}

/// Where `sel` stands once it stops moving (an open or a close animates the card and the rail): measured again every
/// 100 ms until two readings agree, for two seconds at most.
fn still(vcx: &mut VisualTestContext, sel: &str) -> Bounds<Pixels> {
    let mut was = vcx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).unwrap_or_else(|| panic!("{sel} is drawn"));
    for _ in 0..20 {
        vcx.executor().advance_clock(std::time::Duration::from_millis(100));
        settle(vcx);
        let now = vcx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).unwrap_or_else(|| panic!("{sel} is drawn"));
        if now == was {
            break;
        }
        was = now;
    }
    was
}

fn settle(vcx: &mut VisualTestContext) {
    for _ in 0..4 {
        vcx.run_until_parked();
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
    }
}

fn at(vcx: &mut VisualTestContext, sel: &str) -> Option<Bounds<Pixels>> {
    vcx.debug_bounds(Box::leak(sel.to_string().into_boxed_str()))
}

fn b(vcx: &mut VisualTestContext, sel: &str) -> Bounds<Pixels> {
    at(vcx, sel).unwrap_or_else(|| panic!("{sel} is drawn"))
}

fn scene<'a>(cx: &'a mut TestAppContext, id: &str) -> &'a mut VisualTestContext {
    init(cx);
    let s = crate::registry::find(id).expect("the scene is registered");
    let route = (s.route)();
    let (_nova, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route.clone(), Chrome::Mac));
    vcx.simulate_resize(size(px(s.width), px(s.height)));
    settle(vcx);
    vcx
}

/// The words a figure needs whole at the rows' size.
fn whole(vcx: &mut VisualTestContext, words: &str) -> f32 {
    vcx.update(|w, _| nova_kit::typeface::text_width(words, nova_kit::Role::SECONDARY, w))
}

/// The card's Context section, after Usage and never a Usage row. The sample thread has used 122k of 200k and Claude
/// Code compacts at 167k. Contract change (a large share over the totals, "122k of 200k", over a bar the block's width):
/// Context reads as a Usage row does, and the count lives on the bar's hover:
/// - one line: the bar, then the share of that room, "73%", at its end, as a plan window's;
/// - the tick on the bar where the CLI compacts (167 of 200 along it);
/// - no totals drawn;
/// - Compact context is its own line under the bar, starting at the block's left, never at the end of the bar's row.
#[gpui::test]
fn the_cards_context_reads_the_room_before_the_cli_compacts(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-card");
    assert_eq!(obs::sample().context.map(|c| (c.used, c.window)), Some((122_000, 200_000)), "control: the sample's context");
    let fill = obs::Fill { used: 122_000, window: 200_000, compact_at: Some(167_000) };
    assert_eq!((fill.figure().as_str(), fill.totals().as_str()), ("73%", "122k of 200k"));
    let (usage, weekly) = (b(vcx, "obs-usage"), b(vcx, "obs-window-weekly"));
    assert!(usage.contains(&weekly.center()), "control: Usage holds the plan's windows");
    let (head, block) = (b(vcx, "obs-head-context"), b(vcx, "obs-context"));
    assert!(!usage.contains(&block.center()) && head.top() >= usage.bottom() - px(0.5) && block.top() >= head.bottom() - px(0.5), "Context's head then its block, under Usage: {usage:?} {head:?} {block:?}");
    assert!(at(vcx, "obs-context-totals").is_none(), "no totals drawn");
    let (figure, bar, tick, compact) = (b(vcx, "obs-context-figure"), b(vcx, "obs-context-bar"), b(vcx, "obs-context-tick"), b(vcx, "obs-compact"));
    assert!(f32::from(figure.size.width) + 0.5 >= whole(vcx, "73%"), "the share of the room, 73%, whole: {figure:?}");
    assert!(bar.right() <= figure.left() && (bar.center().y - figure.center().y).abs() < px(1.5), "one line: the bar, then the share at its end: {bar:?} {figure:?}");
    assert!(bar.right() <= block.right() && f32::from(bar.size.width) > 0.5 * f32::from(block.size.width), "the bar takes the line: {bar:?} in {block:?}");
    let want = f32::from(bar.left()) + 167. / 200. * f32::from(bar.size.width);
    assert!((f32::from(tick.center().x) - want).abs() < 1.5, "the tick where the CLI compacts, 167 of 200 along the bar: {tick:?} on {bar:?}");
    assert!(compact.top() >= bar.bottom() - px(0.5) && compact.left() < bar.center().x, "Compact context on its own line under the bar: {compact:?} under {bar:?}");
    let card = b(vcx, "obs-card");
    assert!(compact.right() <= card.right() && compact.bottom() <= card.bottom(), "inside the card: {compact:?} in {card:?}");
}

/// The figures a Context section shows, from what the CLI reported and where it compacts: the brief's example (124k
/// used, compaction at 160k) reads 78% over "124k of 200k"; a CLI that never compacts has no tick and reads the share
/// of its whole window. The bar always covers the whole window. Its ink warms only near the compaction point: three
/// quarters of the window is neutral for a CLI that never compacts and the warning colour for one that compacts at 167k.
#[test]
fn the_context_figure_is_the_share_of_the_room_before_compaction() {
    let f = obs::Fill { used: 124_000, window: 200_000, compact_at: Some(160_000) };
    assert_eq!((f.figure().as_str(), f.totals().as_str()), ("78%", "124k of 200k"));
    assert_eq!((f.bar(), f.tick()), (0.62, Some(0.8)), "the bar is of the whole window, the tick where it compacts");
    let none = obs::Fill { compact_at: None, ..f };
    assert_eq!((none.figure().as_str(), none.tick()), ("62%", None), "a CLI that never compacts: the share of the whole window, no tick");
    assert_eq!(obs::Fill { used: 188_000, window: 200_000, compact_at: Some(167_000) }.figure(), "100%", "past the point is full, never more");
    assert_eq!(f.words(), "124,000 of 200,000 tokens. Compacts by itself at 160,000.");
    assert_eq!(none.words(), "124,000 of 200,000 tokens");
    for t in [nova_kit::Theme::light(), nova_kit::Theme::dark()] {
        let at = |used: u64, compact_at: Option<u64>| obs::Fill { used, window: 200_000, compact_at }.ink(&t);
        assert_eq!(at(24_000, Some(167_000)), t.text3, "{:?}: 12% is neutral", t.mode);
        assert_eq!(at(150_000, None), t.text3, "{:?}: control: three quarters of a window that never compacts is neutral", t.mode);
        assert_ne!(at(150_000, Some(167_000)), t.text3, "{:?}: the same count near its compaction point warms", t.mode);
        assert_eq!(at(160_000, Some(167_000)), t.warn, "{:?}: at the point it is the warning colour", t.mode);
        assert_eq!(at(188_000, Some(167_000)), t.warn, "{:?}: 94% warns", t.mode);
    }
}

/// Compact context in the card runs the thread's compaction: on the sample thread, the "Summarised up to" line.
#[gpui::test]
fn the_cards_compact_context_compacts(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-card");
    let view = vcx.update(|_, cx| super::thread(crate::pages::surfaces::SAMPLE_THREAD, cx));
    let lines = |v: &ThreadView, _: &gpui::App| v.model.items.iter().filter(|i| matches!(i, data::Item::System(s) if s.starts_with("Summarised up to"))).count();
    assert_eq!(view.read_with(vcx, lines), 0, "control: nothing compacted yet");
    let compact = b(vcx, "obs-compact");
    vcx.simulate_click(compact.center(), Modifiers::none());
    settle(vcx);
    assert_eq!(view.read_with(vcx, lines), 1, "Compact context compacted");
}

/// No usage said yet: the Context section reads the model's window with nothing used, never an empty or missing one,
/// and offers no Compact context, as nothing is there to compact. A stored coding thread nothing has run in yet.
/// Control: its card is drawn.
#[gpui::test]
fn no_usage_reads_the_models_window_and_offers_no_compact(cx: &mut TestAppContext) {
    init(cx);
    cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("cx-no-context"), cx));
    cx.executor().allow_parking();
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let dir = nova_data::testing::TestDir::new("cx-no-context");
    let folder = dir.path().join("demo");
    std::fs::create_dir_all(&folder).unwrap();
    let idle = {
        let s = api.store.lock().unwrap();
        let id = s.create_thread_as("Nothing run yet", "claude", None, "chat", Some(&folder.to_string_lossy())).unwrap();
        s.add_message(id, "user", "text", "Look at the README.").unwrap();
        id
    };
    let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&crate::real::thread_key(idle)), cx));
    vcx.simulate_resize(size(px(1400.), px(900.)));
    settle(vcx);
    open_card(vcx);
    assert!(at(vcx, "obs-card").is_some(), "control: the card is drawn");
    assert_eq!(view.read_with(vcx, |v, _| v.context), None, "no usage yet");
    // Contract change: the section was left out until a run reported, so the card had no Context for the first turn.
    for sel in ["obs-head-context", "obs-context", "obs-context-figure"] {
        assert!(at(vcx, sel).is_some(), "{sel}: the model's window before the first turn");
    }
    assert!(at(vcx, "obs-compact").is_none(), "nothing to compact yet");
}

/// A CLI that compacts its own session (Claude Code, Codex) gets Compact context; one that does not, none.
#[test]
fn only_a_cli_that_compacts_offers_it() {
    for (agent, offers) in [("claude", true), ("codex", true), ("gemini", false), ("pi", false), ("", false)] {
        assert_eq!(super::tools::cli_compacts(agent), offers, "{agent}");
    }
}

/// A usage event's JSON, as a run sends it.
fn usage(used: u64, window: u64) -> serde_json::Value {
    serde_json::json!({ "type": "usage", "input_tokens": 10, "output_tokens": 5, "context_tokens": used, "context_window": window })
}

/// The chat box says nothing about context. A usage event at 12% and at 94% reaches a coding thread and a Pilot's chat
/// (control: the view holds it), and the box stays exactly as it stood: no ring, no meter, no warning mark, nothing to
/// hover, and none of its parts moved.
#[gpui::test]
fn a_usage_event_draws_nothing_about_context_in_the_box(cx: &mut TestAppContext) {
    init(cx);
    let boxed = |vcx: &mut VisualTestContext| {
        let mut parts: Vec<(String, Bounds<Pixels>)> = vcx.debug_selectors().into_iter().filter(|(s, _)| s.starts_with("composer-")).collect();
        parts.sort_by(|a, b| a.0.cmp(&b.0));
        parts.dedup();
        parts
    };
    for (what, key, coding) in [("a coding thread", "site-launch", true), ("a Pilot's chat", "dm:Scout", false)] {
        let (view, vcx) = cx.add_window_view(|_, cx| {
            let mut v = ThreadView::new(data::source(cx).thread(key), cx);
            v.coding = coding;
            v.context = None;
            v
        });
        vcx.simulate_resize(size(px(1400.), px(900.)));
        settle(vcx);
        let before = boxed(vcx);
        assert!(before.iter().any(|(s, _)| s.ends_with("-send")), "{what}: control: the box is drawn: {before:?}");
        for (used, percent) in [(24_000, 12), (188_000, 94)] {
            view.update(vcx, |v, cx| v.demo_event(usage(used, 200_000), cx));
            settle(vcx);
            assert_eq!(view.read_with(vcx, |v, _| v.context.map(|c| c.percent())), Some(percent), "{what}: control: the usage event reached the thread");
            let after = boxed(vcx);
            let about: Vec<&String> = after.iter().map(|(s, _)| s).filter(|s| s.contains("context")).collect();
            assert!(about.is_empty(), "{what} at {percent}%: nothing about context in the box: {about:?}");
            assert_eq!(after, before, "{what} at {percent}%: the box is as it stood");
        }
    }
}

/// A Pilot's chat reads its context in Details as the card does: one line of the bar with its tick and the share at its
/// end, no totals, and Compact context on its own line. Control: nothing there until a run says how full it is.
/// Contract change (the share, the totals under it, then the bar): the count lives on the bar's hover.
#[gpui::test]
fn a_pilots_details_read_the_context_as_the_card_does(cx: &mut TestAppContext) {
    init(cx);
    let (view, vcx) = cx.add_window_view(|_, cx| {
        let mut v = ThreadView::new(data::source(cx).thread("dm:Scout"), cx);
        v.context = None;
        v
    });
    vcx.simulate_resize(size(px(1400.), px(900.)));
    view.update(vcx, |v, cx| v.toggle_details(cx));
    settle(vcx);
    assert!(at(vcx, "details-pane").is_some() && at(vcx, "details-context").is_none(), "control: Details is open, with no Context yet");
    view.update(vcx, |v, cx| v.demo_event(usage(124_000, 200_000), cx));
    settle(vcx);
    let fill = view.read_with(vcx, |v, cx| v.fill(cx)).expect("the context, against its room");
    assert_eq!((fill.compact_at, fill.figure().as_str()), (Some(167_000), "74%"), "the sample Pilot runs Claude Code: 124k of the 167k before it compacts");
    assert!(at(vcx, "details-context-totals").is_none(), "no totals drawn");
    let (block, figure, bar, tick, compact) = (b(vcx, "details-context"), b(vcx, "details-context-figure"), b(vcx, "details-context-bar"), b(vcx, "details-context-tick"), b(vcx, "details-compact"));
    assert!(f32::from(figure.size.width) + 0.5 >= whole(vcx, "74%"), "the share, whole: {figure:?}");
    assert!(bar.right() <= figure.left() && (bar.center().y - figure.center().y).abs() < px(1.5) && f32::from(bar.size.width) > 0.5 * f32::from(block.size.width), "one line: the bar, then the share: {bar:?} {figure:?} in {block:?}");
    let want = f32::from(bar.left()) + 167. / 200. * f32::from(bar.size.width);
    assert!((f32::from(tick.center().x) - want).abs() < 1.5, "the tick where the CLI compacts: {tick:?} on {bar:?}");
    assert!(compact.top() >= bar.bottom() - px(0.5) && compact.left() < bar.center().x && block.contains(&compact.center()), "Compact context on its own line under the bar: {compact:?} under {bar:?} in {block:?}");
}

/// A stored coding thread reads where its CLI compacts from the CLI's own settings: the thread's folder asks Claude
/// Code to compact at half its window, so 24k of 200k reads 24% with the tick half way along the bar. Controls: the
/// same thread on a CLI that never compacts has no tick and no Compact context, and reads 12% of its whole window.
#[gpui::test]
fn a_stored_thread_reads_its_clis_own_compaction_point(cx: &mut TestAppContext) {
    init(cx);
    cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("cx-compact-at"), cx));
    cx.executor().allow_parking();
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let dir = nova_data::testing::TestDir::new("cx-compact-at");
    let folder = dir.path().join("demo");
    std::fs::create_dir_all(folder.join(".claude")).unwrap();
    std::fs::write(folder.join(".claude").join("settings.json"), r#"{"env":{"CLAUDE_AUTOCOMPACT_PCT_OVERRIDE":"50"}}"#).unwrap();
    let thread = |agent: &str| {
        let s = api.store.lock().unwrap();
        let id = s.create_thread_as("Fix the header", agent, None, "chat", Some(&folder.to_string_lossy())).unwrap();
        s.add_message(id, "user", "text", "Make the header stay put.").unwrap();
        id
    };
    for (agent, at, figure) in [("claude", Some(100_000), "24%"), ("pi", None, "12%")] {
        let id = thread(agent);
        let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&crate::real::thread_key(id)), cx));
        vcx.simulate_resize(size(px(1400.), px(900.)));
        view.update(vcx, |v, cx| {
            v.context = Some(ContextUse { used: 24_000, window: 200_000 });
            cx.notify();
        });
        settle(vcx);
        open_card(vcx);
        let fill = view.read_with(vcx, |v, cx| v.fill(cx)).expect("its context");
        assert_eq!((fill.compact_at, fill.figure().as_str()), (at, figure), "{agent}: where its own settings say it compacts");
        let bar = b(vcx, "obs-context-bar");
        match at {
            Some(_) => {
                let tick = b(vcx, "obs-context-tick");
                assert!((tick.center().x - bar.center().x).abs() < px(1.5), "{agent}: the tick half way along the bar: {tick:?} on {bar:?}");
                assert!(at_sel(vcx, "obs-compact"), "{agent}: it offers Compact context");
            }
            None => assert!(!at_sel(vcx, "obs-context-tick") && !at_sel(vcx, "obs-compact"), "{agent}: a CLI that never compacts has no tick and no Compact context"),
        }
    }
}

/// Contract change (the run card opens from the side panel's Context row; it stood at the thread's right): opens it.
fn open_card(vcx: &mut VisualTestContext) {
    let row = b(vcx, "side-list-context");
    vcx.simulate_click(row.center(), Modifiers::none());
    settle(vcx);
}

fn at_sel(vcx: &mut VisualTestContext, sel: &str) -> bool {
    at(vcx, sel).is_some()
}

/// A thread's place is one row wherever it shows: the device's own icon (the one its header wears), then the path of
/// the folder it works in, and the whole path on hover. The card's head and Details' Workspace block both draw it; no
/// second row names the computer or the folder again. Control: the path is this thread's own folder.
#[gpui::test]
fn a_threads_place_is_one_row_of_the_devices_icon_and_its_folders_path(cx: &mut TestAppContext) {
    init(cx);
    cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("cx-place"), cx));
    cx.executor().allow_parking();
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let dir = nova_data::testing::TestDir::new("cx-place");
    let folder = dir.path().join("demo");
    std::fs::create_dir_all(&folder).unwrap();
    let id = {
        let s = api.store.lock().unwrap();
        let id = s.create_thread_as("Fix the header", "claude", None, "chat", Some(&folder.to_string_lossy())).unwrap();
        s.add_message(id, "user", "text", "Make the header stay put.").unwrap();
        id
    };
    let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&crate::real::thread_key(id)), cx));
    vcx.simulate_resize(size(px(1400.), px(900.)));
    settle(vcx);
    open_card(vcx);
    let place = view.read_with(vcx, obs::place_of);
    let icon = crate::computers::of_thread(&api, id);
    assert_eq!(place.icon, icon, "the device's own icon, the header's");
    let (_, whole_path) = place.folder.clone().expect("control: the thread works in a folder");
    assert_eq!(whole_path.as_ref(), folder.to_string_lossy().as_ref(), "control: its own folder");
    assert!(place.tip().starts_with(whole_path.as_ref()), "the whole path on hover: {}", place.tip());

    let head = b(vcx, "obs-head");
    let (glyph, words) = (b(vcx, &format!("obs-place-icon-{icon}")), b(vcx, "obs-place-words"));
    assert!(head.contains(&glyph.center()) && words.left() >= glyph.right(), "the card's head: the device's icon, then the path: {glyph:?} {words:?} in {head:?}");
    assert_eq!(place.words().as_ref(), "demo", "the thread's own folder by its name");
    assert!(at(vcx, "obs-repo").is_none(), "no second row names the folder again");
    vcx.simulate_mouse_move(words.center(), None, Modifiers::none());
    vcx.executor().advance_clock(std::time::Duration::from_millis(600));
    settle(vcx);
    assert!(at(vcx, &format!("tooltip-{}", place.tip())).is_some(), "the whole path in the tooltip");

    view.update(vcx, |v, cx| v.toggle_details(cx));
    settle(vcx);
    let (row, glyph, words) = (b(vcx, "details-workspace-folder"), b(vcx, &format!("details-place-icon-{icon}")), b(vcx, "details-workspace-folder-words"));
    assert!(row.contains(&glyph.center()) && words.left() >= glyph.right(), "Details: the same icon, then the path: {glyph:?} {words:?} in {row:?}");
    assert!(at(vcx, "details-workspace-computer").is_none(), "Details names the place once");

    // Put away, the side panel's rows stand again. Contract change (the rail is gone, and with it its mark for the
    // place: the place reads in the card's head, which the Context row opens).
    view.update(vcx, |v, cx| v.toggle_details(cx));
    settle(vcx);
    // The card moves as Details closes: Minimise is measured once it stands still, or the press lands on the path beside
    // it (which opens the folder). The pointer travels there first, as a person's does, so the path's tooltip goes.
    let away = still(vcx, "obs-minimize");
    vcx.simulate_mouse_move(away.center(), None, Modifiers::none());
    settle(vcx);
    assert!(at(vcx, &format!("tooltip-{}", place.tip())).is_none(), "control: off the path, its tooltip goes");
    let away = still(vcx, "obs-minimize");
    vcx.simulate_click(away.center(), Modifiers::none());
    vcx.simulate_mouse_move(gpui::point(px(400.), px(400.)), None, Modifiers::none());
    // The card leaves on an animation: wait for it, up to two seconds, before the controls.
    for _ in 0..20 {
        vcx.executor().advance_clock(std::time::Duration::from_millis(100));
        settle(vcx);
        if at(vcx, "obs-card").is_none() && at(vcx, &format!("tooltip-{}", place.tip())).is_none() {
            break;
        }
    }
    assert!(at(vcx, "obs-card").is_none(), "control: the card is put away");
    assert!(at(vcx, &format!("tooltip-{}", place.tip())).is_none(), "control: no tooltip stands");
    assert!(at(vcx, "side-list-context").is_some() && at(vcx, "obs-rail").is_none(), "the rows stand again, no rail");
}

/// A run's folder reads as its own name ("Agent Work"), never a cut path ("...\Documents\Agent Work"), whatever its
/// system's separator; the whole path is the hover. Control: no folder, the computer's name.
#[test]
fn a_place_shows_its_folders_own_name() {
    let place = |path: &str| obs::Place::new("laptop", "This computer".into(), Some(path));
    for (whole, name) in [
        ("C:\\Users\\ana\\Documents\\Agent Work", "Agent Work"),
        ("/home/ana/code/site", "site"),
        ("/home/ana/code/site/", "site"),
        ("C:\\dev\\harbor\\", "harbor"),
    ] {
        let p = place(whole);
        assert_eq!(p.folder, Some((name.into(), whole.into())), "{whole}");
        assert_eq!(p.words().as_ref(), name, "the row reads the folder's name: {whole}");
        assert_eq!(p.tip().as_ref(), format!("{whole} on This computer"), "the whole path on hover");
    }
    let none = obs::Place::new("laptop", "This computer".into(), None);
    assert_eq!(none.words().as_ref(), "This computer", "no folder: the computer's name");
    assert_eq!(none.tip().as_ref(), "This computer");
}

/// Before a run reported, only a thread one model answers in reads a window: a coding thread and a one-agent chat do; a
/// group (of people, or of several agents), a channel that is a room and a person's DM have no model whose window it
/// is, so they read none.
#[gpui::test]
fn only_a_thread_one_model_answers_reads_a_window_before_a_run(cx: &mut TestAppContext) {
    use super::data::Kind;
    init(cx);
    cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("cx-whose-window"), cx));
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let dir = nova_data::testing::TestDir::new("cx-whose-window");
    let folder = dir.path().join("demo");
    std::fs::create_dir_all(&folder).unwrap();
    let (coding, chat) = {
        let s = api.store.lock().unwrap();
        let coding = s.create_thread_as("Coding", "claude", None, "chat", Some(&folder.to_string_lossy())).unwrap();
        let chat = s.create_thread_as("Chat", "claude", None, "chat", None).unwrap();
        (coding, chat)
    };
    let open = |id: i64, cx: &mut TestAppContext| cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&crate::real::thread_key(id)), cx)).0;
    for (id, what) in [(coding, "a coding thread"), (chat, "a one-agent chat")] {
        let view = open(id, cx);
        assert!(cx.read(|cx| view.read(cx).fill(cx)).is_some(), "control: {what} reads its model's window");
    }
    type Make = fn(&mut ThreadView);
    let rooms: [(&str, Make); 3] = [
        ("a group", |v| v.model.kind = Kind::Group),
        ("a channel that is a room", |v| {
            v.model.kind = Kind::Channel;
            v.turns = false;
            v.coding = false;
        }),
        ("a person's DM", |v| {
            v.model.kind = Kind::Dm;
            v.model.pilot = None;
        }),
    ];
    for (what, make) in rooms {
        let view = open(chat, cx);
        cx.update(|cx| view.update(cx, |v, _| make(v)));
        assert!(cx.read(|cx| view.read(cx).fill(cx)).is_none(), "{what}: no model's window");
    }
}

/// A window read before the agent reported its models follows the report: the thread's model, unknown at the open,
/// reads its own window once the models cache has it.
#[gpui::test]
fn the_window_before_a_run_follows_the_models_the_agent_reports(cx: &mut TestAppContext) {
    init(cx);
    cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("cx-window-later"), cx));
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let id = api.store.lock().unwrap().create_thread_as("Chat", "claude", None, "chat", None).unwrap();
    let view = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&crate::real::thread_key(id)), cx)).0;
    cx.update(|cx| view.update(cx, |v, _| v.model.real.as_mut().unwrap().model = Some("claude-test-9".into())));
    let window = |cx: &mut TestAppContext| cx.read(|cx| view.read(cx).fill(cx).map(|f| f.window));
    assert_ne!(window(cx), Some(77_000), "control: nothing reported that window yet");
    let model = serde_json::json!({ "id": "claude-test-9", "name": "claude-test-9", "desc": "", "context": 77000, "efforts": [], "recommended": null });
    let mut cache = seq_providers::models::Cache::default();
    cache.providers.insert("claude".into(), seq_providers::models::CacheEntry { at_ms: 0, version: None, models: vec![serde_json::from_value(model).unwrap()] });
    cache.save(&seq_providers::models::cache_path(&nova_data::seq_shell::live::data_dir())).unwrap();
    assert_eq!(window(cx), Some(77_000), "the reported model's window");
}
