//! No work in channels, and a coding thread that reads right. The room side (a report has no "Worked for"
//! line; its name and face open the Pilot's own chat at the run) is channel_reports_tests.rs. Here: the Pilot's own chat and
//! a coding thread keep their "Worked for" rows; a coding thread's run fills the panel's Context row from its usage
//! event; and the coding thread's transcript, as the fake coder's real run leaves it, is one "Worked for" row with its
//! "Edited README.md +1 -1" step, then the plain answer, with the end state a kit message gap under it.
#![cfg(test)]
use gpui::{Entity, TestAppContext, VisualTestContext};
use nova_data::sequence_core::teammates::Teammate;
use nova_kit::controls::composer::ContextUse;
use std::sync::Arc;

use super::data::{self, Item, Span, Step, Who};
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

/// A folder of the test's own.
fn test_dir(tag: &str) -> nova_data::testing::TestDir {
    nova_data::testing::TestDir::new(tag)
}

fn items(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> Vec<Item> {
    view.read_with(cx, |v, _| v.model.items.clone())
}

fn at(cx: &mut VisualTestContext, sel: String) -> Option<gpui::Bounds<gpui::Pixels>> {
    cx.debug_bounds(Box::leak(sel.into_boxed_str()))
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

/// Waits for the view's turn to end.
fn run_out(view: &Entity<ThreadView>, cx: &mut VisualTestContext) {
    for _ in 0..1500 {
        cx.run_until_parked();
        if !view.read_with(cx, |v, _| v.running()) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("the turn never ended");
}

/// Lead on the fake Claude, its own chat, and a coding thread under it on `folder` (a README with the typo).
fn lead_and_coding(api: &nova_data::Api, folder: &std::path::Path, title: &str) -> (i64, i64) {
    std::fs::create_dir_all(folder).unwrap();
    std::fs::write(folder.join("README.md"), "# Demo\n\nA smal demo of the site.\n").unwrap();
    let s = api.store.lock().unwrap();
    let t: Teammate = nova_data::serde_json::from_value(nova_data::serde_json::json!({ "id": "lead", "name": "Lead", "agent": "claude" })).unwrap();
    s.put_teammate(&t).unwrap();
    let own = nova_data::seq_shell::dm::open(&s, &t, None).unwrap();
    let coding = s.create_thread_as(title, "claude", Some(own), "chat", Some(&folder.to_string_lossy())).unwrap();
    (own, coding)
}

/// Every step list in `items`: a run's Activity row or a message's work.
fn step_lists(items: &[Item]) -> Vec<(usize, Vec<Step>)> {
    items
        .iter()
        .enumerate()
        .filter_map(|(ix, i)| match i {
            Item::Activity { steps, .. } if !steps.is_empty() => Some((ix, steps.clone())),
            Item::Message { work: Some(w), .. } if !w.steps.is_empty() => Some((ix, w.steps.clone())),
            _ => None,
        })
        .collect()
}

/// The words of every agent answer paragraph in `items`.
fn answer_words(items: &[Item]) -> Vec<String> {
    items
        .iter()
        .filter_map(|i| match i {
            Item::Message { who: Who::Pilot(_), body, .. } if !body.is_empty() => Some(
                body.iter()
                    .map(|s| match s {
                        Span::Text(x) => x.to_string(),
                        Span::Mention { name, .. } => format!("@{name}"),
                    })
                    .collect(),
            ),
            Item::PilotLine { text, .. } => Some(text.to_string()),
            _ => None,
        })
        .collect()
}

/// A channel shows no work, which belongs in a sub-thread or the Pilot's own chat: the work stays where it ran. The
/// Pilot's own chat and a coding thread each
/// draw their run's "Worked for" row.
#[gpui::test]
fn a_pilots_own_chat_and_a_coding_thread_keep_their_worked_for_rows(cx: &mut TestAppContext) {
    let api = boot("ct-worked", cx);
    let dir = test_dir("ct-worked");
    let (_, coding) = lead_and_coding(&api, &dir.path().join("demo"), "Read the README");
    for key in ["dm:lead".to_string(), thread_key(coding)] {
        let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        view.update(vcx, |v, cx| v.real_send("Read the README.\nTOOL Read {\"file_path\": \"README.md\"}".into(), vec![], cx));
        run_out(&view, vcx);
        draw(vcx);
        let end = items(&view, vcx);
        let lists = step_lists(&end);
        assert_eq!(lists.len(), 1, "{key}: the run's steps under one row: {end:?}");
        let ix = lists[0].0;
        assert!(at(vcx, format!("work-row-{ix}")).is_some(), "{key}: the run's Worked for row is drawn: {end:?}");
    }
}

/// The coding thread's panel: a Context row in "This computer", the meter's style with its
/// percent at the right, read from the run's own usage event. The fake coder's result says 24,000 of a 200,000 window:
/// the open thread's row reads 12% as the run ends, and the thread opened again reads the same. A coding thread with no
/// run reads its model's window with nothing used.
#[gpui::test]
fn a_coding_threads_usage_event_fills_its_context_row_and_none_reads_the_models_window(cx: &mut TestAppContext) {
    let api = boot("ct-context", cx);
    let dir = test_dir("ct-context");
    let (own, coding) = lead_and_coding(&api, &dir.path().join("demo"), "Fix the README typo");
    let idle = {
        let s = api.store.lock().unwrap();
        let idle = s.create_thread_as("Nothing run yet", "claude", Some(own), "chat", Some(&dir.path().join("demo").to_string_lossy())).unwrap();
        s.add_message(idle, "user", "text", "Look at the README.").unwrap();
        idle
    };
    let want = ContextUse { used: 24_000, window: 200_000 };

    let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(coding)), cx));
    view.update(vcx, |v, cx| v.real_send("Fix the typo in README.md.".into(), vec![], cx));
    run_out(&view, vcx);
    assert_eq!(view.read_with(vcx, |v, _| v.context), Some(want), "the run's usage event fills the open thread's Context");
    assert_eq!(api.store.lock().unwrap().thread_context(coding), Some((24_000, 200_000)), "and the thread keeps it");

    let (again, acx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(coding)), cx));
    draw(acx);
    let read = again.read_with(acx, |v, _| v.context);
    assert_eq!(read, Some(want), "opened again, the thread reads its last usage");
    assert_eq!(read.map(|c| c.percent()), Some(12));
    // Contract change (the run card opens from the side panel's Context row, no longer standing at rest).
    let row = at(acx, "side-list-context".into()).expect("control: the side panel's Context row");
    acx.simulate_click(row.center(), gpui::Modifiers::none());
    draw(acx);
    assert!(at(acx, "obs-card".into()).is_some(), "control: the panel is drawn");
    let row = at(acx, "obs-context".into()).expect("the Context block in the panel");
    // Contract change: the block reads the bar and the share of the room on one line, as a plan window does, and
    // Compact context on its own line under it. It read the share, the totals under it, then the bar; the count now
    // lives on the bar's hover.
    assert!(at(acx, "obs-context-totals".into()).is_none(), "no totals drawn");
    let end = at(acx, "obs-context-figure".into()).expect("its share");
    let compact = at(acx, "obs-compact".into()).expect("Compact context");
    assert!(row.contains(&end.center()) && compact.top() >= end.bottom() && compact.right() <= row.right(), "the share, then Compact under it, inside the block: {end:?} {compact:?} in {row:?}");

    let (none, ncx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(idle)), cx));
    draw(ncx);
    let row = at(ncx, "side-list-context".into()).expect("control: the idle thread's Context row");
    ncx.simulate_click(row.center(), gpui::Modifiers::none());
    draw(ncx);
    assert!(at(ncx, "obs-card".into()).is_some(), "control: the idle thread's panel is drawn");
    assert_eq!(none.read_with(ncx, |v, _| v.context), None, "no usage, no context");
    // Contract change: before its first turn the thread already knows its model's window, so its Context reads that
    // window with nothing used. It drew no Context block at all until a run reported, a card missing for the first turn.
    let window = nova_data::Api::list_models().provider("claude").and_then(|p| p.models.first()).map(|m| m.context).expect("control: Claude's default model has a window");
    assert!(at(ncx, "obs-context".into()).is_some(), "the Context block before the first turn");
    assert_eq!(none.read_with(ncx, |v, cx| v.fill(cx).map(|f| (f.used, f.window))), Some((0, window)), "the model's window, nothing used");
}

/// The rows the fake coder's real run (run.sh, CODER WRITE then REPLY) stored for its coding thread: the ask, the model,
/// the edit's artifact and its Edit call running then done by its result, the answer, the end.
fn stored_run(api: &nova_data::Api, coding: i64, folder: &std::path::Path) {
    let readme = folder.join("README.md").to_string_lossy().to_string();
    let step = |status: &str| {
        nova_data::serde_json::json!({
            "type": "step", "kind": "edit", "label": "Edited", "target": readme, "status": status, "id": "tu_edit_1_0",
            "added": 1, "removed": 1, "patch": "-A smal demo of the site.\n+A small demo of the site.\n"
        })
        .to_string()
    };
    let s = api.store.lock().unwrap();
    s.add_message(coding, "user", "text", "Fix the typo in README.md.").unwrap();
    s.add_message(coding, "agent", "model", r#"{"type":"model","model":"sonnet","effort":"high","label":"Sonnet 4.6"}"#).unwrap();
    // seq-providers records an artifact for every Edit call (the pane opens the file from it), before its step row.
    s.add_artifact(coding, &readme, "README", &readme, "markdown", "markdown", "").unwrap();
    s.add_message(coding, "agent", "step", &step("running")).unwrap();
    s.add_message(coding, "agent", "step", &step("done")).unwrap();
    s.add_message(coding, "agent", "text", r#"{"type":"text","delta":"Fixed \"smal\" to \"small\" in README.md."}"#).unwrap();
    s.add_message(coding, "agent", "done", r#"{"type":"done","summary":"ok"}"#).unwrap();
    s.add_message(coding, "agent", "exit", r#"{"type":"exit","code":0,"duration_ms":1200,"stderr_tail":""}"#).unwrap();
}

/// Once, " wrote README.md" ran on as the answer's own paragraph, and a wide gap stood above
/// "Done". Now the coding thread's transcript is one "Worked for" row holding the edit as a step, "Edited README.md +1 -1",
/// then the plain answer; no raw tool line is an answer paragraph and no product chip stands for an edit; nothing stands
/// under the answer.
#[gpui::test]
fn a_coding_threads_edit_is_a_step_under_worked_for_then_the_plain_answer_and_no_done_line(cx: &mut TestAppContext) {
    let api = boot("ct-transcript", cx);
    let dir = test_dir("ct-transcript");
    let folder = dir.path().join("demo");
    let (_, coding) = lead_and_coding(&api, &folder, "Fix the README typo");
    stored_run(&api, coding, &folder);
    let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(coding)), cx));
    draw(vcx);
    let end = items(&view, vcx);

    let lists = step_lists(&end);
    assert_eq!(lists.len(), 1, "one Worked for row: {end:?}");
    let (row, steps) = &lists[0];
    assert!(at(vcx, format!("work-row-{row}")).is_some(), "the Worked for row is drawn");
    let said: Vec<(String, Option<String>)> = steps.iter().map(|s| (super::items::step_said(s).to_string(), s.meta.as_ref().map(|m| m.to_string()))).collect();
    assert_eq!(said.len(), 1, "the edit is one step: {said:?}");
    assert!(said[0].0.starts_with("Edited") && said[0].0.ends_with("README.md"), "the step says the edit: {said:?}");
    assert_eq!(said[0].1.as_deref(), Some("+1 -1"), "with its lines: {said:?}");

    let words = answer_words(&end);
    assert_eq!(words, ["Fixed \"smal\" to \"small\" in README.md."], "the plain answer alone: {end:?}");
    for w in &words {
        assert!(!w.lines().any(|l| l.trim_start().starts_with("wrote ") || l.trim_start().starts_with("read ")), "no raw tool line as an answer paragraph: {w:?}");
    }
    let chips = end.iter().any(|i| matches!(i, Item::Message { products, .. } if !products.is_empty()));
    assert!(!chips, "an edit to a file that was there is a step, never a product chip: {end:?}");

    let answer = end.iter().position(|i| matches!(i, Item::Message { who: Who::Pilot(_), body, .. } if !body.is_empty())).expect("the answer");
    let text = at(vcx, format!("msg-text-{answer}")).expect("the answer's text");
    let worked = at(vcx, format!("work-row-{row}")).unwrap();
    assert!(*row <= answer && worked.bottom() <= text.top(), "the Worked for row stands above the answer: {worked:?} over {text:?}");
    // Contract change: no "Done" line under the answer; the idle composer says the run ended.
    assert!(at(vcx, "session-status".into()).is_none(), "no Done line under the answer");

    // The run settled: its receipt comes after the answer, hidden in a coding thread ("Worked for" holds the run).
    let mut settled = end.clone();
    settled.push(Item::Receipt("1 tool call; 1 file".into()));
    view.update(vcx, |v, _| v.set_items(settled));
    draw(vcx);
    assert!(at(vcx, "run-receipt".into()).is_none(), "control: the receipt is hidden here");
    assert!(at(vcx, format!("msg-text-{answer}")).is_some(), "the answer still draws");
    assert!(at(vcx, "session-status".into()).is_none(), "and still no Done line");
}

/// The coding thread's report copies its artifacts up into the Pilot's own chat: an edit to a file that was there
/// draws no chip there either; the coding thread's card under the answer holds the work. Control: a doc the coding
/// thread wrote new keeps its chip.
#[gpui::test]
fn the_pilots_own_chat_draws_no_chip_for_a_file_its_coding_thread_edited(cx: &mut TestAppContext) {
    let api = boot("ct-own-chip", cx);
    let dir = test_dir("ct-own-chip");
    let folder = dir.path().join("demo");
    let (own, coding) = lead_and_coding(&api, &folder, "Fix the README typo");
    let (readme, plan) = (folder.join("README.md").to_string_lossy().to_string(), folder.join("plan.md").to_string_lossy().to_string());
    // In the real run's order: the person's ask in the own chat, the coding thread's run, then what its report left.
    api.store.lock().unwrap().add_message(own, "user", "text", "Fix the typo in README of ~/tmp/demo").unwrap();
    stored_run(&api, coding, &folder);
    {
        let s = api.store.lock().unwrap();
        // As the real run's report leaves them: the child's artifact copied into the own chat, the report row, then
        // Lead's answer.
        s.add_artifact(own, &readme, "README", &readme, "markdown", "markdown", "").unwrap();
        let report = nova_data::serde_json::json!({ "type": "report", "thread_id": coding, "agent": "claude", "title": "Fix the README typo", "text": "Fixed \"smal\" to \"small\" in README.md." });
        s.add_message(own, "agent", "report", &report.to_string()).unwrap();
        s.add_message(own, "agent", "text", r#"{"type":"text","delta":"Fixed the typo in README.md."}"#).unwrap();
    }
    let lead = api.store.lock().unwrap().teammate("lead").unwrap().unwrap();
    // However the chat folds a chip under its words, it is a DocChip named after the file.
    let chips = |lines: &[Item]| -> Vec<&'static str> {
        let drawn = format!("{lines:?}");
        ["README", "plan"].into_iter().filter(|n| drawn.contains(&format!("name: \"{n}\""))).collect()
    };
    let lines = super::real::items_of(&api, own, true, crate::real::mark_of(&lead));
    assert!(chips(&lines).is_empty(), "the edited README has no chip: {lines:?}");
    // The run stays in the own chat (RT's 06 shot): the coding thread's replies card still opens it.
    let card = lines.iter().any(|i| matches!(i, Item::Message { replies: Some(r), .. } if r.thread == Some(coding)));
    assert!(card, "the coding thread's replies card stays in the own chat: {lines:?}");

    // Control: a doc the coding thread wrote new keeps its chip.
    {
        let s = api.store.lock().unwrap();
        s.add_message(coding, "agent", "step", &nova_data::serde_json::json!({ "type": "step", "kind": "edit", "label": "Wrote", "target": plan, "status": "done" }).to_string()).unwrap();
        s.add_artifact(own, &plan, "plan", &plan, "markdown", "markdown", "# Plan").unwrap();
    }
    let lines = super::real::items_of(&api, own, true, crate::real::mark_of(&lead));
    assert_eq!(chips(&lines), ["plan"], "the new doc keeps its chip: {lines:?}");
}
