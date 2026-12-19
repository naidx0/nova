use async_trait::async_trait;
use seq_providers::failover::{drive, Host};
use seq_providers::test_support::isolated;
use seq_providers::{AccountEnv, AgentEvent, Decision, Session, SessionSpec};
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::failover::Candidate;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

const RUN: &str = "skip-run";

struct SkipHost {
    hub: Arc<ApprovalHub>,
    dir: PathBuf,
}

#[async_trait]
impl Host for SkipHost {
    async fn open(&self, _agent: &str, _program: &Path) -> Result<Box<dyn Session>, String> {
        Err("no failover here".into())
    }
    async fn approve(&self, tool: &str, input: serde_json::Value) -> Decision {
        self.hub.request(RUN, tool, input).await
    }
    fn account_id(&self, agent: &str) -> String {
        format!("acc_{agent}")
    }
    async fn candidates(&self, _current: &str) -> Vec<Candidate> {
        vec![]
    }
}

impl Drop for SkipHost {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[tokio::test]
async fn a_skip_run_that_asks_permission_three_times_proceeds_with_no_approval_event() {
    let dir = std::env::temp_dir().join(format!("seqp-skip-literal-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
    hub.set_run_mode(RUN, Mode::Skip);
    let (card_tx, mut cards) = mpsc::channel(64);
    hub.attach(RUN, card_tx);
    let host = SkipHost {
        hub: hub.clone(),
        dir: dir.clone(),
    };
    let account = AccountEnv {
        account_id: "acc_claude".into(),
        provider: "claude".into(),
        config_dir: dir.clone(),
        env: vec![(
            "CLAUDE_CONFIG_DIR".to_string(),
            dir.to_string_lossy().into_owned(),
        )]
        .into(),
    };
    let program = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(if cfg!(windows) {
            "fake-claude.cmd"
        } else {
            "fake-claude"
        });
    let first = seq_providers::open(isolated(SessionSpec::new(program, account)))
        .await
        .unwrap();
    let prompt = "tidy up\nASK Bash rm -rf build\nASK Bash git push --force origin main\nASK Bash curl https://example.com\n";
    let (tx, mut rx) = mpsc::channel(256);
    let (_keep, mut stop) = oneshot::channel::<()>();
    tokio::time::timeout(
        Duration::from_secs(20),
        drive(&host, first, "claude", prompt, None, &tx, &mut stop),
    )
    .await
    .expect("the turn ended");
    drop(tx);
    let mut said = String::new();
    while let Some(e) = rx.recv().await {
        match e {
            AgentEvent::Approval { .. } => panic!("an approval event reached the stream: {e:?}"),
            AgentEvent::Text { delta, .. } => said += &delta,
            _ => {}
        }
    }
    for k in 0..3 {
        assert!(said.contains(&format!(" ask {k} Bash: allow")), "{said}");
    }
    assert!(asks.try_recv().is_err(), "an approval request was raised");
    assert!(cards.try_recv().is_err(), "a card reached the chat");
}
