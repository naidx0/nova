//! A run streams steadily: a tool group opens and closes only on a press, a live thought keeps the one line it ends
//! on, a call repeated in the same words is one row that says how many times it ran, live and after the run, and the
//! run's live line stays for as long as the run goes.
#![cfg(test)]
use gpui::{Bounds, Entity, Modifiers, Pixels, TestAppContext, VisualTestContext};
use nova_kit::icons::Mark;
use nova_kit::motion::set_rest;
use nova_kit::MarkState;

use super::data::{self, ChatSource, Item, Step};
use super::items::WORK_LINE_H;
use super::view::ThreadView;

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
}

fn frames(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
}

fn at(cx: &mut VisualTestContext, sel: String) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(Box::leak(sel.into_boxed_str()))
}

fn thread<'a>(cx: &'a mut TestAppContext, key: &str, coding: bool) -> (Entity<ThreadView>, &'a mut VisualTestContext) {
    init(cx);
    let key = key.to_string();
    let (view, vcx) = cx.add_window_view(move |_, cx| ThreadView::new(data::Fixtures.thread(&key), cx));
    view.update(vcx, |v, _| v.coding = coding);
    (view, vcx)
}

/// A turn under way: the person's ask, the live row, then the run's own events through the live builder.
fn live_turn(v: &mut ThreadView, events: &[serde_json::Value], cx: &mut gpui::Context<ThreadView>) {
    let mark = Mark::Lead;
    v.set_items(vec![Item::bubble("Keep the email when the password is wrong."), Item::Thinking { mark, state: MarkState::Thinking, label: "Thinking".into(), subs: vec![] }]);
    let mut b = super::real::Builder::new(v.model.kind.direct(), mark);
    b.live = true;
    v.live = Some(b);
    for e in events {
        v.demo_event(e.clone(), cx);
    }
}

fn event(view: &Entity<ThreadView>, vcx: &mut VisualTestContext, e: serde_json::Value) {
    view.update(vcx, |v, cx| v.demo_event(e, cx));
    frames(vcx);
}

fn read(path: &str, id: &str, status: &str) -> serde_json::Value {
    serde_json::json!({ "type": "step", "kind": "read", "label": "Read", "target": path, "status": status, "id": id })
}

fn ran(cmd: &str, id: &str, status: &str) -> serde_json::Value {
    serde_json::json!({ "type": "step", "kind": "term", "label": "Ran", "target": cmd, "status": status, "id": id })
}

fn think(text: &str) -> serde_json::Value {
    serde_json::json!({ "type": "thinking", "text": text })
}

fn run_ix(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |v, _| v.model.items.iter().position(|i| matches!(i, Item::Message { work: Some(_), .. } | Item::Activity { .. }))).expect("the run's row")
}

fn steps_of(view: &Entity<ThreadView>, ix: usize, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |v, _| match &v.model.items[ix] {
        Item::Message { work: Some(w), .. } => w.steps.len(),
        Item::Activity { steps, .. } => steps.len(),
        _ => 0,
    })
}

/// Which of the run's step rows are drawn.
fn rows_drawn(view: &Entity<ThreadView>, ix: usize, vcx: &mut VisualTestContext) -> Vec<usize> {
    (0..steps_of(view, ix, vcx)).filter(|k| at(vcx, format!("step-row-{ix}-{k}")).is_some()).collect()
}

fn click(vcx: &mut VisualTestContext, sel: String) {
    let b = at(vcx, sel.clone()).unwrap_or_else(|| panic!("{sel} is drawn"));
    vcx.simulate_click(b.center(), Modifiers::none());
    frames(vcx);
}

/// A group of tool steps never opens or closes by itself while the run streams: it stood open while one of its steps
/// ran and shut between steps, so it flipped on every call and the rows under it jumped. Closed, its row keeps its
/// place and height through the stream; opened by a press, it stays open as steps end and start.
#[gpui::test]
fn a_tool_group_opens_and_closes_only_on_a_press(cx: &mut TestAppContext) {
    set_rest(true);
    let (view, vcx) = thread(cx, "site-launch", true);
    view.update(vcx, |v, cx| live_turn(v, &[read("src/a.rs", "r1", "running"), read("src/a.rs", "r1", "done"), read("src/b.rs", "r2", "running")], cx));
    frames(vcx);
    let ix = run_ix(&view, vcx);
    assert!(at(vcx, format!("step-group-{ix}-0")).is_some(), "control: the two reads are one group");
    let stream = [
        read("src/b.rs", "r2", "done"),
        ran("npm test", "t1", "running"),
        ran("npm test", "t1", "done"),
        read("src/c.rs", "r3", "running"),
        read("src/c.rs", "r3", "done"),
        read("src/d.rs", "r4", "running"),
    ];
    let mut seen = vec![(rows_drawn(&view, ix, vcx), at(vcx, format!("work-steps-{ix}")).map(|b| f32::from(b.size.height)))];
    for e in stream {
        event(&view, vcx, e);
        seen.push((rows_drawn(&view, ix, vcx), at(vcx, format!("work-steps-{ix}")).map(|b| f32::from(b.size.height))));
    }
    assert!(seen.iter().all(|(rows, _)| rows.is_empty()), "nobody pressed the group, so it never opened: {seen:?}");
    assert!(seen.iter().all(|(_, h)| h.is_some() && *h == seen[0].1), "the run's rows keep one height through the stream: {seen:?}");
    click(vcx, format!("step-group-{ix}-0"));
    assert!(!rows_drawn(&view, ix, vcx).is_empty(), "control: a press opens the group");
    for e in [read("src/d.rs", "r4", "done"), read("src/e.rs", "r5", "running"), read("src/e.rs", "r5", "done")] {
        event(&view, vcx, e);
        let rows = rows_drawn(&view, ix, vcx);
        assert_eq!(rows.len(), steps_of(&view, ix, vcx), "opened by a press, it stays open on every step: {rows:?}");
    }
    set_rest(false);
}

/// A thought long enough to wrap in the run's column.
const LONG: &str = "Both pass. The error should sit under the password field, not over the form, so a screen reader reads it with \
the field. Next, the field's aria-describedby. The reset in onError clears every field, so the email goes too; it should \
keep the email and clear only the password.";

/// A live thought is one line, its newest words showing, the line it keeps once said: it grew to three lines while
/// it streamed and dropped to one when the next step came, so every row under it jumped.
#[gpui::test]
fn a_live_thought_keeps_one_line_so_the_rows_under_it_never_jump(cx: &mut TestAppContext) {
    set_rest(true);
    let (view, vcx) = thread(cx, "site-launch", true);
    view.update(vcx, |v, cx| live_turn(v, &[read("src/a.rs", "r1", "done"), think(LONG)], cx));
    frames(vcx);
    let ix = run_ix(&view, vcx);
    let text = at(vcx, format!("step-thought-text-{ix}-1")).expect("the live thought's words");
    let words = at(vcx, format!("step-thought-words-{ix}-1")).expect("the words themselves");
    assert!(f32::from(words.size.height) > WORK_LINE_H + 1.0, "control: the thought is longer than a line: {words:?}");
    assert!((f32::from(text.size.height) - WORK_LINE_H).abs() <= 0.5, "streaming, the thought is one line: {text:?}");
    assert!((f32::from(words.bottom()) - f32::from(text.bottom())).abs() <= 0.5, "its newest words show: {words:?} {text:?}");
    event(&view, vcx, ran("npm test", "t1", "running"));
    let said = at(vcx, format!("step-thought-text-{ix}-1")).expect("the said thought");
    assert!((f32::from(said.size.height) - f32::from(text.size.height)).abs() <= 0.5, "said, the same one line: {text:?} {said:?}");
    set_rest(false);
}

/// A call repeated in the same words (a file read again, a provider's "Read file" for every read) is one row that says
/// how many times it ran, and the group counts every call: live and after the run.
#[gpui::test]
fn a_call_repeated_in_the_same_words_is_one_row_with_its_count(cx: &mut TestAppContext) {
    set_rest(true);
    let (view, vcx) = thread(cx, "site-launch", true);
    let events = [read("src/app.rs", "r1", "done"), read("src/b.rs", "r2", "done"), read("src/app.rs", "r3", "done"), read("src/app.rs", "r4", "running")];
    view.update(vcx, |v, cx| live_turn(v, &events, cx));
    frames(vcx);
    event(&view, vcx, read("src/app.rs", "r4", "done"));
    let ix = run_ix(&view, vcx);
    assert!(at(vcx, "step-group-words-Read 4 files".into()).is_some(), "the group counts every read, app.rs three times");
    click(vcx, format!("step-group-{ix}-0"));
    assert!(at(vcx, "step-times-Read src/app.rs-3".into()).is_some(), "app.rs is one row that says it was read three times");
    assert!(at(vcx, "step-words-Read src/b.rs".into()).is_some() && at(vcx, "step-times-Read src/b.rs-1".into()).is_none(), "control: b.rs read once, no count");
    assert_eq!(rows_drawn(&view, ix, vcx).len(), 2, "two rows, one per file");
    view.update(vcx, |v, cx| v.end_turn(cx));
    frames(vcx);
    click(vcx, format!("work-row-{ix}"));
    assert!(at(vcx, "step-times-Read src/app.rs-3".into()).is_some(), "after the run, the same one row and count");
    // A provider that titles every read "Read file": twenty-eight calls, one row, and the group says how many.
    let reads: Vec<serde_json::Value> = (0..28).map(|i| serde_json::json!({ "type": "step", "kind": "read", "label": "Read file", "target": "", "status": "done", "id": format!("d{i}") })).collect();
    let (view, vcx) = thread(cx, "site-launch", true);
    view.update(vcx, |v, cx| live_turn(v, &reads, cx));
    frames(vcx);
    let ix = run_ix(&view, vcx);
    assert!(at(vcx, "step-group-words-Read 28 files".into()).is_some(), "the group says twenty-eight reads");
    click(vcx, format!("step-group-{ix}-0"));
    assert!(at(vcx, "step-times-Read file-28".into()).is_some(), "one row that ran twenty-eight times");
    assert_eq!(rows_drawn(&view, ix, vcx).len(), 1, "never twenty-eight rows");
    set_rest(false);
}

/// The live line shows for as long as the run goes. A row drawn under the live row while the run went on (Nova's own
/// thread tools write theirs as they happen, a /btw is asked) left the live row behind: the next events no longer
/// found it last, so it was never put back under the run, and the run's line went quiet mid-run.
#[gpui::test]
fn the_live_line_stays_with_the_run_when_a_row_lands_mid_run(cx: &mut TestAppContext) {
    set_rest(true);
    let (view, vcx) = thread(cx, "site-launch", true);
    view.update(vcx, |v, cx| live_turn(v, &[read("src/a.rs", "r1", "done")], cx));
    frames(vcx);
    // A row lands under the live row, as a thread tool's does.
    view.update(vcx, |v, cx| v.push(Item::System("Posted to the thread".into()), cx));
    frames(vcx);
    // The run goes on: its words, then more work and a thought.
    for e in [serde_json::json!({ "type": "text", "delta": "Checking the form next." }), read("src/b.rs", "r2", "done"), think("The reset clears the email.")] {
        event(&view, vcx, e);
    }
    let (last, live, ix) = view.read_with(vcx, |v, _| {
        let ix = v.model.items.iter().rposition(|i| matches!(i, Item::Message { work: Some(_), .. })).expect("the run's row");
        (matches!(v.model.items.last(), Some(Item::Thinking { .. })), v.model.items.iter().filter(|i| matches!(i, Item::Thinking { .. })).count(), ix)
    });
    assert!(last && live == 1, "one live row, under the run's newest rows: last {last}, {live} live rows");
    assert!(at(vcx, format!("work-row-{ix}-says-Thinking")).is_some(), "the run's line says what it does now");
    event(&view, vcx, read("src/c.rs", "r3", "done"));
    assert!(at(vcx, format!("work-row-{ix}-says-Working")).is_some(), "between steps it still says Working, never Worked");
    set_rest(false);
}

/// Steps that came with no call id (a people chat's agent run, an older store) and repeat in a row draw as one row
/// with its count too.
#[gpui::test]
fn repeated_steps_without_ids_draw_as_one_row(cx: &mut TestAppContext) {
    set_rest(true);
    let (view, vcx) = thread(cx, "dm:Lead", false);
    let step = |glyph: &'static str, text: &str| Step { glyph, text: text.to_string().into(), meta: None, running: false, failed: false, opens: None, call: None };
    view.update(vcx, |v, _| {
        v.set_items(vec![
            Item::bubble("Read the notes."),
            Item::Activity {
                mark: Mark::Lead,
                verb: "worked".into(),
                duration: "4s".into(),
                steps: vec![step("file", "Read file"), step("file", "Read file"), step("file", "Read file"), step("play", "Ran ls")],
                closing: None,
                // Open under the "Steps of a run" default.
                collapsed: crate::pages::settings::appearance::steps_open(false),
                turn: None,
            },
        ])
    });
    frames(vcx);
    let ix = run_ix(&view, vcx);
    assert!(at(vcx, format!("step-row-{ix}-3")).is_some(), "control: the run stands open on its steps");
    assert_eq!(rows_drawn(&view, ix, vcx), [0, 3], "the three reads are one row, the command its own");
    assert!(at(vcx, "step-times-Read file-3".into()).is_some(), "the one row says it ran three times");
    set_rest(false);
}
