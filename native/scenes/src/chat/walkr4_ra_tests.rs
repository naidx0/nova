//! Walk r4, lane RA: how a Pilot's work on its sub-threads and their reports read in its chat. Each test fails on main
//! 3064321e2.
#![cfg(test)]
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_kit::icons::Mark;

use super::data::{self, ChatSource, Item, Span, Step, Who};
use super::view::ThreadView;

fn step(text: &str, running: bool) -> Step {
    Step { glyph: "wrench", text: text.to_string().into(), meta: None, running, failed: false, opens: None, call: None }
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

/// 24 ("waiting for a thread, waited for a thread ... it kind of stops on turns"): while the Pilot waits on a sub-thread
/// its work says so, in the present; once the wait is over it reads as done.
#[test]
fn a_pilot_waiting_on_a_sub_thread_says_so_while_it_waits() {
    use super::items::{step_said, work_words};
    assert_eq!(step_said(&step("Waited for a thread", true)).as_ref(), "Waiting on a sub-thread");
    assert_eq!(step_said(&step("Waited for a thread", false)).as_ref(), "Waited for a sub-thread");
    let d: gpui::SharedString = "18s".into();
    let steps = [step("Delegated to Claude Code docs map", false), step("Waited for a thread", true)];
    assert_eq!(work_words(&d, &steps, true, true), ("Waiting on a sub-thread".into(), true), "folded, the line says what it waits on");
    assert_eq!(work_words(&d, &steps, false, true), ("Waiting on a sub-thread".into(), true), "open too: not a bare Working for");
}

/// 18:54 03 ("there's just so much text. People want cleaner explanations"): a report back leads with its first
/// paragraph; the rest waits behind a quiet "Show details".
#[test]
fn a_report_reads_its_first_paragraph_and_folds_the_rest() {
    use super::items::report_summary;
    let t = |s: &str| Span::Text(s.to_string().into());
    let long = [t("The plugin cannot come into the app.\n\nDid: checked the plan.\n\n- one\n- two")];
    let short = report_summary(&long).expect("a long report folds");
    let said: String = short.iter().map(|s| match s { Span::Text(x) => x.to_string(), _ => String::new() }).collect();
    assert_eq!(said, "The plugin cannot come into the app.");
    assert!(report_summary(&[t("Only one paragraph.")]).is_none(), "a short report shows whole");
    assert!(report_summary(&[t("One paragraph.\n\n  ")]).is_none(), "trailing blank lines are not details");
}

#[gpui::test]
fn a_nested_report_shows_its_summary_and_opens_its_details(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
    let person = Who::Person { name: "Sam".into(), initials: "S".into(), fill: 0 };
    let body = "The app could borrow the idea of asking a shared repository from a server.\n\nDid: checked the plan and the workspace code. The app already exchanges Git status.\n\n- Peer chat plan\n- workspace.rs\n\nNext: I can outline a small service.";
    // Contract change, walk r6: in a room a Pilot's report is a post of its own ("they report back in the group
    // chat", Max); a peer's report hangs under the Pilot that handed it the work, so the turn hands it on first, and
    // its hand-off chain is open.
    let handed = Item::Handoff { from: Mark::Lead, to: Mark::Reviewer, task: "Ask about a shared repository".into(), thread: None, made: None };
    view.update(vcx, |v, _| {
        v.set_items(vec![
            Item::message(person, "6:48 PM", vec![data::t("ask the reviewer about it")]),
            Item::message(Who::Pilot(Mark::Lead), "6:50 PM", vec![data::t("Asked the reviewer.")]),
            handed,
            Item::message(Who::Pilot(Mark::Reviewer), "6:51 PM", vec![data::t(body)]),
        ]);
        let chain = super::items::chain(&v.model.items, 3).expect("the hand-off chain");
        v.trace_open.insert(chain.start);
    });
    frames(vcx);
    let more = vcx.debug_bounds("report-more-3").expect("the report folds its details");
    let short = vcx.debug_bounds("msg-text-3").expect("its summary");
    vcx.simulate_click(more.center(), Modifiers::none());
    vcx.run_until_parked();
    frames(vcx);
    let long = vcx.debug_bounds("msg-text-3").expect("its whole text");
    assert!(long.size.height > short.size.height * 2.0, "Show details opens the rest: {short:?} {long:?}");
    assert!(vcx.debug_bounds("report-more-3").is_some(), "and it folds again from the same place");
}

fn lead_waiting() -> Item {
    let mut m = Item::message(Who::Pilot(Mark::Lead), "6:50 PM", vec![data::t("Asked the reviewer to look.")]);
    if let Item::Message { work, .. } = &mut m {
        *work = Some(data::Work { duration: "18s".into(), steps: vec![step("Delegated to Reviewer: check the plan", false), step(super::items::AWAITED, true)], collapsed: true });
    }
    m
}

fn awaiting(items: &[Item]) -> bool {
    items.iter().any(|i| matches!(i, Item::Message { work: Some(w), .. } if w.steps.iter().any(|s| s.running && s.text.as_ref() == super::items::AWAITED)))
}

/// Walk r4 round 2 (230r: "Waiting on a sub-thread" while the report is already back below it): once another Pilot's
/// report is in the turn, the wait reads as over.
#[test]
fn a_wait_reads_as_over_once_the_report_is_in() {
    let person = Item::message(Who::Person { name: "Sam".into(), initials: "S".into(), fill: 0 }, "6:48 PM", vec![data::t("ask the reviewer")]);
    let mut waiting = vec![person.clone(), lead_waiting()];
    super::real::fold_work(&mut waiting);
    assert!(awaiting(&waiting), "control: with no report yet the Pilot still waits");
    let report = Item::message(Who::Pilot(Mark::Reviewer), "6:51 PM", vec![data::t("It fits.")]);
    let mut answered = vec![person, lead_waiting(), report];
    super::real::fold_work(&mut answered);
    assert!(!awaiting(&answered), "the report is in: Waited for a sub-thread");
}

fn report(pilot: Option<nova_data::serde_json::Value>) -> nova_data::serde_json::Value {
    let mut v = nova_data::serde_json::json!({"type": "report", "thread_id": 5, "agent": "claude", "title": "Map the docs",
        "text": "The docs fall in three groups.\n\nDid: read each of them.", "artifacts": [], "pages": []});
    if let Some(p) = pilot {
        v["pilot"] = p;
    }
    v
}

/// Walk r4 round 2 (47, lane RB's `pilot` on a report): a stored report another Pilot made speaks as that Pilot (its
/// face and name), nested under the Pilot that asked, its summary first.
#[test]
fn a_stored_report_speaks_as_the_pilot_that_did_the_work() {
    let ada = nova_kit::icons::pilot("walkr4-ra-ada", "Ada", nova_kit::marks::MarkSpec::from_seed(7));
    let person = Item::message(Who::Person { name: "Sam".into(), initials: "S".into(), fill: 0 }, "6:48 PM", vec![data::t("ask Ada")]);
    let mut items = vec![person, Item::message(Who::Pilot(Mark::Lead), "6:50 PM", vec![data::t("Asked Ada.")])];
    let mut b = super::real::Builder::new(false, Mark::Lead);
    b.names = vec![("Ada".into(), Some(ada))];
    b.event(&mut items, &report(Some(nova_data::serde_json::json!({"id": "walkr4-ra-ada", "name": "Ada"}))), 1_000);
    let Some(Item::Message { who: Who::Pilot(m), body, .. }) = items.last() else { panic!("the report is a message: {:?}", items.last()) };
    assert_eq!((*m, m.name()), (ada, "Ada"), "Ada's face and name");
    let said: String = body.iter().map(|s| match s { Span::Text(x) => x.to_string(), _ => String::new() }).collect();
    assert!(said.starts_with("The docs fall in three groups."), "its words: {said}");
    // Contract change (Max: "if you click on who had messaged ... you can actually observe that
    // conversation"): a "Message from" line now stands over the report, so the report is the row after it.
    assert!(matches!(&items[2], Item::Relay { out: false, .. }), "Message from Ada over it: {:?}", items[2]);
    assert!(super::items::nested(&items, 3), "nested under the Pilot that asked");
    assert!(super::items::report_summary(body).is_some(), "summary first, details folded");

    let mut plain = vec![];
    super::real::Builder::new(false, Mark::Lead).event(&mut plain, &report(None), 1_000);
    assert!(plain.is_empty(), "control: a report with no other Pilot is the asking Pilot's to tell, as before");
}

/// Walk r4 round 2 (lane RB's walk, b: Details said "Ran" while the sidebar said Working): a working sub-thread's row
/// says Working, the one word the sidebar and its top right use, whatever step it is on.
#[test]
fn a_working_sub_threads_row_says_working_not_its_step() {
    use nova_shell::SessionStatus;
    use super::details::row_words;
    assert_eq!(row_words(Some(SessionStatus::Working), Some("Ran".into())).as_ref(), "Working");
    assert_eq!(row_words(Some(SessionStatus::NeedsYou), Some("Ran".into())).as_ref(), "Needs you");
    assert_eq!(row_words(None, None).as_ref(), "Done", "control: at rest it is done");
}
