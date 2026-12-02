//! A thread's sidebar line after a run that says a line before each tool call: the answer it ended on.
#![cfg(test)]
use gpui::TestAppContext;
use nova_data::sequence_core::teammates::Teammate;

use super::data;
use super::run_view_tests::{boot, wait_idle};
use super::view::ThreadView;

/// A Pilot's run in a coding thread says "Let me look at the folder first." on its way to its first tool call, and two
/// more lines before the next two, then answers. The thread's row in the sidebar said the first of those lines: its
/// line was every word of the turn, the steps between them unseen. It says the answer the person reads under "Worked
/// for".
#[gpui::test]
fn after_a_narrated_run_the_threads_row_says_its_answer(cx: &mut TestAppContext) {
    let api = boot("run-preview", cx);
    let t: Teammate = nova_data::serde_json::from_value(nova_data::serde_json::json!({ "id": "atlas", "name": "Atlas", "agent": "claude" })).unwrap();
    api.store.lock().unwrap().put_teammate(&t).unwrap();
    let folder = nova_data::testing::TestDir::new("run-preview");
    let id = api.create_thread("Model factory".into(), "claude".into(), None, Some(folder.path().to_string_lossy().into_owned()), None).unwrap();
    let key = crate::real::thread_key(id);
    let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
    cx.run_until_parked();
    let atlas = cx.update(|_, cx| super::add::candidates(&[], cx)).into_iter().flat_map(|(_, l)| l).find(|c| c.member.name == "Atlas").expect("Atlas is offered");
    view.update(cx, |v, cx| v.add_member(atlas, cx));
    let composer = view.read_with(cx, |v, _| v.composer.clone());
    composer.update(cx, |c, cx| {
        c.set_text("@Atlas NARRATE research the model factory", cx);
        c.send(cx);
    });
    cx.run_until_parked();
    wait_idle(cx, &view);
    let m = crate::real::sidebar(&api);
    let row = m.sections.iter().flat_map(|s| &s.channels).find(|c| c.key.as_ref() == key).expect("the thread's row");
    let line = row.line.as_deref().unwrap_or_default();
    // A coding row's line leads with its folder (#29); the part after it is the run's answer.
    let said = line.rsplit(nova_kit::typeface::SEP).next().unwrap_or_default();
    assert!(said.starts_with("The research brief is ready"), "the row says the run's answer: {line:?}");
    assert!(!line.contains("Let me look"), "and none of what it said on the way: {line:?}");
}
