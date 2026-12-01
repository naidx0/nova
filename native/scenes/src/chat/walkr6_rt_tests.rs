//! Walk r6 RT: coding goes to coding threads. The person asks `@Lead` in a channel to fix a typo in a repository; Lead
//! hands the fix to a coding thread under its own chat (the run itself is proven through the harness in
//! crates/seq-shell/tests/coding_threads.rs; a scene test boot has no seqd for the agent's MCP). Here the store is as
//! that run leaves it, and the channel shows the person's line, Lead's short answer and one card for the coding thread
//! under it (the kit's attachment card); a press on the card opens the thread.
#![cfg(test)]
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use nova_data::sequence_core::groupchat::OwnRun;
use nova_data::sequence_core::teammates::Teammate;
use nova_shell::Route;
use std::sync::{Arc, Mutex};

use super::data::{self, Item, Span, Who};
use super::view::ThreadView;
use crate::real::thread_key;

fn boot(tag: &str, cx: &mut TestAppContext) -> Arc<nova_data::Api> {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(nova_data::testing::boot_fakes(tag), cx);
    });
    cx.executor().allow_parking();
    cx.update(|cx| nova_data::api(cx).unwrap())
}


fn items(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> Vec<Item> {
    view.read_with(cx, |v, _| v.model.items.clone())
}

fn said(body: &[Span]) -> String {
    body.iter()
        .map(|s| match s {
            Span::Text(x) => x.to_string(),
            Span::Mention { name, .. } => format!("@{name}"),
        })
        .collect()
}

#[gpui::test]
fn a_pilots_answer_in_a_channel_carries_one_card_for_the_coding_thread_it_started(cx: &mut TestAppContext) {
    let api = boot("rt-room", cx);
    let (channel, own, coding, other) = {
        let s = api.store.lock().unwrap();
        let t: Teammate = nova_data::serde_json::from_value(nova_data::serde_json::json!({ "id": "lead", "name": "Lead", "agent": "claude" })).unwrap();
        s.put_teammate(&t).unwrap();
        let c = s.create_thread_as("site", "claude", None, "project", None).unwrap();
        s.add_thread_person(c, "me", "Max").unwrap();
        s.add_thread_teammate(c, "lead", "me").unwrap();
        let own = nova_data::seq_shell::dm::open(&s, &t, None).unwrap();
        let ask = s.add_message_by(c, "user", "text", "@Lead fix the typo in README of ~/tmp/demo", Some("me")).unwrap();
        // A thread Lead started before this run is not this answer's.
        let other = s.create_thread_as("Older work", "claude", Some(own), "chat", Some("/tmp/demo")).unwrap();
        s.add_message(other, "user", "text", "Older task.").unwrap();
        let from = s.add_message(own, "system", "system", "#site").unwrap();
        s.add_message(own, "user", "text", "@Lead fix the typo in README of ~/tmp/demo").unwrap();
        let coding = s.create_thread_as("Fix the README typo", "claude", Some(own), "chat", Some("/tmp/demo")).unwrap();
        s.add_message(coding, "user", "text", "Fix the typo in README.md.").unwrap();
        s.add_message(coding, "agent", "text", "Fixed smal to small in README.md.").unwrap();
        s.add_message(own, "step", "step", "Started a thread").unwrap();
        let report = s.add_message_by(c, "agent", "text", "Fixed the typo in README in a coding thread.", Some("mate:lead")).unwrap();
        s.set_kv(&format!("room.run.{report}"), &nova_data::serde_json::json!(OwnRun { thread: own, from, ms: 2000 }).to_string()).unwrap();
        let _ = ask;
        (c, own, coding, other)
    };
    let _ = other;
    let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(channel)), cx));
    assert!(view.read_with(cx, |v, _| v.room()), "a channel is a room");
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let end = items(&view, cx);
    let work = end.iter().find(|i| matches!(i, Item::Activity { .. } | Item::Handoff { .. } | Item::Message { work: Some(_), .. } | Item::Message { brain: Some(_), .. }));
    assert!(work.is_none(), "no run step reaches the room: {work:?}");
    let answers: Vec<(usize, String)> = end
        .iter()
        .enumerate()
        .filter_map(|(ix, i)| match i {
            Item::Message { who: Who::Pilot(_), body, .. } => Some((ix, said(body))),
            _ => None,
        })
        .collect();
    assert_eq!(answers.iter().map(|a| a.1.as_str()).collect::<Vec<_>>(), ["Fixed the typo in README in a coding thread."], "one answer: {end:?}");
    let lead = answers[0].0;

    let went = Arc::new(Mutex::new(Vec::<Route>::new()));
    let log = went.clone();
    cx.update(|_, cx| cx.set_global(nova_shell::Navigator(std::rc::Rc::new(move |r, _, _| log.lock().unwrap().push(r)))));
    let at = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    let card = cx.debug_bounds(at(format!("coding-card-{lead}-0"))).expect("the coding thread's card under the answer");
    assert!(cx.debug_bounds(at(format!("coding-card-{lead}-0-glyph"))).is_some(), "the kit attachment card's tile");
    assert!(cx.debug_bounds(at(format!("coding-card-{lead}-1"))).is_none(), "one card for one coding thread");
    for ix in (0..end.len()).filter(|&ix| ix != lead) {
        assert!(cx.debug_bounds(at(format!("coding-card-{ix}-0"))).is_none(), "only the answer carries the card");
    }
    let report = match &end[lead] {
        Item::Message { id: Some(k), .. } => *k,
        _ => unreachable!(),
    };
    let rows = view.read_with(cx, |v, _| v.coding_rows.get(&report).cloned().unwrap_or_default());
    assert_eq!(rows.iter().map(|r| (r.id, r.title.clone(), r.agent.clone())).collect::<Vec<_>>(), [(coding, "Fix the README typo".to_string(), "claude".to_string())]);
    let words = cx.debug_bounds(at(format!("coding-card-{lead}-0-name"))).expect("the card names the thread");
    assert!(card.contains(&words.center()));
    cx.simulate_click(card.center(), Modifiers::none());
    // As its row in the sidebar opens it: a thread under Lead's own chat, never a channel of its own.
    assert_eq!(went.lock().unwrap().as_slice(), [Route::Thread(thread_key(own).into(), thread_key(coding).into())], "a press opens the coding thread");
}
