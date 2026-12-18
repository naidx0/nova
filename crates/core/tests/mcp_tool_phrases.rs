use sequence_core::event::mcp_call_phrase;
use serde_json::json;

/// The thread MCP registry is the list ACP agents actually see. Every tool in it has copy of its own, so a raw
/// `mcp_seq_*` wire name never reaches the chat; the unknown-tool control still falls back generically.
#[test]
fn every_thread_mcp_tool_has_a_plain_phrase() {
    for tool in seq_mcp::thread::ThreadServer::all_tool_names() {
        let (label, _) = mcp_call_phrase("seq", &tool, &json!({}));
        assert!(
            !label.starts_with("Used ")
                && !label.contains("mcp_seq")
                && !label.contains("mcp__seq"),
            "{tool} has no plain phrase: {label}"
        );
    }
    let (control, _) = mcp_call_phrase("seq", "not_a_real_tool", &json!({}));
    assert_eq!(control, "Used not_a_real_tool");
}

/// Lane BR1: the eight browser tools each read as a sentence in the chat, never "Used browser_click"; an address the
/// step opened rides as its target. Changed contract (lane C1): they defer behind `find_tools`/`use_tool`, so a run
/// lists the pair while the eight stay callable — and keep their phrases.
#[test]
fn every_browser_tool_has_a_plain_phrase() {
    let all = seq_mcp::Caps {
        browser: true,
        ..seq_mcp::Caps::default()
    };
    let served = seq_mcp::served_names(0, seq_mcp::DEFAULT_MAX_DEPTH, all, None);
    for pair in ["find_tools", "use_tool"] {
        assert!(served.iter().any(|n| n == pair), "{pair} in {served:?}");
    }
    assert!(
        !served.iter().any(|n| n.starts_with("browser_")),
        "the deferred eight are not listed: {served:?}"
    );
    // The deferred browser tools come from the server's own list: a new browser_* tool joins this loop on its own.
    let browser: Vec<String> = seq_mcp::HarnessServer::all_tool_names()
        .into_iter()
        .filter(|n| n.starts_with("browser_"))
        .collect();
    assert!(!browser.is_empty(), "no deferred browser tools");
    // The catch-all a browser tool with no phrase of its own falls to; each of the eight has its own.
    let (catch_all, _) = mcp_call_phrase("seq", "browser_not_a_real_tool", &json!({}));
    assert_eq!(catch_all, "Browsed");
    for tool in &browser {
        let (label, _) = mcp_call_phrase("seq", tool, &json!({}));
        assert!(
            !label.starts_with("Used ") && !label.contains("browser") && label != catch_all,
            "{tool} has no plain phrase: {label}"
        );
    }
    let url = json!({"url": "https://a.test/"});
    assert_eq!(
        mcp_call_phrase("seq", "browser_open", &url),
        ("Opened".into(), "https://a.test/".into())
    );
    assert_eq!(
        mcp_call_phrase(
            "seq",
            "browser_act",
            &json!({"action": "press", "key": "Enter"})
        ),
        ("Pressed".into(), "Enter".into())
    );
    assert_eq!(
        mcp_call_phrase("seq", "browser_navigate", &json!({"back": true})).0,
        "Went back"
    );
    // What a write typed rides as its target, as the computer's typing does, so the step can say it.
    assert_eq!(
        mcp_call_phrase(
            "seq",
            "browser_write",
            &json!({"ref": "e2", "text": "maya@example.com"})
        ),
        ("Typed on the page".into(), "maya@example.com".into())
    );
}

/// A deferred step reads as the call it stands for, never "Used use_tool": `use_tool` recurses into the phraser with
/// the tool name and arguments it carries, so `use_tool{browser_open, {url}}` reads exactly like a direct
/// `browser_open`, on the harness server and through a connector's deferred list alike. `find_tools` has a phrase of
/// its own.
#[test]
fn a_deferred_call_reads_as_the_tool_it_stands_for() {
    let url = json!({"url": "https://a.test/"});
    let deferred = mcp_call_phrase(
        "seq",
        "use_tool",
        &json!({"name": "browser_open", "arguments": {"url": "https://a.test/"}}),
    );
    assert_eq!(deferred, mcp_call_phrase("seq", "browser_open", &url));
    assert_eq!(deferred, ("Opened".into(), "https://a.test/".into()));
    let (label, _) = mcp_call_phrase(
        "seqc_hub",
        "use_tool",
        &json!({"name": "search_issues", "arguments": {}}),
    );
    assert!(
        !label.starts_with("Used use_tool") && label.contains("search_issues"),
        "a connector's deferred call names the real tool: {label}"
    );
    let (find, target) = mcp_call_phrase("seq", "find_tools", &json!({"query": "click a ref"}));
    assert!(!find.starts_with("Used "), "find_tools phrase: {find}");
    assert_eq!(target, "click a ref");
}

/// A connector Nova gave the agent reads by the name the person gave it, before what the call is about: "Searched GitHub
/// issues for" plus what it looked for. A search with nothing to name has no dangling "for"; a tool whose name starts
/// with no verb is "Used <tool> in <name>". The Web search row's own words win (none here).
#[test]
fn a_connector_call_reads_with_the_connectors_name() {
    use sequence_core::event::connector_call_phrase;
    let cases = [
        (
            "GitHub",
            "search_issues",
            "release",
            "Searched GitHub issues for",
            "release",
        ),
        ("GitHub", "search_issues", "", "Searched GitHub issues", ""),
        (
            "GitHub",
            "search",
            "release",
            "Searched GitHub for",
            "release",
        ),
        (
            "GitHub",
            "create_pull_request",
            "Wave 4",
            "Created GitHub pull request",
            "Wave 4",
        ),
        ("GitHub", "whoami", "", "Used whoami in GitHub", ""),
        // A made-up name: the words come from the name given, never from the server's wire name.
        (
            "Studio Tracker",
            "list_issues",
            "",
            "Listed Studio Tracker issues",
            "",
        ),
    ];
    for (name, tool, target, label, shown) in cases {
        let said = connector_call_phrase(name, "seqc_github", tool, target);
        assert_eq!(
            said.as_ref().map(|(l, t)| (l.as_str(), t.as_str())),
            Some((label, shown)),
            "{name} {tool}"
        );
    }
    assert_eq!(
        connector_call_phrase(
            "Web search",
            "seqc_web_search",
            "firecrawl_search",
            "release"
        ),
        None,
        "the Web search row keeps \"Searched the web for\""
    );
    assert_eq!(
        connector_call_phrase("Web search", "seqc_web_search", "map", "a").map(|p| p.0),
        Some("Used map in Web search".into()),
        "control: a tool off the Web search list reads by the row's name"
    );
}

/// An agent that renames or settles a thread says so in the chat (Codex and ACP read `mcp_call_phrase`), never "Read a
/// thread", the phrase every action without its own fell to.
#[test]
fn the_thread_tool_says_when_it_renames_or_settles() {
    assert_eq!(
        mcp_call_phrase(
            "seq",
            "thread",
            &json!({"action": "rename", "title": "Drone RL benchmark"})
        ),
        ("Renamed a thread".into(), "Drone RL benchmark".into())
    );
    assert_eq!(
        mcp_call_phrase(
            "seq",
            "thread",
            &json!({"action": "settle", "thread_id": 2})
        )
        .0,
        "Settled a thread"
    );
    assert_eq!(
        mcp_call_phrase("seq", "thread", &json!({"action": "read"})).0,
        "Read a thread"
    );
}
