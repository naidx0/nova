//! The event pump: batching, store failures, the environment notice and children's outcomes.
use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn production_pump_associates_batched_text_and_artifact_with_the_run() {
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let thread = store
        .lock()
        .unwrap()
        .create_thread("run pump", "claude", None)
        .unwrap();
    let input = store
        .lock()
        .unwrap()
        .add_run_message("run-a", thread, "user", "text", "current prompt")
        .unwrap();
    let (tx, rx) = mpsc::channel(8);
    for delta in ["one", "two"] {
        tx.send(AgentEvent::Text {
            delta: delta.into(),
            phase: None,
        })
        .await
        .unwrap();
    }
    tx.send(AgentEvent::Artifact {
        artifact_id: None,
        version: None,
        key: "page".into(),
        title: "Page".into(),
        path: String::new(),
        kind: "html".into(),
        language: "html".into(),
        content: "<p>run output</p>".into(),
    })
    .await
    .unwrap();
    drop(tx);
    pump_events_hiding_for_run(
        "run-a".into(),
        seq_usage::RunClass::ChatTurn,
        store.clone(),
        None,
        thread,
        "claude".into(),
        "account".into(),
        |_| "account".into(),
        rx,
        |_| true,
        crate::peers::sanitize::Hide::default(),
        None,
        None,
    )
    .await
    .unwrap();
    let snapshot = store
        .lock()
        .unwrap()
        .run_proof_snapshot("run-a", thread)
        .unwrap();
    // Changed with the per-window write: the two pieces queued together are stored as one row of the run.
    assert_eq!(
        snapshot.messages.iter().map(|m| m.id).collect::<Vec<_>>(),
        vec![input, input + 1]
    );
    assert_eq!(snapshot.artifacts.len(), 1);
    assert_eq!(snapshot.artifacts[0].content, "<p>run output</p>");
    let _ = store
        .lock()
        .unwrap()
        .add_message(thread, "agent", "text", "legacy")
        .unwrap();
    // Changed with the one-reply rule: the row with no run ends run-a's reply, so its two pieces are folded into
    // one row as its own end would have folded them. The run keeps its prompt and that row, never the other.
    assert_eq!(
        store
            .lock()
            .unwrap()
            .run_proof_snapshot("run-a", thread)
            .unwrap()
            .messages
            .len(),
        2
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_ten_thousand_event_stream_does_not_block_concurrent_chat_reads() {
    let dir = scratch("10k-event-stream");
    let store = Arc::new(Mutex::new(Store::open(dir.join("sequence.db")).unwrap()));
    let thread = store
        .lock()
        .unwrap()
        .create_thread("stream", "claude", None)
        .unwrap();
    // Changed with the per-window write: pieces are stored a window (or 16 KiB) at a time, so the stream is counted
    // in its words, not its rows, and each piece is long enough that it takes many writes.
    const WORDS: usize = 10_000 * 100;
    let (tx, rx) = mpsc::channel(10_001);
    for _ in 0..10_000 {
        tx.send(AgentEvent::Text {
            delta: "x".repeat(100),
            phase: None,
        })
        .await
        .unwrap();
    }
    drop(tx);

    let gate = Arc::new(tokio::sync::Barrier::new(2));
    let pumping = {
        let store = store.clone();
        let gate = gate.clone();
        tokio::spawn(async move {
            gate.wait().await;
            pump_events_hiding(
                store,
                None,
                thread,
                "claude".into(),
                "account".into(),
                |_| "account".into(),
                rx,
                |_| true,
                crate::peers::sanitize::Hide::default(),
                None,
            )
            .await
            .unwrap();
        })
    };
    let reading = {
        let store = store.clone();
        let gate = gate.clone();
        tokio::spawn(async move {
            gate.wait().await;
            // Read the chat until the stream is fully stored. A pump that held the store for the whole stream
            // would only ever let a read see none or all of it; a read that lands mid-stream proves it was not
            // blocked by the writer. Counted in events, not milliseconds, so a busy machine cannot fail it
            // (#818, ticket 857).
            // wait: until the stream is stored; 60 s only bounds a store that comes up short, which then fails.
            // The reader pauses a millisecond between reads instead of re-locking at once: barging on the same
            // mutex back to back can starve the pump's own lock past the whole stream on a loaded machine,
            // which is the hang this test had (it was still running when the gate killed it).
            let by = std::time::Instant::now() + std::time::Duration::from_secs(60);
            let (mut reads, mut mid_stream) = (0, 0);
            loop {
                assert!(
                    std::time::Instant::now() < by,
                    "the 10,000-event stream was not fully stored in 60 s ({reads} reads)"
                );
                let stored = stored_text(&store.lock().unwrap(), thread).len();
                reads += 1;
                if stored == WORDS {
                    break;
                }
                if stored > 0 {
                    mid_stream += 1;
                }
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
            (reads, mid_stream)
        })
    };
    pumping.await.unwrap();
    let (reads, mid_stream) = reading.await.unwrap();
    eprintln!("10,000-event stream: {mid_stream} of {reads} chat reads landed mid-stream");
    assert!(
        mid_stream > 0,
        "no chat read completed while 10,000 events were being stored ({reads} reads)"
    );
    assert_eq!(stored_text(&store.lock().unwrap(), thread).len(), WORDS);
    drop(store);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn save_failure_reaches_windows_outside_the_turn_before_exit() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("sequence.db");
    let store = Store::open(&db).unwrap();
    let thread = store.create_thread("t", "codex", None).unwrap();
    let (events, notices) = crate::channel_events();
    let live = Live::new_in(
        Arc::new(Mutex::new(store)),
        sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Ask).0,
        Default::default(),
        Default::default(),
        Default::default(),
        events.clone(),
        dir.path().into(),
        dir.path().into(),
        Box::new(Vec::new),
    );
    let raw = rusqlite::Connection::open(&db).unwrap();
    raw.execute_batch("CREATE TRIGGER no_messages BEFORE INSERT ON messages BEGIN SELECT RAISE(ABORT, 'disk is full'); END;").unwrap();
    let (tx, rx) = mpsc::channel(2);
    tx.send(AgentEvent::Text {
        delta: "unsaved".into(),
        phase: None,
    })
    .await
    .unwrap();
    drop(tx);
    let pump = live.pump(
        thread,
        "codex".into(),
        rx,
        move |ev| {
            events.send("stream", ev).unwrap();
            true
        },
        |_| {},
    );
    assert!(pump.await.unwrap().unwrap_err().contains("disk is full"));
    let mut warned = false;
    while let Ok((topic, p)) = notices.try_recv() {
        if topic == "store://failed" && p["thread_id"] == thread {
            assert!(p["message"].as_str().unwrap().contains("disk is full"));
            assert_eq!(p["sticky"], true);
            assert_eq!(p["keep_live"], true);
            warned = true;
        }
        if topic == "stream" && p["type"] == "exit" {
            assert!(warned);
        }
    }
    assert!(warned);
}

#[tokio::test]
async fn the_event_pump_stops_and_surfaces_a_store_write_failure() {
    let dir = scratch("pump-store-failure");
    let db = dir.join("sequence.db");
    let store = Arc::new(Mutex::new(Store::open(&db).unwrap()));
    let thread = store
        .lock()
        .unwrap()
        .create_thread("t", "codex", None)
        .unwrap();
    let raw = rusqlite::Connection::open(&db).unwrap();
    raw.execute_batch("CREATE TRIGGER no_messages BEFORE INSERT ON messages BEGIN SELECT RAISE(ABORT, 'disk is full'); END;").unwrap();
    let (tx, rx) = mpsc::channel(2);
    tx.send(AgentEvent::Text {
        delta: "unsaved".into(),
        phase: None,
    })
    .await
    .unwrap();
    drop(tx);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let output = seen.clone();
    let result = pump_events_hiding(
        store,
        None,
        thread,
        "claude".into(),
        "a".into(),
        |_| "a".into(),
        rx,
        move |ev| {
            output.lock().unwrap().push(ev);
            true
        },
        crate::peers::sanitize::Hide::default(),
        None,
    )
    .await;
    assert!(result.as_ref().is_err_and(|e| e.contains("disk is full")));
    assert!(seen.lock().unwrap().iter().any(
        |ev| matches!(ev, AgentEvent::Error { message } if message.contains("could not be saved"))
    ));
    assert!(seen
        .lock()
        .unwrap()
        .iter()
        .any(|ev| matches!(ev, AgentEvent::Exit { code: Some(1), .. })));
    drop(raw);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn the_event_pump_fails_on_non_text_event_store_errors_too() {
    let dir = scratch("pump-nontext-store-failure");
    let db = dir.join("sequence.db");
    let store = Arc::new(Mutex::new(Store::open(&db).unwrap()));
    let thread = store
        .lock()
        .unwrap()
        .create_thread("t", "claude", None)
        .unwrap();
    let raw = rusqlite::Connection::open(&db).unwrap();
    raw.execute_batch("CREATE TRIGGER no_messages BEFORE INSERT ON messages BEGIN SELECT RAISE(ABORT, 'disk is full'); END;").unwrap();
    let (tx, rx) = mpsc::channel(2);
    tx.send(AgentEvent::Done {
        summary: String::new(),
    })
    .await
    .unwrap();
    drop(tx);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let output = seen.clone();
    let result = pump_events_hiding(
        store,
        None,
        thread,
        "claude".into(),
        "a".into(),
        |_| "a".into(),
        rx,
        move |ev| {
            output.lock().unwrap().push(ev);
            true
        },
        crate::peers::sanitize::Hide::default(),
        None,
    )
    .await;
    assert!(result.as_ref().is_err_and(|e| e.contains("disk is full")));
    assert!(seen
        .lock()
        .unwrap()
        .iter()
        .any(|ev| matches!(ev, AgentEvent::Error { .. })));
    assert!(seen
        .lock()
        .unwrap()
        .iter()
        .any(|ev| matches!(ev, AgentEvent::Exit { code: Some(1), .. })));
    drop(raw);
    let _ = std::fs::remove_dir_all(dir);
}

/// Polish 1.2, changed contract: the tools note no longer rides in a Codex or ACP agent's first prompt; it
/// reaches every agent once per session in the agent's own channel, with the environment notice
/// (`the_environment_notice_reaches_codex_and_acp...`). No turn prompt carries it; Claude reads it in the MCP instructions.
#[tokio::test]
async fn the_tools_note_is_in_no_turn_prompt_and_claude_reads_it_in_its_mcp_instructions() {
    use sequence_core::context::{brief_in, Setting, HARNESS_TOOLS_NOTE};
    let role = brief_in(Setting::Chat, None);
    let home = scratch("note-claude-home");
    // A fresh session: nothing to resume.
    let mut spec = claude_spec(&home, &home, "");
    spec.resume = None;
    let mut claude = seq_providers::open(isolated(spec)).await.unwrap();
    claude
        .prompt(&turn_prompt("claude", false, Some(&role), "first ask"))
        .await
        .unwrap();
    let (said, _) = turn(&mut claude).await;
    claude.close().await;
    assert!(
        said.contains(&format!(
            "got: <sequence>
{role}
</sequence>
first ask"
        )),
        "{said}"
    );
    assert!(!said.contains(HARNESS_TOOLS_NOTE), "{said}");
    assert_eq!(
        seq_mcp::instructions().matches(HARNESS_TOOLS_NOTE).count(),
        1,
        "Claude reads the note in the MCP instructions"
    );
    let dir = scratch("note-codex");
    let mut codex = seq_providers::open(isolated(codex_spec(&dir, "t1-codex-note")))
        .await
        .unwrap();
    codex
        .prompt(&turn_prompt("codex", false, Some(&role), "first ask"))
        .await
        .unwrap();
    let (first, _) = turn(&mut codex).await;
    codex.close().await;
    assert!(first.contains("first ask"), "{first}");
    assert!(!first.contains(HARNESS_TOOLS_NOTE), "{first}");
    for agent in ["claude", "codex", "gemini"] {
        assert_eq!(
            turn_prompt(agent, false, None, "x"),
            "x",
            "{agent}: a turn prompt with no role brief is the message"
        );
    }
}

/// The tool names an environment notice gives: its guide lines ("- artifact: ...") and its "Also:" list, read from
/// the tools block alone (the card after it has "- place:" lines of its own).
fn notice_names(notice: &str) -> Vec<String> {
    let from = notice.find("You are ").unwrap();
    let to = notice
        .find(sequence_core::whereami::RULES)
        .expect("the rules follow the notice");
    let mut names: Vec<String> = vec![];
    for line in notice[from..to].lines() {
        if let Some(rest) = line.strip_prefix("- ") {
            names.push(rest.split(':').next().unwrap().to_string());
        } else if let Some(rest) = line.strip_prefix("Also: ") {
            names.extend(rest.trim_end_matches('.').split(", ").map(String::from));
        }
    }
    names.sort();
    names
}

/// A Pilot did not know where it was or how to show a page, so it wrote a file with a shell and said
/// the chat has no control to open it. Every driver is now told once per session, in its own channel, who it is, where,
/// and the harness tools by when to use them, built from the tools the run lists (Claude reads the same text in the
/// `seq` server's instructions: `crates/seq-mcp/tests/harness.rs`).
#[tokio::test]
async fn the_environment_notice_reaches_codex_and_acp_in_their_own_channel_and_names_what_the_harness_serves(
) {
    use sequence_core::context::{brief_in, Setting, HARNESS_TOOLS_NOTE};
    let dir = scratch("notice-env");
    let store = Store::memory_db().unwrap();
    let thread = store
        .create_thread_as(
            "Tree drawing",
            "codex",
            None,
            "project",
            Some(&dir.to_string_lossy()),
        )
        .unwrap();
    let scope = sequence_core::threadtools::Scope {
        thread_id: thread,
        pilot: "Iris".into(),
        read_only: false,
        on_its_own: false,
    };
    let caps = seq_mcp::Caps {
        worktree: true,
        ..Default::default()
    };
    let notice = seq_mcp::environment_text(&store, &scope, caps, 0, Some(false));
    let served = seq_mcp::served_names(0, seq_mcp::DEFAULT_MAX_DEPTH, caps, Some(false));
    assert_eq!(notice_names(&notice), served, "{notice}");
    for tool in [
        "artifact",
        "delegate",
        "thread_child",
        "approval_ask",
        "show",
    ] {
        assert!(served.contains(&tool.to_string()), "{tool} is served");
    }
    assert!(notice.starts_with(HARNESS_TOOLS_NOTE), "{notice}");
    assert!(
        notice.contains("You are Iris, the agent of a coding thread in Sequence Nova"),
        "{notice}"
    );
    assert!(
        notice.contains(&dir.to_string_lossy().to_string()),
        "{notice}"
    );
    assert!(
        notice.contains("open true shows it beside this chat"),
        "{notice}"
    );
    let role = brief_in(Setting::Session, None);
    // Codex: its own developer message, on thread/start; the first prompt carries no note.
    let capture = dir.join("start.json");
    let mut spec = codex_spec(&dir, "t9-codex-notice");
    spec.account.env = vec![(
        "FAKE_CODEX_START".into(),
        capture.to_string_lossy().into_owned(),
    )]
    .into();
    spec.instructions = Some(notice.clone());
    let mut codex = seq_providers::open(isolated(spec)).await.unwrap();
    let prompt = turn_prompt("codex", false, Some(&role), "first ask");
    codex.prompt(&prompt).await.unwrap();
    let (said, _) = turn(&mut codex).await;
    codex.close().await;
    let got: Value = crate::json_from_str(&std::fs::read_to_string(&capture).unwrap()).unwrap();
    assert_eq!(got["developerInstructions"], json!(notice));
    assert!(!said.contains(HARNESS_TOOLS_NOTE), "{said}");
    // An ACP agent has no system field: the first prompt of its session carries it, the next prompts do not.
    let mut spec = SessionSpec::new(
        fake_bin("fake-acp"),
        AccountEnv {
            provider: "gemini".into(),
            ..AccountEnv::default()
        },
    );
    let acp_notice = seq_mcp::environment_notice(&store, &scope, caps, 0, Some(false));
    spec.instructions = Some(acp_notice.clone());
    let block = seq_mcp::thread::scope_block(&store, &scope, true).unwrap();
    spec.where_block = Some(std::sync::Arc::new(move || Some(block.clone())));
    let mut acp = seq_providers::open(isolated(spec)).await.unwrap();
    acp.prompt(&turn_prompt("gemini", false, Some(&role), "first ask"))
        .await
        .unwrap();
    let (first, _) = turn(&mut acp).await;
    acp.prompt(&turn_prompt("gemini", true, Some(&role), "second ask"))
        .await
        .unwrap();
    let (second, _) = turn(&mut acp).await;
    acp.close().await;
    assert_eq!(first.matches(&acp_notice).count(), 1, "{first}");
    assert!(
        first.find(&acp_notice).unwrap() < first.find(sequence_core::whereami::RULES).unwrap(),
        "stable text first: {first}"
    );
    assert_eq!(
        first.matches(sequence_core::whereami::RULES).count(),
        1,
        "{first}"
    );
    assert!(
        second.contains("second ask")
            && !second.contains(&acp_notice)
            && !second.contains(sequence_core::whereami::RULES),
        "{second}"
    );
    // A run at the depth cap is not told of tools it lacks; a read-only run has no writes.
    let leaf = seq_mcp::environment_text(
        &store,
        &scope,
        caps,
        seq_mcp::DEFAULT_MAX_DEPTH,
        Some(false),
    );
    assert!(
        !notice_names(&leaf).iter().any(|n| n == "delegate"),
        "{leaf}"
    );
    let ro = sequence_core::threadtools::Scope {
        read_only: true,
        ..scope
    };
    let ro_text = seq_mcp::environment_text(&store, &ro, caps, 0, Some(true));
    assert!(!ro_text.contains("- approval_ask"), "{ro_text}");
}

/// W6 in the app shell: an ACP chat's first prompt puts the stable environment notice before the rules and card;
/// the same warm session gets a changed card alone, so the cached stable text is never repeated.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_acp_chat_gets_the_notice_once_and_a_changed_card_without_the_rules() {
    use sequence_core::context::HARNESS_TOOLS_NOTE;
    use sequence_core::whereami::RULES;
    let dir = scratch("acp-card");
    let acp = fake_bin("fake-acp");
    let app = live_app(&dir, vec![("gemini", acp.clone())]);
    let live = &app.live;
    let thread = thread_of(live, "gemini");
    let first = chat_turn(live, thread, "gemini", &acp, "first ask", vec![]).await;
    assert_eq!(first.outcome, fo::Outcome::Finished, "{}", first.text);
    let note = first
        .text
        .find(HARNESS_TOOLS_NOTE)
        .unwrap_or_else(|| panic!("the first prompt carries the tools note: {}", first.text));
    let who = first
        .text
        .find("You are gemini")
        .unwrap_or_else(|| panic!("the first prompt carries who the agent is: {}", first.text));
    let rules = first
        .text
        .find(RULES)
        .unwrap_or_else(|| panic!("the first prompt carries the rules: {}", first.text));
    assert!(
        note < who && who < rules,
        "stable text first: {}",
        first.text
    );
    assert_eq!(
        first.text.matches("How work shows here:").count(),
        1,
        "{}",
        first.text
    );
    assert_eq!(
        first.text.matches("Where you are:").count(),
        1,
        "{}",
        first.text
    );
    live.store
        .lock()
        .unwrap()
        .create_thread_as("Side card", "codex", Some(thread), "chat", None)
        .unwrap();
    let second = chat_turn(live, thread, "gemini", &acp, "second ask", vec![]).await;
    assert_eq!(second.outcome, fo::Outcome::Finished, "{}", second.text);
    assert!(second.warm, "the second turn took the warm session");
    assert!(
        second.text.contains("Side card"),
        "the changed card reaches the same session: {}",
        second.text
    );
    assert!(
        !second.text.contains("How work shows here:") && !second.text.contains(HARNESS_TOOLS_NOTE),
        "the stable text is not repeated: {}",
        second.text
    );
    live.close_sessions();
    let _ = std::fs::remove_dir_all(dir);
}

/// An ACP agent's context reaches its thread: a Gemini chat turn whose agent reports 41,000 of 200,000 tokens in
/// context leaves the thread's context at that, which the card and Details read. Control: an agent that reports
/// none leaves none.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_acp_agents_reported_context_is_its_threads() {
    for (tag, usage, want) in [
        ("acp-context", Some("41000/200000"), Some((41_000, 200_000))),
        ("acp-no-context", None, None),
    ] {
        let dir = scratch(tag);
        let env: Vec<(&str, String)> = usage
            .map(|u| ("FAKE_ACP_USAGE", u.to_string()))
            .into_iter()
            .collect();
        let acp = fake_with_env(&dir, "fake-acp", &env);
        let app = live_app(&dir, vec![("gemini", acp.clone())]);
        let live = &app.live;
        let thread = thread_of(live, "gemini");
        let t = chat_turn(live, thread, "gemini", &acp, "hello", vec![]).await;
        assert_eq!(t.outcome, fo::Outcome::Finished, "{}", t.text);
        assert_eq!(
            live.store.lock().unwrap().thread_context(thread),
            want,
            "{usage:?}"
        );
        live.close_sessions();
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn an_acp_agent_starts_with_its_acp_switch_before_the_model_flags() {
    let model = vec!["--model".to_string(), "fast-1".to_string()];
    assert_eq!(
        agent_args("gemini", model.clone()),
        ["--experimental-acp", "--model", "fast-1"]
    );
    assert_eq!(agent_args("opencode", vec![]), ["acp"]);
    // Claude and Codex add their own transport flags in their drivers.
    assert_eq!(agent_args("codex", model.clone()), model);
}

/// Wave 6: a lead asked for Claude Haiku 5.5 and the side thread ran Sonnet. `delegate` now starts the child CLI
/// with the flags for what was asked, as `Live::open_in` builds its spec; the fake Claude's init line names the
/// `--model` it got. The header's label and the marker a reopened thread reads come from the same run.
/// Native continuation: a finished turn keeps its vendor session for this agent, account and folder; a failed turn drops it.
#[test]
fn a_child_that_failed_hit_a_limit_or_was_stopped_never_reads_as_done() {
    use fo::Outcome::*;
    assert_eq!(
        task_result("codex", &Finished, "found X".into(), false),
        (TaskStatus::Done, "found X".into())
    );
    // Changed contract (lane K2): a stop reaches the lead as `stopped`, saying who stopped it, never `failed`.
    for (o, by_lead, status, want) in [
        (
            Failed("crashed".into()),
            false,
            TaskStatus::Failed,
            "It failed: crashed",
        ),
        (
            Limit("usage limit".into()),
            false,
            TaskStatus::Failed,
            "usage limit and stopped",
        ),
        (
            Stopped,
            false,
            TaskStatus::Stopped,
            "The person stopped it before it finished.",
        ),
        (
            Stopped,
            true,
            TaskStatus::Stopped,
            "You stopped it before it finished.",
        ),
    ] {
        let (st, text) = task_result("codex", &o, String::new(), by_lead);
        assert_eq!(st, status, "{o:?}");
        assert!(text.contains(want), "{text}");
        if status == TaskStatus::Stopped {
            assert!(!text.contains("failed"), "{text}");
        }
        let (_, with) = task_result("codex", &o, "partial".into(), by_lead);
        assert!(with.starts_with("partial") && with.contains(want));
    }
}

/// A side thread the person stopped (`v2_stop_subagent`, `v2_stop_thread`) read "Run failed": its turn's end stored
/// `failed`. It is stored `stopped` now, its own status, and its lead's `await` hears `stopped` (lane K2), never
/// done or failed; a crash stays `failed`.
#[tokio::test]
async fn a_stopped_side_thread_is_stored_stopped_not_failed() {
    let dir = scratch("child-stopped");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let (lead, kids) = {
        let s = live.store.lock().unwrap();
        let lead = s.create_thread("lead", "claude", None).unwrap();
        let kids: Vec<i64> = (0..3)
            .map(|i| {
                let k = s
                    .create_thread_as(&format!("side {i}"), "claude", Some(lead), "chat", None)
                    .unwrap();
                s.set_status(k, "running").unwrap();
                k
            })
            .collect();
        (lead, kids)
    };
    for (tid, status, outcome, stored, heard) in [
        (
            kids[0],
            None,
            fo::Outcome::Stopped,
            "stopped",
            TaskStatus::Stopped,
        ),
        (
            kids[1],
            None,
            fo::Outcome::Failed("crashed".into()),
            "failed",
            TaskStatus::Failed,
        ),
        (
            kids[2],
            Some(TaskStatus::Stopped),
            fo::Outcome::Stopped,
            "stopped",
            TaskStatus::Stopped,
        ),
    ] {
        let (st, text) = task_result("claude", &outcome, String::new(), false);
        let st = status.unwrap_or(st);
        let (tx, rx) = watch::channel(TaskResult::new("t", TaskStatus::Running, ""));
        live.finish_child(
            tid,
            lead,
            "claude",
            "side",
            &text,
            None,
            st,
            child_end(st, &outcome),
            None,
            "t",
            &tx,
            None,
        );
        let row = live.store.lock().unwrap().thread(tid).unwrap().unwrap();
        assert_eq!(row.status, stored, "{outcome:?}");
        assert_eq!(rx.borrow().status, heard, "{outcome:?}");
    }
    assert_eq!(
        child_end(TaskStatus::Done, &fo::Outcome::Finished),
        ThreadStatus::Done
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A side thread on a signed-out Codex handed its lead the provider's raw error, and the lead
/// printed it in the chat (a URL, a header name, a ray id, a request id). The lead is told what a person is told.
#[test]
fn a_signed_out_child_tells_its_lead_in_plain_words() {
    let raw = "unexpected status 401 Unauthorized: Missing bearer or basic authentication in header, url: https://api.openai.com/v1/responses, cf-ray: 9a1b2c3d4e5f-EWR, request id: req_0123456789abcdef";
    for (agent, name) in [
        ("codex", "Codex"),
        ("claude", "Claude"),
        ("gemini", "Gemini CLI"),
    ] {
        let (st, text) = task_result(
            agent,
            &fo::Outcome::Failed(raw.into()),
            String::new(),
            false,
        );
        assert_eq!(st, TaskStatus::Failed);
        assert_eq!(
            text,
            format!("It failed: {name} is signed out. Connect it in Settings.")
        );
    }
    // Control: a failure that is no sign-in keeps its reason.
    let (_, text) = task_result(
        "codex",
        &fo::Outcome::Failed("crashed".into()),
        String::new(),
        false,
    );
    assert_eq!(text, "It failed: crashed");
}

#[tokio::test]
async fn a_finished_turn_keeps_its_session_and_a_failed_one_drops_it() {
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let thread = store
        .lock()
        .unwrap()
        .create_thread("t", "claude", None)
        .unwrap();
    let run = |events: Vec<AgentEvent>| {
        let store = store.clone();
        async move {
            let (tx, rx) = mpsc::channel(8);
            for e in events {
                tx.send(e).await.unwrap();
            }
            drop(tx);
            pump_events_hiding(
                store,
                None,
                thread,
                "codex".into(),
                "acc".into(),
                |_| "acc".into(),
                rx,
                |_| true,
                crate::peers::sanitize::Hide::default(),
                Some(ResumeContext {
                    agent: "codex".into(),
                    account_id: "acc".into(),
                    cwd: "/p".into(),
                    config_id: "cfg".into(),
                }),
            )
            .await
            .unwrap();
        }
    };
    let session = AgentEvent::Session {
        session_id: "sid-9".into(),
        model: "m".into(),
    };
    run(vec![
        session.clone(),
        AgentEvent::Done {
            summary: String::new(),
        },
        AgentEvent::Exit {
            code: Some(0),
            duration_ms: 1,
            stderr_tail: String::new(),
            termination: None,
        },
    ])
    .await;
    let got = |s: &Arc<Mutex<Store>>| {
        s.lock()
            .unwrap()
            .resume_for(thread, "codex", "acc", "/p", "cfg")
            .unwrap()
    };
    assert_eq!(got(&store).as_deref(), Some("sid-9"));
    store.lock().unwrap().clear_resume(thread).unwrap();
    run(vec![
        session.clone(),
        AgentEvent::Done {
            summary: String::new(),
        },
    ])
    .await;
    assert_eq!(
        got(&store),
        None,
        "Done without a successful Exit is not durable completion"
    );
    run(vec![
        session.clone(),
        AgentEvent::Done {
            summary: String::new(),
        },
        AgentEvent::Error {
            message: "late failure".into(),
        },
    ])
    .await;
    assert_eq!(
        got(&store),
        None,
        "a later error must cancel a Done candidate"
    );
    run(vec![
        session.clone(),
        AgentEvent::Done {
            summary: String::new(),
        },
        AgentEvent::Exit {
            code: Some(7),
            duration_ms: 1,
            stderr_tail: String::new(),
            termination: None,
        },
    ])
    .await;
    assert_eq!(
        got(&store),
        None,
        "a failed final exit must not keep a session"
    );
    run(vec![AgentEvent::Error {
        message: "gone".into(),
    }])
    .await;
    assert_eq!(got(&store), None);
}

#[tokio::test]
async fn failed_resume_record_write_overrides_an_earlier_done_event() {
    let dir = scratch("resume-write-failure");
    let db = dir.join("sequence.db");
    let store = Arc::new(Mutex::new(Store::open(&db).unwrap()));
    let thread = store
        .lock()
        .unwrap()
        .create_thread("t", "codex", None)
        .unwrap();
    let raw = rusqlite::Connection::open(&db).unwrap();
    raw.execute_batch("CREATE TRIGGER no_resume BEFORE INSERT ON app_kv WHEN NEW.key LIKE 'resume.%' BEGIN SELECT RAISE(ABORT, 'disk is full'); END;")
        .unwrap();
    let (tx, rx) = mpsc::channel(8);
    for event in [
        AgentEvent::Session {
            session_id: "sid-1".into(),
            model: "m".into(),
        },
        AgentEvent::Done {
            summary: String::new(),
        },
        AgentEvent::Exit {
            code: Some(0),
            duration_ms: 1,
            stderr_tail: String::new(),
            termination: None,
        },
    ] {
        tx.send(event).await.unwrap();
    }
    drop(tx);
    let result = pump_events_hiding(
        store.clone(),
        None,
        thread,
        "codex".into(),
        "acc".into(),
        |_| "acc".into(),
        rx,
        |_| true,
        crate::peers::sanitize::Hide::default(),
        Some(ResumeContext {
            agent: "codex".into(),
            account_id: "acc".into(),
            cwd: "/p".into(),
            config_id: "cfg".into(),
        }),
    )
    .await;
    assert!(result.is_err_and(|e| e.contains("disk is full")));
    assert_eq!(
        store
            .lock()
            .unwrap()
            .resume_for(thread, "codex", "acc", "/p", "cfg")
            .unwrap(),
        None
    );
    drop(raw);
    let _ = std::fs::remove_dir_all(dir);
}

/// A run of `run-a` in a new thread of a memory store, pumped on this runtime: what it was shown, in order, and its
/// handle. The shown events carry the thread's agent text as stored at the moment each non-text event was shown.
#[allow(clippy::type_complexity)]
fn streamed_run() -> (
    Arc<Mutex<Store>>,
    i64,
    mpsc::Sender<AgentEvent>,
    Arc<Mutex<Vec<(AgentEvent, Option<String>)>>>,
    tokio::task::JoinHandle<Result<(), String>>,
) {
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let thread = {
        let s = store.lock().unwrap();
        let t = s.create_thread("stream", "claude", None).unwrap();
        s.add_run_message("run-a", t, "user", "text", "write it")
            .unwrap();
        t
    };
    let shown = Arc::new(Mutex::new(Vec::new()));
    let (tx, rx) = mpsc::channel(64);
    let (seen, kept) = (shown.clone(), store.clone());
    let pump = tokio::spawn(pump_events_hiding_for_run(
        "run-a".into(),
        seq_usage::RunClass::ChatTurn,
        store.clone(),
        None,
        thread,
        "claude".into(),
        "account".into(),
        |_| "account".into(),
        rx,
        move |ev| {
            let stored = (!matches!(ev, AgentEvent::Text { .. }))
                .then(|| stored_text(&kept.lock().unwrap(), thread));
            seen.lock().unwrap().push((ev, stored));
            true
        },
        crate::peers::sanitize::Hide::default(),
        None,
        None,
    ));
    (store, thread, tx, shown, pump)
}

/// The words of `thread`'s agent text rows, oldest first.
fn stored_text(s: &Store, thread: i64) -> String {
    text_rows(s, thread).concat()
}

/// Each of `thread`'s agent text rows, as its words.
fn text_rows(s: &Store, thread: i64) -> Vec<String> {
    s.messages(thread, 0, 100_000)
        .unwrap()
        .into_iter()
        .filter(|m| m.role == "agent" && m.kind == "text")
        .filter_map(|m| match serde_json::from_str(&m.body) {
            Ok(AgentEvent::Text { delta, .. }) => Some(delta),
            _ => None,
        })
        .collect()
}

/// A reply streamed a piece at a time is shown a piece at a time, as each arrives, but stored a window at a time: 50
/// pieces 10 ms apart are a handful of rows while they stream, not 50 writes (each a commit, a run log line and, at the
/// reply's end, a row the fold deletes). The reply reads the same, and once it ends it is one row as before.
#[tokio::test(start_paused = true)]
async fn a_streamed_reply_is_shown_per_piece_and_stored_per_window() {
    let (store, thread, tx, shown, pump) = streamed_run();
    let pieces: Vec<String> = (0..50).map(|i| format!("w{i} ")).collect();
    for (i, piece) in pieces.iter().enumerate() {
        tx.send(AgentEvent::Text {
            delta: piece.clone(),
            phase: None,
        })
        .await
        .unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        assert_eq!(shown.lock().unwrap().len(), i + 1, "shown as it arrives");
    }
    let rows = text_rows(&store.lock().unwrap(), thread).len();
    assert!(
        (4..=6).contains(&rows),
        "50 pieces over 500 ms are stored in {rows} rows, not one per piece"
    );
    tx.send(AgentEvent::Done {
        summary: String::new(),
    })
    .await
    .unwrap();
    drop(tx);
    pump.await.unwrap().unwrap();
    let whole = pieces.concat();
    let s = store.lock().unwrap();
    assert_eq!(
        text_rows(&s, thread),
        vec![whole.clone()],
        "one row at the end"
    );
    let shown = shown.lock().unwrap();
    let words: String = shown
        .iter()
        .filter_map(|(ev, _)| match ev {
            AgentEvent::Text { delta, .. } => Some(delta.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(words, whole, "every piece shown, in order");
    assert_eq!(shown.len(), 51);
}

/// The child finishes after the window showed the second piece but before the pump's timer can save it.
#[tokio::test(start_paused = true)]
async fn a_child_report_cannot_split_the_leads_already_shown_reply() {
    let dir = tempfile::tempdir().unwrap();
    let TestApp { live, .. } = live_app(dir.path(), vec![]);
    let (lead, child) = {
        let s = live.store.guard();
        let lead = s.create_thread("lead", "claude", None).unwrap();
        let child = s.create_thread("side", "codex", Some(lead)).unwrap();
        (lead, child)
    };
    let seen = Arc::new(Mutex::new(Vec::new()));
    let into = seen.clone();
    let _tap = live
        .taps
        .watch(lead, Arc::new(move |e| into.guard().push(e.clone())));
    let (shown, mut view) = mpsc::unbounded_channel();
    let (tx, rx) = mpsc::channel(8);
    let pump = tokio::spawn(pump_events_hiding_for_run(
        "lead-run".into(),
        seq_usage::RunClass::ChatTurn,
        live.store.clone(),
        None,
        lead,
        "claude".into(),
        "account".into(),
        |_| "account".into(),
        rx,
        move |ev| shown.send(ev).is_ok(),
        crate::peers::sanitize::Hide::default(),
        Some(live.taps.clone()),
        None,
    ));
    let text = |d: &str| AgentEvent::Text {
        delta: d.into(),
        phase: None,
    };
    for piece in ["Before ", "the report."] {
        tx.send(text(piece)).await.unwrap();
        assert_eq!(view.recv().await.unwrap(), text(piece));
    }
    assert_eq!(stored_text(&live.store.guard(), lead), "Before ");
    let (task, _rx) = watch::channel(TaskResult::new("t", TaskStatus::Running, ""));
    live.finish_child(
        child,
        lead,
        "codex",
        "side",
        "Ready.",
        None,
        TaskStatus::Done,
        ThreadStatus::Done,
        None,
        "t",
        &task,
        None,
    );
    tx.send(text("After.")).await.unwrap();
    drop(tx);
    pump.await.unwrap().unwrap();
    let s = live.store.guard();
    let rows = s.messages(lead, 0, 10).unwrap();
    assert_eq!(
        rows.iter().map(|m| m.kind.as_str()).collect::<Vec<_>>(),
        ["text", "report", "text"]
    );
    assert_eq!(text_rows(&s, lead), ["Before the report.", "After."]);
    let seen = seen.guard();
    assert_eq!(seen.len(), 3);
    assert!(seen[0].uid.is_some());
    assert_eq!(seen[0].uid, s.reply_uid_of(rows[0].id).unwrap());
    assert_eq!(seen[1].uid, seen[0].uid);
    assert_ne!(seen[2].uid, seen[0].uid);
    assert_eq!(seen[2].uid, s.reply_uid_of(rows[2].id).unwrap());
}

/// The second piece has reached the window but its timer has not fired when the other writer arrives.
async fn assert_write_follows_shown_text(kind: &str, write: impl FnOnce(&Store, i64, i64)) {
    let (store, thread, tx, shown, pump) = streamed_run();
    let text = |d: &str| AgentEvent::Text {
        delta: d.into(),
        phase: None,
    };
    for piece in ["Before ", "the write."] {
        tx.send(text(piece)).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(1)).await;
    }
    assert_eq!(shown.guard().len(), 2);
    let uid = {
        let s = store.guard();
        assert_eq!(stored_text(&s, thread), "Before ");
        let rows = s.messages(thread, 0, 10).unwrap();
        let uid = s.reply_uid_of(rows[1].id).unwrap();
        assert!(uid.is_some());
        write(&s, thread, rows[0].id);
        assert_eq!(stored_text(&s, thread), "Before the write.");
        let rows = s.messages(thread, 0, 10).unwrap();
        assert_eq!(rows.last().unwrap().kind, kind);
        assert_eq!(s.reply_uid_of(rows[rows.len() - 2].id).unwrap(), uid);
        uid
    };
    tx.send(text("After.")).await.unwrap();
    drop(tx);
    pump.await.unwrap().unwrap();
    let s = store.guard();
    assert_eq!(stored_text(&s, thread), "Before the write.After.");
    let last = s.messages(thread, 0, 1).unwrap().pop().unwrap();
    assert_ne!(s.reply_uid_of(last.id).unwrap(), uid);
}

#[tokio::test(start_paused = true)]
async fn a_reaction_cannot_overtake_shown_text() {
    assert_write_follows_shown_text("reaction", |s, thread, prompt| {
        assert!(s.toggle_reaction(thread, prompt, "me", "like").unwrap());
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_reply_note_cannot_overtake_shown_text() {
    assert_write_follows_shown_text("reply", |s, thread, prompt| {
        s.note_reply(thread, prompt, "me").unwrap();
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_synced_message_cannot_overtake_shown_text() {
    assert_write_follows_shown_text("text", |s, thread, _| {
        let peer = Store::memory_db().unwrap();
        let other = peer.create_thread("unrelated", "codex", None).unwrap();
        peer.add_message(other, "user", "text", "elsewhere")
            .unwrap();
        let device = peer.mem_device().unwrap();
        let unrelated = peer.mem_ops_since(&device, 0).unwrap();
        assert!(s.mem_apply(&unrelated).unwrap() > 0);
        assert_eq!(
            stored_text(s, thread),
            "Before ",
            "unrelated batch stays buffered"
        );

        let local = s.mem_device().unwrap();
        peer.mem_apply(&s.mem_ops_since(&local, 0).unwrap())
            .unwrap();
        let uid = s.thread_uid(thread).unwrap().unwrap();
        let mapped = peer.thread_with_uid(&uid).unwrap().unwrap();
        assert_ne!(mapped, thread);
        peer.add_message(mapped, "user", "text", "from peer")
            .unwrap();
        let after = s.mem_vector().unwrap()[&device];
        assert!(
            s.mem_apply(&peer.mem_ops_since(&device, after).unwrap())
                .unwrap()
                > 0
        );
        assert_eq!(s.messages(thread, 0, 1).unwrap()[0].body, "from peer");
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_synced_dm_cannot_overtake_shown_text_on_first_contact() {
    assert_write_follows_shown_text("text", |s, thread, _| {
        let peer = Store::memory_db().unwrap();
        let pilot = serde_json::from_value(serde_json::json!({
            "id": "builder", "name": "Builder", "agent": "codex"
        }))
        .unwrap();
        for store in [s, &peer] {
            store.put_teammate(&pilot).unwrap();
        }
        s.set_kv("teammate.builder.dm", &thread.to_string())
            .unwrap();
        s.set_kv(&sequence_core::teammates::dm_thread_key(thread), "builder")
            .unwrap();
        let dm = crate::dm::open(&peer, &pilot, None).unwrap();
        peer.add_message(dm, "user", "text", "first DM").unwrap();
        let uid = peer.thread_uid(dm).unwrap().unwrap();
        assert_eq!(s.thread_with_uid(&uid).unwrap(), None);
        let ops = peer.mem_ops_since(&peer.mem_device().unwrap(), 0).unwrap();
        assert!(s.mem_apply(&ops).unwrap() > 0);
        assert_eq!(s.messages(thread, 0, 1).unwrap()[0].body, "first DM");
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn empty_pieces_count_toward_the_write_limit() {
    let (store, thread, tx, shown, pump) = streamed_run();
    let text = |d: &str| AgentEvent::Text {
        delta: d.into(),
        phase: None,
    };
    tx.send(text("first")).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(1)).await;
    tx.send(text("second")).await.unwrap();
    for _ in 0..254 {
        tx.send(text("")).await.unwrap();
    }
    tokio::time::sleep(std::time::Duration::from_millis(1)).await;
    assert_eq!(shown.guard().len(), 256);
    assert_eq!(text_rows(&store.guard(), thread), ["first"]);
    tx.send(text("")).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(1)).await;
    assert_eq!(shown.guard().len(), 257);
    assert_eq!(text_rows(&store.guard(), thread), ["first", "second"]);
    drop(tx);
    pump.await.unwrap().unwrap();
}

/// Everything streamed before another event is stored before that event is: a step, a question, a failure, a stop.
/// The run's words never trail what follows them, and a stopped run keeps every word it said.
#[tokio::test(start_paused = true)]
async fn held_text_is_stored_before_any_other_event_and_when_the_run_ends() {
    let (store, thread, tx, shown, pump) = streamed_run();
    let text = |d: &str| AgentEvent::Text {
        delta: d.into(),
        phase: None,
    };
    let step: AgentEvent = serde_json::from_value(json!({"type": "step", "kind": "read",
        "label": "Read", "target": "src/a.rs", "status": "done", "id": "toolu_1"}))
    .unwrap();
    let approval: AgentEvent = serde_json::from_value(json!({"type": "approval", "id": "ask-1",
        "tool": "Bash", "label": "Run tests", "input": {"command": "cargo test"}}))
    .unwrap();
    let error = AgentEvent::Error {
        message: "the agent hit a wall".into(),
    };
    let stopped = AgentEvent::Exit {
        code: None,
        duration_ms: 5,
        stderr_tail: String::new(),
        termination: Some(sequence_core::ExitTermination::Stopped),
    };
    // Sent back to back: no window ends between them, so only the events between pieces can store them.
    for ev in [
        text("Reading "),
        text("it. "),
        step,
        text("Running "),
        approval,
        text("Failed. "),
        error,
        text("Stopping."),
        stopped,
        text(" Late words."),
    ] {
        tx.send(ev).await.unwrap();
    }
    drop(tx);
    pump.await.unwrap().unwrap();
    let shown = shown.lock().unwrap();
    let mut said = String::new();
    for (ev, stored) in shown.iter() {
        match ev {
            AgentEvent::Text { delta, .. } => said.push_str(delta),
            other => assert_eq!(
                stored.as_deref(),
                Some(said.as_str()),
                "every word before {other:?} is stored when it is shown"
            ),
        }
    }
    assert_eq!(
        stored_text(&store.lock().unwrap(), thread),
        "Reading it. Running Failed. Stopping. Late words.",
        "the words after the end are stored when the run's events end"
    );
}

/// A reply's declared phase reaches the page with each piece and the store with each reply, sent back to back as a fast
/// stream does: a mark with no words declares the words right before it (Claude learns it once the response calls a
/// tool), a mark with no words before it marks nothing and is neither shown nor stored, and a piece that declares another
/// phase than the reply it follows is stored as a reply of its own (Codex's narration, then its answer).
#[tokio::test(start_paused = true)]
async fn a_declared_phase_reaches_the_page_per_piece_and_the_store_per_reply() {
    let (store, thread, tx, shown, pump) = streamed_run();
    let ev = |v: serde_json::Value| -> AgentEvent { serde_json::from_value(v).unwrap() };
    for e in [
        json!({"type": "text", "delta": "Looking "}),
        json!({"type": "text", "delta": "around."}),
        // A context snapshot between a streamed block and its phase is not a reply boundary.
        json!({"type": "context", "context_tokens": 42, "context_window": 200000}),
        json!({"type": "text", "delta": "", "phase": "commentary"}),
        json!({"type": "step", "kind": "read", "label": "Read", "target": "a.rs", "status": "done", "id": "t1"}),
        json!({"type": "text", "delta": "", "phase": "final_answer"}),
        json!({"type": "text", "delta": "Plan: ", "phase": "commentary"}),
        json!({"type": "text", "delta": "check it.", "phase": "commentary"}),
        json!({"type": "text", "delta": "\n\nIt works.", "phase": "final_answer"}),
        json!({"type": "done", "summary": ""}),
    ] {
        tx.send(ev(e)).await.unwrap();
    }
    drop(tx);
    pump.await.unwrap().unwrap();
    let text = |delta: &str, phase: Option<&str>| match phase {
        Some(p) => json!({"type": "text", "delta": delta, "phase": p}),
        None => json!({"type": "text", "delta": delta}),
    };
    let pieces: Vec<serde_json::Value> = shown
        .lock()
        .unwrap()
        .iter()
        .map(|(e, _)| serde_json::to_value(e).unwrap())
        .filter(|v| v["type"] == "text")
        .collect();
    assert_eq!(
        pieces,
        [
            text("Looking ", None),
            text("around.", None),
            text("", Some("commentary")),
            text("Plan: ", Some("commentary")),
            text("check it.", Some("commentary")),
            text("\n\nIt works.", Some("final_answer")),
        ]
    );
    let rows: Vec<serde_json::Value> = store
        .lock()
        .unwrap()
        .messages(thread, 0, 100)
        .unwrap()
        .into_iter()
        .filter(|m| m.role == "agent" && m.kind == "text")
        .map(|m| serde_json::from_str(&m.body).unwrap())
        .collect();
    assert_eq!(
        rows,
        [
            text("Looking around.", Some("commentary")),
            text("Plan: check it.", Some("commentary")),
            text("\n\nIt works.", Some("final_answer")),
        ]
    );
}

/// A mark declares the words right before it in the thread. When another writer stores a row after the words were
/// stored and before the mark comes (a reaction, the person's line), the words' reply has ended: the mark marks nothing,
/// so it is neither shown nor stored as an empty reply of its own, and nothing empty travels to the person's other
/// computers.
#[tokio::test(start_paused = true)]
async fn a_mark_after_another_writers_row_marks_nothing() {
    let (store, thread, tx, shown, pump) = streamed_run();
    let text = |delta: &str, phase: Option<sequence_core::TextPhase>| AgentEvent::Text {
        delta: delta.into(),
        phase,
    };
    tx.send(text("Looking ", None)).await.unwrap();
    tx.send(text("around.", None)).await.unwrap();
    // The window ends and the words are stored.
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert_eq!(
        stored_text(&store.lock().unwrap(), thread),
        "Looking around."
    );
    store
        .lock()
        .unwrap()
        .add_message(thread, "user", "text", "thanks")
        .unwrap();
    tx.send(text("", Some(sequence_core::TextPhase::Commentary)))
        .await
        .unwrap();
    tx.send(AgentEvent::Done {
        summary: String::new(),
    })
    .await
    .unwrap();
    drop(tx);
    pump.await.unwrap().unwrap();
    let pieces: Vec<AgentEvent> = shown
        .lock()
        .unwrap()
        .iter()
        .map(|(e, _)| e.clone())
        .filter(|e| matches!(e, AgentEvent::Text { .. }))
        .collect();
    assert_eq!(pieces, [text("Looking ", None), text("around.", None)]);
    let s = store.lock().unwrap();
    let rows: Vec<String> = s
        .messages(thread, 0, 100)
        .unwrap()
        .into_iter()
        .filter(|m| m.role == "agent" && m.kind == "text")
        .map(|m| m.body)
        .collect();
    assert_eq!(rows, [r#"{"type":"text","delta":"Looking around."}"#]);
    let device = s.mem_device().unwrap();
    let empty: Vec<String> = s
        .mem_ops_since(&device, 0)
        .unwrap()
        .into_iter()
        .filter(|o| o.kind == "msg" && o.body.contains(r#"\"delta\":\"\""#))
        .map(|o| o.body)
        .collect();
    assert!(empty.is_empty(), "{empty:?}");
}

/// A pump that dies mid-reply (the app killed, its task dropped) loses at most the words of the window it held: what
/// it stored is the reply's start, in order, and no more than one window of pieces is missing.
#[tokio::test(start_paused = true)]
async fn a_pump_that_dies_mid_reply_loses_at_most_one_window() {
    let (store, thread, tx, _shown, pump) = streamed_run();
    let pieces: Vec<String> = (0..25).map(|i| format!("w{i} ")).collect();
    for piece in &pieces {
        tx.send(AgentEvent::Text {
            delta: piece.clone(),
            phase: None,
        })
        .await
        .unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    pump.abort();
    assert!(pump.await.unwrap_err().is_cancelled());
    let stored = stored_text(&store.lock().unwrap(), thread);
    let sent = pieces.concat();
    assert!(sent.starts_with(&stored), "{stored:?}");
    let kept = pieces
        .iter()
        .scan(String::new(), |at, p| {
            at.push_str(p);
            Some(at.len())
        })
        .position(|n| n == stored.len())
        .map_or(0, |i| i + 1);
    assert!(
        kept >= 15,
        "only {kept} of 25 pieces stored: more than one window lost"
    );
}
