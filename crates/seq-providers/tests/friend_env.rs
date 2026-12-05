//! A friend's run starts its agent on an allow-list of the app's own environment: the person's tokens and the agent's
//! own switches (a plugin folder, auto-memory forced back on) never reach it; the person's own run keeps them. One test:
//! it owns this process's environment.
#![cfg(unix)]
use seq_providers::{claude::ClaudeSession, AccountEnv, Session, SessionSpec};
use serde_json::Value;
use std::path::PathBuf;
use std::time::Duration;

const PLANTED: &[&str] = &[
    "NOVA_TEST_PLANTED_TOKEN",
    "CLAUDE_CODE_PLUGIN_DIRS",
    "CLAUDE_CODE_DISABLE_AUTO_MEMORY",
];

async fn spawned_env(dir: &std::path::Path, case: &str, asks: bool) -> Value {
    let log = dir.join(format!("{case}.jsonl"));
    let fake = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-claude");
    let mut names: Vec<&str> = PLANTED.to_vec();
    names.push("PATH");
    let mut spec = SessionSpec::new(
        fake,
        AccountEnv {
            provider: "claude".into(),
            env: vec![
                (
                    "FAKE_SPAWN_LOG".to_string(),
                    log.to_string_lossy().into_owned(),
                ),
                ("FAKE_ENV_NAMES".to_string(), names.join(",")),
            ]
            .into(),
            ..Default::default()
        },
    );
    spec.cwd = dir.to_path_buf();
    spec.asks = asks;
    let mut session = ClaudeSession::start(spec).await.unwrap();
    let line = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if let Some(l) = std::fs::read_to_string(&log)
                .ok()
                .and_then(|s| s.lines().next().map(str::to_string))
            {
                return l;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the fake never started");
    session.close().await;
    serde_json::from_str::<Value>(&line).unwrap()["env"].clone()
}

#[tokio::test]
async fn a_friends_run_gets_none_of_the_apps_tokens_or_agent_switches() {
    let dir = std::env::temp_dir().join(format!("seqp-friend-env-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("NOVA_TEST_PLANTED_TOKEN", "planted");
    std::env::set_var("CLAUDE_CODE_PLUGIN_DIRS", "/planted/plugins");
    std::env::set_var("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "0");
    let own = spawned_env(&dir, "own", false).await;
    assert_eq!(
        own["NOVA_TEST_PLANTED_TOKEN"], "planted",
        "control: the person's own run inherits it"
    );
    assert_eq!(own["CLAUDE_CODE_PLUGIN_DIRS"], "/planted/plugins");
    let friend = spawned_env(&dir, "friend", true).await;
    assert_eq!(friend["NOVA_TEST_PLANTED_TOKEN"], Value::Null, "{friend}");
    assert_eq!(friend["CLAUDE_CODE_PLUGIN_DIRS"], Value::Null, "{friend}");
    assert_eq!(friend["CLAUDE_CODE_DISABLE_AUTO_MEMORY"], "1", "{friend}");
    assert!(
        friend["PATH"].as_str().is_some_and(|p| !p.is_empty()),
        "{friend}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
