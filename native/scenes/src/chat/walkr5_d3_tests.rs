//! Walk r5, lane D3 (Nov 29 12:50, 03): "When you tell a pilot to do something it just does it, delegates, you see
//! everything under it systematically, and you see it in the sub-thread." A Pilot's delegated work hangs under that
//! Pilot's own reply as its sub-thread tree (1228/01: Lead's reply, then the tree lines), never as loose cards under the
//! person's message. Each test fails on main 6aaa71fcf.
#![cfg(test)]
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_kit::icons::Mark;

use super::data::{self, ChatSource, Item, Who};
use super::items::nested;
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

fn sessions(items: &[Item]) -> Vec<usize> {
    items.iter().enumerate().filter(|(_, i)| matches!(i, Item::Session { .. })).map(|(k, _)| k).collect()
}

/// The first thing the delegating Pilot says in reply.
fn reply(items: &[Item], by: Mark) -> Option<usize> {
    items.iter().position(|i| matches!(i, Item::Message { who: Who::Pilot(m), .. } | Item::PilotLine { mark: m, .. } if *m == by))
}

fn said(items: &[Item]) -> String {
    items
        .iter()
        .map(|i| match i {
            Item::Message { body, .. } => body.iter().map(|s| match s { data::Span::Text(x) => x.to_string(), _ => String::new() }).collect(),
            Item::PilotLine { text, .. } => text.to_string(),
            _ => String::new(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The channel (j4b) and the Pilot DM (1127) samples: the reply first, every sub-thread on its tree under it, and the
/// reply never points at "the count above".
#[test]
fn the_samples_hang_sub_threads_under_the_pilots_reply() {
    for (name, items, by) in [("j4b", data::items_sessions(3), Mark::Shipper), ("j4a", data::items_sessions(1), Mark::Shipper), ("1127", data::items_dm_delegate(), Mark::Lead)] {
        let at = reply(&items, by).unwrap_or_else(|| panic!("{name}: the Pilot replies"));
        let rows = sessions(&items);
        assert!(!rows.is_empty(), "{name}: control, it delegates");
        for ix in rows {
            assert!(ix > at, "{name}: sub-thread {ix} hangs under the reply at {at}, not under the person's message");
            assert!(nested(&items, ix), "{name}: sub-thread {ix} sits on the reply's tree");
        }
        let words = said(&items).to_lowercase();
        assert!(!words.contains("count above") && !words.contains("opens them"), "{name}: {words}");
    }
}

/// The real path: a Pilot's `agent_spawn` rows are stored before its reply, so they read in under the person's message.
/// The fold hangs each under the reply of the Pilot that started it, in their order, in a channel and in a DM.
#[test]
fn the_fold_hangs_stored_sub_threads_under_the_reply() {
    let person = Item::message(Who::me(), "10:40", vec![data::t("fix the form and add the tests")]);
    let spawn = |task: &str, k: i64| data::spawned_item(Mark::Shipper, Mark::Shipper, task, Some(k), Some(nova_shell::SessionStatus::Working), None);
    let answer = Item::message(Who::Pilot(Mark::Shipper), "10:41", vec![data::t("On it: two sub-threads.")]);
    let mut items = vec![person.clone(), spawn("Fix the form", 1), spawn("Add the tests", 2), answer.clone()];
    super::real::fold_work(&mut items);
    assert_eq!(reply(&items, Mark::Shipper), Some(1), "the reply first: {items:?}");
    let tasks: Vec<String> = items.iter().filter_map(|i| match i { Item::Session { title, .. } => Some(title.to_string()), _ => None }).collect();
    assert_eq!(tasks, ["Fix the form", "Add the tests"], "in the order they started");
    assert!(sessions(&items).into_iter().all(|ix| nested(&items, ix)), "on its tree");

    let mut dm = vec![Item::bubble("start a thread for it"), spawn("tree drawing", 3), Item::line(Mark::Shipper, "Started tree drawing.")];
    super::real::fold_work(&mut dm);
    assert!(matches!(dm[1], Item::PilotLine { .. }) && matches!(dm[2], Item::Session { .. }), "a DM too: {dm:?}");

    // Control: a turn the Pilot has not answered yet keeps its sub-thread where it came in, and the next turn's reply
    // never takes it.
    let mut open = vec![person.clone(), spawn("Fix the form", 1)];
    super::real::fold_work(&mut open);
    assert!(matches!(open[1], Item::Session { .. }), "{open:?}");
    let mut two = vec![person.clone(), spawn("Fix the form", 1), person, answer];
    super::real::fold_work(&mut two);
    assert!(matches!(two[1], Item::Session { .. }), "another turn's reply does not take it: {two:?}");
}

fn drawn<'a>(key: &str, items: Vec<Item>, cx: &'a mut TestAppContext) -> (gpui::Entity<ThreadView>, &'a mut VisualTestContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread(key), cx));
    view.update(vcx, |v, _| v.set_items(items));
    frames(vcx);
    (view, vcx)
}

/// Each sub-thread is one compact row on the tree line (the elbow beside it, as Scout's line in 1228/01), under the
/// reply, and the row opens its sub-thread.
#[gpui::test]
fn a_channel_draws_each_sub_thread_as_a_row_on_the_replys_tree(cx: &mut TestAppContext) {
    let items = data::items_sessions(3);
    let at = reply(&items, Mark::Shipper).expect("the reply");
    let rows = sessions(&items);
    let (view, vcx) = drawn("site-launch", items, cx);
    let text = vcx.debug_bounds(Box::leak(format!("msg-text-{at}").into_boxed_str())).expect("the reply's words");
    for &ix in &rows {
        let line = vcx.debug_bounds(Box::leak(format!("session-line-{ix}").into_boxed_str())).expect("the row");
        let arrow = vcx.debug_bounds(Box::leak(format!("nested-arrow-{ix}").into_boxed_str())).expect("row {ix} hangs on the tree line");
        assert!(f32::from(arrow.left() - text.left()).abs() <= 0.5, "the line drops from under the reply's words: {arrow:?} {text:?}");
        assert!(line.top() >= text.bottom(), "row {ix} under the reply: {line:?} {text:?}");
        assert!(line.left() > text.left(), "row {ix} steps in past the reply's words: {line:?} {text:?}");
        assert!(f32::from(line.size.height) <= 28.0, "row {ix} is a compact line, not a card: {line:?}");
    }
    let first = vcx.debug_bounds(Box::leak(format!("session-line-{}", rows[0]).into_boxed_str())).unwrap();
    vcx.simulate_click(first.center(), Modifiers::none());
    frames(vcx);
    assert_eq!(view.read_with(vcx, |v, _| v.active_session), Some(rows[0]), "the row opens its sub-thread");
}

/// The same tree in a Pilot DM: the Pilot's answer, then its sub-thread on the line under it.
#[gpui::test]
fn a_pilot_dm_draws_its_sub_thread_on_the_replys_tree(cx: &mut TestAppContext) {
    let items = data::items_dm_delegate();
    let at = reply(&items, Mark::Lead).expect("the answer");
    let rows = sessions(&items);
    let (_view, vcx) = drawn("dm:Lead", items, cx);
    let text = vcx.debug_bounds(Box::leak(format!("bubble-{at}").into_boxed_str())).expect("the answer's bubble");
    for &ix in &rows {
        let line = vcx.debug_bounds(Box::leak(format!("session-line-{ix}").into_boxed_str())).expect("the row");
        let arrow = vcx.debug_bounds(Box::leak(format!("nested-arrow-{ix}").into_boxed_str())).expect("row hangs on the tree line in a DM too");
        assert!(line.top() >= text.bottom(), "under the answer: {line:?} {text:?}");
        let words = f32::from(text.left()) + super::items::BUBBLE_PAD_X;
        assert!((f32::from(arrow.left()) - words).abs() <= 0.5, "the line drops from under the bubble's words: {arrow:?} {text:?}");
    }
}
