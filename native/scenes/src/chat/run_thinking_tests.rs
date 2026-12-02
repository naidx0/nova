//! A turn's live line offers to open only when something is listed under it.
#![cfg(test)]
use gpui::{Entity, TestAppContext, VisualTestContext};
use nova_kit::icons::Mark;
use nova_kit::MarkState;

use super::data::{self, ChatSource, Item};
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

fn thinking(subs: &[&str]) -> Item {
    Item::Thinking { mark: Mark::Lead, state: MarkState::Thinking, label: "Thinking".into(), subs: subs.iter().map(|s| s.to_string().into()).collect() }
}

/// While an agent thought and its provider sent nothing to list, the live line still drew a chevron: a press turned it
/// and opened nothing. With nothing under it the line is its words alone, at the line's left edge, and a press does
/// nothing. Control: with reads listed under it, the chevron is there and the press opens them.
#[gpui::test]
fn a_live_line_with_nothing_under_it_offers_nothing_to_open(cx: &mut TestAppContext) {
    for key in ["dm:Lead", "dm:Priya Shah"] {
        let (view, cx) = open(cx, key);
        view.update(cx, |v, _| v.set_items(vec![thinking(&[])]));
        frames(cx);
        let line = cx.debug_bounds("thinking-0").expect("the live line");
        assert!(cx.debug_bounds("thinking-0-chevron").is_none(), "{key}: nothing to open, so no chevron");
        let words = cx.debug_bounds("thinking-0-words").expect("its words");
        assert!(words.left() - line.left() < gpui::px(1.), "{key}: the words start the line: {words:?} in {line:?}");
        cx.simulate_click(line.center(), gpui::Modifiers::none());
        frames(cx);
        view.read_with(cx, |v, _| assert!(v.rail_open.is_empty(), "{key}: a press opens nothing"));

        view.update(cx, |v, _| v.set_items(vec![thinking(&["notes.md", "AGENTS.md"])]));
        frames(cx);
        assert!(cx.debug_bounds("thinking-0-chevron").is_some(), "{key}: control: reads to open, so a chevron");
        assert!(cx.debug_bounds("thinking-rail").is_none(), "{key}: control: folded until pressed");
        let line = cx.debug_bounds("thinking-0").expect("the live line");
        cx.simulate_click(line.center(), gpui::Modifiers::none());
        frames(cx);
        assert!(cx.debug_bounds("thinking-rail").is_some(), "{key}: control: the press opens the reads");
    }
}
