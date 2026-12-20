//! Model discovery against the fake CLIs in tests/fixtures/fake-bins. No real CLI, no account.
use seq_providers::models::{self, Cache, CacheEntry};
use seq_providers::AccountEnv;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn bin(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(format!("{name}{}", if cfg!(windows) { ".cmd" } else { "" }))
}

fn acct(provider: &str, env: &[(&str, &str)]) -> AccountEnv {
    AccountEnv {
        account_id: format!("acc_{provider}"),
        provider: provider.into(),
        config_dir: std::env::temp_dir(),
        env: env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    }
}

#[tokio::test]
async fn pi_models_come_from_the_rpc_inventory() {
    let list = models::discover_pi(&bin("fake-pi"), &acct("pi", &[]), &std::env::temp_dir())
        .await
        .unwrap();
    let ids: Vec<&str> = list.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["default", "fake/fake-model", "other/small"]);
    let fake = &list[1];
    assert_eq!(fake.name, "Fake Model");
    assert_eq!(fake.context, 200_000);
    assert_eq!(fake.efforts, ["minimal", "low", "medium", "high", "xhigh"]);
    assert_eq!(fake.recommended.as_deref(), Some("medium"));
    assert!(
        list[2].efforts.is_empty(),
        "a non-reasoning model offers no effort"
    );
    assert_eq!(list[0].name, "Pi default");
}

#[tokio::test]
async fn claude_models_come_from_the_initialize_response() {
    let list = models::discover_claude(
        &bin("fake-claude"),
        &acct("claude", &[]),
        &std::env::temp_dir(),
    )
    .await
    .unwrap();
    let ids: Vec<&str> = list.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(&ids[..4], ["default", "sonnet", "haiku", "opus"]);
    let d = &list[0];
    assert_eq!(
        (d.name.as_str(), d.label.as_deref()),
        ("Default", Some("Opus 5.5"))
    );
    assert_eq!(d.efforts, ["low", "medium", "high", "xhigh", "max"]);
    assert_eq!(
        d.recommended.as_deref(),
        Some("medium"),
        "5.5 line defaults to medium"
    );
    assert_eq!(d.context, 1_000_000);
    let s = list.iter().find(|m| m.id == "sonnet").unwrap();
    assert_eq!(s.name, "Sonnet 4.6");
    assert_eq!(
        s.efforts,
        ["low", "medium", "high", "max"],
        "4.6 has no xhigh"
    );
    assert_eq!(s.context, 200_000);
    let h = list.iter().find(|m| m.id == "haiku").unwrap();
    assert!(h.efforts.is_empty() && h.recommended.is_none());
    let o = list.iter().find(|m| m.id == "opus").unwrap();
    assert_eq!(
        o.desc,
        "Best for everyday, complex tasks, ~2x usage vs Sonnet"
    );
    // Aliases the list does not carry: opusplan always, [1m] only where the alias lacks the window.
    assert!(list.iter().any(|m| m.id == "opusplan"));
    assert!(list
        .iter()
        .any(|m| m.id == "sonnet[1m]" && m.context == 1_000_000));
    assert!(
        !list.iter().any(|m| m.id == "opus[1m]"),
        "Opus 5.5 already has 1M"
    );
    let fast = |id: &str| {
        let m = list.iter().find(|m| m.id == id).unwrap();
        m.speeds.iter().map(|s| s.id.as_str()).collect::<Vec<_>>() == ["fast"]
    };
    assert!(fast("default") && fast("opus"), "supportsFastMode");
    assert!(!fast("sonnet") && !fast("haiku"), "no supportsFastMode");
    for m in &list {
        for t in [&m.name, &m.desc, &m.id] {
            assert!(!t.contains('\u{b7}'), "no middle dot in {t:?}");
        }
    }
}

#[tokio::test]
async fn a_refused_or_dead_cli_is_an_error_not_an_empty_list() {
    let env = [("FAKE_MODELS_FAIL", "1")];
    let c = models::discover_claude(
        &bin("fake-claude"),
        &acct("claude", &env),
        &std::env::temp_dir(),
    )
    .await;
    assert!(c.is_err(), "claude exits before answering");
    let x = models::discover_codex(
        &bin("fake-codex"),
        &acct("codex", &env),
        &std::env::temp_dir(),
    )
    .await;
    assert!(x.is_err(), "codex answers with an RPC error");
}

#[tokio::test]
async fn codex_models_skip_hidden_and_keep_all_levels_and_follow_pages() {
    for pages in [false, true] {
        let env: Vec<(&str, &str)> = if pages {
            vec![("FAKE_MODELS_PAGES", "1")]
        } else {
            vec![]
        };
        let list = models::discover_codex(
            &bin("fake-codex"),
            &acct("codex", &env),
            &std::env::temp_dir(),
        )
        .await
        .unwrap();
        let ids: Vec<&str> = list.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            ["gpt-6.1-sol", "gpt-6-luna"],
            "hidden model skipped (pages={pages})"
        );
        let sol = &list[0];
        assert_eq!(sol.name, "GPT 6.1 Sol");
        assert_eq!(
            sol.efforts,
            // The slider follows the provider, including a sixth stop.
            ["low", "medium", "high", "xhigh", "max", "ultra"],
            "all advertised levels in provider order"
        );
        assert_eq!(
            sol.recommended.as_deref(),
            Some("low"),
            "the CLI's own default"
        );
        assert_eq!(list[1].efforts, ["low", "medium", "high"]);
        let speeds = |m: &sequence_core::providers::Model| {
            (m.speeds.iter())
                .map(|s| (s.id.clone(), s.name.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(speeds(sol), [("priority".into(), "Fast".into())]);
        assert_eq!(speeds(&list[1]), [], "a model with no tiers offers none");
    }
}

#[tokio::test]
async fn acp_models_come_from_session_new_when_advertised() {
    let on = [("FAKE_ACP_MODELS", "1")];
    let list = models::discover_acp(
        &bin("fake-acp"),
        &[],
        &acct("gemini", &on),
        &std::env::temp_dir(),
    )
    .await
    .unwrap();
    assert_eq!(
        list.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
        ["fast-1", "deep-2"]
    );
    assert_eq!(list[1].desc, "Slow, thorough");
    let off = models::discover_acp(
        &bin("fake-acp"),
        &[],
        &acct("gemini", &[]),
        &std::env::temp_dir(),
    )
    .await;
    assert!(
        off.is_err(),
        "an agent that advertises no models keeps the static list"
    );
}

/// An agent that publishes its model and thought-level choices as ACP `configOptions` (the way
/// Devin does, where `models` is absent) fills the same pickers: each select option is a model, the
/// thought-level's values are the efforts and its current value the recommended one.
#[tokio::test]
async fn acp_config_options_become_models_and_thought_levels() {
    let on = [("FAKE_ACP_CONFIG", "1")];
    let list = models::discover_acp(
        &bin("fake-acp"),
        &[],
        &acct("opencode", &on),
        &std::env::temp_dir(),
    )
    .await
    .unwrap();
    let ids: Vec<&str> = list.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["swe-fast", "swe-max"]);
    assert_eq!(list[1].name, "SWE Max");
    assert_eq!(list[1].desc, "Deep, pricey");
    for m in &list {
        assert_eq!(m.efforts, ["low", "medium", "high"], "{}", m.id);
        assert_eq!(m.recommended.as_deref(), Some("medium"), "{}", m.id);
    }
    for m in &list {
        for t in [&m.name, &m.desc, &m.id] {
            assert!(!t.contains('\u{b7}'), "no middle dot in {t:?}");
        }
    }
}

#[test]
fn cache_is_keyed_by_cli_version_and_age_and_merges_over_the_registry() {
    let dir = std::env::temp_dir().join(format!("seq-mc-{}", std::process::id()));
    let path = models::cache_path(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        Cache::load(&path),
        Cache::default(),
        "no file is an empty cache"
    );
    let m = |id: &str| sequence_core::providers::Model {
        id: id.into(),
        name: id.into(),
        desc: String::new(),
        context: 1,
        efforts: vec![],
        recommended: None,
        label: None,
        speeds: vec![],
    };
    let mut c = Cache::default();
    c.providers.insert(
        "claude".into(),
        CacheEntry {
            at_ms: 1_000,
            version: Some("2.1.0".into()),
            models: vec![m("opus")],
        },
    );
    c.save(&path).unwrap();
    let c = Cache::load(&path);
    assert!(c.fresh("claude", Some("2.1.0"), 2_000).is_some());
    assert!(
        c.fresh("claude", Some("2.2.0"), 2_000).is_none(),
        "a CLI update refreshes the list"
    );
    assert!(
        c.fresh("claude", Some("2.1.0"), 1_000 + models::CACHE_TTL_MS)
            .is_none(),
        "old entries expire"
    );
    assert!(c.fresh("codex", Some("2.1.0"), 2_000).is_none());
    std::fs::write(&path, b"{ not json").unwrap();
    assert_eq!(
        Cache::load(&path),
        Cache::default(),
        "a corrupt file is ignored, not fatal"
    );
    let mut versions = BTreeMap::new();
    versions.insert("claude".to_string(), "2.1.0".to_string());
    let mut c = Cache::default();
    c.providers.insert(
        "claude".into(),
        CacheEntry {
            at_ms: 1,
            version: Some("2.1.0".into()),
            models: vec![m("opus")],
        },
    );
    let reg = models::merged(sequence_core::providers::registry(), &c, &versions);
    let claude = reg.provider("claude").unwrap();
    assert_eq!(
        (claude.source.as_str(), claude.version.as_deref()),
        ("cli", Some("2.1.0"))
    );
    assert_eq!(claude.models.len(), 1);
    let codex = reg.provider("codex").unwrap();
    assert_eq!(
        codex.source, "static",
        "no cache entry keeps the static list"
    );
    assert!(codex.version.is_none() && codex.models.len() > 1);
    let _ = std::fs::remove_dir_all(&dir);
}
