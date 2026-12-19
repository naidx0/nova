//! Provider errors end the turn as Failed (docs/POLISH-PLAN.md 0.1). A Claude `result` with `is_error`, a Codex turn that
//! completes `failed` after its `error` notification, and an ACP `session/prompt` answered with an error each end the drive
//! within seconds with `Outcome::Failed`, not at the 15-minute quiet deadline and not as a finished turn. The turn guard
//! never continues a turn that ended on an error. Against the fake CLIs; no real CLI, account or network.
use async_trait::async_trait;
use seq_providers::failover::{drive_outcome, Host, Outcome};
use seq_providers::test_support::isolated;
use seq_providers::{AccountEnv, AgentEvent, Decision, Session, SessionSpec};
use sequence_core::failover::Candidate;
use sequence_core::runs::{Settled, TaskStatus};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

fn bin(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(format!("{name}{}", if cfg!(windows) { ".cmd" } else { "" }))
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = uniq();
        let p = std::env::temp_dir().join(format!("seqp-err-{tag}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A host whose lead always has a delegated task that just settled: the turn guard would continue any turn that ends.
struct OpenTasks {
    asked: AtomicUsize,
}

#[async_trait]
impl Host for OpenTasks {
    async fn open(&self, _agent: &str, _program: &Path) -> Result<Box<dyn Session>, String> {
        Err("these tests open no other session".into())
    }
    async fn approve(&self, _tool: &str, _input: serde_json::Value) -> Decision {
        Decision::Allow
    }
    fn account_id(&self, agent: &str) -> String {
        format!("acc_{agent}")
    }
    async fn candidates(&self, _current: &str) -> Vec<Candidate> {
        vec![]
    }
    async fn settle_open_tasks(&self) -> Option<Vec<Settled>> {
        let n = self.asked.fetch_add(1, Ordering::SeqCst) + 1;
        Some(vec![Settled {
            task_id: format!("task-{n}"),
            status: TaskStatus::Done,
            result: "found X".into(),
            receipt: None,
        }])
    }
}

const PROMPT: &str = "fix the parser";

/// One turn of `agent` (provider `agent`) on the fake CLI `fake` with `env` set, timed from the prompt to the end of the
/// drive. The session's config folder is `home_var`. Panics when the drive takes 3 s or more.
async fn failed_turn(
    agent: &str,
    fake: &str,
    home_var: &str,
    env: &[(&str, &str)],
) -> (Outcome, Vec<AgentEvent>, usize) {
    let dir = TempDir::new(agent);
    let mut vars = vec![(home_var.to_string(), dir.0.to_string_lossy().into_owned())];
    vars.extend(env.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    let account = AccountEnv {
        account_id: format!("acc_{agent}"),
        provider: agent.into(),
        config_dir: dir.0.clone(),
        env: vars.into(),
    };
    let session = seq_providers::open(isolated(SessionSpec::new(bin(fake), account)))
        .await
        .unwrap();
    let host = OpenTasks {
        asked: AtomicUsize::new(0),
    };
    let (tx, mut rx) = mpsc::channel(256);
    let (_keep, mut stop) = oneshot::channel::<()>();
    let (_, outcome) = tokio::time::timeout(
        Duration::from_secs(3),
        drive_outcome(&host, session, agent, PROMPT, None, &tx, &mut stop),
    )
    .await
    .unwrap_or_else(|_| panic!("the {agent} turn that ended on an error did not end within 3 s"));
    drop(tx);
    let mut evs = vec![];
    while let Some(e) = rx.recv().await {
        evs.push(e);
    }
    (outcome, evs, host.asked.load(Ordering::SeqCst))
}

/// What a turn that ended on `message` must look like: Failed with the message, the error shown once, no Done (as for
/// every other failed end: a limit, a quiet agent, a crash), exactly one Exit, and no continuation from the turn guard.
fn assert_failed_with(message: &str, (outcome, evs, asked): (Outcome, Vec<AgentEvent>, usize)) {
    assert!(
        matches!(&outcome, Outcome::Failed(m) if m.contains(message)),
        "outcome {outcome:?}, events {evs:?}"
    );
    let errors = evs
        .iter()
        .filter(|e| matches!(e, AgentEvent::Error { message: m } if m.contains(message)))
        .count();
    assert_eq!(errors, 1, "the user sees the error once: {evs:?}");
    assert!(
        !evs.iter().any(|e| matches!(e, AgentEvent::Done { .. })),
        "a failed turn is not done: {evs:?}"
    );
    let exits = evs
        .iter()
        .filter(|e| matches!(e, AgentEvent::Exit { .. }))
        .count();
    assert_eq!(exits, 1, "exactly one Exit: {evs:?}");
    assert!(
        matches!(evs.last(), Some(AgentEvent::Exit { .. })),
        "{evs:?}"
    );
    assert_eq!(
        asked, 0,
        "the turn guard never waits on, or continues, a turn that ended on an error"
    );
    let prompts = evs
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Text { delta, .. } => Some(delta.matches("got: ").count()),
            _ => None,
        })
        .sum::<usize>();
    assert_eq!(prompts, 1, "one prompt, no continuation: {evs:?}");
}

#[tokio::test]
async fn a_claude_error_result_ends_the_turn_as_failed() {
    let got = failed_turn(
        "claude",
        "fake-claude",
        "CLAUDE_CONFIG_DIR",
        &[("FAKE_ERROR", "1")],
    )
    .await;
    assert_failed_with("API Error: 500 Internal server error (fake)", got);
}

#[tokio::test]
async fn a_failed_codex_turn_ends_as_failed() {
    let got = failed_turn("codex", "fake-codex", "CODEX_HOME", &[("FAKE_ERROR", "1")]).await;
    assert_failed_with("unexpected status 500 Internal Server Error (fake)", got);
}

#[tokio::test]
async fn an_acp_prompt_error_ends_the_turn_as_failed() {
    let got = failed_turn("gemini", "fake-acp", "HOME", &[("FAKE_ACP_ERROR", "1")]).await;
    assert_failed_with("API Error: 500 Internal Server Error (fake)", got);
}

/// An ACP agent that dies mid-turn never answers the prompt, and its connection task never ends while the session is
/// open: before, the turn saw only the transport's error and waited out the quiet deadline. The process ending is a
/// crash like any other provider's (`Exit`), so the turn ends at once on the driver's crash path.
#[tokio::test]
async fn an_acp_agent_that_dies_mid_turn_ends_the_turn_as_failed() {
    let got = failed_turn("gemini", "fake-acp", "HOME", &[("FAKE_ACP_CRASH", "1")]).await;
    assert_failed_with("stopped unexpectedly", got);
}

/// The time, then a count that makes the name this test's own: the clock ticks in microseconds on macOS, so two tests
/// starting in one tick were given the same folder and the first to finish removed it under the other (ticket 985).
fn uniq() -> u128 {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    (now << 32) | u128::from(n)
}
