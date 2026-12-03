//! A web search step that failed because the month's free credits ran out says so in Nova's words and has one action,
//! which opens Settings, Tools, where the Web search row offers what ends it. A step that failed for another reason
//! keeps its plain failed row.
#![cfg(test)]
use gpui::{Modifiers, TestAppContext};
use nova_data::serde_json::{json, Value};
use nova_data::sequence_core::connectors::{limit_words, Limit};
use nova_kit::icons::Mark;

use super::data::{Item, Step};
use super::real::Builder;

/// A Web search call's step event as the agent's driver sends it, failed with `detail` (its result's first line).
fn search_step(id: &str, status: &str, detail: Option<&str>) -> Value {
    let args = json!({"query": "release notes"});
    let (label, target) = nova_data::sequence_core::event::mcp_call_phrase("seqc_web_search", "firecrawl_search", &args);
    let mut v = json!({"type": "step", "kind": "tool", "label": label, "target": target, "status": status, "id": id});
    if let Some(d) = detail {
        v["detail"] = json!(d);
    }
    v
}

/// What Nova answers a search the credits stopped (`connectors::limited`), as its first line reaches the step.
fn spent_words() -> String {
    let dec15 = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_797_292_800);
    format!("{} So this search did not run. Web search in Settings > Tools has the row.", limit_words(Limit::Credits, dec15))
}

fn steps_of(items: &[Item]) -> Vec<Step> {
    let steps = items.iter().filter_map(|i| match i {
        Item::Activity { steps, .. } => Some(steps.clone()),
        Item::Message { work: Some(w), .. } => Some(w.steps.clone()),
        _ => None,
    });
    steps.flatten().collect()
}

fn spent(s: &Step) -> bool {
    s.call.as_ref().is_some_and(|c| c.out_of_credits)
}

#[test]
fn a_search_stopped_by_the_credits_is_marked_and_another_failure_is_not() {
    let mut b = Builder::new(true, Mark::Lead);
    let mut items = vec![];
    let words = spent_words();
    let events = [
        search_step("s1", "running", None),
        search_step("s1", "failed", Some(&words)),
        search_step("s2", "running", None),
        search_step("s2", "failed", Some("Tool 'firecrawl_search' execution failed: Failed to scrape URL.")),
        search_step("s3", "done", Some(&words)),
    ];
    for (i, v) in events.iter().enumerate() {
        b.event(&mut items, v, 10_000 + i as i64 * 500);
    }
    let steps = steps_of(&items);
    assert_eq!(steps.len(), 3, "{items:?}");
    assert!(steps[0].failed && spent(&steps[0]), "the credits stopped it: {:?}", steps[0]);
    assert!(steps[1].failed && !spent(&steps[1]), "another failure: {:?}", steps[1]);
    assert!(!spent(&steps[2]), "a call that went through is not out of credits: {:?}", steps[2]);
}

#[gpui::test]
fn the_step_says_out_of_credits_and_its_one_action_opens_tools_at_web_search(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Dm("Lead".into()), nova_shell::Chrome::Mac));
    let mut b = Builder::new(true, Mark::Lead);
    let mut items = vec![];
    let words = spent_words();
    let events = [search_step("s1", "running", None), search_step("s1", "failed", Some(&words))];
    for (i, v) in events.iter().enumerate() {
        b.event(&mut items, v, 10_000 + i as i64 * 500);
    }
    let mut steps = steps_of(&items);
    steps.push(Step { glyph: "wrench", text: "Ran a check".into(), meta: None, running: false, failed: true, opens: None, call: None });
    let activity = Item::Activity { mark: Mark::Lead, verb: "worked".into(), duration: "4s".into(), steps, closing: None, collapsed: false, turn: None };
    let view = cx.update(|_, cx| super::thread("dm:Lead", cx));
    view.update(cx, |v, cx| {
        v.set_items(vec![activity]);
        cx.notify();
    });
    cx.run_until_parked();
    for _ in 0..2 {
        cx.update(|w, cx| w.draw(cx).clear(cx));
    }
    assert!(cx.debug_bounds("step-credits-s1").is_some(), "the step says it ran out of credits");
    let open = cx.debug_bounds("step-credits-open-s1").expect("one action on the step");
    assert!(cx.debug_bounds("connector-web-search").is_none(), "control: Tools is not open yet");
    cx.simulate_click(open.center(), Modifiers::none());
    cx.run_until_parked();
    for _ in 0..2 {
        cx.update(|w, cx| w.draw(cx).clear(cx));
    }
    assert!(cx.debug_bounds("connector-web-search").is_some(), "Settings, Tools, at the Web search row");
    assert_eq!(cx.update(|_, cx| nova.read(cx).route.clone()), nova_shell::Route::Dm("Lead".into()), "Settings is a sheet over the thread");
}
