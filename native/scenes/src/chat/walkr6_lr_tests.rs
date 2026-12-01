//! Walk r6 lane LR (Max, Nov 30: "while working i dont mind it to be open actually like t3code, and as soon as its done
//! it has to close or minimze asap"; 10:05: "I don't think we need any diff in the chat at all... we kind of have this
//! control panel view where you can just see... plus minus changes"): a coding thread's live run stands open and folds
//! on the kit's motion the moment it ends, keeps a press the person made, draws no files-changed line, and the thread's
//! own panel carries its +/- and opens the Changes pane in one press. A DM's run stays closed.
#![cfg(test)]
use std::time::{Duration, Instant};

use gpui::{px, size, Bounds, Entity, Modifiers, Pixels, TestAppContext, VisualTestContext};
use nova_kit::icons::Mark;
use nova_kit::motion::{set_rest, set_virtual_now};
use nova_kit::MarkState;
use nova_shell::Chrome;

use super::data::{self, ChatSource, Item};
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

/// A thread drawn as a coding thread (`key` a channel's fixture), or a Pilot's DM with a folder (`dm:Lead`).
fn thread<'a>(cx: &'a mut TestAppContext, key: &str) -> (Entity<ThreadView>, &'a mut VisualTestContext) {
    init(cx);
    let key = key.to_string();
    let (view, vcx) = cx.add_window_view(move |_, cx| ThreadView::new(data::Fixtures.thread(&key), cx));
    view.update(vcx, |v, _| v.coding = true);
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

/// A coding run as it streams: a read, an edit with its lines, then the tests still running.
fn run() -> Vec<serde_json::Value> {
    vec![
        serde_json::json!({ "type": "step", "kind": "read", "label": "Read", "target": "src/signup/SignupForm.tsx", "status": "done" }),
        serde_json::json!({ "type": "step", "kind": "edit", "label": "Edited", "target": "src/signup/SignupForm.tsx", "status": "done", "added": 12, "removed": 2 }),
        serde_json::json!({ "type": "step", "kind": "term", "label": "Ran", "target": "npm test", "status": "running", "id": "t1" }),
    ]
}

/// The run's row: the reply that carries the work (a coding thread), or the DM's work line.
fn run_ix(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |v, _| v.model.items.iter().position(|i| matches!(i, Item::Message { work: Some(_), .. } | Item::Activity { .. }))).expect("the run's row")
}

/// The run's first row is drawn: its first step, or the group row its first steps are in.
fn steps_drawn(cx: &mut VisualTestContext, ix: usize) -> bool {
    at(cx, format!("step-row-{ix}-0")).is_some() || at(cx, format!("step-group-{ix}-0")).is_some()
}

fn end(view: &Entity<ThreadView>, cx: &mut VisualTestContext) {
    view.update(cx, |v, cx| v.end_turn(cx));
}

/// Max, Nov 30: open while it works, folded once it is done. At rest (a scene's frame) the fold lands at once. The
/// control: a Pilot's DM with a folder keeps its live run closed (audit ui-r1 #35, unchanged).
#[gpui::test]
fn a_live_coding_run_stands_open_and_folds_when_it_ends(cx: &mut TestAppContext) {
    set_rest(true);
    let (view, vcx) = thread(cx, "site-launch");
    view.update(vcx, |v, cx| live_turn(v, &run(), cx));
    frames(vcx);
    let ix = run_ix(&view, vcx);
    assert!(at(vcx, format!("work-row-{ix}")).is_some(), "control: the run's working line is drawn");
    assert!(steps_drawn(vcx, ix), "while it works its steps stand open under the line");
    // Max, Nov 30 10:15 (T3 Code's work log): the run's tool steps in a row are one group in T3 Code's words, open while
    // the run works in it, its head keeping those words over the running row.
    assert!(at(vcx, "step-group-words-Read 1 file, edited 1 file, and ran 1 command".into()).is_some(), "the group says what it did");
    assert!(at(vcx, format!("step-row-{ix}-2")).is_some(), "and stands open on its running command");
    end(&view, vcx);
    frames(vcx);
    assert!(at(vcx, format!("work-row-{ix}")).is_some(), "the one line stays");
    assert!(!steps_drawn(vcx, ix), "the moment it ends the steps fold to the line");
    let (dm, vcx) = thread(cx, "dm:Lead");
    dm.update(vcx, |v, cx| live_turn(v, &run(), cx));
    frames(vcx);
    let ix = run_ix(&dm, vcx);
    assert!(at(vcx, format!("work-row-{ix}")).is_some(), "control: the DM's working line is drawn");
    assert!(!steps_drawn(vcx, ix), "a DM's live run stays closed");
    set_rest(false);
}

/// The fold moves on the kit's size spring (MOTION.md, Size): part way shut 60 ms after the end, its steps still
/// drawn, shut once it settles. Under reduced motion it folds at once.
#[gpui::test]
fn the_fold_moves_on_the_kits_motion_and_lands_at_once_under_reduced_motion(cx: &mut TestAppContext) {
    let (view, vcx) = thread(cx, "site-launch");
    let t0 = Instant::now();
    set_virtual_now(Some(t0));
    view.update(vcx, |v, cx| live_turn(v, &run(), cx));
    frames(vcx);
    let t1 = t0 + Duration::from_secs(2);
    set_virtual_now(Some(t1));
    frames(vcx);
    let ix = run_ix(&view, vcx);
    let height = |vcx: &mut VisualTestContext| f32::from(at(vcx, format!("work-steps-{ix}")).expect("the run's steps box").size.height);
    let whole = height(vcx);
    assert!(whole > 20.0 && steps_drawn(vcx, ix), "control: open while it works ({whole})");
    end(&view, vcx);
    frames(vcx);
    set_virtual_now(Some(t1 + Duration::from_millis(60)));
    frames(vcx);
    let mid = height(vcx);
    assert!(mid > 1.0 && mid < whole - 1.0, "60 ms after the end it is part way shut, not gone at once: {mid} of {whole}");
    assert!(steps_drawn(vcx, ix), "its steps draw until it has shut");
    set_virtual_now(Some(t1 + Duration::from_secs(4)));
    frames(vcx);
    assert!(!steps_drawn(vcx, ix), "settled, the run is its one line");
    vcx.update(|_, cx| cx.set_reduce_motion(true));
    view.update(vcx, |v, cx| live_turn(v, &run(), cx));
    frames(vcx);
    assert!(steps_drawn(vcx, ix), "control: under reduced motion it opens too");
    end(&view, vcx);
    frames(vcx);
    assert!(!steps_drawn(vcx, ix), "reduced motion: folded at once, the clock never moved");
    vcx.update(|_, cx| cx.set_reduce_motion(false));
    set_virtual_now(None);
}

/// A run the person closed or opened by hand keeps their choice: closed while it works, it stays closed at its end;
/// closed and opened again, it stays open past the end (a flip of the default would fold it there).
#[gpui::test]
fn a_run_the_person_opened_or_closed_keeps_their_choice(cx: &mut TestAppContext) {
    set_rest(true);
    let (view, vcx) = thread(cx, "site-launch");
    let press = |vcx: &mut VisualTestContext, ix: usize| {
        let line = at(vcx, format!("work-row-{ix}")).expect("the working line");
        vcx.simulate_click(line.center(), Modifiers::none());
        frames(vcx);
    };
    view.update(vcx, |v, cx| live_turn(v, &run(), cx));
    frames(vcx);
    let ix = run_ix(&view, vcx);
    press(vcx, ix);
    assert!(!steps_drawn(vcx, ix), "the press closes the live run");
    end(&view, vcx);
    frames(vcx);
    assert!(!steps_drawn(vcx, ix), "closed by hand, it stays closed at its end");
    press(vcx, ix);
    assert!(steps_drawn(vcx, ix), "a finished run still opens on its line");
    view.update(vcx, |v, cx| live_turn(v, &run(), cx));
    frames(vcx);
    let ix = run_ix(&view, vcx);
    press(vcx, ix);
    press(vcx, ix);
    assert!(steps_drawn(vcx, ix), "closed and opened again while it works");
    end(&view, vcx);
    frames(vcx);
    assert!(steps_drawn(vcx, ix), "opened by hand, it stays open past its end");
    set_rest(false);
}

/// Max, Nov 30 10:05 ("I don't think we need any diff in the chat at all"): a finished coding run that edited files
/// draws no "N files changed | +a -d" line under its working line; the thread's panel carries the changes.
#[gpui::test]
fn a_finished_coding_run_draws_no_files_changed_line(cx: &mut TestAppContext) {
    set_rest(true);
    let (view, vcx) = thread(cx, "site-launch");
    view.update(vcx, |v, cx| live_turn(v, &run(), cx));
    end(&view, vcx);
    frames(vcx);
    let ix = run_ix(&view, vcx);
    let edited = view.read_with(vcx, |v, _| match &v.model.items[ix] {
        Item::Message { work: Some(w), .. } => w.steps.iter().any(|s| s.glyph == "code" && s.meta.as_deref() == Some("+12 -2")),
        _ => false,
    });
    assert!(edited, "control: the run edited a file by twelve lines added and two removed");
    assert!(at(vcx, format!("work-row-{ix}")).is_some(), "control: its working line is drawn");
    assert!(at(vcx, format!("files-changed-{ix}")).is_none(), "no diff line under it");
    set_rest(false);
}

fn settle(vcx: &mut VisualTestContext) {
    for _ in 0..4 {
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
    }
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

fn click(vcx: &mut VisualTestContext, sel: &str) {
    let b = at(vcx, sel.to_string()).unwrap_or_else(|| panic!("{sel} is drawn"));
    vcx.simulate_click(b.center(), Modifiers::none());
    settle(vcx);
}

/// Max, Nov 30 10:05: the control panel shows "what plus minus changes": the run card's repository row carries the
/// thread's +/- and a press on them opens the Changes pane beside the thread (the card goes, one side panel at a
/// time). Details' branch row, which stands in the card's place, does the same.
#[gpui::test]
fn the_threads_panel_carries_its_changes_and_opens_them_in_one_press(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-card");
    assert!(at(vcx, "obs-branch-end".into()).is_some(), "control: the card's repository row carries the +/-");
    assert!(at(vcx, "pane-tab-Changes".into()).is_none(), "control: no work pane is open beside the thread");
    click(vcx, "obs-branch-end");
    assert!(at(vcx, "pane-tab-Changes".into()).is_some(), "the +/- opens the Changes pane");
    assert!(at(vcx, "obs-card".into()).is_none(), "and the card makes way for it");
    let vcx = scene(cx, "ob-card");
    click(vcx, "hdr-pane");
    assert!(at(vcx, "details-workspace-branch".into()).is_some(), "control: Details names the branch");
    assert!(at(vcx, "details-workspace-diff".into()).is_some(), "with the thread's +/- on it");
    click(vcx, "details-workspace-branch");
    assert!(at(vcx, "pane-tab-Changes".into()).is_some(), "the branch row opens the Changes pane");
    assert!(at(vcx, "details-pane".into()).is_none(), "and Details makes way for it");
}

fn think(text: &str) -> serde_json::Value {
    serde_json::json!({ "type": "thinking", "text": text })
}

fn ran(cmd: &str, id: &str, status: &str) -> serde_json::Value {
    serde_json::json!({ "type": "step", "kind": "term", "label": "Ran", "target": cmd, "status": status, "id": id })
}

fn work_steps(view: &Entity<ThreadView>, ix: usize, cx: &mut VisualTestContext) -> Vec<(String, String, bool)> {
    view.read_with(cx, |v, _| match &v.model.items[ix] {
        Item::Message { work: Some(w), .. } => w.steps.iter().map(|s| (s.glyph.to_string(), s.text.to_string(), s.running)).collect(),
        Item::Activity { steps, .. } => steps.iter().map(|s| (s.glyph.to_string(), s.text.to_string(), s.running)).collect(),
        _ => vec![],
    })
}

/// Max, Nov 30 10:15 ("while it's working, you see thinking streams, you see commands being run"): the agent's
/// reasoning reaches a coding thread's live run as it arrives, a thought row streaming on its brain's row; its next
/// piece joins the same row, and once a step comes the thought is one line.
#[gpui::test]
fn a_thinking_delta_mid_run_draws_a_live_thinking_row(cx: &mut TestAppContext) {
    set_rest(true);
    let (view, vcx) = thread(cx, "site-launch");
    let read = serde_json::json!({ "type": "step", "kind": "read", "label": "Read", "target": "src/signup/SignupForm.tsx", "status": "done" });
    view.update(vcx, |v, cx| live_turn(v, &[read, think("The form drops the email on a wrong password; "), think("the reset sits in onError.")], cx));
    frames(vcx);
    let ix = run_ix(&view, vcx);
    let steps = work_steps(&view, ix, vcx);
    assert_eq!(steps.len(), 2, "control: the read, then one thought: {steps:?}");
    assert_eq!(steps[1], ("brain".into(), "The form drops the email on a wrong password; the reset sits in onError.".into(), true), "the pieces join one streaming thought");
    assert!(at(vcx, format!("step-thought-{ix}-1")).is_some(), "the live thought row is drawn");
    // Contract change (Max, Nov 30 11:38: "instead of showing thinking and then the text under it just ... show the brain
    // for thinking and then the text there"): the streaming words are on the brain's row, its newest lines, not whole
    // under a title.
    assert!(at(vcx, format!("step-thought-words-{ix}-1")).is_some(), "its words stream on its row");
    view.update(vcx, |v, cx| v.demo_event(ran("npm test", "t1", "running"), cx));
    frames(vcx);
    assert!(!work_steps(&view, ix, vcx)[1].2, "a step ends the thought");
    assert!(at(vcx, format!("step-thought-{ix}-1")).is_some(), "the thought stays, one line");
    assert!(at(vcx, format!("step-thought-words-{ix}-1")).is_none(), "its words fold to that line");
    set_rest(false);
}

/// Max, Nov 30 10:15 ("as soon as it's done, condensed, hidden behind the work thing. You can expand it to see it
/// again"): the folded run opens to the same thoughts and steps it showed live, the commands in a row as T3 Code's
/// "Ran 2 commands" group that opens on them, and a thought's chevron opens it whole.
#[gpui::test]
fn the_folded_run_reopens_to_the_same_rows(cx: &mut TestAppContext) {
    set_rest(true);
    let (view, vcx) = thread(cx, "site-launch");
    let read = serde_json::json!({ "type": "step", "kind": "read", "label": "Read", "target": "src/signup/SignupForm.tsx", "status": "done" });
    let events = [think("Reading the form first."), read, think("Now the tests and the lint."), ran("npm test", "t1", "done"), ran("npm run lint", "t2", "done")];
    view.update(vcx, |v, cx| live_turn(v, &events, cx));
    frames(vcx);
    let ix = run_ix(&view, vcx);
    let rows = [format!("step-thought-{ix}-0"), format!("step-row-{ix}-1"), format!("step-thought-{ix}-2"), format!("step-group-{ix}-3")];
    let drawn = |vcx: &mut VisualTestContext| rows.iter().map(|r| at(vcx, r.clone()).is_some()).collect::<Vec<_>>();
    assert_eq!(drawn(vcx), [true; 4], "live: the thoughts, the read and the commands' group");
    assert!(at(vcx, "step-group-words-Ran 2 commands".into()).is_some(), "the two commands are one group in T3 Code's words");
    end(&view, vcx);
    frames(vcx);
    assert_eq!(drawn(vcx), [false; 4], "ended, all of it folds behind the line");
    let line = at(vcx, format!("work-row-{ix}")).expect("the working line");
    vcx.simulate_click(line.center(), Modifiers::none());
    frames(vcx);
    assert_eq!(drawn(vcx), [true; 4], "opened, the same rows");
    assert!(at(vcx, format!("step-row-{ix}-3")).is_none(), "control: the group stands closed");
    let group = at(vcx, format!("step-group-{ix}-3")).expect("the group row");
    vcx.simulate_click(group.center(), Modifiers::none());
    frames(vcx);
    assert!(at(vcx, format!("step-row-{ix}-3")).is_some() && at(vcx, format!("step-row-{ix}-4")).is_some(), "the group opens on its commands");
    assert!(at(vcx, "step-mono-Ran npm run lint".into()).is_some(), "a command row is the command itself, in mono (T3 Code, his 03)");
    assert!(at(vcx, format!("step-thought-whole-{ix}-0")).is_none(), "control: a said thought is one line");
    let thought = at(vcx, format!("step-thought-{ix}-0")).expect("the thought row");
    vcx.simulate_click(thought.center(), Modifiers::none());
    frames(vcx);
    assert!(at(vcx, format!("step-thought-whole-{ix}-0")).is_some(), "its chevron opens it whole");
    set_rest(false);
}

/// Max, Nov 30 10:15 ("I don't want to see this for Pilots"): a Pilot's DM takes none of the reasoning; its run stays
/// the one closed line it was.
#[gpui::test]
fn a_dm_run_shows_no_thinking(cx: &mut TestAppContext) {
    set_rest(true);
    let (dm, vcx) = thread(cx, "dm:Lead");
    dm.update(vcx, |v, cx| live_turn(v, &[think("Reading the form first."), ran("npm test", "t1", "running")], cx));
    frames(vcx);
    let ix = run_ix(&dm, vcx);
    let steps = work_steps(&dm, ix, vcx);
    assert!(steps.iter().any(|s| s.1.contains("npm test")), "control: the DM's run took its step: {steps:?}");
    assert!(steps.iter().all(|s| s.0 != "brain"), "no thought from the reasoning: {steps:?}");
    assert!(!steps_drawn(vcx, ix), "and its live run stays closed");
    assert!(at(vcx, format!("step-thought-{ix}-0")).is_none());
    set_rest(false);
}

/// The lane's scenes stage what their shots show: 201lv the run streaming open, its reasoning live on its row and
/// its commands one group; 201ld that run just ended, its one line; 201lo opened again, the commands' group open.
#[gpui::test]
fn the_live_run_scenes_stage_the_run_open_folded_and_opened(cx: &mut TestAppContext) {
    let run = 3;
    let vcx = scene(cx, "201lv");
    // Contract change (Max, Nov 30 11:38): the reasoning streams on the brain's row, not whole under a title.
    assert!(at(vcx, format!("step-thought-words-{run}-8")).is_some(), "201lv: the reasoning streams on its row");
    assert!(at(vcx, format!("step-group-{run}-5")).is_some(), "201lv: the edit and the two commands are one group");
    let vcx = scene(cx, "201ld");
    assert!(at(vcx, format!("work-row-{run}")).is_some(), "201ld: control, the run's line");
    assert!(at(vcx, format!("work-steps-{run}")).is_some_and(|b| f32::from(b.size.height) < 1.0), "201ld: folded to it");
    let vcx = scene(cx, "201lo");
    assert!(at(vcx, format!("step-thought-{run}-0")).is_some(), "201lo: opened, the first thought");
    assert!(at(vcx, format!("step-row-{run}-6")).is_some(), "201lo: and the group's commands");
    assert!(at(vcx, format!("step-thought-words-{run}-8")).is_none(), "201lo: the last thought is one line now");
}
