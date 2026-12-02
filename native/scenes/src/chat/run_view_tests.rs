//! How a Pilot's run reads in a coding thread: its narration and tool calls are the reply's "Worked for" track, and
//! only the answer stands below it, live and read back from the store.
#![cfg(test)]
use gpui::{Entity, TestAppContext, VisualTestContext};
use nova_data::sequence_core::teammates::Teammate;
use std::sync::Arc;
use std::time::Duration;

use super::data::{self, Item, Span, Who};
use super::view::ThreadView;

pub(super) fn boot(tag: &str, cx: &mut TestAppContext) -> Arc<nova_data::Api> {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(nova_data::testing::boot_fakes_added(tag), cx);
    });
    cx.executor().allow_parking();
    cx.update(|cx| nova_data::api(cx).unwrap())
}

/// Runs the foreground until the turn is idle (the fake CLI answers on its own process), at most 60 s.
pub(super) fn wait_idle(cx: &mut VisualTestContext, view: &Entity<ThreadView>) {
    for _ in 0..600 {
        cx.run_until_parked();
        if view.read_with(cx, |v, _| v.turn.is_idle()) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("the turn did not finish: {:?}", view.read_with(cx, |v, _| v.model.items.clone()));
}

fn said(body: &[Span]) -> String {
    body.iter()
        .map(|s| match s {
            Span::Text(x) => x.to_string(),
            Span::Mention { name, .. } => format!("@{name}"),
        })
        .collect()
}

/// The Pilot's reply to the ask: its words and its work's rows (glyph, words).
fn reply(items: &[Item]) -> (String, Vec<(String, String)>) {
    let at = items.iter().rposition(|i| matches!(i, Item::Message { who: Who::Pilot(_), .. })).unwrap_or_else(|| panic!("a Pilot's reply: {items:?}"));
    let Item::Message { body, work, .. } = &items[at] else { unreachable!() };
    let rows = work.as_ref().map(|w| w.steps.iter().map(|s| (s.glyph.to_string(), s.text.to_string())).collect()).unwrap_or_default();
    (said(body), rows)
}

/// A Pilot added to a coding thread answers in it. Its narration before each tool call ("Let me look at the folder
/// first.") printed as paragraphs of the answer once the run ended, a flat wall of words with no work row: its member
/// run kept only the reply's whole text in the thread, never its steps. Now the run's rows are kept in the thread as
/// a one-on-one turn keeps them, so the reopened thread folds the narration and the calls into "Worked for", and the
/// answer stands alone.
#[gpui::test]
fn a_pilots_narration_and_calls_fold_into_its_work_and_only_the_answer_shows(cx: &mut TestAppContext) {
    let api = boot("run-view-fold", cx);
    let t: Teammate = nova_data::serde_json::from_value(nova_data::serde_json::json!({ "id": "atlas", "name": "Atlas", "agent": "claude" })).unwrap();
    api.store.lock().unwrap().put_teammate(&t).unwrap();
    let folder = nova_data::testing::TestDir::new("run-view-fold");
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
    let answer = "The research brief is ready: a native serving layer with a pluggable training step.";
    let narration = ["Let me look at the folder first.", "Found it: the folder is empty. Checking the notes next.", "Confirmed. One more search, then I'll write it up."];
    let live = view.read_with(cx, |v, _| reply(&v.model.items));
    assert_eq!(live.0.trim(), answer, "once the run ends, only the answer shows: {live:?}");
    let items = cx.update(|_, cx| data::source(cx).thread(&key)).items;
    let replies = items.iter().filter(|i| matches!(i, Item::Message { who: Who::Pilot(_), .. })).count();
    assert_eq!(replies, 1, "one reply, its answer never posted twice: {items:?}");
    let stored = reply(&items);
    assert_eq!(stored.0.trim(), answer, "read back, only the answer shows under the work: {stored:?}");
    let thoughts: Vec<&str> = stored.1.iter().filter(|(g, _)| g == "brain").map(|(_, t)| t.as_str()).collect();
    for line in narration {
        assert!(thoughts.contains(&line), "{line:?} is a thought in the work: {:?}", stored.1);
    }
    assert!(stored.1.iter().filter(|(g, _)| g != "brain").count() >= 3, "each tool call is a row of the work: {:?}", stored.1);
}

/// The seconds and the steps a live run's work row shows now: `None` before its first step.
fn live_work(items: &[Item]) -> Option<(u32, usize)> {
    items.iter().rev().find_map(|i| match i {
        Item::Message { who: Who::Pilot(_), work: Some(w), .. } => Some((w.duration.trim_end_matches('s').parse().unwrap_or(0), w.steps.len())),
        _ => None,
    })
}

/// "Working for 10s" stood still for seconds at a time: a live run's time was set only when one of its events came, so
/// it waited through every long step. A slow run (an event every 1.5 s) now shows each second as it turns and each
/// step as it comes, with no input to the window.
#[gpui::test]
fn a_live_runs_time_moves_each_second_between_its_events(cx: &mut TestAppContext) {
    std::env::set_var("FAKE_NARRATE_MS", "1500");
    let api = boot("run-view-clock", cx);
    let t: Teammate = nova_data::serde_json::from_value(nova_data::serde_json::json!({ "id": "atlas", "name": "Atlas", "agent": "claude" })).unwrap();
    api.store.lock().unwrap().put_teammate(&t).unwrap();
    let folder = nova_data::testing::TestDir::new("run-view-clock");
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
    // The test's clock moves with the real one, 50 ms at a time: the run is a real process, and nothing touches the
    // window. Each change of the row is kept.
    let mut seen: Vec<(u32, usize)> = Vec::new();
    for _ in 0..1200 {
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        let (idle, now) = view.read_with(cx, |v, _| (v.turn.is_idle(), live_work(&v.model.items)));
        if idle {
            break;
        }
        if let Some(now) = now.filter(|now| seen.last() != Some(now)) {
            seen.push(now);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(view.read_with(cx, |v, _| v.turn.is_idle()), "the run ended: {seen:?}");
    let mut secs: Vec<u32> = seen.iter().map(|(s, _)| *s).collect();
    secs.dedup();
    let last = *secs.last().expect("the row showed the run's time");
    assert!(last >= 6, "control: the run took seconds: {seen:?}");
    // Set by its events alone, the row showed 0s, 3s, 4s, 6s, 7s, 9s. A busy machine may still miss a second or two.
    assert!(secs.windows(2).all(|w| w[1] <= w[0] + 2), "the row never waited for an event to move on: {secs:?}");
    assert!(secs.len() as u32 * 10 >= (last + 1) * 8, "it showed the seconds as they turned: {secs:?}");
    let mut steps: Vec<usize> = seen.iter().map(|(_, n)| *n).collect();
    steps.dedup();
    assert!(steps.len() >= 3 && steps.windows(2).all(|w| w[1] > w[0]), "its steps came one by one while it ran: {seen:?}");
}
