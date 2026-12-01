//! The limits probes read the fake CLIs' own free status answers. No real CLI, account,
//! network or token spend: Claude is asked `initialize` then `get_usage`, Codex `account/read`, `config/read` and
//! `account/rateLimits/read`, all local IPC.

use seq_providers::models::{self, LimitsAnswer};
use seq_providers::AccountEnv;
use std::path::PathBuf;

fn bin(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(format!("{name}{}", if cfg!(windows) { ".cmd" } else { "" }))
}

/// A config home this test owns, removed when it ends.
struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Self {
        let d =
            std::env::temp_dir().join(format!("seq-limits-probe-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Home(d)
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn acct(provider: &str, home: &Home) -> AccountEnv {
    let var = match provider {
        "claude" => "CLAUDE_CONFIG_DIR",
        _ => "CODEX_HOME",
    };
    AccountEnv {
        account_id: format!("acc_{provider}"),
        provider: provider.into(),
        config_dir: home.0.clone(),
        env: vec![(var.into(), home.0.display().to_string())]
            .into_iter()
            .collect(),
    }
}

#[tokio::test]
async fn claude_limits_come_from_the_get_usage_control_answer() {
    let home = Home::new("claude");
    std::fs::write(home.0.join(".signed-in"), "").unwrap();
    let answer = models::probe_claude_limits(
        &bin("fake-claude"),
        &acct("claude", &home),
        &std::env::temp_dir(),
    )
    .await
    .unwrap();
    let LimitsAnswer::Claude { init, usage } = answer else {
        panic!("Claude's probe answers Claude: {answer:?}");
    };
    assert_eq!(init["account"]["tokenSource"], "claude.ai");
    assert_eq!(usage["rate_limits_available"], true);
    assert_eq!(usage["rate_limits"]["five_hour"]["utilization"], 40.0);
    assert!(usage["rate_limits"]["seven_day"]["utilization"].is_number());
}

#[tokio::test]
async fn codex_limits_come_from_account_config_and_rate_limit_reads() {
    let home = Home::new("codex");
    std::fs::write(home.0.join(".signed-in"), "").unwrap();
    let answer = models::probe_codex_limits(
        &bin("fake-codex"),
        &acct("codex", &home),
        &std::env::temp_dir(),
    )
    .await
    .unwrap();
    let LimitsAnswer::Codex {
        account,
        config,
        limits,
    } = answer
    else {
        panic!("Codex's probe answers Codex: {answer:?}");
    };
    let account = account.unwrap();
    assert_eq!(account["account"]["type"], "chatgpt");
    assert_eq!(config, Some(serde_json::json!({})));
    let limits = limits
        .expect("a native ChatGPT sign-in is asked for its rate limits")
        .unwrap();
    assert_eq!(limits["rateLimits"]["primary"]["usedPercent"], 15);
    assert_eq!(limits["rateLimits"]["secondary"]["usedPercent"], 41);
}
