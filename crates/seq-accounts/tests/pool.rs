//! Several accounts of one provider (slice 24 and PLAN-account-pool): rename, sign out with the CLI's own command,
//! defaults per scope, removing an account a chat is pinned to, two accounts with the same name or email, and the opt-in
//! custom endpoint ("your own CLIProxyAPI"). Runs on Windows and Unix: the fake CLIs are called through their wrappers.
use seq_accounts::*;
use std::path::PathBuf;

fn fake(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fake-bins");
    if cfg!(windows) {
        dir.join(format!("{name}.cmd"))
    } else {
        dir.join(name)
    }
}
fn tmp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("seqa-pool-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}
fn open(tag: &str) -> (Accounts, PathBuf) {
    let d = tmp(tag);
    let s = Accounts::open(d.join("data"), d.join("home"))
        .unwrap()
        .with_store(Box::new(seq_vault::MemStore::default()));
    (s, d)
}

#[test]
fn a_second_account_of_the_same_provider_signs_in_and_out_on_its_own() {
    let (s, _d) = open("second");
    let a = s.add("claude", "Work", None, false).unwrap();
    let b = s.add("claude", "Personal", None, false).unwrap();
    std::fs::write(a.home.join(".signed-in"), "").unwrap();
    let st = |id: &str| s.status(id, Some(&fake("fake-claude"))).unwrap().state;
    assert_eq!(st(&a.id), SignInState::SignedIn);
    assert_eq!(
        st(&b.id),
        SignInState::SignedOut,
        "the second account has its own home"
    );
    // Sign out runs the CLI's own `auth logout` in that account's home only.
    assert_eq!(
        s.sign_out(&a.id, &fake("fake-claude")).unwrap().state,
        SignInState::SignedOut
    );
    assert!(!a.home.join(".signed-in").exists());
    std::fs::write(b.home.join(".signed-in"), "").unwrap();
    assert_eq!(st(&b.id), SignInState::SignedIn);
    assert_eq!(st(&a.id), SignInState::SignedOut);
    // Codex: `codex logout` with that account's CODEX_HOME.
    let c = s.add("codex", "Work", None, false).unwrap();
    std::fs::write(c.home.join(".signed-in"), "").unwrap();
    assert_eq!(
        s.sign_out(&c.id, &fake("fake-codex")).unwrap().state,
        SignInState::SignedOut
    );
    // Negative control: a provider without a sign-out command says so instead of pretending.
    let g = s.add("opencode", "Side", None, false).unwrap();
    assert!(s.sign_out(&g.id, &fake("fake-claude")).is_err());
}

#[test]
fn rename_keeps_the_id_home_and_pins() {
    let (s, _d) = open("rename");
    let a = s.add("claude", "Work", None, false).unwrap();
    s.pin_thread(7, &a.id).unwrap();
    let r = s.rename(&a.id, "  Client work ").unwrap();
    assert_eq!(
        (r.id.as_str(), r.label.as_str()),
        (a.id.as_str(), "Client work")
    );
    assert_eq!(r.home, a.home);
    assert_eq!(s.pin(7).unwrap().unwrap().account_id, a.id);
    assert!(s.rename(&a.id, "   ").is_err(), "an empty name is refused");
    assert!(s.rename("acc_nope", "X").is_err());
}

#[test]
fn two_accounts_with_the_same_name_or_email_stay_two() {
    let (s, _d) = open("same");
    let a = s.add("claude", "Work", None, false).unwrap();
    let b = s.add("claude", "Work", None, false).unwrap();
    assert_ne!(a.id, b.id);
    assert_ne!(a.home, b.home);
    for h in [&a.home, &b.home] {
        std::fs::write(h.join(".signed-in"), "").unwrap();
        std::fs::write(h.join(".fake-status.json"), r#"{"email":"ana@example.com","subscriptionType":"max","rateLimitTier":"default_claude_max_20x"}"#).unwrap();
    }
    for id in [&a.id, &b.id] {
        let st = s.status(id, Some(&fake("fake-claude"))).unwrap();
        assert_eq!(st.identity.as_deref(), Some("ana@example.com"));
    }
    let list = s.list().unwrap();
    assert_eq!(list.len(), 2);
    assert!(list
        .iter()
        .all(|x| x.identity.as_deref() == Some("ana@example.com")));
    // The person can tell them apart: same sign-in, reported once per pair.
    assert_eq!(same_sign_in(&list), vec![(a.id.clone(), b.id.clone())]);
}

#[test]
fn defaults_per_scope_are_the_persons_choice_and_the_nearest_wins() {
    let (s, _d) = open("defaults");
    let a = s.add("claude", "Work", None, false).unwrap();
    let b = s.add("claude", "Personal", None, false).unwrap();
    let c = s.add("codex", "Work", None, false).unwrap();
    let scopes = |p: &str| {
        vec![
            "project:9".to_string(),
            "workspace:2".into(),
            "global".into(),
            p.into(),
        ]
    };
    assert_eq!(s.default_for(&scopes("x")[..3], "claude").unwrap(), None);
    s.set_default("global", "claude", &a.id).unwrap();
    s.set_default("workspace:2", "claude", &b.id).unwrap();
    assert_eq!(
        s.default_for(&scopes("x")[..3], "claude").unwrap(),
        Some(b.id.clone())
    );
    assert_eq!(
        s.default_for(&["global".to_string()], "claude").unwrap(),
        Some(a.id.clone())
    );
    s.set_default("project:9", "claude", &a.id).unwrap();
    assert_eq!(
        s.default_for(&scopes("x")[..3], "claude").unwrap(),
        Some(a.id.clone())
    );
    s.clear_default("project:9", "claude").unwrap();
    assert_eq!(
        s.default_for(&scopes("x")[..3], "claude").unwrap(),
        Some(b.id.clone())
    );
    assert_eq!(s.defaults().unwrap().len(), 2);
    // Refused: an account of another provider, an unknown scope.
    assert!(s.set_default("global", "claude", &c.id).is_err());
    assert!(s.set_default("everywhere", "claude", &a.id).is_err());
    // A thread's pin is never replaced by a default.
    s.pin_thread(5, &a.id).unwrap();
    assert_eq!(s.env_for_thread(5).unwrap().unwrap().account_id, a.id);
}

#[test]
fn removing_the_account_a_chat_is_pinned_to_frees_the_chat_and_its_defaults() {
    let (s, _d) = open("remove");
    let a = s.add("claude", "Work", None, false).unwrap();
    let b = s.add("claude", "Personal", None, false).unwrap();
    s.pin_thread(11, &a.id).unwrap();
    s.set_default("global", "claude", &a.id).unwrap();
    s.login(&a.id, "claude").unwrap();
    let r = s.remove_with_pins(&a.id).unwrap();
    assert_eq!(r.unpinned, vec![11]);
    assert!(r.removed);
    assert!(s.env_for_thread(11).unwrap().is_none());
    assert_eq!(
        s.default_for(&["global".to_string()], "claude").unwrap(),
        None
    );
    // The chat can be pinned again (no stale pin left to refuse it), and the home goes with the account (T66: a later account takes the same id, a left-over login must not come back).
    assert_eq!(s.pin_thread(11, &b.id).unwrap().account_id, b.id);
    assert!(!a.home.exists());
    assert!(!s.remove(&a.id).unwrap(), "a second remove finds nothing");
}

#[test]
fn a_custom_endpoint_points_the_cli_at_the_persons_proxy_and_keeps_the_key_in_the_store() {
    let (s, _d) = open("endpoint");
    let key = "sk-proxy-0123456789";
    let e = s
        .add_endpoint(
            "claude",
            "My proxy",
            "http://127.0.0.1:8317/v1/",
            Some(key.to_string().into()),
        )
        .unwrap();
    assert_eq!(e.kind, AccountKind::Endpoint);
    assert_eq!(e.base_url.as_deref(), Some("http://127.0.0.1:8317"));
    assert!(e.has_key);
    let env = s.run_env(&e.id).unwrap().env.clone();
    let get = |k: &str| env.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone());
    assert_eq!(
        get("ANTHROPIC_BASE_URL").as_deref(),
        Some("http://127.0.0.1:8317")
    );
    assert_eq!(get("ANTHROPIC_AUTH_TOKEN").as_deref(), Some(key));
    assert_eq!(
        get("CLAUDE_CONFIG_DIR").as_deref(),
        Some(&*e.home.to_string_lossy())
    );
    // Never in what is stored or printed: the row, the JSON, the redacted env.
    let row = serde_json::to_string(&s.get(&e.id).unwrap()).unwrap();
    assert!(!row.contains(key));
    let shown = serde_json::to_string(&redacted(s.run_env(&e.id).unwrap())).unwrap();
    assert!(!shown.contains(key) && shown.contains("ANTHROPIC_AUTH_TOKEN"));
    // No sign-in for an endpoint: it is ready once added.
    assert_eq!(
        s.status(&e.id, Some(&fake("fake-claude"))).unwrap().state,
        SignInState::SignedIn
    );
    // Codex: the documented config overrides (-c), the key through env_key.
    let c = s
        .add_endpoint(
            "codex",
            "Proxy",
            "http://127.0.0.1:8317",
            Some(key.to_string().into()),
        )
        .unwrap();
    let args = s.cli_args(&c.id).unwrap();
    // #557: the override is named after the account the person sees ("Proxy"), never CLIProxyAPI.
    for want in [
        "model_provider=proxy",
        "model_providers.proxy.name=Proxy",
        "model_providers.proxy.base_url=http://127.0.0.1:8317/v1",
        "model_providers.proxy.wire_api=responses",
        "model_providers.proxy.env_key=NOVA_PROXY_KEY",
    ] {
        assert!(
            args.windows(2).any(|w| w[0] == "-c" && w[1] == want),
            "{want} in {args:?}"
        );
    }
    assert!(s
        .run_env(&c.id)
        .unwrap()
        .env
        .iter()
        .any(|(k, v)| k == "NOVA_PROXY_KEY" && v == key));
    assert!(s
        .cli_args(&s.add("codex", "Plain", None, false).unwrap().id)
        .unwrap()
        .is_empty());
    // Without a key: no auth variable at all, and no env_key for Codex.
    let n = s
        .add_endpoint("codex", "Open", "https://proxy.example.com", None)
        .unwrap();
    assert!(!s
        .cli_args(&n.id)
        .unwrap()
        .iter()
        .any(|a| a.contains("env_key")));
    // Removing the endpoint deletes its key.
    s.remove(&e.id).unwrap();
    assert!(s.endpoint_key(&e.id).is_none());
    // Refused: a provider without a base-URL setting, a URL that is not http(s), a pasted URL with spaces.
    assert!(s
        .add_endpoint("gemini", "X", "http://127.0.0.1:1", None)
        .is_err());
    assert!(s
        .add_endpoint("claude", "X", "file:///etc/passwd", None)
        .is_err());
    assert!(s.add_endpoint("claude", "X", "http://a b", None).is_err());
}

#[test]
fn the_models_url_of_a_pasted_base() {
    assert_eq!(
        models_url("http://127.0.0.1:8317"),
        "http://127.0.0.1:8317/v1/models"
    );
    assert_eq!(
        models_url("http://127.0.0.1:8317/v1/"),
        "http://127.0.0.1:8317/v1/models"
    );
}

/// #557: a named provider's endpoint account (Add provider) carries the person's name, the model its server listed
/// and the wire API it speaks into the spawn arguments; the key is in the environment, never an argument.
#[test]
fn a_provider_endpoint_carries_its_name_listed_model_and_wire_api_into_the_spawn() {
    let (s, _d) = open("provider-endpoint");
    let a = s
        .add_provider_endpoint(
            "codex",
            "OpenRouter",
            "https://openrouter.ai/api/v1",
            Some("sk-or-x".to_string().into()),
            "openai/gpt-oss-20b",
            "chat",
        )
        .unwrap();
    assert_eq!(a.kind, AccountKind::Endpoint);
    assert_eq!(a.provider_name.as_deref(), Some("OpenRouter"));
    assert_eq!(a.model.as_deref(), Some("openai/gpt-oss-20b"));
    let args = s.cli_args(&a.id).unwrap();
    for want in [
        "model_provider=openrouter",
        "model_providers.openrouter.name=OpenRouter",
        "model_providers.openrouter.base_url=https://openrouter.ai/api/v1",
        "model_providers.openrouter.wire_api=chat",
        "model_providers.openrouter.env_key=NOVA_PROXY_KEY",
        "model=openai/gpt-oss-20b",
    ] {
        assert!(
            args.windows(2).any(|w| w[0] == "-c" && w[1] == want),
            "{want} in {args:?}"
        );
    }
    assert!(!args.iter().any(|x| x.contains("sk-or-x")));
    let mut routed = args.clone();
    let index = routed.iter().position(|v| v.starts_with("model=")).unwrap();
    routed.drain(index - 1..=index);
    assert_eq!(s.cli_args_for_model(&a.id, true).unwrap(), routed);
    assert!(s
        .run_env(&a.id)
        .unwrap()
        .env
        .iter()
        .any(|(k, v)| k == "NOVA_PROXY_KEY" && v == "sk-or-x"));
    // A Claude endpoint sends its listed model with the one flag it has.
    let c = s
        .add_provider_endpoint(
            "claude",
            "Corp",
            "https://llm.corp.example",
            None,
            "claude-corp-1",
            "chat",
        )
        .unwrap();
    assert_eq!(
        s.cli_args(&c.id).unwrap(),
        ["--model".to_string(), "claude-corp-1".to_string()]
    );
}

/// Windows CI (Dec 1): a signed-in CLI whose own status took longer than the read's cap (a cold start: the runner's took
/// 3.8 s at rest) read as signed out where it keeps no login file.
#[test]
fn a_slow_status_still_reads_signed_in() {
    let (s, _d) = open("slow-status");
    let a = s.add("claude", "Work", None, false).unwrap();
    std::fs::write(a.home.join(".signed-in"), "").unwrap();
    std::fs::write(a.home.join(".fake-status-ms"), "6000").unwrap();
    let st = s.status(&a.id, Some(&fake("fake-claude"))).unwrap();
    assert_eq!(st.state, SignInState::SignedIn, "{st:?}");
}
