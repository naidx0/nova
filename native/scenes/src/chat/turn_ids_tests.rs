//! A turn's work is one row from its first step to its end, keyed by the turn and each call's id: words said between
//! steps, a thought, a question, a sub-thread and a call made again never split it or fold it back, live or stored.
#![cfg(test)]
use std::sync::Arc;

use gpui::{Entity, TestAppContext, VisualTestContext};
use nova_data::sequence_core::AgentEvent;
use nova_data::Api;
use nova_kit::icons::Mark;
use nova_kit::MarkState;
use serde_json::{json, Value};

use super::data::{self, ChatSource, Item, Who};
use super::real::Builder;
use super::view::ThreadView;

const PROMPT: &str = "Keep the email when the password is wrong.";

fn frames(cx: &mut VisualTestContext) {
    for _ in 0..2 {
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
}

fn read(path: &str, id: &str, status: &str) -> Value {
    json!({ "type": "step", "kind": "read", "label": "Read", "target": path, "status": status, "id": id })
}

fn ran(cmd: &str, id: &str, status: &str) -> Value {
    json!({ "type": "step", "kind": "term", "label": "Ran", "target": cmd, "status": status, "id": id })
}

fn said(text: &str) -> Value {
    json!({ "type": "text", "delta": text })
}

fn think(text: &str) -> Value {
    json!({ "type": "thinking", "text": text })
}

/// One frame of the run: an event the agent streamed, or a sub-thread's row a thread tool wrote (`thread://tools`).
enum Frame {
    Ev(Value),
    SubThread(&'static str),
}

/// A turn as a coding run streams it, frame by frame: steps with words said between them, a thought in two pieces, a
/// question, a sub-thread started, a file read again, then the answer.
fn turn() -> Vec<Frame> {
    use Frame::*;
    vec![
        Ev(read("src/form.tsx", "toolu_r1", "running")),
        Ev(read("src/form.tsx", "toolu_r1", "done")),
        Ev(said("The reset clears every field. ")),
        Ev(said("I'll keep the email and clear only the password.")),
        Ev(read("src/form.test.tsx", "toolu_r2", "running")),
        Ev(read("src/form.test.tsx", "toolu_r2", "done")),
        Ev(think("Both pass. The error should sit under the password field, ")),
        Ev(think("not over the form, so a screen reader reads it with the field.")),
        Ev(json!({ "type": "approval", "id": "ap1", "label": "Run npm test?", "tool": "Bash", "input": { "command": "npm test" } })),
        Ev(ran("npm test", "toolu_t1", "running")),
        Ev(ran("npm test", "toolu_t1", "done")),
        Ev(said("Tests pass. A sub-thread checks the copy.")),
        Ev(json!({ "type": "step", "kind": "tool", "label": "Started a thread", "target": "check the copy", "status": "running", "id": "toolu_s1" })),
        Ev(json!({ "type": "step", "kind": "tool", "label": "Started a thread", "target": "check the copy", "status": "done", "id": "toolu_s1" })),
        SubThread("check the copy"),
        Ev(read("src/form.tsx", "toolu_r3", "running")),
        Ev(read("src/form.tsx", "toolu_r3", "done")),
        Ev(read("src/form.tsx", "toolu_r4", "done")),
        Ev(said("The email stays when the password is wrong.")),
        Ev(json!({ "type": "done", "summary": "" })),
    ]
}

/// The turn's work rows: its runs (a coding reply's work, a Pilot chat's run line) after the person's message.
fn work_rows(items: &[Item]) -> usize {
    let from = items.iter().position(|i| matches!(i, Item::Bubble { .. } | Item::Message { who: Who::Person { .. }, .. })).map_or(0, |k| k + 1);
    items[from..].iter().filter(|i| matches!(i, Item::Activity { .. } | Item::Message { work: Some(_), .. })).count()
}

/// The words of the turn's calls, in order (thoughts left out: a live thought is not stored).
fn calls(items: &[Item]) -> Vec<String> {
    items
        .iter()
        .flat_map(|i| match i {
            Item::Activity { steps, .. } | Item::Message { work: Some(data::Work { steps, .. }), .. } => steps.iter().filter(|s| s.glyph != "brain").map(|s| s.text.to_string()).collect(),
            _ => vec![],
        })
        .collect()
}

/// A store with the thread the turn runs in, the person's prompt in its run.
fn store(cx: &mut TestAppContext, name: &str) -> (Arc<Api>, i64) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(nova_data::testing::boot_temp(name), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let t = {
        let s = api.store.lock().unwrap();
        let t = s.create_thread("Form fix", "claude", None).unwrap();
        s.add_run_message("run-1", t, "user", "text", PROMPT).unwrap();
        t
    };
    (api, t)
}

/// Streams [`turn`] into a live view of thread `key`, storing each event in the run as the app's pump does, and lands
/// the sub-thread's row as `thread://tools` draws it. Returns the work-row count after every frame.
fn stream(api: &Arc<Api>, t: i64, view: &Entity<ThreadView>, vcx: &mut VisualTestContext) -> Vec<usize> {
    view.update(vcx, |v, cx| {
        let dm = v.model.kind.direct();
        let mut items = vec![];
        let mut b = Builder::new(dm, Mark::Lead);
        b.person(&mut items, PROMPT, 0);
        items.push(Item::Thinking { mark: Mark::Lead, state: MarkState::Thinking, label: "Thinking".into(), subs: vec![] });
        v.set_items(items);
        b.live = true;
        v.live = Some(b);
        cx.notify();
    });
    frames(vcx);
    let mut seen = vec![];
    for f in turn() {
        match f {
            Frame::Ev(e) => {
                let ev: AgentEvent = serde_json::from_value(e.clone()).unwrap();
                api.store.lock().unwrap().record_run_event_id("run-1", t, "claude", "d0", &ev).unwrap();
                view.update(vcx, |v, cx| v.demo_event(e, cx));
            }
            Frame::SubThread(task) => {
                let (after, upto) = {
                    let s = api.store.lock().unwrap();
                    let child = s.create_thread(task, "claude", None).unwrap();
                    let after = s.messages(t, 0, 4000).unwrap().last().map_or(0, |m| m.id);
                    let row = json!({ "pilot": "", "agent": "claude", "thread": child, "name": "Scout", "task": task });
                    (after, s.add_message(t, "assistant", "spawned", &row.to_string()).unwrap())
                };
                view.update(vcx, |v, cx| {
                    super::real::tool_rows_after(api, t, &mut v.model.items, Mark::Lead, after, upto);
                    v.list.reset(v.model.items.len());
                    cx.notify();
                });
            }
        }
        frames(vcx);
        seen.push(view.read_with(vcx, |v, _| work_rows(&v.model.items)));
    }
    seen
}

/// Once the turn's work row is there it stays the one row: the count never drops back and never splits.
fn assert_one_row(what: &str, seen: &[usize], items: &[Item]) {
    let first = seen.iter().position(|n| *n > 0).unwrap_or_else(|| panic!("{what}: the run drew a work row: {seen:?}"));
    assert!(seen[..first].iter().all(|n| *n == 0) && seen[first..].iter().all(|n| *n == 1), "{what}: one work row from the first step on, frame by frame: {seen:?}\n{items:#?}");
}

/// A coding run's work stays one row while it streams, whatever lands between its steps: it split into a second reply
/// with its own work at a question, and again at a sub-thread's row, because a step went to whatever reply was last
/// instead of its turn's. The stored thread reads the same one row with the same calls.
#[gpui::test]
fn a_coding_turns_work_is_one_row_frame_by_frame(cx: &mut TestAppContext) {
    let (api, t) = store(cx, "turn-ids-coding");
    let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
    view.update(vcx, |v, _| v.coding = true);
    assert!(view.read_with(vcx, |v, _| !v.model.kind.direct()), "control: a coding thread, its work in its reply");
    let seen = stream(&api, t, &view, vcx);
    let live = view.read_with(vcx, |v, _| v.model.items.clone());
    assert_one_row("live", &seen, &live);
    let stored = super::real::items_of(&api, t, false, Mark::Lead);
    assert_eq!(work_rows(&stored), 1, "stored: one work row\n{stored:#?}");
    assert_eq!(calls(&stored), calls(&live), "stored: the same calls as live");
}

/// A Pilot chat's run line holds the same turn as one row, live and stored.
#[gpui::test]
fn a_pilot_chats_run_is_one_row_frame_by_frame(cx: &mut TestAppContext) {
    let (api, t) = store(cx, "turn-ids-dm");
    let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("dm:Lead"), cx));
    assert!(view.read_with(vcx, |v, _| v.model.kind.direct()), "control: a Pilot's chat, its work on its run line");
    let seen = stream(&api, t, &view, vcx);
    let live = view.read_with(vcx, |v, _| v.model.items.clone());
    assert_one_row("live", &seen, &live);
    let stored = super::real::items_of(&api, t, true, Mark::Lead);
    assert_eq!(work_rows(&stored), 1, "stored: one work row\n{stored:#?}");
    assert_eq!(calls(&stored), calls(&live), "stored: the same calls as live");
}

/// Two calls the agent named are two rows whatever their words: a look-up of the memory and one of a branch of it read
/// as the same call to a hand-kept list of Nova's own tool words, and the second call's row was folded into the
/// first. Only a row with no call id (Nova's own tool row) still joins the agent's call in its words.
#[test]
fn two_calls_the_agent_named_stay_two_rows_whatever_their_words() {
    let recall = |target: &str, id: &str| json!({ "type": "step", "kind": "tool", "label": "Looked up memory", "target": target, "status": "done", "id": id });
    for dm in [true, false] {
        let mut b = Builder::new(dm, Mark::Lead);
        b.live = true;
        let mut items = vec![];
        b.person(&mut items, PROMPT, 0);
        b.event(&mut items, &recall("", "toolu_m1"), 1_000);
        b.event(&mut items, &recall("tree", "toolu_m2"), 2_000);
        assert_eq!(calls(&items), ["Looked up memory", "Looked up memory tree"], "dm {dm}: two calls, two rows: {items:#?}");
        // In a Pilot's chat, Nova's own row for a call names only the act: it is that call's row, not a third.
        if dm {
            items.push(data::mcp_activity(Mark::Lead, &["looked up memory"]));
            super::real::fold_work(&mut items);
            assert_eq!(work_rows(&items), 1, "one work row: {items:#?}");
            assert_eq!(calls(&items).len(), 2, "the app's own row joins a call in its words: {items:#?}");
        }
    }
}

/// A Pilot chat's run: its person's ask and live line, then `events` through the live builder.
fn live_dm(view: &Entity<ThreadView>, vcx: &mut VisualTestContext, before: Vec<Item>, events: &[Value]) {
    view.update(vcx, |v, cx| {
        let dm = v.model.kind.direct();
        let mut items = before;
        let mut b = Builder::new(dm, Mark::Lead);
        b.person(&mut items, PROMPT, 0);
        items.push(Item::Thinking { mark: Mark::Lead, state: MarkState::Thinking, label: "Thinking".into(), subs: vec![] });
        v.set_items(items);
        b.live = true;
        v.live = Some(b);
        for e in events {
            v.demo_event(e.clone(), cx);
        }
    });
    frames(vcx);
}

/// A file read again anywhere in a Pilot chat's run is one row that says how many times it ran, as it was when the
/// builder folded a call into another's row by its words; each read is its own step now, so the row is drawn that way.
#[gpui::test]
fn a_call_made_again_in_a_pilot_chats_run_is_one_row_with_its_count(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("dm:Lead"), cx));
    live_dm(&view, vcx, vec![], &[read("src/a.rs", "toolu_1", "done"), read("src/b.rs", "toolu_2", "done"), read("src/a.rs", "toolu_3", "done")]);
    view.update(vcx, |v, cx| v.demo_event(json!({ "type": "done", "summary": "" }), cx));
    frames(vcx);
    let ix = view.read_with(vcx, |v, _| v.model.items.iter().position(|i| matches!(i, Item::Activity { .. }))).expect("the run's row");
    assert_eq!(view.read_with(vcx, |v, _| calls(&v.model.items).len()), 3, "control: three calls, three steps");
    let b = vcx.debug_bounds(Box::leak(format!("work-row-{ix}").into_boxed_str())).expect("the run's line");
    vcx.simulate_click(b.center(), gpui::Modifiers::none());
    frames(vcx);
    let drawn: Vec<usize> = (0..3).filter(|k| vcx.debug_bounds(Box::leak(format!("step-row-{ix}-{k}").into_boxed_str())).is_some()).collect();
    assert_eq!(drawn, [0, 1], "a.rs is one row where it first stood, b.rs its own");
    assert!(vcx.debug_bounds("step-times-Read src/a.rs-2").is_some(), "the a.rs row says it ran twice");
}

/// A reader up the thread while a reply said after a question becomes the turn's work: the reply's row goes and the
/// "New messages" pill counts what came, never a row past the list's end.
#[gpui::test]
fn a_reply_folded_into_the_work_while_the_reader_is_up_the_thread(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
    vcx.simulate_resize(gpui::size(gpui::px(720.), gpui::px(480.)));
    view.update(vcx, |v, _| v.coding = true);
    let earlier: Vec<Item> = (0..40).map(|k| Item::message(Who::Pilot(Mark::Lead), "9:00", vec![data::t(&format!("Earlier line {k}"))])).collect();
    live_dm(&view, vcx, earlier, &[read("src/form.tsx", "toolu_r1", "done"), json!({ "type": "approval", "id": "ap1", "label": "Run npm test?", "tool": "Bash", "input": { "command": "npm test" } })]);
    // A run drawn with no live line of its own (a demo's, a followed run's before its first word).
    view.update(vcx, |v, _| {
        v.model.items.retain(|i| !matches!(i, Item::Thinking { .. }));
        v.list.reset(v.model.items.len());
        v.list.scroll_to(gpui::ListOffset { item_ix: 0, offset_in_item: gpui::px(0.) });
    });
    frames(vcx);
    assert!(view.read_with(vcx, |v, _| !v.follows_tail()), "control: the reader is up the thread");
    for e in [said("Running the tests."), ran("npm test", "toolu_t1", "running")] {
        view.update(vcx, |v, cx| v.demo_event(e, cx));
        frames(vcx);
    }
    let (rows, count) = view.read_with(vcx, |v, _| (work_rows(&v.model.items), v.list.item_count() == v.model.items.len()));
    assert_eq!(rows, 1, "one work row");
    assert!(count, "the list holds the thread's rows");
}

/// fold_work joins a turn's rows by its turn, whatever stands between them, and never two turns' rows, even side by
/// side; rows no run wrote (an older store's) still join as they did, the next row past at most one plain line.
#[test]
fn work_rows_join_by_their_turn_and_old_rows_by_position() {
    let step = |text: &str| data::Step { glyph: "file", text: text.to_string().into(), meta: None, running: false, failed: false, opens: None, call: None };
    let work = |turn: Option<&str>, text: &str| Item::Activity { mark: Mark::Lead, verb: "worked".into(), duration: "2s".into(), steps: vec![step(text)], closing: None, collapsed: true, turn: turn.map(|t| t.to_string().into()) };
    let question = || {
        let q = data::Question { title: "Run npm test?".into(), options: vec![("Allow".into(), true)], other: "".into(), detail: "".into(), picked: None };
        Item::PilotLine { mark: Mark::Lead, text: "".into(), citations: vec![], question: Some(q), id: None, reactions: vec![] }
    };
    let rows = |items: &[Item]| items.iter().filter_map(|i| if let Item::Activity { turn, steps, .. } = i { Some((turn.as_ref().map(|t| t.to_string()), steps.iter().map(|s| s.text.to_string()).collect::<Vec<_>>())) } else { None }).collect::<Vec<_>>();
    // One turn's rows past a question: one row, above it.
    let mut items = vec![Item::bubble(PROMPT), work(Some("run-1"), "Read a.rs"), question(), work(Some("run-1"), "Read b.rs")];
    assert!(super::real::fold_work(&mut items));
    assert_eq!(rows(&items), [(Some("run-1".to_string()), vec!["Read a.rs".to_string(), "Read b.rs".into()])], "one turn, one row: {items:#?}");
    assert!(matches!(items.last(), Some(Item::PilotLine { question: Some(_), .. })), "the question stays under it");
    // Two turns' rows side by side: two rows.
    let mut items = vec![Item::bubble(PROMPT), work(Some("run-1"), "Read a.rs"), work(Some("run-2"), "Read b.rs")];
    super::real::fold_work(&mut items);
    assert_eq!(rows(&items).len(), 2, "two turns never join: {items:#?}");
    // Old rows: the next row past one plain line joins, the line its thought; past a question it does not.
    let mut items = vec![Item::bubble(PROMPT), work(None, "Read a.rs"), Item::line(Mark::Lead, "Now the form."), work(None, "Read b.rs")];
    super::real::fold_work(&mut items);
    assert_eq!(rows(&items), [(None, vec!["Read a.rs".to_string(), "Now the form.".into(), "Read b.rs".into()])], "old rows join by position: {items:#?}");
    let mut items = vec![Item::bubble(PROMPT), work(None, "Read a.rs"), question(), work(None, "Read b.rs")];
    super::real::fold_work(&mut items);
    assert_eq!(rows(&items).len(), 2, "old rows past a question stay apart, as before: {items:#?}");
}
