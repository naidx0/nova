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
use super::real::{Builder, Marks};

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

/// The run these tests' stored rows belong to.
const RUN: &str = "r1";

/// A builder over stored rows of run [`RUN`] whose run log marks steps `ids` of that run ([`Marks`]).
fn builder(ids: &[&str]) -> Builder {
    let marks: Marks = ids.iter().map(|i| (RUN.to_string(), i.to_string())).collect();
    let mut b = Builder::new(true, Mark::Lead);
    b.marks = Some(Box::new(move || marks.clone()));
    b.row(Some(RUN));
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
    let mut b = builder(&["s1", "s2", "s3"]);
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

/// A step is marked only when the run log marks it for the run its row belongs to, for every tool on the allow list,
/// and only a connector's failed step: the same id with no identity (the connector's words alone) or as a command
/// stays plain, and so does a step the log does not mark (a second claim on one call) or the same id in another run.
#[test]
fn a_step_is_marked_only_when_the_run_log_marks_it_for_its_own_run() {
    use nova_data::sequence_core::connectors::{allowlist_at, WEB_SEARCH_KEY_URL};
    use nova_data::sequence_core::event::{mcp_call_phrase, mcp_tool_label};
    let tools: Vec<&str> = allowlist_at(WEB_SEARCH_KEY_URL).expect("the Web search allow list").iter().map(|(t, _)| *t).collect();
    let ids: Vec<String> = tools.iter().map(|t| format!("s-{t}")).collect();
    let mut marked: Vec<&str> = ids.iter().map(String::as_str).collect();
    marked.extend(["words", "bash"]);
    let mut b = builder(&marked);
    let mut items = vec![];
    let mut events: Vec<Value> = tools.iter().map(|t| failed(&format!("s-{t}"), "tool", &mcp_tool_label(SERVER, t), Some(via(t)))).collect();
    let searches = events.len();
    events.push(failed("again", "tool", &mcp_tool_label(SERVER, tools[0]), Some(via(tools[0]))));
    events.push(failed("words", "tool", &mcp_call_phrase(SERVER, "firecrawl_search", &json!({})).0, None));
    events.push(failed("bash", "term", "Ran", None));
    for (i, v) in events.iter().enumerate() {
        b.event(&mut items, v, 10_000 + i as i64 * 500);
    }
    b.row(Some("r2"));
    events.push(failed(&ids[0], "tool", &mcp_tool_label(SERVER, tools[0]), Some(via(tools[0]))));
    b.event(&mut items, events.last().unwrap(), 20_000);
    let steps = steps_of(&items);
    assert_eq!(steps.len(), events.len(), "{items:?}");
    for s in &steps[..searches] {
        assert_eq!(spent(s), Some(sentence()), "a Web search call sent: {s:?}");
    }
    for s in &steps[searches..] {
        assert!(s.failed && spent(s).is_none(), "the log does not mark it for its run, so a plain failed step: {s:?}");
    }
}

/// With no mark in the thread's run log, the connector's own step with its identity is a plain failed step.
#[test]
fn a_step_no_sent_call_stands_behind_is_not_marked() {
    let mut b = builder(&[]);
    let mut items = vec![];
    b.event(&mut items, &failed("s1", "tool", "Searched the web for", Some(via("firecrawl_search"))), 10_000);
    let steps = steps_of(&items);
    assert!(steps[0].failed && spent(&steps[0]).is_none(), "{:?}", steps[0]);
}

/// A build reads the run log once however many failed steps it draws; a live build, which knows its steps by id,
/// reads it again only for a step it does not know yet.
#[test]
fn a_build_reads_the_run_log_once() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    use std::sync::Arc;
    for live in [false, true] {
        let reads = Arc::new(AtomicUsize::new(0));
        let n = reads.clone();
        let mut b = Builder::new(true, Mark::Lead);
        b.marks = Some(Box::new(move || {
            n.fetch_add(1, SeqCst);
            (0..12).map(|i| (RUN.to_string(), format!("s{i}"))).collect()
        }));
        b.row(Some(RUN));
        b.live = live;
        let mut items = vec![];
        for i in 0..12 {
            b.event(&mut items, &failed(&format!("s{i}"), "tool", "Searched the web for", Some(via("firecrawl_search"))), 10_000 + i * 500);
        }
        assert_eq!(reads.load(SeqCst), 1, "live {live}: twelve marked steps, one read");
        b.event(&mut items, &failed("s99", "tool", "Searched the web for", Some(via("firecrawl_search"))), 20_000);
        assert_eq!(reads.load(SeqCst), 1 + usize::from(live), "live {live}: a step not known yet");
        let steps = steps_of(&items);
        assert_eq!(spent(&steps[0]), Some(sentence()), "live {live}: {:?}", steps[0]);
        assert!(spent(steps.last().unwrap()).is_none(), "live {live}");
    }
}

/// Every build of a real thread marks the same steps, decided from its run log and the steps' own ids: the whole thread,
/// its rows after a turn (`items_drawn` after a drawn read), the rows from a given one on (`items_range`, as "load
/// earlier" reads) and the newest page. Runs r1 and r3 sent a call to the Web search row; r2's step says the same with no call
/// of its own run behind it and stays plain, while r3's call is still free when r2's step is drawn.
#[gpui::test]
fn every_build_of_a_thread_marks_the_same_steps(cx: &mut TestAppContext) {
    use nova_data::sequence_core::connectors::{Connector, WEB_SEARCH, WEB_SEARCH_KEY_URL};
    use nova_data::sequence_core::runlog::{dispatch_record, RunLog};
    use nova_data::sequence_core::AgentEvent;
    cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("credits-marks"), cx));
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let row: Connector = nova_data::serde_json::from_value(json!({"id": "c-web_search", "name": "Web search", "server": SERVER,
        "kind": "http", "url": WEB_SEARCH_KEY_URL, "catalog": WEB_SEARCH, "created_at": 0})).unwrap();
    let (t, root) = {
        let s = api.store.lock().unwrap();
        s.put_connector(&row).unwrap();
        (s.create_thread("Search", "claude", None).unwrap(), s.runlog_root().expect("a run log").to_path_buf())
    };
    let turn = |run: &str, step: &str, sent: bool| {
        let s = api.store.lock().unwrap();
        s.add_message(t, "user", "text", "search the release notes").unwrap();
        if sent {
            let mut d = dispatch_record(&row, "firecrawl_search");
            d.run = Some(run.into());
            RunLog::at(&root).append(t, d).unwrap();
        }
        let ev = AgentEvent::parse_line(&failed(step, "tool", "Searched the web for", Some(via("firecrawl_search"))).to_string());
        s.record_run_event_id(run, t, "claude", "d1", &ev).unwrap();
    };
    let marked = |items: &[Item]| -> Vec<String> {
        steps_of(items).iter().filter(|s| spent(s).is_some()).filter_map(|s| s.call.as_ref().map(|c| c.id.to_string())).collect()
    };
    let base = Mark::Shipper;
    turn("r1", "s1", true);
    let (mut items, d) = super::real::items_drawn(&api, t, false, base, None).unwrap();
    assert_eq!(marked(&items), ["s1"], "after the first turn");
    let after = d.last_id;
    RunLog::at(&root).append(t, { let mut d = dispatch_record(&row, "firecrawl_search"); d.run = Some("r3".into()); d }).unwrap();
    turn("r2", "s2", false);
    turn("r3", "s3", false);
    let full = super::real::items_drawn(&api, t, false, base, None).unwrap().0;
    assert_eq!(marked(&full), ["s1", "s3"], "the whole thread");
    let more = super::real::items_drawn(&api, t, false, base, Some(d)).expect("the rows after the turn");
    super::real::append_drawn(&mut items, d, more);
    assert_eq!(marked(&items), ["s1", "s3"], "the rows after a turn, drawn onto the first read");
    let from = super::real::items_range(&api, t, false, base, None, Some(after + 1), super::real::PAGE).unwrap().0;
    assert_eq!(marked(&from), ["s3"], "the rows from a later one on (load earlier's range)");
    let newest = super::real::items_range(&api, t, false, base, None, None, 2).unwrap().0;
    assert_eq!(marked(&newest), ["s3"], "the newest page");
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
    let mut b = builder(&["s1"]);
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
