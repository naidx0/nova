//! Slice C (Claude) of docs/provider-probe-plan.md: Claude Code is probed the way T3 Code's `ClaudeProvider.ts` does it
//! (MIT, T3 Tools Inc.): `--version`, then the stream-json `initialize` account, with `claudeAuthStatus`'s rules. The
//! program is the fake in tests/fixtures/fake-bins; its account comes from `FAKE_ACCOUNT`. No real CLI runs.

use seq_providers::probe::{self, AuthStatus, Status, CLAUDE_SIGNED_OUT};
use seq_providers::AccountEnv;
use std::path::PathBuf;
use std::time::Duration;

fn fake() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-claude")
        .with_extension(if cfg!(windows) { "cmd" } else { "" })
}

fn acct(env: &[(&str, &str)]) -> AccountEnv {
    AccountEnv {
        account_id: "probe-test".into(),
        provider: "claude".into(),
        config_dir: std::env::temp_dir(),
        env: env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    }
}

async fn probe_with(account: &str) -> probe::ProbeResult {
    probe::claude(
        &fake(),
        &acct(&[("FAKE_ACCOUNT", account)]),
        &std::env::temp_dir(),
    )
    .await
}

#[tokio::test]
async fn a_subscription_sign_in_is_ready_with_its_plan_and_email() {
    let r = probe_with(
        r#"{"email":"ana@example.com","subscriptionType":"max","tokenSource":"claude.ai"}"#,
    )
    .await;
    assert_eq!(
        (r.installed, r.version.as_deref(), r.status),
        (true, Some("2.1.296"), Status::Ready)
    );
    assert_eq!(r.auth.status, AuthStatus::Authenticated);
    assert_eq!(
        (
            r.auth.kind.as_deref(),
            r.auth.label.as_deref(),
            r.auth.email.as_deref()
        ),
        (
            Some("max"),
            Some("Claude Max Subscription"),
            Some("ana@example.com")
        )
    );
    assert_eq!(r.message, None);
}

#[tokio::test]
async fn a_signed_out_claude_is_an_error_that_says_how_to_sign_in() {
    let r = probe_with(r#"{"tokenSource":"none","apiKeySource":"none"}"#).await;
    assert_eq!(
        (r.status, r.auth.status),
        (Status::Error, AuthStatus::Unauthenticated)
    );
    assert_eq!(r.message.as_deref(), Some(CLAUDE_SIGNED_OUT));
    assert!(
        CLAUDE_SIGNED_OUT.contains("`claude auth login`"),
        "the fix is named"
    );
}

#[tokio::test]
async fn an_api_key_is_signed_in_even_with_no_token() {
    let r = probe_with(r#"{"tokenSource":"none","apiKeySource":"ANTHROPIC_API_KEY"}"#).await;
    assert_eq!(
        (r.status, r.auth.status),
        (Status::Ready, AuthStatus::Authenticated)
    );
    assert_eq!(
        (r.auth.kind.as_deref(), r.auth.label.as_deref()),
        (Some("apiKey"), Some("Claude API Key"))
    );
}

#[tokio::test]
async fn bedrock_is_signed_in_through_the_cloud() {
    let r = probe_with(r#"{"tokenSource":"none","apiProvider":"bedrock"}"#).await;
    assert_eq!(
        (r.status, r.auth.status),
        (Status::Ready, AuthStatus::Authenticated)
    );
    assert_eq!(
        (r.auth.kind.as_deref(), r.auth.label.as_deref()),
        (Some("bedrock"), Some("Amazon Bedrock"))
    );
}

#[tokio::test]
async fn an_initialize_that_never_answers_times_out_as_a_warning_with_the_sign_in_unknown() {
    let t = Duration::from_millis(1500);
    let r = probe::claude_within(
        &fake(),
        &acct(&[("FAKE_INIT_HANG", "1")]),
        &std::env::temp_dir(),
        t,
    )
    .await;
    assert_eq!(
        (r.installed, r.status, r.auth.status),
        (true, Status::Warning, AuthStatus::Unknown)
    );
    assert!(
        r.message
            .as_deref()
            .is_some_and(|m| m.starts_with("Timed out after 1.5s")),
        "{:?}",
        r.message
    );
    assert_eq!(
        r.version.as_deref(),
        Some("2.1.296"),
        "the version from --version stays"
    );
}

#[tokio::test]
async fn a_claude_that_is_not_there_is_not_installed() {
    let r = probe::claude(
        &PathBuf::from("/nonexistent/claude"),
        &acct(&[]),
        &std::env::temp_dir(),
    )
    .await;
    assert_eq!((r.installed, r.status), (false, Status::Error));
}

#[test]
fn plan_labels_follow_t3s_wording() {
    for (t, want) in [
        ("max", "Claude Max Subscription"),
        ("claude_max_subscription", "Claude Max Subscription"),
        ("max20", "Claude Ultra Subscription"),
        ("pro", "Claude Pro Subscription"),
        ("team", "Claude Team Subscription"),
        ("business_plus", "Claude Business Plus Subscription"),
    ] {
        assert_eq!(probe::claude_plan_label(t), want, "{t}");
    }
}

#[test]
fn only_token_source_none_with_nothing_else_is_signed_out() {
    let st = |j: &str| {
        probe::ClaudeAccount::from_init(&serde_json::json!({ "account": serde_json::from_str::<serde_json::Value>(j).unwrap() })).status()
    };
    assert_eq!(
        st(r#"{}"#),
        AuthStatus::Authenticated,
        "no tokenSource field does not disprove a sign-in"
    );
    assert_eq!(st(r#"{"tokenSource":"none"}"#), AuthStatus::Unauthenticated);
    assert_eq!(
        st(r#"{"tokenSource":"none","email":"a@b.c"}"#),
        AuthStatus::Authenticated
    );
    assert_eq!(
        st(r#"{"tokenSource":"none","apiProvider":"firstParty"}"#),
        AuthStatus::Unauthenticated,
        "first party proves nothing"
    );
}

/// Provider doctor slice 2: the `initialize` that says who is signed in also lists the models (T3 Code's snapshot
/// carries them), so a row needs no second spawn for its model picker.
#[tokio::test]
async fn a_ready_claude_lists_its_models() {
    let r = probe_with(
        r#"{"email":"ana@example.com","subscriptionType":"max","tokenSource":"claude.ai"}"#,
    )
    .await;
    assert_eq!(r.status, Status::Ready);
    let ids: Vec<&str> = r.models.iter().map(|m| m.id.as_str()).collect();
    for want in ["default", "sonnet", "haiku"] {
        assert!(ids.contains(&want), "{want} in {ids:?}");
    }
}
