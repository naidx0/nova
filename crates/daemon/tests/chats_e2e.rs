//! Ticket 80, end to end: in their own chat a person asks "can you see my chats in this app"; the agent must not fail
//! and have its Sequence tool call declined. Here the fake Claude CLI asks
//! for the harness `chats` tool exactly as the real CLI does under `--permission-prompt-tool stdio` (a `can_use_tool`
//! for `mcp__seq__chats`), the answer comes from the app's approval hub in the person's own mode, and on a yes it calls
//! the real `seqd mcp`, which reaches this test's harness over the IPC endpoint. The person's chats come back, by id and
//! title, with no question asked. A memory write in the same chat still asks (the instrument can see a question).
use futures::FutureExt;
use seq_mcp::{ApprovalAsk, Approver, LocalHarness, Spawner};
use seq_providers::test_support::isolated;
use seq_providers::{AccountEnv, AgentEvent, Session, SessionSpec};
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::asks::ApprovalRequest;
use sequence_core::Store;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

fn bin(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(format!("{name}{}", if cfg!(windows) { ".cmd" } else { "" }))
}

/// A harness whose store holds the person's chats: a private chat about a launch, and the chat the agent works in
/// (bound to `run`). Returns the endpoint and the private chat's id.
async fn harness(tag: &str, run: &str) -> (PathBuf, i64) {
    let dir = std::env::temp_dir().join(format!("seqd-chats-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("harness.sock");
    let store = Store::memory_db().unwrap();
    let launch = store.create_thread("Launch plan", "claude", None).unwrap();
    store
        .add_message(launch, "agent", "text", "We picked Friday for the launch.")
        .unwrap();
    let here = store
        .create_thread("Can you see my chats", "claude", None)
        .unwrap();
    let approver: Approver = Arc::new(|_a: ApprovalAsk| async { seq_mcp::Decision::Deny }.boxed());
    let spawner: Spawner = Arc::new(|_a: seq_mcp::Spawn| {
        async { Err::<Box<dyn Session>, String>("no sessions".into()) }.boxed()
    });
    let local = LocalHarness::new(store, approver, spawner, seq_mcp::DEFAULT_MAX_DEPTH);
    local.serve_chats();
    local.bind_run(run, here);
    let h: Arc<dyn seq_mcp::Harness> = Arc::new(local);
    let s = sock.clone();
    tokio::spawn(async move { seq_mcp::serve_socket(&s, h).await });
    for _ in 0..6000 {
        if sock.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(sock.exists(), "the harness socket never appeared");
    (sock, launch)
}

/// One turn: every permission question the CLI asks is answered by the hub as the app answers it (`request`). A question
/// the hub puts to the person is answered `person` and recorded. Returns the reply text and the questions the person got.
async fn turn(
    s: &mut Box<dyn Session>,
    hub: &Arc<ApprovalHub>,
    asks: &mut tokio::sync::mpsc::UnboundedReceiver<ApprovalRequest>,
    run: &str,
    prompt: &str,
    person: seq_mcp::Decision,
) -> (String, Vec<String>) {
    s.prompt(prompt).await.unwrap();
    let (mut text, mut asked) = (String::new(), vec![]);
    loop {
        let ev = tokio::time::timeout(Duration::from_secs(30), s.events().recv())
            .await
            .expect("the turn ends")
            .expect("events");
        match ev {
            AgentEvent::Approval {
                id, tool, input, ..
            } => {
                let h = hub.clone();
                let r = run.to_string();
                let t = tokio::spawn(async move { h.request(&r, &tool, input).await });
                // The person is asked only if the hub puts the call to them.
                if let Ok(Some(q)) =
                    tokio::time::timeout(Duration::from_millis(500), asks.recv()).await
                {
                    asked.push(q.tool.clone());
                    hub.respond(&q.id, person);
                }
                let d = t.await.unwrap();
                s.respond(&id, d).await.unwrap();
            }
            AgentEvent::Text { delta, .. } => text.push_str(&delta),
            AgentEvent::Done { .. } | AgentEvent::Error { .. } => break,
            _ => {}
        }
    }
    (text, asked)
}

async fn can_you_see_my_chats(mode: Mode) {
    let run = format!("t80-{mode:?}-1").to_lowercase();
    let (sock, launch) = harness(&format!("{mode:?}"), &run).await;
    let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
    hub.set_run_mode(&run, mode);
    let mut spec = SessionSpec::new(
        bin("fake-claude"),
        AccountEnv {
            account_id: "acc_claude".into(),
            provider: "claude".into(),
            ..AccountEnv::default()
        },
    );
    spec.args = vec![
        "--mcp-config".into(),
        seq_mcp::claude_mcp_config(env!("CARGO_BIN_EXE_seqd"), &sock.to_string_lossy(), &run, 0),
    ];
    let mut s = seq_providers::open(isolated(spec)).await.unwrap();
    let (text, asked) = turn(
        &mut s,
        &hub,
        &mut asks,
        &run,
        "can you see my chats in this app\nMCP chats {\"action\": \"list\"}",
        seq_mcp::Decision::Deny,
    )
    .await;
    assert!(asked.is_empty(), "{mode:?}: the person was asked {asked:?}");
    assert!(text.contains(" mcp 0 chats: allow"), "{text}");
    assert!(
        text.contains(&format!("\"chat_id\": {launch}")) && text.contains("Launch plan"),
        "{text}"
    );
    assert!(
        !text.contains("Can you see my chats\""),
        "the calling chat is left out: {text}"
    );
    // Then what was said there, with the chat named, and a search of memory: reads, so no question either.
    let (text, asked) = turn(
        &mut s,
        &hub,
        &mut asks,
        &run,
        &format!(
            "what did we talk about in the launch chat\nMCP chats {{\"action\": \"read\", \"chat_id\": {launch}}}\nMCP memory {{\"action\": \"search\", \"query\": \"launch\"}}"
        ),
        seq_mcp::Decision::Deny,
    )
    .await;
    assert!(asked.is_empty(), "{mode:?}: the person was asked {asked:?}");
    assert!(text.contains("We picked Friday for the launch."), "{text}");
    assert!(
        text.contains(&format!("chat {launch} \\\"Launch plan\\\"")),
        "{text}"
    );
    assert!(text.contains(" mcp 1 memory: allow"), "{text}");
    // Positive control for the instrument: the same session seated as a friend's run asks the owner (the person's own
    // run no longer asks for anything), and their no reaches the agent as a decline.
    hub.set_run_peer(&run, mode);
    let (text, asked) = turn(
        &mut s,
        &hub,
        &mut asks,
        &run,
        "MCP memory {\"action\": \"write\", \"scope\": \"personal\", \"key\": \"k\", \"body\": \"b\"}",
        seq_mcp::Decision::Deny,
    )
    .await;
    assert_eq!(asked, ["mcp__seq__memory"], "{text}");
    assert!(text.contains(" mcp 0 memory: deny"), "{text}");
    s.close().await;
}

#[tokio::test]
async fn can_you_see_my_chats_lists_them_without_a_decline_in_ask() {
    can_you_see_my_chats(Mode::Ask).await;
}

#[tokio::test]
async fn can_you_see_my_chats_lists_them_without_a_decline_in_auto() {
    can_you_see_my_chats(Mode::Auto).await;
}
