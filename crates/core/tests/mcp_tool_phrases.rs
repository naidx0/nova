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
/// step opened rides as its target.
#[test]
fn every_browser_tool_has_a_plain_phrase() {
    let all = seq_mcp::Caps {
        browser: true,
        ..seq_mcp::Caps::default()
    };
    let browser: Vec<String> = seq_mcp::served_names(0, seq_mcp::DEFAULT_MAX_DEPTH, all, None)
        .into_iter()
        .filter(|n| n.starts_with("browser_"))
        .collect();
    assert_eq!(browser.len(), 8, "{browser:?}");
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
