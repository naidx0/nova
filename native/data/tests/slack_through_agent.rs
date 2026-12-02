//! R2: Slack reaches a Pilot through the person's own agent, the way Gmail and Drive do. Claude Code's own config sets
//! up a Slack server (here the repo's fake MCP server, which records each request it gets); Codex has none. A Pilot on
//! Codex is asked to post in Slack: the turn starts on Claude, Claude's call reaches the Slack server, and the server's
//! reply lands in the chat. The fake agent CLIs and the fake server only: no account, no token, no network.

use nova_data::sequence_core::approval::Mode;
use std::time::{Duration, Instant};

#[test]
fn a_pilots_slack_call_goes_through_the_agent_that_has_slack_and_its_reply_lands_in_the_chat() {
    let server = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/fake-mcp/server.mjs");
    let booted = nova_data::testing::boot_fakes_added("slack-through-agent");
    let (api, home) = (booted.api.clone(), booted.paths.home.clone());
    let record = home.join("slack-requests.jsonl");
    let args = [server.to_string(), "--tools".into(), "1".into(), "--record".into(), record.to_string_lossy().into_owned()];
    // Claude Code's own config (its default home's `.claude.json`): a server named slack. Codex's has none.
    let own = serde_json::json!({ "mcpServers": { "slack": { "command": "node", "args": args } } });
    std::fs::write(home.join(".claude.json"), own.to_string()).unwrap();
    // What `claude mcp list` says of it, as the real CLI lists a server of its own config.
    std::env::set_var("FAKE_MCP_LIST", format!("Checking MCP server health…\n\nslack: node {} - ✓ Connected", args.join(" ")));
    let folder = home.join("project");
    std::fs::create_dir_all(&folder).unwrap();
    let thread = api.create_thread("Standup".into(), "codex".into(), None, Some(folder.to_string_lossy().into_owned()), None).unwrap();
    let ask = "Post the standup in Slack.\nMCPX slack tool_0 {\"text\": \"Standup at 10\"}";
    let ran = nova_data::seq_shell::rt::block_on(api.run_agent(thread, ask.into(), "codex".into(), Mode::Skip, None, None, None, None, None, None, std::sync::Arc::new(|_| true)));
    assert!(ran.is_ok(), "{ran:?}");
    let said = |kind: &str| -> Vec<String> {
        let msgs = api.store.lock().unwrap().messages(thread, 0, 500).unwrap();
        msgs.into_iter().filter(|m| m.kind == kind).map(|m| m.body).collect()
    };
    let end = Instant::now() + Duration::from_secs(120);
    while !said("text").iter().any(|t| t.contains(" result: ")) && !said("text").iter().any(|t| t.contains("not configured")) {
        assert!(Instant::now() < end, "the turn never answered: {:?} {:?}", said("text"), said("failover"));
        std::thread::sleep(Duration::from_millis(50));
    }
    let switches = said("provider_switch");
    assert!(switches.iter().any(|s| s.contains("\"from\":\"codex\"") && s.contains("\"to\":\"claude\"")), "the turn starts on Claude, which has Slack: {switches:?} {:?}", said("failover"));
    assert!(said("failover").iter().any(|m| m.contains("Codex does not have Slack. Starting on Claude.")), "the thread says why: {:?}", said("failover"));
    let reached = std::fs::read_to_string(&record).unwrap_or_default();
    assert!(reached.lines().any(|l| l.contains("\"tools/call\"") && l.contains("\"tool_0\"") && l.contains("Standup at 10")), "the call reached the Slack server: {reached:?}");
    let texts = said("text");
    assert!(texts.iter().any(|t| t.contains(" result: ") && t.contains("Standup at 10")), "the server's reply is in the chat: {texts:?}");
    std::env::remove_var("FAKE_MCP_LIST");
}
