//! Provider doctor slice 2: one call checks any provider's CLI with the probe it answers (`probe::check`): Claude Code
//! and Codex their account check, an ACP agent its handshake, any other CLI its `--version` alone. The programs are the
//! fakes in tests/fixtures/fake-bins. No real CLI runs.

use seq_providers::probe::{self, AuthStatus, Status};
use seq_providers::AccountEnv;
use std::path::{Path, PathBuf};

fn fake(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(name)
        .with_extension(if cfg!(windows) { "cmd" } else { "" })
}

fn acct(provider: &str, env: &[(&str, &str)]) -> AccountEnv {
    AccountEnv {
        account_id: "probe-test".into(),
        provider: provider.into(),
        config_dir: std::env::temp_dir(),
        env: env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    }
}

#[tokio::test]
async fn each_cli_is_checked_by_the_probe_it_answers() {
    let tmp = std::env::temp_dir();
    let claude = probe::check(
        "claude",
        "Claude Code",
        &fake("fake-claude"),
        None,
        &acct(
            "claude",
            &[(
                "FAKE_ACCOUNT",
                r#"{"email":"max@example.com","subscriptionType":"max"}"#,
            )],
        ),
        &tmp,
    )
    .await;
    assert_eq!(
        (claude.auth.status, claude.auth.label.as_deref()),
        (AuthStatus::Authenticated, Some("Claude Max Subscription")),
        "Claude Code: its initialize account"
    );

    let pi = probe::check("pi", "Pi", &fake("fake-pi"), None, &acct("pi", &[]), &tmp).await;
    assert_eq!(
        (pi.status, pi.auth.status, pi.models.len()),
        (Status::Ready, AuthStatus::Authenticated, 3),
        "Pi: its RPC model inventory proves a credential without reading auth.json"
    );
    assert_eq!(pi.models[0].id, "default");

    let signed_out = probe::check(
        "pi",
        "Pi",
        &fake("fake-pi"),
        None,
        &acct("pi", &[("FAKE_PI_NO_MODELS", "1")]),
        &tmp,
    )
    .await;
    assert_eq!(
        (signed_out.status, signed_out.auth.status),
        (Status::Warning, AuthStatus::Unauthenticated),
        "Pi without a credentialed provider is signed out"
    );
    assert_eq!(signed_out.message.as_deref(), Some(probe::PI_SIGNED_OUT));

    let agent = probe::check(
        "fake-acp",
        "Fake agent",
        &fake("fake-acp"),
        Some(&[]),
        &acct("fake-acp", &[("FAKE_ACP_AUTH_REQUIRED", "1")]),
        &tmp,
    )
    .await;
    assert_eq!(
        agent.auth.status,
        AuthStatus::Unauthenticated,
        "an ACP agent: its handshake"
    );

    // Any other CLI: its --version alone (the fake Claude answers one), with the sign-in unknown.
    let other = probe::check(
        "grok",
        "Grok",
        &fake("fake-claude"),
        None,
        &acct("grok", &[]),
        &tmp,
    )
    .await;
    assert_eq!(
        (other.status, other.version.as_deref(), other.auth.status),
        (Status::Ready, Some("2.1.296"), AuthStatus::Unknown)
    );

    let gone = probe::check(
        "grok",
        "Grok",
        Path::new("/no/such/grok"),
        None,
        &acct("grok", &[]),
        &tmp,
    )
    .await;
    assert!(
        !gone.installed,
        "a program that is not there is not installed"
    );
}
