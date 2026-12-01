// Unix fake bins (Python scripts); Windows coverage is the lib build.
#![cfg(unix)]
//! A long run's multi-file hand-off, end to end with real fake-claude processes in a real project folder: one agent
//! writes three instruction files, hands the work to another through the durable inbox, and the recipient's next turn
//! reads every file the hand-off names, in order, once. No real agent, network or account is touched.
use futures::FutureExt;
use seq_mcp::{ApprovalAsk, Approver, Caller, DelegateArgs, Harness, LocalHarness, Spawner};
use seq_providers::test_support::isolated;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

fn fake_claude() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fake-bins/fake-claude")
}

/// The harness, served on a socket the way seqd serves it: every agent it starts gets `seqd mcp` for its own run id
/// and depth through `--mcp-config`, so it calls the harness tools as itself. Setting the flag makes the next agent
/// process die mid-turn (the fake's FAKE_CRASH).
async fn harness(project: PathBuf) -> Arc<LocalHarness> {
    harness_with(project, Arc::default(), seq_mcp::DEFAULT_MAX_DEPTH).await
}

async fn harness_with(project: PathBuf, crash: Arc<AtomicBool>, max: u32) -> Arc<LocalHarness> {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let sock = std::env::temp_dir().join(format!(
        "seq-hf-{}-{}.sock",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_file(&sock);
    let spawner: Spawner = Arc::new({
        let sock = sock.clone();
        move |sp: seq_mcp::Spawn| {
            let project = project.clone();
            let crash = crash.swap(false, Ordering::SeqCst);
            let mcp = seq_mcp::claude_mcp_config(
                env!("CARGO_BIN_EXE_seqd"),
                &sock.to_string_lossy(),
                &sp.run_id,
                sp.depth,
            );
            async move {
                let home = project.join(".home");
                let acct = seq_providers::AccountEnv {
                    account_id: "acc_claude".into(),
                    provider: sp.agent,
                    config_dir: home.clone(),
                    env: [(
                        "CLAUDE_CONFIG_DIR".to_string(),
                        home.to_string_lossy().into_owned(),
                    )]
                    .into_iter()
                    .chain(crash.then(|| ("FAKE_CRASH".to_string(), "1".to_string())))
                    .collect(),
                };
                let mut spec = seq_providers::SessionSpec::new(fake_claude(), acct);
                spec.args = sp.args;
                spec.args.extend(["--mcp-config".into(), mcp]);
                spec.cwd = project;
                seq_providers::open(isolated(spec))
                    .await
                    .map_err(|e| e.to_string())
            }
            .boxed()
        }
    });
    let approver: Approver = Arc::new(|_a: ApprovalAsk| async { seq_mcp::Decision::Allow }.boxed());
    let h = LocalHarness::new(
        sequence_core::Store::memory_db().unwrap(),
        approver,
        spawner,
        max,
    );
    let served: Arc<dyn Harness> = Arc::new(h.clone());
    tokio::spawn(async move { seq_mcp::serve_socket(&sock, served).await });
    h
}

async fn run(h: &Arc<LocalHarness>, lead: &Caller, prompt: &str) -> (i64, String) {
    let t = h
        .delegate(lead, &DelegateArgs::new("claude", prompt))
        .await
        .unwrap();
    let r = h.await_task(lead, &t, 30_000).await.unwrap();
    (r.thread_id.unwrap(), r.result)
}

async fn say(h: &Arc<LocalHarness>, lead: &Caller, to: i64, text: &str) -> String {
    let m = h.thread_message(lead, to, text).await.unwrap();
    h.await_task(lead, &m, 30_000).await.unwrap().result
}

#[tokio::test]
async fn instruction_files_written_by_one_agent_reach_the_next_through_a_handoff_once() {
    let project = std::env::temp_dir().join(format!("seq-handoff-files-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let h = harness(project.clone()).await;
    let lead = Caller {
        run_id: "lead-files".into(),
        depth: 0,
    };
    let (tb, _) = run(&h, &lead, "Stand by for the build").await;

    // The lead starts A, which writes the instruction files the way an agent edits a repo and then, in the same turn,
    // hands the build to B itself through its own harness tools, naming every file.
    let (ta, said) = run(
        &h,
        &lead,
        &format!("Write the plan.\nWRITE AGENTS.md\n# Agents: build, then review\nEND\nWRITE docs/STEPS.md\n1. cargo build\nEND\nWRITE web/CLAUDE.md\nUse the design tokens\nEND\nINBOX\nHANDOFF {tb} build\nFollow @AGENTS.md, then @docs/STEPS.md and @web/CLAUDE.md\nEND"),
    )
    .await;
    assert!(
        said.contains("wrote AGENTS.md,docs/STEPS.md,web/CLAUDE.md"),
        "{said}"
    );
    for f in ["AGENTS.md", "docs/STEPS.md", "web/CLAUDE.md"] {
        assert!(project.join(f).is_file(), "{f} written in the project");
    }
    assert!(
        said.contains(&format!("inbox of {ta}")),
        "A's tools act as A's own thread: {said}"
    );
    assert!(said.contains(&format!("handed build to {tb}")), "{said}");

    // B's next turn uses its fresh run ID. Delivery clears the pending row before the prompt is sent.
    let got = say(&h, &lead, tb, "INBOX").await;
    let at = |w: &str| {
        got.find(w)
            .unwrap_or_else(|| panic!("{w} missing in {got}"))
    };
    assert!(
        at("read AGENTS.md: # Agents: build, then review")
            < at("read docs/STEPS.md: 1. cargo build")
            && at("read docs/STEPS.md") < at("read web/CLAUDE.md: Use the design tokens"),
        "every file, in the hand-off's order: {got}"
    );
    assert!(
        got.contains(&format!("inbox of {tb}: pending=0 delivered=1")),
        "the actual active B run sees one delivered hand-off: {got}"
    );
    let repeated = say(&h, &lead, tb, "INBOX").await;
    assert!(
        repeated.contains(&format!("inbox of {tb}: pending=0 delivered=1")),
        "a later turn must not deliver the hand-off twice: {repeated}"
    );

    // Once: the next turn carries no hand-off, and the stage stays B's.
    let again = say(&h, &lead, tb, "status?").await;
    // The turn replays the chat so far as <history>; nothing new is handed over after it.
    let fresh = again.rsplit("</history>").next().unwrap();
    assert!(
        !fresh.contains("<handoffs>") && !fresh.contains("read AGENTS.md"),
        "delivered once: {again}"
    );
    assert!(
        h.handoff(&lead, ta, "build", "take it back").await.is_err(),
        "the build stage has one owner"
    );
    let _ = std::fs::remove_dir_all(&project);
}

/// A long run survives an agent that dies mid-turn: the lead's await ends as failed instead of waiting forever, and the
/// same thread works again on its next message (a new process, with the chat so far).
#[tokio::test]
async fn an_agent_that_dies_mid_turn_fails_its_task_and_the_thread_recovers() {
    let project = std::env::temp_dir().join(format!("seq-handoff-crash-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let crash = Arc::new(AtomicBool::new(false));
    let h = harness_with(project.clone(), crash.clone(), seq_mcp::DEFAULT_MAX_DEPTH).await;
    let lead = Caller {
        run_id: "lead-crash".into(),
        depth: 0,
    };
    let (t, _) = run(&h, &lead, "Start the build").await;

    crash.store(true, Ordering::SeqCst);
    let m = h
        .thread_message(&lead, t, "WRITE notes/half.md\nhalf done\nEND")
        .await
        .unwrap();
    let r = tokio::time::timeout(
        std::time::Duration::from_secs(30),
        h.await_task(&lead, &m, 30_000),
    )
    .await
    .expect("await ends, never hangs")
    .unwrap();
    assert_eq!(r.status, seq_mcp::TaskStatus::Failed, "{r:?}");
    assert!(
        project.join("notes/half.md").is_file(),
        "what it wrote before dying stays"
    );

    let back = say(&h, &lead, t, "Carry on").await;
    assert!(
        back.contains("Carry on"),
        "the thread answers again: {back}"
    );
    let _ = std::fs::remove_dir_all(&project);
}

/// The depth reaches the child too: with a cap of one, a child the lead started is at the cap, so its own hand-off is
/// refused by its own harness server (the old way it had no tools at all, so nothing here could be checked).
#[tokio::test]
async fn a_child_at_the_delegation_cap_is_refused_a_handoff_by_its_own_server() {
    let project = std::env::temp_dir().join(format!("seq-handoff-cap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let h = harness_with(project.clone(), Arc::default(), 1).await;
    let lead = Caller {
        run_id: "lead-cap".into(),
        depth: 0,
    };
    let (tb, _) = run(&h, &lead, "Stand by").await;
    let (_, said) = run(&h, &lead, &format!("HANDOFF {tb} build\nGo\nEND")).await;
    assert!(
        said.contains("handoff refused") && said.contains("depth cap"),
        "{said}"
    );
    let inbox = say(&h, &lead, tb, "INBOX").await;
    assert!(
        inbox.contains(&format!("inbox of {tb}: pending=0 delivered=0")),
        "the active child sees no hand-off after the depth-cap refusal: {inbox}"
    );
    let _ = std::fs::remove_dir_all(&project);
}
