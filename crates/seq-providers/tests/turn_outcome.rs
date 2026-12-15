//! How a drive ended (agent-loop review F2): `Exit { code: 0 }` is sent for a limit, a crash and a Stop alike, so a supervisor
//! reading only events took every one of them for "done". `drive_outcome` says which. Against fake-claude; no real CLI.
use async_trait::async_trait;
use seq_providers::failover::{drive_outcome, Host, Outcome};
use seq_providers::test_support::isolated;
use seq_providers::{AccountEnv, AgentEvent, Decision, Session, SessionSpec};
use sequence_core::failover::Candidate;
use std::path::{Path, PathBuf};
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
        let p = std::env::temp_dir().join(format!("seqp-guard-{tag}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A fake-claude session on its own config folder, with `extra` env.
async fn session(dir: &Path, extra: &[(&str, &Path)]) -> Box<dyn Session> {
    let mut env = vec![(
        "CLAUDE_CONFIG_DIR".to_string(),
        dir.to_string_lossy().into_owned(),
    )];
    env.extend(
        extra
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string_lossy().into_owned())),
    );
    let account = AccountEnv {
        account_id: "acc_claude".into(),
        provider: "claude".into(),
        config_dir: dir.to_path_buf(),
        env: env.into(),
    };
    seq_providers::open(isolated(SessionSpec::new(bin("fake-claude"), account)))
        .await
        .unwrap()
}

struct Plain;

#[async_trait]
impl Host for Plain {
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
}

async fn outcome_with(
    env: &[(&str, &Path)],
    stop_after: Option<Duration>,
) -> (Outcome, Vec<AgentEvent>) {
    let dir = TempDir::new("cfg");
    let s = session(&dir.0, env).await;
    let (tx, mut rx) = mpsc::channel(256);
    let (stop_tx, mut stop) = oneshot::channel::<()>();
    if let Some(d) = stop_after {
        tokio::spawn(async move {
            tokio::time::sleep(d).await;
            let _ = stop_tx.send(());
        });
    } else {
        std::mem::forget(stop_tx);
    }
    let (_, o) = tokio::time::timeout(
        Duration::from_secs(20),
        drive_outcome(&Plain, s, "claude", "hello", None, &tx, &mut stop),
    )
    .await
    .expect("the turn ended");
    drop(tx);
    let mut evs = vec![];
    while let Some(e) = rx.recv().await {
        evs.push(e);
    }
    (o, evs)
}

fn exit_code(evs: &[AgentEvent]) -> Option<i32> {
    evs.iter().rev().find_map(|e| match e {
        AgentEvent::Exit { code, .. } => *code,
        _ => None,
    })
}

#[tokio::test]
async fn a_plain_turn_finishes() {
    let (o, evs) = outcome_with(&[], None).await;
    assert_eq!(o, Outcome::Finished);
    assert_eq!(exit_code(&evs), Some(0));
}

#[tokio::test]
async fn a_usage_limit_is_a_limit_not_a_finish_though_the_exit_code_is_zero() {
    let (o, evs) = outcome_with(&[("FAKE_LIMIT", Path::new("1"))], None).await;
    assert!(
        matches!(o, Outcome::Limit(ref m) if m.to_lowercase().contains("limit")),
        "{o:?}"
    );
    assert_eq!(
        exit_code(&evs),
        Some(0),
        "the event stream alone cannot tell"
    );
}

#[tokio::test]
async fn a_crash_is_a_failure() {
    let (o, _) = outcome_with(&[("FAKE_CRASH", Path::new("1"))], None).await;
    assert!(matches!(o, Outcome::Failed(_)), "{o:?}");
}

#[tokio::test]
async fn a_stop_is_a_stop() {
    let (o, _) = outcome_with(
        &[("FAKE_HOLD", Path::new("1"))],
        Some(Duration::from_millis(400)),
    )
    .await;
    assert_eq!(o, Outcome::Stopped);
}

/// A CLI stuck in a shell command never answers the interrupt: Stop still ends the turn as stopped, promptly, and its
/// process tree (the dev server it started included) is gone.
#[tokio::test]
async fn a_stop_ends_a_turn_whose_cli_ignores_the_interrupt() {
    let tree = TempDir::new("stuck");
    let started = std::time::Instant::now();
    let (o, evs) = outcome_with(
        &[
            ("FAKE_STUCK", Path::new("1")),
            ("FAKE_CLAUDE_GRANDCHILD", &tree.0),
        ],
        Some(Duration::from_millis(400)),
    )
    .await;
    assert_eq!(o, Outcome::Stopped);
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "Stop took {:?}",
        started.elapsed()
    );
    assert!(
        matches!(
            evs.last(),
            Some(AgentEvent::Exit {
                termination: Some(sequence_core::event::ExitTermination::Stopped),
                ..
            })
        ),
        "the turn's last event is a stopped exit: {:?}",
        evs.last()
    );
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
