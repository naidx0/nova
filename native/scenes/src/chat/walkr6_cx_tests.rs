//! Walk r6 CX (Max, Nov 30 23:53: "context is obviously under the wrong thing. We had it in some other screenshots"):
//! DECISIONS' "One Details panel" orders Workspace, Working, Usage, then Context, its own section with one thin bar,
//! "124k / 200k" and Compact context. The coding thread's card and Details both draw it there, never as a Usage row,
//! and only once a run has said how full the context is. The box's warning mark stands past three quarters full.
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

/// The card: Usage holds the plan's windows only; Context is its own section under it, headed "Context", its row one
/// thin bar with the tokens as "122k / 200k" (no percent, no second "Context" word), and Compact context at its end.
#[gpui::test]
fn the_cards_context_is_its_own_section_after_usage(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-card");
    let (usage, weekly) = (b(vcx, "obs-usage"), b(vcx, "obs-window-weekly"));
    assert!(usage.contains(&weekly.center()), "control: Usage holds the plan's windows");
    let (head, row) = (b(vcx, "obs-head-context"), b(vcx, "obs-context"));
    assert!(!usage.contains(&row.center()), "Context is never a Usage row: {row:?} in {usage:?}");
    assert!(head.top() >= usage.bottom() - px(0.5) && row.top() >= head.bottom() - px(0.5), "Context's head then its row, under Usage: {usage:?} {head:?} {row:?}");
    assert!(at(vcx, "obs-context-words").is_none(), "the head names it; the row does not say Context again");
    let end = b(vcx, "obs-context-end");
    let tokens = obs::sample().context.expect("the sample's context").short();
    assert_eq!(tokens, "122k / 200k");
    assert!(f32::from(end.size.width) + 0.5 >= whole(vcx, &tokens), "the row says {tokens} whole, not a percent: {end:?}");
    let compact = b(vcx, "obs-compact");
    assert!(row.contains(&compact.center()) && compact.left() >= end.right() - px(0.5), "Compact context at the row's end: {compact:?} in {row:?} after {end:?}");
    let card = b(vcx, "obs-card");
    assert!(compact.right() <= card.right(), "inside the card: {compact:?} in {card:?}");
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

/// The coding thread's box past three quarters full: one small warning mark right of the tail, its tooltip "Context
/// 82% full". Control: at 74% there is none.
#[gpui::test]
fn the_warning_mark_stands_past_three_quarters_and_says_how_full(cx: &mut TestAppContext) {
    init(cx);
    let key = crate::pages::surfaces::SAMPLE_THREAD;
    let (view, vcx) = cx.add_window_view(|_, cx| {
        let mut v = ThreadView::new(data::Fixtures.thread(key), cx);
        v.coding = true;
        v
    });
    vcx.simulate_resize(size(px(1400.), px(900.)));
    let warn = format!("composer-{key}-context-warn");
    let put = |vcx: &mut VisualTestContext, used: u64| {
        view.update(vcx, |v, cx| {
            v.context = Some(ContextUse { used, window: 200_000 });
            cx.notify();
        });
        settle(vcx);
    };
    put(vcx, 148_000);
    assert!(at(vcx, &warn).is_none(), "74%: no mark");
    put(vcx, 164_000);
    let (mark, tail) = (b(vcx, &warn), b(vcx, &format!("composer-{key}-model")));
    assert!(mark.left() >= tail.right(), "right of the tail: {mark:?} {tail:?}");
    vcx.simulate_mouse_move(mark.center(), None, Modifiers::none());
    vcx.executor().advance_clock(std::time::Duration::from_millis(600));
    settle(vcx);
    // Contract change: near full the tooltip also says what to do (the sample thread's CLI compacts).
    assert!(at(vcx, "tooltip-Context 82% full. Compact it or start a new thread.").is_some(), "its tooltip says how full and what to do");
}

/// A coding thread with Claude in it, and a Pilot's chat, showed nothing of the context below three quarters full: the
/// run's `usage` event reached the view, and the box drew only a warning. Each draws the meter from the first usage
/// event that names a window, with the count on hover. Controls: none before a run says, none for an unknown window,
/// and none in a channel, whose called agents work in their own threads.
#[gpui::test]
fn a_usage_event_draws_the_meter_wherever_one_agent_answers(cx: &mut TestAppContext) {
    init(cx);
    let usage = |used: u64, window: u64| serde_json::json!({ "type": "usage", "input_tokens": 10, "output_tokens": 5, "context_tokens": used, "context_window": window });
    let meter = |vcx: &mut VisualTestContext| vcx.debug_selectors().into_iter().map(|(s, _)| s.to_string()).find(|s| s.starts_with("composer-") && s.ends_with("-context"));
    for (what, key, coding, draws) in [("a coding thread", "site-launch", true, true), ("a Pilot's chat", "dm:Scout", false, true), ("a channel", "site-launch", false, false)] {
        let (view, vcx) = cx.add_window_view(|_, cx| {
            let mut v = ThreadView::new(data::source(cx).thread(key), cx);
            v.coding = coding;
            v
        });
        vcx.simulate_resize(size(px(1400.), px(900.)));
        settle(vcx);
        assert_eq!(meter(vcx), None, "{what}: nothing until a run says");
        view.update(vcx, |v, cx| v.demo_event(usage(24_000, 0), cx));
        settle(vcx);
        assert_eq!(meter(vcx), None, "{what}: an unknown window draws nothing, never a guess");
        view.update(vcx, |v, cx| v.demo_event(usage(24_000, 200_000), cx));
        settle(vcx);
        let drawn = meter(vcx);
        assert_eq!(drawn.is_some(), draws, "{what}: the meter after a usage event");
        let Some(sel) = drawn else { continue };
        let mark = b(vcx, &sel);
        vcx.simulate_mouse_move(mark.center(), None, Modifiers::none());
        vcx.executor().advance_clock(std::time::Duration::from_millis(600));
        settle(vcx);
        assert!(at(vcx, "tooltip-24k of 200k tokens").is_some(), "{what}: the hover says the count");
        assert!(at(vcx, &format!("{sel}-warn")).is_none(), "{what}: quiet at 12%");
    }
}
