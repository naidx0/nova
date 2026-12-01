//! Slice C (ACP) of docs/provider-probe-plan.md: an ACP agent is probed the way T3 Code's `provider-acp-registry` probe
//! does it (MIT, T3 Tools Inc.): `initialize`, a test `session/new`, then stop. The agent is the fake in
//! tests/fixtures/fake-bins; its sign-in methods and refusals come from `FAKE_ACP_*`. No real agent runs.

use seq_providers::probe::{self, AuthStatus, Status, ACP_NO_SESSION, ACP_SIGNED_OUT};
use seq_providers::AccountEnv;
use std::path::PathBuf;
use std::time::Duration;

fn fake() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-acp")
        .with_extension(if cfg!(windows) { "cmd" } else { "" })
}

fn acct(env: &[(&str, &str)]) -> AccountEnv {
    AccountEnv {
        account_id: "probe-test".into(),
        provider: "fake-acp".into(),
        config_dir: std::env::temp_dir(),
        env: env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    }
}

async fn probe_with(env: &[(&str, &str)]) -> probe::ProbeResult {
    probe::acp(
        "Fake agent",
        &fake(),
        &[],
        &acct(env),
        &std::env::temp_dir(),
    )
    .await
}

#[tokio::test]
async fn an_agent_whose_test_session_opens_is_ready_with_its_version() {
    let r = probe_with(&[]).await;
    assert_eq!(
        (r.installed, r.version.as_deref(), r.status, r.message),
        (true, Some("0.0.1"), Status::Ready, None)
    );
    assert_eq!(
        r.auth.status,
        AuthStatus::Unknown,
        "it lists no sign-in, so none is claimed"
    );
}

#[tokio::test]
async fn an_agent_with_sign_in_methods_whose_session_opens_is_signed_in() {
    let r = probe_with(&[("FAKE_ACP_AUTH", "1")]).await;
    assert_eq!(
        (r.status, r.auth.status),
        (Status::Ready, AuthStatus::Authenticated)
    );
}

#[tokio::test]
async fn a_session_refused_for_a_sign_in_is_signed_out() {
    let r = probe_with(&[("FAKE_ACP_AUTH_REQUIRED", "1")]).await;
    assert_eq!(
        (r.status, r.auth.status, r.message.as_deref()),
        (
            Status::Error,
            AuthStatus::Unauthenticated,
            Some(ACP_SIGNED_OUT)
        )
    );
    assert_eq!(r.version.as_deref(), Some("0.0.1"));
}

#[tokio::test]
async fn an_agent_that_fails_initialize_is_an_error_with_its_sign_in_unknown() {
    let r = probe_with(&[("FAKE_ACP_INIT_ERROR", "1")]).await;
    assert_eq!(
        (r.installed, r.status, r.auth.status, r.message.as_deref()),
        (
            true,
            Status::Error,
            AuthStatus::Unknown,
            Some(ACP_NO_SESSION)
        )
    );
}

#[tokio::test]
async fn an_agent_that_never_answers_times_out_as_a_warning() {
    let t = Duration::from_millis(1500);
    let r = probe::acp_within(
        "Fake agent",
        &fake(),
        &[],
        &acct(&[("FAKE_ACP_INIT_HANG", "1")]),
        &std::env::temp_dir(),
        t,
    )
    .await;
    assert_eq!(
        (r.installed, r.status, r.auth.status),
        (true, Status::Warning, AuthStatus::Unknown)
    );
    assert_eq!(
        r.message.as_deref(),
        Some("Timed out after 1.5s while checking Fake agent.")
    );
}

#[tokio::test]
async fn an_agent_that_is_not_there_is_not_installed() {
    let r = probe::acp(
        "Fake agent",
        &PathBuf::from("/nonexistent/agent"),
        &[],
        &acct(&[]),
        &std::env::temp_dir(),
    )
    .await;
    assert_eq!((r.installed, r.status), (false, Status::Error));
}

#[test]
fn a_sign_in_failure_is_code_32000_or_an_error_about_signing_in() {
    let init = serde_json::json!({"agentInfo": {"version": "1.2.3"}, "authMethods": []});
    let st = |e: &str| probe::acp_result(&init, &Err(e.to_string())).auth.status;
    assert_eq!(
        st(r#"{"code":-32000,"message":"x"}"#),
        AuthStatus::Unauthenticated
    );
    assert_eq!(
        st(r#"{"code":-32603,"message":"Please log in first"}"#),
        AuthStatus::Unauthenticated
    );
    assert_eq!(
        st(r#"{"code":-32603,"message":"missing credentials"}"#),
        AuthStatus::Unauthenticated
    );
    assert_eq!(
        st(r#"{"code":-32603,"message":"No browser is available here to complete login"}"#),
        AuthStatus::Unauthenticated,
        "Antigravity reports headless sign-in required as -32603"
    );
    assert_eq!(
        st(r#"{"code":-32603,"message":"Please sign in first"}"#),
        AuthStatus::Unauthenticated
    );
    assert_eq!(
        st(r#"{"code":-32603,"message":"blog index failed"}"#),
        AuthStatus::Unknown,
        "words, not substrings"
    );
    assert_eq!(
        st(r#"{"code":-32603,"message":"disk full"}"#),
        AuthStatus::Unknown
    );
}

/// Provider doctor slice 2: the test `session/new` that proves the agent works also says what it offers (T3 Code's
/// ACP probe), so its row carries the models.
#[tokio::test]
async fn a_ready_acp_agent_lists_its_models() {
    let r = probe_with(&[("FAKE_ACP_MODELS", "1")]).await;
    assert_eq!(r.status, Status::Ready);
    let ids: Vec<&str> = r.models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["fast-1", "deep-2"]);
}
