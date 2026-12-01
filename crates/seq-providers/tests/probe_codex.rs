//! Slice C (Codex) of docs/provider-probe-plan.md: Codex is probed the way T3 Code's `CodexProvider.ts` does it (MIT,
//! T3 Tools Inc.): `--version`, then `account/read` over `codex app-server`, with `accountProbeStatus`'s rules. The
//! program is the fake in tests/fixtures/fake-bins; its account comes from a `CODEX_HOME` this test owns, or from
//! `FAKE_ACCOUNT_READ`. No real CLI runs.

use seq_providers::probe::{self, AuthStatus, Status};
use seq_providers::AccountEnv;
use std::path::PathBuf;
use std::time::Duration;

fn fake() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-codex")
        .with_extension(if cfg!(windows) { "cmd" } else { "" })
}

/// A `CODEX_HOME` this test owns, removed when it ends.
struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("seq-probe-codex-{name}-{}", std::process::id()));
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

fn acct(home: &Home, env: &[(&str, &str)]) -> AccountEnv {
    let mut vars: Vec<(String, String)> = vec![("CODEX_HOME".into(), home.0.display().to_string())];
    vars.extend(env.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    AccountEnv {
        account_id: "probe-test".into(),
        provider: "codex".into(),
        config_dir: home.0.clone(),
        env: vars.into_iter().collect(),
    }
}

#[tokio::test]
async fn a_chatgpt_sign_in_is_ready_with_its_plan_and_email() {
    let h = Home::new("chatgpt");
    std::fs::write(h.0.join(".signed-in"), "").unwrap();
    std::fs::write(h.0.join(".fake-plan"), "prolite").unwrap();
    let r = probe::codex(&fake(), &acct(&h, &[]), &std::env::temp_dir()).await;
    assert_eq!(
        (r.installed, r.version.as_deref(), r.status),
        (true, Some("0.162.1"), Status::Ready)
    );
    assert_eq!(r.auth.status, AuthStatus::Authenticated);
    assert_eq!(
        (
            r.auth.kind.as_deref(),
            r.auth.label.as_deref(),
            r.auth.email.as_deref()
        ),
        (
            Some("chatgpt"),
            Some("ChatGPT Pro 100 Subscription"),
            Some("dev@example.com")
        )
    );
    assert_eq!(r.message, None);
}

#[tokio::test]
async fn a_signed_out_codex_is_an_error_that_names_the_fix_and_its_home() {
    let h = Home::new("out");
    let r = probe::codex(&fake(), &acct(&h, &[]), &std::env::temp_dir()).await;
    assert_eq!(
        (r.status, r.auth.status),
        (Status::Error, AuthStatus::Unauthenticated)
    );
    let home = h.0.display().to_string();
    assert_eq!(r.message, Some(probe::codex_signed_out(Some(&home))));
    let m = r.message.unwrap();
    assert!(m.contains("`codex login`") && m.contains(&home), "{m}");
}

#[tokio::test]
async fn an_api_key_is_signed_in_with_its_label() {
    let h = Home::new("key");
    let read = r#"{"account":{"type":"apiKey"},"requiresOpenaiAuth":true}"#;
    let r = probe::codex(
        &fake(),
        &acct(&h, &[("FAKE_ACCOUNT_READ", read)]),
        &std::env::temp_dir(),
    )
    .await;
    assert_eq!(
        (r.status, r.auth.status),
        (Status::Ready, AuthStatus::Authenticated)
    );
    assert_eq!(
        (
            r.auth.kind.as_deref(),
            r.auth.label.as_deref(),
            r.auth.email.as_deref()
        ),
        (Some("apiKey"), Some("OpenAI API Key"), None)
    );
}

#[tokio::test]
async fn no_account_where_openai_sign_in_is_not_needed_is_ready_with_the_sign_in_unknown() {
    let h = Home::new("custom");
    let read = r#"{"account":null,"requiresOpenaiAuth":false}"#;
    let r = probe::codex(
        &fake(),
        &acct(&h, &[("FAKE_ACCOUNT_READ", read)]),
        &std::env::temp_dir(),
    )
    .await;
    assert_eq!(
        (r.status, r.auth.status, r.message),
        (Status::Ready, AuthStatus::Unknown, None)
    );
}

#[tokio::test]
async fn an_account_check_that_never_answers_times_out_as_a_warning() {
    let h = Home::new("hang");
    let t = Duration::from_millis(1500);
    let r = probe::codex_within(
        &fake(),
        &acct(&h, &[("FAKE_ACCOUNT_HANG", "1")]),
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
        Some("0.162.1"),
        "the version from --version stays"
    );
}

#[tokio::test]
async fn a_codex_that_is_not_there_is_not_installed() {
    let h = Home::new("missing");
    let r = probe::codex(
        &PathBuf::from("/nonexistent/codex"),
        &acct(&h, &[]),
        &std::env::temp_dir(),
    )
    .await;
    assert_eq!((r.installed, r.status), (false, Status::Error));
}

#[test]
fn plan_labels_follow_t3s_wording() {
    for (p, want) in [
        ("free", "ChatGPT Free Subscription"),
        ("plus", "ChatGPT Plus Subscription"),
        ("pro", "ChatGPT Pro 200 Subscription"),
        ("promax", "ChatGPT Pro 500 Subscription"),
        (
            "self_serve_business_prolite",
            "ChatGPT Business Premium Subscription",
        ),
        ("team", "ChatGPT Business Subscription"),
        ("ent26", "ChatGPT Enterprise Subscription"),
        ("edu_plus", "ChatGPT Edu Subscription"),
        ("something_new", "ChatGPT Subscription"),
    ] {
        assert_eq!(probe::codex_plan_label(p), want, "{p}");
    }
    assert_eq!(
        probe::codex_signed_out(None),
        "Codex CLI is not authenticated. Run `codex login` and try again."
    );
}

/// Provider doctor slice 2: a signed-in Codex is asked `model/list` in the same app-server session as `account/read`
/// (T3 Code's `CodexProvider.ts`), so its row carries the models.
#[tokio::test]
async fn a_ready_codex_lists_its_models() {
    let h = Home::new("models");
    std::fs::write(h.0.join(".signed-in"), "").unwrap();
    let r = probe::codex(&fake(), &acct(&h, &[]), &std::env::temp_dir()).await;
    assert_eq!(r.status, Status::Ready);
    let ids: Vec<&str> = r.models.iter().map(|m| m.id.as_str()).collect();
    for want in ["gpt-6.1-sol", "gpt-6-luna"] {
        assert!(ids.contains(&want), "{want} in {ids:?}");
    }
}
