//! A step of a connector Nova gave the agent reads with the connector's name as the person knows it (its stored row's
//! name, else its catalogue entry's), whichever agent made the call, and the call's subject reads as plain words.
#![cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use nova_data::serde_json::{json, Value};
use nova_data::sequence_core::connectors::Connector;
use nova_data::sequence_core::event::{mcp_call_phrase, mcp_tool_label};
use nova_kit::icons::Mark;

use super::data::{Item, Step};
use super::real::Builder;

fn row(server: &str, name: &str, entry: Option<&str>) -> Connector {
    let mut c: Connector = nova_data::serde_json::from_value(json!({
        "id": format!("c-{server}"), "name": name, "server": server, "kind": "stdio", "created_at": 0
    }))
    .unwrap();
    if let Some(e) = entry {
        c.extra.insert("catalog".into(), e.into());
    }
    c
}

/// A finished step event as a driver sends it, through `server`'s `tool`.
fn step(id: &str, label: &str, target: &str, tool: Option<(&str, &str)>) -> Value {
    let mut v = json!({"type": "step", "kind": "tool", "label": label, "target": target, "status": "done", "id": id});
    if let Some((server, tool)) = tool {
        v["tool"] = json!({"server": server, "tool": tool});
    }
    v
}

fn texts(items: &[Item]) -> Vec<String> {
    let steps = items.iter().filter_map(|i| match i {
        Item::Activity { steps, .. } => Some(steps.clone()),
        Item::Message { work: Some(w), .. } => Some(w.steps.clone()),
        _ => None,
    });
    steps.flatten().map(|s: Step| s.text.to_string()).collect()
}

/// A builder whose store holds `rows`, counting how often it reads them.
fn builder(rows: Vec<Connector>) -> (Builder, Arc<AtomicUsize>) {
    let reads = Arc::new(AtomicUsize::new(0));
    let counted = reads.clone();
    let mut b = Builder::new(true, Mark::Lead);
    b.connectors = Some(Box::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
        rows.clone()
    }));
    b.row(Some("r1"));
    (b, reads)
}

#[test]
fn a_connector_step_reads_with_the_name_the_person_knows_it_by() {
    let (mut b, reads) = builder(vec![
        row("seqc_github", "GitHub", Some("github")),
        row("seqc_tracker", "Studio Tracker", None),
        row("seqc_github_2", "", Some("github")),
        row("seqc_web_search", "Web search", Some("web-search")),
    ]);
    let codex = |server: &str, tool: &str, args: Value| mcp_call_phrase(server, tool, &args);
    let (tracker, _) = codex("seqc_tracker", "list_items", json!({}));
    let (second, second_on) = codex("seqc_github_2", "search_issues", json!({"title": "release"}));
    let (web, web_on) = codex("seqc_web_search", "firecrawl_search", json!({"query": "release notes"}));
    let events = [
        step("s1", &mcp_tool_label("seqc_github", "search_issues"), "release", Some(("seqc_github", "search_issues"))),
        step("s2", &tracker, "", Some(("seqc_tracker", "list_items"))),
        step("s3", &second, &second_on, Some(("seqc_github_2", "search_issues"))),
        step("s4", &web, &web_on, Some(("seqc_web_search", "firecrawl_search"))),
        step("s5", &mcp_tool_label("seqc_gone", "search_issues"), "release", Some(("seqc_gone", "search_issues"))),
        step("s6", &mcp_tool_label("seqc_github", "search_issues"), "release", None),
    ];
    let mut items = vec![];
    for (i, v) in events.iter().enumerate() {
        b.event(&mut items, v, 10_000 + i as i64 * 500);
    }
    assert_eq!(
        texts(&items),
        [
            "Searched GitHub issues for release",
            "Listed Studio Tracker items",
            "Searched GitHub issues for release",
            "Searched the web for release notes",
            // Controls: a server no row runs, and a step with no identity, keep the driver's words.
            "Searched issues in Gone release",
            "Searched issues in Github release",
        ]
    );
    assert_eq!(reads.load(Ordering::SeqCst), 1, "the rows are read once a build");
}

/// A thread whose steps went through no connector never reads the rows.
#[test]
fn a_thread_with_no_connector_step_reads_no_rows() {
    let (mut b, reads) = builder(vec![row("seqc_github", "GitHub", None)]);
    let mut items = vec![];
    b.event(&mut items, &step("s1", "Got design context in Figma", "", Some(("claude_ai_Figma", "get_design_context"))), 10_000);
    b.event(&mut items, &json!({"type": "step", "kind": "term", "label": "Ran", "target": "ls", "status": "done", "id": "s2"}), 10_500);
    assert_eq!(texts(&items), ["Got design context in Figma", "Ran ls"]);
    assert_eq!(reads.load(Ordering::SeqCst), 0);
}
