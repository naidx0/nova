//! The `brought` record (#568): the MCP servers a cli account's own session reported on its init line,
//! names and statuses only, replaced on each session start. A key account can never hold one: a key
//! login loads no claude.ai connectors.
use seq_accounts::*;
use sequence_core::connectors::BroughtServer;

fn open(tag: &str) -> Accounts {
    let d = std::env::temp_dir().join(format!("seqa-brought-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    Accounts::open(d.join("data"), d.join("home"))
        .unwrap()
        .with_store(Box::new(seq_vault::MemStore::default()))
}

fn server(name: &str, status: &str) -> BroughtServer {
    BroughtServer {
        name: name.into(),
        status: status.into(),
    }
}

#[test]
fn a_cli_accounts_record_replaces_on_each_session_start() {
    let s = open("replace");
    let a = s.add("claude", "Main", None, false).unwrap();
    let first = vec![server("claude_ai_Gmail", "connected")];
    s.set_brought(&a.id, &first).unwrap();
    assert_eq!(s.get(&a.id).unwrap().brought, first);
    let second = vec![server("claude_ai_Slack", "needs-auth")];
    s.set_brought(&a.id, &second).unwrap();
    assert_eq!(
        s.get(&a.id).unwrap().brought,
        second,
        "the next session's list replaced the record, it did not merge"
    );
    s.set_brought(&a.id, &[]).unwrap();
    assert!(
        s.get(&a.id).unwrap().brought.is_empty(),
        "a session with no server of its own clears the record"
    );
}

#[test]
fn a_key_account_reports_none_and_only_names_and_states_are_kept() {
    let s = open("key");
    let cli = s.add("claude", "Main", None, false).unwrap();
    let key = s
        .add_key("claude", "Key", "sk-ant-test-568".to_string().into())
        .unwrap();
    let servers = vec![server("claude_ai_Gmail", "connected")];
    s.set_brought(&cli.id, &servers).unwrap();
    s.set_brought(&key.id, &servers).unwrap();
    assert!(
        s.get(&key.id).unwrap().brought.is_empty(),
        "a key account's login loads no claude.ai connectors: it reports none"
    );
    let row = s.get(&cli.id).unwrap();
    let stored = serde_json::to_value(&row.brought).unwrap();
    assert_eq!(
        stored,
        serde_json::json!([{"name": "claude_ai_Gmail", "status": "connected"}]),
        "nothing but names and statuses is stored"
    );
    s.set_brought("no-such-account", &servers).unwrap();
}
