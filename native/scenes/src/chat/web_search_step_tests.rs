//! A web search step that failed because the month's free credits ran out says so in Nova's words and has one action,
//! which opens Settings, Tools, where the Web search row offers what ends it. A step that failed for another reason
//! keeps its plain failed row.
#![cfg(test)]
use gpui::{Modifiers, TestAppContext};
use nova_data::serde_json::{json, Value};
use nova_data::sequence_core::connectors::{limit_words, Limit};
use nova_data::sequence_core::StepTool;
use nova_kit::icons::Mark;

use super::data::{Item, Step};
use super::real::Builder;

/// A Web search call's step event as the agent's driver sends it, failed with `detail` (its result's first line).
fn search_step(id: &str, status: &str, detail: Option<&str>) -> Value {
    search_for(id, status, detail, "release notes")
}

fn search_for(id: &str, status: &str, detail: Option<&str>, query: &str) -> Value {
    let args = json!({"query": query});
    let (label, target) = nova_data::sequence_core::event::mcp_call_phrase("seqc_web_search", "firecrawl_search", &args);
    let mut v = json!({"type": "step", "kind": "tool", "label": label, "target": target, "status": status, "id": id,
        "tool": {"server": SERVER, "tool": "firecrawl_search"}});
    if let Some(d) = detail {
        v["detail"] = json!(d);
    }
    v
}

/// The server the Web search row runs as in these tests.
const SERVER: &str = "seqc_web_search";

fn via(tool: &str) -> StepTool {
    StepTool { server: SERVER.into(), tool: tool.into() }
}

/// A thread's builder where this computer sent the Web search row the calls `sent`.
fn builder(sent: Vec<StepTool>) -> Builder {
    let mut b = Builder::new(true, Mark::Lead);
    b.sent = Some(Box::new(move || sent.clone()));
    b
}

/// The one sentence out of credits reads, on December 15 (UTC).
fn sentence() -> String {
    limit_words(Limit::Credits, std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_797_292_800))
}

/// What Nova answers a search the credits stopped (`connectors::limited`), as its first line reaches the step.
fn spent_words() -> String {
    format!("{} So this search did not run. Web search in Settings > Tools has the row.", sentence())
}

fn steps_of(items: &[Item]) -> Vec<Step> {
    let steps = items.iter().filter_map(|i| match i {
        Item::Activity { steps, .. } => Some(steps.clone()),
        Item::Message { work: Some(w), .. } => Some(w.steps.clone()),
        _ => None,
    });
    steps.flatten().collect()
}

fn spent(s: &Step) -> Option<String> {
    s.call.as_ref().and_then(|c| c.out_of_credits.as_ref()).map(|w| w.to_string())
}

#[test]
fn a_search_stopped_by_the_credits_is_marked_and_another_failure_is_not() {
    let mut b = builder(vec![via("firecrawl_search"); 3]);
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
    assert!(steps[0].failed, "{:?}", steps[0]);
    assert_eq!(spent(&steps[0]), Some(sentence()), "the credits stopped it: the sentence alone, nothing after its full stop");
    assert!(steps[1].failed && spent(&steps[1]).is_none(), "another failure: {:?}", steps[1]);
    assert_eq!(spent(&steps[2]), None, "a call that went through is not out of credits: {:?}", steps[2]);
}

/// A failed step event of `kind` and `label`, its first line the out-of-credits answer, saying it went through `tool`.
fn failed(id: &str, kind: &str, label: &str, tool: Option<StepTool>) -> Value {
    let mut v = json!({"type": "step", "kind": kind, "label": label, "target": "release notes", "status": "failed", "id": id, "detail": spent_words()});
    if let Some(t) = tool {
        v["tool"] = json!({"server": t.server, "tool": t.tool});
    }
    v
}

/// Only a Web search call this computer sent is marked, one step per call sent, for every tool on its allow list. The
/// connector's words with no identity, a command that printed the sentence, another connector's call, a custom server
/// that took the name, and a second step claiming a call already stood behind all stay plain failed steps.
#[test]
fn only_a_web_search_call_is_marked_whatever_printed_the_sentence() {
    use nova_data::sequence_core::connectors::{allowlist_at, WEB_SEARCH_KEY_URL};
    use nova_data::sequence_core::event::{mcp_call_phrase, mcp_tool_label};
    let tools: Vec<&str> = allowlist_at(WEB_SEARCH_KEY_URL).expect("the Web search allow list").iter().map(|(t, _)| *t).collect();
    let mut b = builder(tools.iter().map(|t| via(t)).collect());
    let mut items = vec![];
    let mut events: Vec<Value> = tools.iter().map(|t| failed(&format!("s-{t}"), "tool", &mcp_tool_label(SERVER, t), Some(via(t)))).collect();
    let searches = events.len();
    events.push(failed("again", "tool", &mcp_tool_label(SERVER, tools[0]), Some(via(tools[0]))));
    events.push(failed("words", "tool", &mcp_call_phrase(SERVER, "firecrawl_search", &json!({})).0, None));
    events.push(failed("bash", "term", "Ran", None));
    events.push(failed("github", "tool", &mcp_tool_label("seqc_github", "search_issues"), Some(StepTool { server: "seqc_github".into(), tool: "search_issues".into() })));
    events.push(failed("custom", "tool", "Searched the web for", Some(StepTool { server: "seqc_web_search_custom".into(), tool: "firecrawl_search".into() })));
    for (i, v) in events.iter().enumerate() {
        b.event(&mut items, v, 10_000 + i as i64 * 500);
    }
    let steps = steps_of(&items);
    assert_eq!(steps.len(), events.len(), "{items:?}");
    for s in &steps[..searches] {
        assert_eq!(spent(s), Some(sentence()), "a Web search call sent: {s:?}");
    }
    for s in &steps[searches..] {
        assert!(s.failed && spent(s).is_none(), "no sent call stands behind it, so a plain failed step: {s:?}");
    }
}

/// With no call sent in the thread, the connector's own step with its identity is a plain failed step.
#[test]
fn a_step_no_sent_call_stands_behind_is_not_marked() {
    let mut b = builder(vec![]);
    let mut items = vec![];
    b.event(&mut items, &failed("s1", "tool", "Searched the web for", Some(via("firecrawl_search"))), 10_000);
    let steps = steps_of(&items);
    assert!(steps[0].failed && spent(&steps[0]).is_none(), "{:?}", steps[0]);
}

#[gpui::test]
fn the_step_says_the_sentence_and_its_one_action_opens_tools_at_web_search(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Dm("Lead".into()), nova_shell::Chrome::Mac));
    // The narrowest window the app opens at: the sentence and its action stay whole and inside the window.
    let narrow = nova_kit::units::WINDOW_MIN_W;
    cx.simulate_resize(gpui::size(gpui::px(narrow), gpui::px(720.)));
    let mut b = builder(vec![via("firecrawl_search")]);
    let mut items = vec![];
    let words = spent_words();
    let query = "release notes for every version shipped this year and the year before, with dates";
    let events = [search_for("s1", "running", None, query), search_for("s1", "failed", Some(&words), query)];
    for (i, v) in events.iter().enumerate() {
        b.event(&mut items, v, 10_000 + i as i64 * 500);
    }
    let mut steps = steps_of(&items);
    let title = steps[0].text.clone();
    // Control: another failed call keeps its plain row, with no sentence and no action.
    let call = super::data::Call { id: "s9".into(), ..Default::default() };
    steps.push(Step { glyph: "wrench", text: "Ran a check".into(), meta: None, running: false, failed: true, opens: None, call: Some(call) });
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
    let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    let said = cx.debug_bounds(leak(format!("step-credits-words-{}", sentence()))).expect("the step draws the sentence itself");
    let open = cx.debug_bounds("step-credits-open-s1").expect("one action on the step");
    let named = cx.debug_bounds(leak(format!("step-words-{title}"))).expect("the step's title");
    // The chat column at the narrowest window is narrower than the sentence: it goes under the title, whole.
    assert!(said.top() >= named.bottom(), "the sentence has its own line under the title: {named:?} {said:?}");
    assert!(said.right() <= gpui::px(narrow) && open.right() <= gpui::px(narrow), "nothing runs out of the window: {said:?} {open:?}");
    let gap = gpui::px(nova_kit::units::sp::sp_7);
    assert!(open.left() - said.right() >= gap || open.top() >= said.bottom(), "a real gap before the action, or its own line: {said:?} {open:?}");
    // In a wide window the action sits on the sentence's line, a real gap after its full stop.
    cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
    for _ in 0..2 {
        cx.update(|w, cx| w.draw(cx).clear(cx));
    }
    let said = cx.debug_bounds(leak(format!("step-credits-words-{}", sentence()))).unwrap();
    let open = cx.debug_bounds("step-credits-open-s1").unwrap();
    assert!(open.top() < said.bottom() && open.left() - said.right() >= gap, "one line, a real gap: {said:?} {open:?}");
    assert!(cx.debug_bounds("step-words-Ran a check").is_some(), "control: the other failed step is drawn");
    assert!(cx.debug_bounds("step-credits-open-s9").is_none(), "control: the other failed step has no action");
    assert!(cx.debug_bounds("connector-web-search").is_none(), "control: Tools is not open yet");
    cx.simulate_click(open.center(), Modifiers::none());
    cx.run_until_parked();
    for _ in 0..2 {
        cx.update(|w, cx| w.draw(cx).clear(cx));
    }
    assert!(cx.debug_bounds("connector-web-search").is_some(), "Settings, Tools, at the Web search row");
    assert_eq!(cx.update(|_, cx| nova.read(cx).route.clone()), nova_shell::Route::Dm("Lead".into()), "Settings is a sheet over the thread");
}
