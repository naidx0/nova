//! Context lives on the right. The chat box says nothing about it at any fill; the coding thread's card and Details
//! each draw one Context section after Usage: the share of the room used before the thread's CLI compacts by itself,
//! the totals under it, one bar over the whole window with a tick where it compacts, and Compact context on its own
//! line. A thread's place reads the same in both: the device's icon, then its folder's path.
#![cfg(test)]
use gpui::{px, size, Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext};
use nova_kit::controls::composer::ContextUse;
use nova_shell::Chrome;

use super::data::{self, ChatSource};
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

/// The figure a Context section's first line shows, at its size.
fn figure_w(vcx: &mut VisualTestContext, words: &str) -> f32 {
    vcx.update(|w, _| nova_kit::typeface::text_width(words, obs::FIGURE, w))
}

/// The card's Context section, after Usage and never a Usage row. The sample thread has used 122k of 200k and Claude
/// Code compacts at 167k:
/// - the main figure is the share of that room, "73%", on the first line;
/// - the totals, "122k of 200k", stand under it;
/// - one bar covers the whole window under them, with a tick where the CLI compacts (167 of 200 along it);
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
    let (figure, totals, bar, tick, compact) = (b(vcx, "obs-context-figure"), b(vcx, "obs-context-totals"), b(vcx, "obs-context-bar"), b(vcx, "obs-context-tick"), b(vcx, "obs-compact"));
    assert!((f32::from(figure.size.width) - figure_w(vcx, "73%")).abs() < 1.5, "the main figure is the share of the room, 73%: {figure:?}");
    assert!(totals.top() >= figure.bottom() - px(0.5), "the totals under the figure: {totals:?} under {figure:?}");
    assert!(f32::from(totals.size.width) + 0.5 >= whole(vcx, "122k of 200k"), "the totals whole: {totals:?}");
    assert!(bar.top() >= totals.bottom() - px(0.5), "the bar under the totals: {bar:?} under {totals:?}");
    assert!((bar.left() - figure.left()).abs() < px(0.5) && bar.right() <= block.right() && f32::from(bar.size.width) > 0.8 * f32::from(block.size.width), "one bar, the block's width: {bar:?} in {block:?}");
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

/// No usage said yet: no Context section at all, never an empty one. A stored coding thread nothing has run in yet.
/// Control: its card is drawn.
#[gpui::test]
fn no_usage_draws_no_context_section(cx: &mut TestAppContext) {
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
    assert!(at(vcx, "obs-card").is_some(), "control: the card is drawn");
    assert_eq!(view.read_with(vcx, |v, _| v.context), None, "no usage yet");
    for sel in ["obs-head-context", "obs-context", "obs-compact"] {
        assert!(at(vcx, sel).is_none(), "{sel}: no section without usage");
    }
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

/// A Pilot's chat reads its context in Details, the same four lines as the card: the figure, the totals under it, the
/// bar with its tick, and Compact context on its own line. Control: nothing there until a run says how full it is.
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
    let (block, figure, totals, bar, tick, compact) = (b(vcx, "details-context"), b(vcx, "details-context-figure"), b(vcx, "details-context-totals"), b(vcx, "details-context-bar"), b(vcx, "details-context-tick"), b(vcx, "details-compact"));
    assert!((f32::from(figure.size.width) - figure_w(vcx, "74%")).abs() < 1.5, "the main figure: {figure:?}");
    assert!(totals.top() >= figure.bottom() - px(0.5) && f32::from(totals.size.width) + 0.5 >= whole(vcx, "124k of 200k"), "the totals under it, whole: {totals:?} under {figure:?}");
    assert!(bar.top() >= totals.bottom() - px(0.5) && f32::from(bar.size.width) > 0.8 * f32::from(block.size.width), "one bar under them, the block's width: {bar:?} in {block:?}");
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
    let place = view.read_with(vcx, |v, cx| obs::place_of(v, cx));
    let icon = crate::computers::of_thread(&api, id);
    assert_eq!(place.icon, icon, "the device's own icon, the header's");
    let (_, whole_path) = place.folder.clone().expect("control: the thread works in a folder");
    assert_eq!(whole_path.as_ref(), folder.to_string_lossy().as_ref(), "control: its own folder");
    assert!(place.tip().starts_with(whole_path.as_ref()), "the whole path on hover: {}", place.tip());

    let head = b(vcx, "obs-head");
    let (glyph, words) = (b(vcx, &format!("obs-place-icon-{icon}")), b(vcx, "obs-place-words"));
    assert!(head.contains(&glyph.center()) && words.left() >= glyph.right(), "the card's head: the device's icon, then the path: {glyph:?} {words:?} in {head:?}");
    let shown = vcx.update(|w, _| place.words(f32::from(words.size.width) + 0.5, w));
    assert!(shown.ends_with("demo") && !shown.contains("This computer"), "the path, ending on the thread's own folder: {shown}");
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

    // Put away, the rail's mark for the place says the same, and a folder with no branch wears no branch mark.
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
    // The rail slides in: its mark is measured once it stands still, or the hover lands where it was a frame ago.
    let mark = still(vcx, "obs-rail-computer");
    assert!(at(vcx, "obs-rail-branch").is_none(), "no branch mark for a folder with no branch");
    vcx.simulate_mouse_move(mark.center(), None, Modifiers::none());
    vcx.executor().advance_clock(std::time::Duration::from_millis(600));
    settle(vcx);
    assert!(at(vcx, &format!("tooltip-{}", place.tip())).is_some(), "the rail's mark says the same place");
}

/// A long path gives way from its start, a folder at a time, so the thread's own folder stays; a short one is whole.
#[test]
fn a_long_path_keeps_its_last_folder() {
    let wide = |s: &str| s.chars().count() as f32;
    assert_eq!(obs::fit_path("~/code/site", 20., wide), "~/code/site", "control: it fits");
    assert_eq!(obs::fit_path("~/code/clients/harbor/site", 20., wide), "\u{2026}/harbor/site");
    assert_eq!(obs::fit_path("C:\\dev\\work\\clients\\harbor\\site", 14., wide), "\u{2026}\\harbor\\site", "a Windows path keeps its own separator");
    assert_eq!(obs::fit_path("~/code/a-very-long-folder-name", 10., wide), "\u{2026}/a-very-long-folder-name", "its last folder is never dropped");
    // The thread's own folder under the home folder, in this system's own spelling.
    let home = std::path::Path::new("home").join("ana");
    let (whole, shown) = (home.join("code").join("site"), std::path::Path::new("~").join("code").join("site"));
    let (whole, shown) = (whole.to_string_lossy().to_string(), shown.to_string_lossy().to_string());
    let home = home.as_path();
    let place = obs::Place::new("laptop", "This computer".into(), Some(&whole), home);
    assert_eq!(place.folder, Some((shown.into(), whole.clone().into())), "the home folder reads as ~");
    assert_eq!(place.tip().as_ref(), format!("{whole} on This computer"));
    let none = obs::Place::new("laptop", "This computer".into(), None, home);
    assert_eq!(none.tip().as_ref(), "This computer", "no folder: the computer's name");
}
