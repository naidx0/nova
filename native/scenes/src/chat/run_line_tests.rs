//! A live run's working line and the rows under it stay one line each, inside the message column.
#![cfg(test)]
use gpui::{Entity, TestAppContext, VisualTestContext};
use nova_kit::icons::Mark;
use nova_kit::MarkState;

use super::data::{self, ChatSource, Item, Step};
use super::items::{work_words, THOUGHT, WORK_LINE_H};
use super::view::ThreadView;

fn frames(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
}

fn open<'a>(cx: &'a mut TestAppContext, key: &str) -> (Entity<ThreadView>, &'a mut VisualTestContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let key = key.to_string();
    cx.add_window_view(move |_, cx| ThreadView::new(data::Fixtures.thread(&key), cx))
}

fn step(glyph: &'static str, text: &str, running: bool) -> Step {
    Step { glyph, text: text.to_string().into(), meta: None, running, failed: false, opens: None, call: None }
}

fn work(steps: Vec<Step>) -> Item {
    Item::Activity { mark: Mark::Lead, verb: "worked".into(), duration: "4s".into(), steps, closing: None, collapsed: true, turn: None }
}

/// Reasoning as an agent streams it: three paragraphs, each wider than the column.
const THOUGHTS: &str = "Sorting out the serving stack first: one crate covers serving and adapters, while two others offer training paths with their own trade-offs to weigh.\n\nPutting the permissively licensed models first, since the other licences could conflict with how the product is used. That favours the smaller open models.\n\nSettling the architecture now: the core services stay native, with a sidecar for the training tasks where the native path is not ready yet.";

/// The folded line of a live run showed its running step's whole text. A streaming thought holds paragraphs, so the
/// line drew a block of them. Its words are one line: a thought's newest, any other step's first.
#[test]
fn the_folded_live_line_says_one_line_of_its_running_step() {
    let d = "3s".into();
    let (said, live) = work_words(&d, &[step(THOUGHT, THOUGHTS, true)], true, true);
    assert!(live, "a running step shimmers");
    assert!(!said.contains('\n'), "one line: {said:?}");
    assert!(said.starts_with("Settling the architecture now"), "a thought's newest line: {said:?}");
    let (said, _) = work_words(&d, &[step("globe", "Fetched the signup page\nand two more", true)], true, true);
    assert_eq!(said.as_ref(), "Fetched the signup page", "another step's first line");
    // Control: one line of words stays as it is.
    let (said, _) = work_words(&d, &[step("file", "Read AGENTS.md", true)], true, true);
    assert_eq!(said.as_ref(), "Read AGENTS.md");
}

/// A streaming thought on the folded live line ran past the window's right edge, and its paragraphs drew over the row
/// above and the row below. The words are one line inside the row, in a chat and in a coding thread.
#[gpui::test]
fn a_streaming_thought_on_the_folded_live_line_stays_inside_its_row(cx: &mut TestAppContext) {
    for (key, coding) in [("dm:Lead", false), ("site-launch", true)] {
        let (view, cx) = open(cx, key);
        cx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(700.)));
        view.update(cx, |v, _| {
            v.coding = coding;
            v.set_items(vec![work(vec![step(THOUGHT, THOUGHTS, true)])]);
            // Folded by the person: a coding thread's run stands open while it goes.
            v.run_held.insert(0, false);
        });
        frames(cx);
        let row = cx.debug_bounds("work-row-0").expect("the working line");
        let words = cx.debug_bounds("work-row-0-words").expect("its words");
        assert!(f32::from(row.right()) <= 900.0, "{key}: control: the row is inside the window: {row:?}");
        assert!(words.right() <= row.right(), "{key}: the words end inside the row: {words:?} in {row:?}");
        let half = gpui::px(0.5);
        assert!(words.size.height <= nova_kit::units::u(WORK_LINE_H) + half, "{key}: one line high: {words:?}");
        assert!(words.top() + half >= row.top() && words.bottom() <= row.bottom() + half, "{key}: no words over the rows around it: {words:?} in {row:?}");
    }
}

/// What a Pilot reads or runs, listed under its live line: a long address ran past the window's right edge. It is cut
/// at the list's edge.
#[gpui::test]
fn a_long_read_under_the_live_line_is_cut_at_the_lists_edge(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "dm:Lead");
    cx.simulate_resize(gpui::size(gpui::px(720.), gpui::px(700.)));
    let long = format!("https://example.com/docs/{}", "a-long-page-name/".repeat(20));
    view.update(cx, |v, _| {
        v.set_items(vec![Item::Thinking { mark: Mark::Lead, state: MarkState::Working, label: "Working".into(), subs: vec![long.into(), "notes.md".into()] }]);
        v.rail_open.insert(0);
    });
    frames(cx);
    let rail = cx.debug_bounds("thinking-rail").expect("the open list");
    let words = cx.debug_bounds("thinking-sub-words-0").expect("the long read's words");
    assert!(f32::from(rail.right()) <= 720.0, "control: the list is inside the window: {rail:?}");
    assert!(words.right() <= rail.right(), "the words end inside the list: {words:?} in {rail:?}");
    // Control: a short read keeps its own width.
    let short = cx.debug_bounds("thinking-sub-words-1").expect("the short read's words");
    assert!(short.right() < rail.right(), "{short:?} in {rail:?}");
}
