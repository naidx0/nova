// Uses Unix fake bins and permissions; Windows coverage is the lib build.
#![cfg(unix)]
use seq_accounts::*;
use std::path::PathBuf;

fn bins() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fake-bins")
}
fn tmp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "seqa-{tag}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn two_accounts_per_provider_get_isolated_homes_and_env() {
    let d = tmp("iso");
    let s = Accounts::open(d.join("data"), d.join("home")).unwrap();
    let a = s.add("claude", "Work", None, false).unwrap();
    let b = s.add("claude", "Personal", None, false).unwrap();
    let c = s.add("codex", "Work", None, false).unwrap();
    assert_ne!(a.home, b.home);
    assert!(a.home.is_dir() && b.home.is_dir());
    assert_eq!(
        s.run_env(&a.id).unwrap().env,
        vec![(
            "CLAUDE_CONFIG_DIR".to_string(),
            a.home.to_string_lossy().to_string()
        )]
    );
    assert_eq!(s.run_env(&c.id).unwrap().env[0].0, "CODEX_HOME");
    assert_eq!(s.list().unwrap().len(), 3);
    let dup = s.add("claude", "Work", None, false).unwrap();
    assert_eq!(dup.id, "acc_claude_work_2");
}

#[test]
fn grok_accounts_get_isolated_homes_and_env() {
    let d = tmp("grok");
    let s = Accounts::open(d.join("data"), d.join("home")).unwrap();
    let a = s.add("grok", "Work", None, false).unwrap();
    let b = s.add("grok", "Personal", None, false).unwrap();
    assert_ne!(a.home, b.home);
    assert!(a.home.is_dir() && b.home.is_dir());

    // Grok selects its home with GROK_HOME, so it needs no isolated HOME.
    for account in [&a, &b] {
        let env = s.run_env(&account.id).unwrap().env.clone();
        assert_eq!(
            env,
            vec![(
                "GROK_HOME".to_string(),
                account.home.to_string_lossy().to_string()
            )]
        );
    }
}

#[test]
fn import_default_points_at_cli_home_without_copying() {
    let d = tmp("imp");
    let s = Accounts::open(d.join("data"), d.join("home")).unwrap();
    let a = s.add("codex", "Default", None, true).unwrap();
    assert_eq!(a.home, d.join("home/.codex"));
    assert!(!a.home.exists(), "import does not create or copy anything");
}

#[test]
fn opencode_gets_isolated_home_with_git_config_restored() {
    let d = tmp("oc");
    let s = Accounts::open(d.join("data"), d.join("home")).unwrap();
    let a = s.add("opencode", "Side", None, false).unwrap();
    let env = s.run_env(&a.id).unwrap().env.clone();
    assert!(env.iter().any(|(k, _)| k == "HOME"));
    assert!(env
        .iter()
        .any(|(k, v)| k == "GIT_CONFIG_GLOBAL" && v.ends_with("home/.gitconfig")));
}

#[test]
fn status_uses_cli_command_then_file_existence() {
    let d = tmp("st");
    let s = Accounts::open(d.join("data"), d.join("home")).unwrap();
    let a = s.add("claude", "Work", None, false).unwrap();
    let st = s.status(&a.id, Some(&bins().join("fake-claude"))).unwrap();
    assert_eq!(
        (st.state, st.method),
        (SignInState::SignedOut, StatusMethod::CliStatus)
    );
    std::fs::write(a.home.join(".signed-in"), "").unwrap();
    let st = s.status(&a.id, Some(&bins().join("fake-claude"))).unwrap();
    assert_eq!(
        (st.state, st.method),
        (SignInState::SignedIn, StatusMethod::CliStatus)
    );

    // No CLI available: fall back to marker existence. The file content is junk on purpose;
    // a reader would have to parse it, existence does not.
    let c = s.add("codex", "Work", None, false).unwrap();
    assert_eq!(s.status(&c.id, None).unwrap().state, SignInState::SignedOut);
    std::fs::write(c.home.join("auth.json"), "not json, never read").unwrap();
    let st = s
        .status(&c.id, Some(std::path::Path::new("/nonexistent/codex")))
        .unwrap();
    assert_eq!(
        (st.state, st.method),
        (SignInState::SignedIn, StatusMethod::FileExists)
    );
    assert!(!st.detail.contains("never read"));
}

#[test]
fn threads_stay_pinned_and_only_switch_manually() {
    let d = tmp("pin");
    let s = Accounts::open(d.join("data"), d.join("home")).unwrap();
    let a = s.add("claude", "A", None, false).unwrap();
    let b = s.add("claude", "B", None, false).unwrap();
    s.pin_thread(7, &a.id).unwrap();
    assert!(
        matches!(s.pin_thread(7, &b.id), Err(Error::AlreadyPinned(7, _))),
        "re-pinning is not a switch"
    );
    assert_eq!(
        s.env_for_thread(7).unwrap().unwrap().account_id,
        a.id,
        "the next run uses the pinned account"
    );
    s.switch_thread(7, &b.id).unwrap();
    assert_eq!(s.env_for_thread(7).unwrap().unwrap().account_id, b.id);
    assert!(s.env_for_thread(8).unwrap().is_none());
}

#[test]
fn login_is_the_cli_flow() {
    let d = tmp("login");
    let s = Accounts::open(d.join("data"), d.join("home")).unwrap();
    let a = s.add("codex", "W", None, false).unwrap();
    match s.login(&a.id, "codex").unwrap() {
        LoginFlow::Pty { argv, env } => {
            assert_eq!(argv, ["codex", "login"]);
            assert_eq!(env[0].0, "CODEX_HOME");
        }
    }
}

#[test]
fn grok_accounts_use_distinct_grok_homes_and_login_argv() {
    assert!(PROVIDERS.contains(&"grok"));
    let d = tmp("grok-accounts");
    let s = Accounts::open(d.join("data"), d.join("home")).unwrap();
    let a = s.add("grok", "Work", None, false).unwrap();
    let b = s.add("grok", "Personal", None, false).unwrap();
    assert_ne!(a.home, b.home);
    assert_eq!(
        s.run_env(&a.id).unwrap().env,
        vec![("GROK_HOME".into(), a.home.display().to_string())]
    );
    assert_eq!(
        s.run_env(&b.id).unwrap().env,
        vec![("GROK_HOME".into(), b.home.display().to_string())]
    );
    let log = d.join("grok-login.log");
    match s.login(&a.id, "grok").unwrap() {
        LoginFlow::Pty { argv, env } => {
            assert_eq!(argv, ["grok", "login"]);
            assert_eq!(env, s.run_env(&a.id).unwrap().env);
            let mut command = std::process::Command::new(bins().join("grok"));
            sequence_core::process::hide_console(&mut command);
            let output = command
                .args(&argv[1..])
                .envs(env.iter().map(|(k, v)| (k, v)))
                .env("GROK_FAKE_LOG", &log)
                .output()
                .unwrap();
            assert!(output.status.success());
            assert_eq!(
                std::fs::read_to_string(log).unwrap(),
                format!("GROK_HOME={}\nlogin\n", a.home.display())
            );
        }
    }
}

#[test]
fn grok_status_fails_closed_without_a_documented_status_command() {
    let d = tmp("grok-status");
    let s = Accounts::open(d.join("data"), d.join("home")).unwrap();
    let a = s.add("grok", "Work", None, false).unwrap();
    std::fs::write(a.home.join("auth.json"), "must not be read").unwrap();
    let fake = bins().join("grok");
    let env = s.run_env(&a.id).unwrap().env.clone();
    let st = s.status(&a.id, Some(&fake)).unwrap();
    assert_eq!(
        (st.state, st.method),
        (SignInState::Unknown, StatusMethod::None)
    );
    assert_eq!(
        env,
        vec![("GROK_HOME".into(), a.home.display().to_string())]
    );
    assert!(
        !a.home.join(".fake-called").exists(),
        "the CLI has no supported status operation"
    );
    assert!(!st.detail.contains("must not be read"));
}

#[test]
fn removing_an_account_takes_its_config_dir() {
    let d = tmp("rm");
    let s = Accounts::open(d.join("data"), d.join("home")).unwrap();
    let a = s.add("claude", "Gone", None, false).unwrap();
    assert!(s.remove(&a.id).unwrap());
    // The home goes with the account (remove_with_pins): a later account with the same id would
    // otherwise start on a stale login. An imported home, the CLI's own, is never touched.
    assert!(!a.home.exists());
}

fn claude_fake() -> PathBuf {
    bins().join("fake-claude")
}

#[test]
fn claude_status_reports_identity_and_plan_and_caches_them_on_the_account() {
    let d = tmp("plan");
    let s = Accounts::open(d.join("data"), d.join("home")).unwrap();
    let a = s.add("claude", "Work", None, false).unwrap();
    std::fs::write(a.home.join(".signed-in"), "").unwrap();
    std::fs::write(
        a.home.join(".fake-status.json"),
        r#"{"email":"ana@example.com","orgName":"Acme","subscriptionType":"max","rateLimitTier":"default_claude_max_20x"}"#,
    )
    .unwrap();
    let st = s.status(&a.id, Some(&claude_fake())).unwrap();
    assert_eq!(st.state, SignInState::SignedIn);
    assert_eq!(st.identity.as_deref(), Some("ana@example.com"));
    let p = st.plan.clone().unwrap();
    assert_eq!(
        (p.name.as_str(), p.raw.as_str()),
        ("Max 20x", "max/default_claude_max_20x")
    );
    assert_eq!(p.source, PlanSource::CliStatus);
    let row = s.get(&a.id).unwrap();
    assert_eq!(row.identity.as_deref(), Some("ana@example.com"));
    assert_eq!(row.plan.as_deref(), Some("Max 20x"));
    let j = serde_json::to_value(&st).unwrap();
    assert_eq!(j["plan"]["source"], "cli_status");
}

#[test]
fn claude_plan_names() {
    let f = |v: serde_json::Value| claude_status_info(&v).1.map(|p| p.name);
    use serde_json::json;
    assert_eq!(
        f(json!({"subscriptionType":"pro"})).as_deref(),
        Some("Claude Pro")
    );
    assert_eq!(
        f(json!({"subscriptionType":"max","rateLimitTier":"default_claude_max_5x"})).as_deref(),
        Some("Max 5x")
    );
    assert_eq!(f(json!({"subscriptionType":"max"})).as_deref(), Some("Max"));
    assert_eq!(
        f(json!({"authMethod":"api_key"})).as_deref(),
        Some("API key")
    );
    assert_eq!(f(json!({"loggedIn":true})), None);
}

#[test]
fn codex_plan_comes_from_app_server_account_read() {
    let d = tmp("cxplan");
    let s = Accounts::open(d.join("data"), d.join("home")).unwrap();
    let a = s.add("codex", "Work", None, false).unwrap();
    std::fs::write(a.home.join(".signed-in"), "").unwrap();
    std::fs::write(a.home.join(".fake-plan"), "plus").unwrap();
    let st = s.status(&a.id, Some(&bins().join("fake-codex"))).unwrap();
    assert_eq!(st.state, SignInState::SignedIn);
    assert_eq!(st.identity.as_deref(), Some("dev@example.com"));
    assert_eq!(st.plan.unwrap().name, "ChatGPT Plus");
    let f = |v| codex_account_info(&v).1.map(|p| p.name);
    assert_eq!(
        f(serde_json::json!({"account":{"type":"chatgpt","planType":"pro"}})).as_deref(),
        Some("ChatGPT Pro")
    );
    assert_eq!(
        f(serde_json::json!({"account":{"type":"apiKey"}})).as_deref(),
        Some("API key")
    );
    assert_eq!(f(serde_json::json!({"account":null})), None);
}

#[test]
fn expired_when_cli_says_signed_out_but_a_login_is_stored() {
    let d = tmp("exp");
    let s = Accounts::open(d.join("data"), d.join("home")).unwrap();
    let a = s.add("claude", "Work", None, false).unwrap();
    // Marker exists but unreadable: status must only test existence.
    let marker = a.home.join(".credentials.json");
    std::fs::write(&marker, "").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&marker, std::fs::Permissions::from_mode(0o000)).unwrap();
    let st = s.status(&a.id, Some(&claude_fake())).unwrap();
    assert_eq!(st.state, SignInState::Expired);
    let since = st.since.unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));
    let again = s.status(&a.id, Some(&claude_fake())).unwrap();
    assert_eq!(
        again.since,
        Some(since),
        "since is the first time it was seen expired"
    );
    assert_eq!(serde_json::to_value(&again).unwrap()["state"], "expired");
    // Signing in again clears it.
    std::fs::write(a.home.join(".signed-in"), "").unwrap();
    let ok = s.status(&a.id, Some(&claude_fake())).unwrap();
    assert_eq!((ok.state, ok.since), (SignInState::SignedIn, None));
    std::fs::set_permissions(&marker, std::fs::Permissions::from_mode(0o600)).unwrap();
}

#[test]
fn expired_when_cli_output_says_expired() {
    let d = tmp("exp2");
    let s = Accounts::open(d.join("data"), d.join("home")).unwrap();
    let a = s.add("claude", "Work", None, false).unwrap();
    std::fs::write(a.home.join(".fake-expired"), "").unwrap();
    assert_eq!(
        s.status(&a.id, Some(&claude_fake())).unwrap().state,
        SignInState::Expired
    );
}

#[test]
fn login_marks_signing_in_until_signed_in_or_cancelled() {
    let d = tmp("signing");
    let s = Accounts::open(d.join("data"), d.join("home")).unwrap();
    let a = s.add("claude", "Work", None, false).unwrap();
    let f = s.login(&a.id, "claude").unwrap();
    assert_eq!(
        serde_json::to_value(&f).unwrap()["argv"],
        serde_json::json!(["claude", "auth", "login"])
    );
    let st = s.status(&a.id, Some(&claude_fake())).unwrap();
    assert_eq!(st.state, SignInState::SigningIn);
    assert!(st.since.is_some());
    let c = s.login_cancel(&a.id, Some(&claude_fake())).unwrap();
    assert_eq!(c.state, SignInState::SignedOut);
    s.login(&a.id, "claude").unwrap();
    std::fs::write(a.home.join(".signed-in"), "").unwrap();
    assert_eq!(
        s.status(&a.id, Some(&claude_fake())).unwrap().state,
        SignInState::SignedIn
    );
    std::fs::remove_file(a.home.join(".signed-in")).unwrap();
    assert_eq!(
        s.status(&a.id, Some(&claude_fake())).unwrap().state,
        SignInState::SignedOut,
        "a finished login does not stay signing_in"
    );
}

#[test]
fn detect_lists_searched_dirs_and_existence_checks_only() {
    let d = tmp("detect");
    let home = d.join("home");
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    std::fs::write(home.join(".claude/.credentials.json"), "").unwrap();
    let s = Accounts::open(d.join("data"), &home).unwrap();
    let r = s.detect();
    assert!(r.searched.contains(&home.join(".codex")));
    assert!(r
        .checked_paths
        .contains(&home.join(".claude/.credentials.json")));
    assert_eq!(r.found.len(), 1);
    assert!(r.found[0].has_login);
    assert_eq!(r.api_keys.len(), 2);
}

#[test]
fn accounts_db_from_v1_gains_identity_and_plan_columns() {
    let d = tmp("migrate");
    let data = d.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let o = v1_accounts_db(&data);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let s = Accounts::open(&data, d.join("home")).unwrap();
    let v = s.list().unwrap();
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].identity, None);
}

/// Writes a v1 accounts.db (no identity/plan columns) with Python's sqlite3, outside our code path.
fn v1_accounts_db(data: &std::path::Path) -> std::process::Output {
    let mut c = std::process::Command::new("python3");
    sequence_core::process::hide_console(&mut c);
    c.arg("-c")
        .arg(format!(
            "import sqlite3; c=sqlite3.connect('{}'); c.execute('CREATE TABLE accounts(id TEXT PRIMARY KEY, provider TEXT NOT NULL, label TEXT NOT NULL, color TEXT NOT NULL, home TEXT NOT NULL, imported INTEGER NOT NULL, created_at INTEGER NOT NULL)'); c.execute(\"INSERT INTO accounts VALUES('acc_claude_x','claude','X','#fff','/tmp/x',0,1)\"); c.commit()",
            data.join("accounts.db").display()
        ))
        .output()
        .unwrap()
}
