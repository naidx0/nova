//! Settings > Providers: every connected account per provider (CLI sign-in, API key, proxy), one default, the narrower
//! overrides, and a key account's key reaching only the spawn's environment. Fake CLIs and an in-memory store only.
use seq_accounts::*;
use sequence_core::accounts::ConnectedAs;
use std::path::PathBuf;

fn fake(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fake-bins");
    if cfg!(windows) {
        dir.join(format!("{name}.cmd"))
    } else {
        dir.join(name)
    }
}

fn open(tag: &str) -> Accounts {
    let d = std::env::temp_dir().join(format!("seqa-byprov-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    Accounts::open(d.join("data"), d.join("home"))
        .unwrap()
        .with_store(Box::new(seq_vault::MemStore::default()))
}

#[test]
fn every_account_lists_under_its_provider_with_how_it_connected_and_one_default() {
    let s = open("list");
    let work = s.add("claude", "Work", None, false).unwrap();
    let key = s
        .add_key("claude", "Team key", "sk-ant-test-0123".to_string().into())
        .unwrap();
    let proxy = s
        .add_endpoint("claude", "My proxy", "http://127.0.0.1:8317", None)
        .unwrap();
    let codex = s.add("codex", "Personal", None, false).unwrap();
    // The CLI's own status names the plan: the fake signs in in the account's home.
    std::fs::write(work.home.join(".signed-in"), "").unwrap();
    s.status(&work.id, Some(&fake("fake-claude"))).unwrap();
    s.set_default("global", "claude", &key.id).unwrap();
    s.set_default("project:p1", "claude", &proxy.id).unwrap();
    s.set_default("pilot:researcher", "claude", &work.id)
        .unwrap();

    let all = s.by_provider().unwrap();
    assert_eq!(
        all.iter().map(|p| p.provider.as_str()).collect::<Vec<_>>(),
        ["claude", "codex"]
    );
    let claude = &all[0];
    let how: Vec<(&str, ConnectedAs, bool)> = claude
        .accounts
        .iter()
        .map(|a| (a.name.as_str(), a.connected_as, a.is_default))
        .collect();
    assert_eq!(
        how,
        [
            ("Work", ConnectedAs::CliSignIn, false),
            ("Team key", ConnectedAs::ApiKey, true),
            ("My proxy", ConnectedAs::Proxy, false),
        ]
    );
    let scopes: Vec<&str> = claude.overrides.iter().map(|o| o.scope.as_str()).collect();
    assert_eq!(scopes, ["pilot:researcher", "project:p1"]);
    assert_eq!(all[1].accounts[0].id, codex.id);
    assert!(
        all[1].accounts[0].is_default,
        "the only account is the default"
    );

    // Removing the default leaves the next account as the one a new chat runs on.
    assert!(s.remove(&key.id).unwrap());
    let claude = s.by_provider().unwrap().remove(0);
    assert_eq!(claude.accounts.len(), 2);
    assert!(claude.accounts[0].is_default);
    let replacement = s
        .add_key("claude", "Team key", String::from("fixture").into())
        .unwrap();
    assert_ne!(replacement.id, key.id);
    // A scope that is none of the four is refused.
    assert!(s.set_default("team:x", "claude", &work.id).is_err());
}

#[test]
fn providers_and_accounts_keep_the_order_they_were_added() {
    let s = open("created-order");
    s.add("codex", "First added", None, false).unwrap();
    s.add("claude", "Second added", None, false).unwrap();
    s.add("claude", "Third added", None, false).unwrap();
    let all = s.by_provider().unwrap();
    assert_eq!(
        all.iter().map(|p| p.provider.as_str()).collect::<Vec<_>>(),
        ["codex", "claude"],
        "a new thread starts on the provider added first"
    );
    let claude = &all[1];
    assert_eq!(
        claude
            .accounts
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>(),
        ["Second added", "Third added"]
    );
    let row = serde_json::to_value(&all[0].accounts[0]).unwrap();
    assert!(
        row["created_at"].as_i64().unwrap_or(0) > 0,
        "the row exposes when the account was added: {row}"
    );
}

#[test]
fn accounts_from_before_created_at_get_their_insertion_order() {
    let root = std::env::temp_dir().join(format!("seqa-created-migrate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let data = root.join("data");
    std::fs::create_dir_all(&data).unwrap();
    {
        let db = rusqlite::Connection::open(data.join("accounts.db")).unwrap();
        db.execute_batch(
            "CREATE TABLE accounts(id TEXT PRIMARY KEY, provider TEXT NOT NULL, label TEXT NOT NULL,
             color TEXT NOT NULL, home TEXT NOT NULL, imported INTEGER NOT NULL);
             INSERT INTO accounts VALUES('acc_codex_first','codex','First added','#1','/tmp/a',0);
             INSERT INTO accounts VALUES('acc_claude_second','claude','Second added','#2','/tmp/b',0);",
        )
        .unwrap();
    }
    // Older versions forgot removed ids. Only the usage ledger remembers this one.
    rusqlite::Connection::open(data.join("usage.db"))
        .unwrap()
        .execute_batch(
            "CREATE TABLE usage_events(account_id TEXT);
         INSERT INTO usage_events VALUES('acc_claude_work'),('acc_claude_second');",
        )
        .unwrap();
    let s = Accounts::open(&data, root.join("home"))
        .unwrap()
        .with_store(Box::new(seq_vault::MemStore::default()));
    let all = s.by_provider().unwrap();
    assert_eq!(
        all.iter().map(|p| p.provider.as_str()).collect::<Vec<_>>(),
        ["codex", "claude"],
        "existing rows keep the order they were inserted in"
    );
    assert!(all[0].accounts[0].created_at < all[1].accounts[0].created_at);
    drop(s);
    let again = Accounts::open(&data, root.join("home")).unwrap();
    assert_eq!(
        again
            .by_provider()
            .unwrap()
            .iter()
            .map(|p| p.provider.as_str())
            .collect::<Vec<_>>(),
        ["codex", "claude"],
        "and the migrated order is stable across opens"
    );
    assert_eq!(
        again.get("acc_claude_second").unwrap().label,
        "Second added"
    );
    let new = again.add("claude", "Work", None, false).unwrap();
    assert_ne!(new.id, "acc_claude_work");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_key_account_hands_its_key_only_to_the_spawn_and_masks_it_in_output() {
    let s = open("key");
    let k = "sk-ant-test-key-42";
    let a = s.add_key("claude", "Key", k.to_string().into()).unwrap();
    assert_eq!(a.kind, AccountKind::Key);
    assert!(a.has_key && a.is_paid());
    let env = s.run_env(&a.id).unwrap();
    assert!(env
        .env
        .iter()
        .any(|(n, v)| n == "ANTHROPIC_API_KEY" && v == k));
    let shown = serde_json::to_string(&redacted(env)).unwrap();
    assert!(!shown.contains(k), "{shown}");
    assert_eq!(
        s.status(&a.id, None).unwrap().state,
        SignInState::SignedIn,
        "a key is ready once added"
    );
    // Codex takes the key through its documented provider override, never by writing its config.
    let c = s
        .add_key("codex", "OpenAI key", "sk-test-openai".to_string().into())
        .unwrap();
    let args = s.cli_args(&c.id).unwrap().join(" ");
    assert!(
        args.contains("model_providers.openai_key.base_url=https://api.openai.com/v1"),
        "{args}"
    );
    assert!(args.contains("env_key=NOVA_PROXY_KEY"), "{args}");
    assert!(s.add_key("cursor", "x", "k".to_string().into()).is_err());
    assert!(s
        .add_key("claude", "Empty", "  ".to_string().into())
        .is_err());
}

#[test]
fn a_custom_provider_round_trips_through_add_list_and_remove_with_its_name_base_url_and_key() {
    let s = open("custom");
    let preset = CUSTOM_PRESETS
        .iter()
        .find(|p| p.name == "OpenRouter")
        .unwrap();
    assert_eq!(preset.base_url, "https://openrouter.ai/api/v1");
    let a = s
        .add_custom(
            preset.name,
            &format!("{}/", preset.base_url),
            "Work",
            Some("sk-or-test".to_string().into()),
        )
        .unwrap();
    assert_eq!(a.provider, "custom_openrouter");
    assert_eq!(a.kind, AccountKind::Custom);
    assert!(a.has_key && a.is_paid());
    assert_eq!(a.connected_as(), ConnectedAs::ApiKey);
    assert_eq!(
        s.endpoint_key(&a.id).as_ref().map(|k| k.expose()),
        Some("sk-or-test")
    );
    // A local server wants no key; `add` takes a custom provider straight.
    let o = s
        .add(
            Provider::custom("Ollama", "http://localhost:11434/v1"),
            "Local",
            None,
            false,
        )
        .unwrap();
    assert!(!o.has_key);
    let listed = s.list().unwrap();
    let got = listed.iter().find(|x| x.id == a.id).unwrap();
    assert_eq!(
        got.custom(),
        Some(Provider::Custom {
            id: "custom_openrouter".into(),
            name: "OpenRouter".into(),
            base_url: "https://openrouter.ai/api/v1".into(),
        })
    );
    assert_eq!(
        listed
            .iter()
            .find(|x| x.id == o.id)
            .unwrap()
            .provider_name
            .as_deref(),
        Some("Ollama")
    );
    assert!(s.remove(&a.id).unwrap());
    assert_eq!(
        s.endpoint_key(&a.id),
        None,
        "the key leaves the credential store"
    );
    assert!(s.list().unwrap().iter().all(|x| x.id != a.id));
    // Built-in providers are as they were.
    assert!(s.add("claude", "Work", None, false).is_ok());
    assert!(matches!(
        s.add("nope", "x", None, false),
        Err(Error::Provider(_))
    ));
}

#[test]
fn a_custom_provider_without_a_name_or_with_a_bad_base_url_is_refused_in_one_line() {
    let s = open("custom-bad");
    for (name, url, why) in [
        (
            "Mine",
            "ftp://example.com/v1",
            "the base URL must start with http:// or https://",
        ),
        (
            "Mine",
            "localhost:1234/v1",
            "the base URL must start with http:// or https://",
        ),
        ("Mine", "https://", "the base URL needs a host"),
        (
            "Mine",
            "https://exa mple.com",
            "the base URL has a space or a character a URL cannot hold",
        ),
        ("  ", "https://example.com/v1", "the provider needs a name"),
    ] {
        let err = s
            .add_custom(name, url, "x", Some("k".to_string().into()))
            .unwrap_err()
            .to_string();
        assert_eq!(err, why, "{name} {url}");
        assert!(!err.contains('\n'));
    }
    assert!(s.list().unwrap().is_empty(), "nothing half-made is left");
}

#[test]
fn removing_an_account_takes_its_home_so_the_next_one_starts_signed_out() {
    let s = open("remove-home");
    let a = s.add("claude", "Account 1", None, false).unwrap();
    std::fs::write(a.home.join(".signed-in"), "").unwrap();
    s.remove_with_pins(&a.id).unwrap();
    assert!(!a.home.exists(), "the home of a removed account is gone");
    let again = s.add("claude", "Account 1", None, false).unwrap();
    // The account id also owns usage history, so the replacement needs its own id and home.
    assert_ne!(again.id, a.id);
    assert_ne!(again.home, a.home);
    assert!(
        !again.home.join(".signed-in").exists(),
        "and with no login left in it"
    );
}

/// How a key of type `K` prints: bare, in an `Option` and in a tuple, with `{:?}` and `{:#?}`.
fn printed<K: From<String> + std::fmt::Debug>(key: &str) -> String {
    let k = || K::from(key.to_string());
    format!(
        "{:?} {:#?} {:?} {:#?} {:?} {:#?}",
        k(),
        k(),
        Some(k()),
        Some(k()),
        (1, k()),
        (1, Some(k()))
    )
}

type Added = seq_accounts::Result<Account>;

/// [`printed`] for the key type each add function takes, read off the function itself.
fn printed_key_of<K: From<String> + std::fmt::Debug>(
    _: fn(&Accounts, &str, &str, K) -> Added,
    key: &str,
) -> String {
    printed::<K>(key)
}

fn printed_key_of_4<K: From<String> + std::fmt::Debug>(
    _: fn(&Accounts, &str, &str, &str, Option<K>) -> Added,
    key: &str,
) -> String {
    printed::<K>(key)
}

fn printed_key_of_6<K: From<String> + std::fmt::Debug>(
    _: fn(&Accounts, &str, &str, &str, Option<K>, &str, &str) -> Added,
    key: &str,
) -> String {
    printed::<K>(key)
}

/// #959: the key an add function is handed, and the key `endpoint_key` hands back, never print: no 4-character piece
/// of it under `{:?}` or `{:#?}`, bare, in an `Option` or in a tuple.
#[test]
fn a_key_argument_and_a_key_handed_back_never_print() {
    const KEY: &str = "sk-test-FAKE-959-QZXJWVQK";
    let s = open("never-prints");
    let a = s
        .add_endpoint(
            "claude",
            "Proxy",
            "http://127.0.0.1:8317",
            Some(KEY.to_string().into()),
        )
        .unwrap();
    let back = s.endpoint_key(&a.id);
    assert!(back.is_some(), "the store has the key");
    let shown = [
        (
            "add_endpoint",
            printed_key_of_4(Accounts::add_endpoint, KEY),
        ),
        (
            "add_provider_endpoint",
            printed_key_of_6(Accounts::add_provider_endpoint, KEY),
        ),
        ("add_custom", printed_key_of_4(Accounts::add_custom, KEY)),
        ("add_key", printed_key_of(Accounts::add_key, KEY)),
        (
            "endpoint_key",
            format!("{back:?} {back:#?} {:?} {:#?}", (1, &back), (1, &back)),
        ),
    ];
    for (what, shown) in shown {
        let leaked: Vec<&str> = (0..KEY.len() - 3)
            .map(|i| &KEY[i..i + 4])
            .filter(|piece| shown.contains(piece))
            .collect();
        assert!(leaked.is_empty(), "{what}: {shown} carries {leaked:?}");
        assert!(shown.contains("<redacted>"), "{what}: {shown}");
    }
}

/// #948, #959: a pasted key is owned as the wiping, never-printing `Key` into `add_key` (so its buffer is wiped on
/// drop, on every return), and the key still reaches the credential store whole.
#[test]
fn a_pasted_key_is_owned_as_zeroizing_and_reads_back() {
    let add_key: fn(&Accounts, &str, &str, Key) -> _ = Accounts::add_key;
    let s = open("zeroizing");
    let a = add_key(
        &s,
        "claude",
        "Key",
        "  sk-test-FAKE-948  ".to_string().into(),
    )
    .unwrap();
    assert_eq!(a.kind, AccountKind::Key);
    assert_eq!(
        s.endpoint_key(&a.id).as_ref().map(|k| k.expose()),
        Some("sk-test-FAKE-948")
    );
}

/// #959: a proxy's and a custom provider's key are owned as `Key` too (wiped on drop, on every return; a `Zeroizing`
/// buffer becomes one without a copy), and still reach the credential store whole.
#[test]
fn endpoint_and_custom_keys_are_owned_as_zeroizing_and_read_back() {
    type K = Option<Key>;
    let add_endpoint: fn(&Accounts, &str, &str, &str, K) -> _ = Accounts::add_endpoint;
    let add_provider_endpoint: fn(&Accounts, &str, &str, &str, K, &str, &str) -> _ =
        Accounts::add_provider_endpoint;
    let add_custom: fn(&Accounts, &str, &str, &str, K) -> _ = Accounts::add_custom;
    let key = || {
        Some(Key::from(Zeroizing::new(
            "  sk-test-FAKE-959  ".to_string(),
        )))
    };
    let s = open("zeroizing-endpoint");
    let url = "https://llm.example/v1";
    let added = [
        add_endpoint(&s, "claude", "Proxy", "http://127.0.0.1:8317", key()).unwrap(),
        add_provider_endpoint(&s, "codex", "Mine", url, key(), "m-1", "chat").unwrap(),
        add_custom(&s, "Other", url, "Work", key()).unwrap(),
    ];
    for a in added {
        assert_eq!(
            s.endpoint_key(&a.id).as_ref().map(|k| k.expose()),
            Some("sk-test-FAKE-959")
        );
    }
}

/// 1034: each row carries the sign-in the CLI's status last reported, so its dot is not always green. A key account is
/// always ready; a CLI account never checked and with no stored login reads signed out.
#[test]
fn each_row_carries_the_sign_in_its_cli_last_reported() {
    use sequence_core::accounts::SignIn;
    let s = open("signin");
    let work = s.add("claude", "Work", None, false).unwrap();
    let old = s.add("claude", "Old", None, false).unwrap();
    s.add("claude", "Fresh", None, false).unwrap();
    let out = s.add("claude", "Out", None, false).unwrap();
    s.add_key("claude", "Team key", "sk-ant-test-0123".to_string().into())
        .unwrap();
    std::fs::write(work.home.join(".signed-in"), "").unwrap();
    std::fs::write(old.home.join(".fake-expired"), "").unwrap();
    for a in [&work, &old, &out] {
        s.status(&a.id, Some(&fake("fake-claude"))).unwrap();
    }
    let read = |s: &Accounts| -> Vec<(String, SignIn)> {
        s.by_provider().unwrap()[0]
            .accounts
            .iter()
            .map(|a| (a.name.clone(), a.sign_in))
            .collect()
    };
    let want = |w: SignIn, o: SignIn| {
        vec![
            ("Work".to_string(), w),
            ("Old".to_string(), o),
            ("Fresh".to_string(), SignIn::SignedOut),
            ("Out".to_string(), SignIn::SignedOut),
            ("Team key".to_string(), SignIn::SignedIn),
        ]
    };
    assert_eq!(read(&s), want(SignIn::SignedIn, SignIn::Expired));
    // Signing in again turns the expired row green; signing out turns a green one grey.
    std::fs::remove_file(old.home.join(".fake-expired")).unwrap();
    std::fs::write(old.home.join(".signed-in"), "").unwrap();
    std::fs::remove_file(work.home.join(".signed-in")).unwrap();
    for a in [&work, &old] {
        s.status(&a.id, Some(&fake("fake-claude"))).unwrap();
    }
    assert_eq!(read(&s), want(SignIn::SignedOut, SignIn::SignedIn));
}

fn open_dir(d: &std::path::Path) -> Accounts {
    Accounts::open(d.join("data"), d.join("home"))
        .unwrap()
        .with_store(Box::new(seq_vault::MemStore::default()))
}

fn last_state_columns(d: &std::path::Path) -> i64 {
    rusqlite::Connection::open(d.join("data/accounts.db"))
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('account_state') WHERE name='last_state'",
            [],
            |r| r.get(0),
        )
        .unwrap()
}

#[test]
fn an_account_expired_before_the_upgrade_reads_expired_and_a_reopened_store_keeps_one_column_and_its_rows(
) {
    use sequence_core::accounts::SignIn;
    let d = std::env::temp_dir().join(format!("seqa-byprov-legacy-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("data")).unwrap();
    {
        // The store as the build before `last_state` left it: an expired row, no state column.
        let db = rusqlite::Connection::open(d.join("data/accounts.db")).unwrap();
        let home = d
            .join("home/acc_claude_old")
            .to_string_lossy()
            .replace('\'', "''");
        db.execute_batch(&format!(
            "CREATE TABLE accounts(id TEXT PRIMARY KEY, provider TEXT NOT NULL, label TEXT NOT NULL,
               color TEXT NOT NULL, home TEXT NOT NULL, imported INTEGER NOT NULL, created_at INTEGER NOT NULL);
             CREATE TABLE account_state(account_id TEXT PRIMARY KEY, expired_since INTEGER, login_started_at INTEGER);
             INSERT INTO accounts VALUES('acc_claude_old','claude','Old','#000','{home}',0,1);
             INSERT INTO account_state VALUES('acc_claude_old', 5, NULL);"
        ))
        .unwrap();
    }
    let read = |s: &Accounts| -> Vec<(String, SignIn)> {
        s.by_provider().unwrap()[0]
            .accounts
            .iter()
            .map(|a| (a.name.clone(), a.sign_in))
            .collect()
    };
    // Opened, closed, opened again, and once more: one column, the same row, still expired (no marker would say
    // not signed in).
    for _ in 0..3 {
        let s = open_dir(&d);
        assert_eq!(read(&s), vec![("Old".to_string(), SignIn::Expired)]);
        drop(s);
        assert_eq!(last_state_columns(&d), 1);
    }
    // A later report replaces the legacy expiry: a signed-in check turns it green and the next open keeps it.
    let s = open_dir(&d);
    let a = s.list().unwrap().remove(0);
    std::fs::create_dir_all(&a.home).unwrap();
    std::fs::write(a.home.join(".signed-in"), "").unwrap();
    s.status(&a.id, Some(&fake("fake-claude"))).unwrap();
    drop(s);
    let s = open_dir(&d);
    assert_eq!(read(&s), vec![("Old".to_string(), SignIn::SignedIn)]);
    assert_eq!(last_state_columns(&d), 1);
    let _ = std::fs::remove_dir_all(&d);
}

/// The Captain -> Pilot rename: a default an older build stored under `captain:<id>` still resolves for `pilot:<id>`,
/// the new row wins when both exist, clearing the new scope clears the old twin, and nothing else is read as a twin.
#[test]
fn a_default_stored_under_the_old_captain_scope_still_resolves_for_the_pilot_scope() {
    let s = open("legacy-scope");
    let old = s.add("claude", "Old", None, false).unwrap();
    let new = s.add("claude", "New", None, false).unwrap();
    s.set_default("captain:researcher", "claude", &old.id)
        .unwrap();
    let scopes = vec!["pilot:researcher".to_string(), "global".to_string()];
    assert_eq!(
        s.default_for(&scopes, "claude").unwrap().as_deref(),
        Some(old.id.as_str())
    );
    // The pilot row, once set, wins over the old one.
    s.set_default("pilot:researcher", "claude", &new.id)
        .unwrap();
    assert_eq!(
        s.default_for(&scopes, "claude").unwrap().as_deref(),
        Some(new.id.as_str())
    );
    // Clearing the pilot scope clears the twin too: no zombie default comes back.
    assert!(s.clear_default("pilot:researcher", "claude").unwrap());
    assert_eq!(s.default_for(&scopes, "claude").unwrap(), None);
    // Negative control: a different pilot's old row is not read.
    s.set_default("captain:scout", "claude", &old.id).unwrap();
    assert_eq!(s.default_for(&scopes, "claude").unwrap(), None);
}

/// Add provider's Save adopts the CLI's default home after a passing test run. Claude Code keeps that login in the OS
/// keychain, where no file shows it: the account reads signed in from the save on, until a status check says it is not.
#[test]
fn a_saved_default_home_reads_signed_in_with_no_login_file_until_a_check_says_otherwise() {
    use sequence_core::accounts::SignIn;
    let s = open("saved-default");
    let a = s.add("claude", "Claude Code", None, true).unwrap();
    let sign_in = |s: &Accounts| s.by_provider().unwrap()[0].accounts[0].sign_in;
    assert_eq!(
        sign_in(&s),
        SignIn::SignedOut,
        "control: no login file, nothing recorded"
    );
    s.set_signed_in(&a.id).unwrap();
    assert_eq!(
        sign_in(&s),
        SignIn::SignedIn,
        "the save records the passing run"
    );
    s.status(&a.id, Some(&fake("fake-claude"))).unwrap();
    assert_eq!(
        sign_in(&s),
        SignIn::SignedOut,
        "a check that finds no login wins"
    );
}

/// A plan belongs to the login that reported it. Someone else signing in on the account, or signing it out, used to
/// keep the old plan on its row (a paid plan on a free account), because a status that named no plan left the stored one.
#[test]
fn a_plan_goes_with_the_login_that_reported_it() {
    let s = open("plan-follows-login");
    let a = s.add("claude", "Work", None, false).unwrap();
    let claude = fake("fake-claude");
    let says = |fields: &str| {
        std::fs::write(a.home.join(".signed-in"), "").unwrap();
        std::fs::write(a.home.join(".fake-status.json"), fields).unwrap();
        s.status(&a.id, Some(&claude)).unwrap();
        let got = s.get(&a.id).unwrap();
        (got.identity, got.plan)
    };
    let row = |who: &str, plan: Option<&str>| (Some(who.to_string()), plan.map(String::from));
    let top = r#"{"email": "ana@work.test", "subscriptionType": "max", "rateLimitTier": "default_claude_max_20x"}"#;
    assert_eq!(says(top), row("ana@work.test", Some("Max 20x")));
    assert_eq!(
        says(r#"{"email": "ana@work.test"}"#),
        row("ana@work.test", Some("Max 20x")),
        "control: the same login read without its plan keeps it"
    );
    assert_eq!(
        says(r#"{"email": "bo@home.test"}"#),
        row("bo@home.test", None),
        "someone else's login does not wear the last one's plan"
    );
    assert_eq!(
        says(r#"{"email": "bo@home.test", "subscriptionType": "pro"}"#),
        row("bo@home.test", Some("Claude Pro"))
    );
    s.sign_out(&a.id, &claude).unwrap();
    let got = s.get(&a.id).unwrap();
    assert_eq!(
        (got.identity, got.plan),
        (None, None),
        "a signed-out account keeps no plan"
    );
}

/// A named provider's account (OpenRouter run on Codex) lists under its own name, so the default Codex's row shows is
/// the one a Codex chat runs on: making an OpenRouter account its default moves OpenRouter's default, never Codex's,
/// and a Codex chat with no default never falls to an OpenRouter account added before the Codex one.
#[test]
fn a_named_providers_account_is_never_its_harness_clis_default() {
    let s = open("named-default");
    let endpoint = |name: &str| {
        s.add_provider_endpoint(
            "codex",
            name,
            "https://openrouter.ai/api/v1",
            None,
            "vendor/model",
            "chat",
        )
        .unwrap()
    };
    let router = endpoint("OpenRouter");
    let router2 = endpoint("OpenRouter");
    let cli = s.add("codex", "Personal", None, false).unwrap();
    let group = format!("{CUSTOM_PREFIX}{}", slug("OpenRouter"));
    let defaults = |s: &Accounts| -> Vec<(String, String)> {
        s.by_provider()
            .unwrap()
            .iter()
            .map(|p| {
                let d = p.accounts.iter().find(|a| a.is_default).unwrap();
                (p.provider.clone(), d.id.clone())
            })
            .collect()
    };
    let global = vec!["global".to_string()];
    assert_eq!(
        defaults(&s),
        [
            (group.clone(), router.id.clone()),
            ("codex".into(), cli.id.clone())
        ]
    );
    assert_eq!(s.default_for(&global, "codex").unwrap(), None);
    assert_eq!(
        s.first_for("codex").unwrap().map(|a| a.id),
        Some(cli.id.clone()),
        "with no default a Codex chat runs on the account the Codex row marks, not the OpenRouter one added first"
    );
    // Settings asks for the account's provider; the default lands on the row the account lists under.
    s.set_default("global", "codex", &router2.id).unwrap();
    assert_eq!(
        defaults(&s),
        [
            (group.clone(), router2.id.clone()),
            ("codex".into(), cli.id.clone())
        ]
    );
    assert_eq!(
        s.default_for(&global, "codex").unwrap(),
        None,
        "a Codex chat does not move to OpenRouter"
    );
    assert_eq!(
        s.default_for(&global, &group).unwrap(),
        Some(router2.id.clone())
    );
    s.set_default("global", "codex", &cli.id).unwrap();
    assert_eq!(
        s.default_for(&global, "codex").unwrap(),
        Some(cli.id.clone())
    );
    // A Claude account is still refused as a Codex default.
    let claude = s.add("claude", "Work", None, false).unwrap();
    assert!(s.set_default("global", "codex", &claude.id).is_err());
}

/// A login signed out outside Nova (the CLI's own logout) takes its identity and plan with it: the next status that
/// reads signed out clears both, so a paid plan never stays on a signed-out row.
#[test]
fn a_sign_out_outside_nova_clears_identity_and_plan_at_the_next_status() {
    let s = open("external-sign-out");
    let a = s.add("claude", "Work", None, false).unwrap();
    let claude = fake("fake-claude");
    std::fs::write(a.home.join(".signed-in"), "").unwrap();
    std::fs::write(
        a.home.join(".fake-status.json"),
        r#"{"email": "ana@work.test", "subscriptionType": "pro"}"#,
    )
    .unwrap();
    s.status(&a.id, Some(&claude)).unwrap();
    let got = s.get(&a.id).unwrap();
    assert_eq!(
        got.plan.as_deref(),
        Some("Claude Pro"),
        "control: read while signed in"
    );
    std::fs::remove_file(a.home.join(".signed-in")).unwrap();
    let st = s.status(&a.id, Some(&claude)).unwrap();
    assert_eq!(st.state, SignInState::SignedOut);
    let got = s.get(&a.id).unwrap();
    assert_eq!((got.identity, got.plan), (None, None));
}

/// Settings and a run read one default per row. A default an older build kept under `codex` for an OpenRouter
/// account is OpenRouter's default in both, and a default since chosen for OpenRouter wins over it in both.
#[test]
fn a_legacy_and_an_explicit_named_provider_default_resolve_the_same_in_settings_and_runs() {
    let d = std::env::temp_dir().join(format!("seqa-byprov-legacy-named-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let s = Accounts::open(d.join("data"), d.join("home"))
        .unwrap()
        .with_store(Box::new(seq_vault::MemStore::default()));
    let endpoint = || {
        s.add_provider_endpoint(
            "codex",
            "OpenRouter",
            "https://openrouter.ai/api/v1",
            None,
            "vendor/model",
            "chat",
        )
        .unwrap()
    };
    let (r1, r2) = (endpoint(), endpoint());
    let cli = s.add("codex", "Personal", None, false).unwrap();
    let group = format!("{CUSTOM_PREFIX}{}", slug("OpenRouter"));
    let global = vec!["global".to_string()];
    let shown = |s: &Accounts, row: &str| {
        let rows = s.by_provider().unwrap();
        let p = rows.iter().find(|p| p.provider == row).unwrap();
        p.accounts.iter().find(|a| a.is_default).unwrap().id.clone()
    };
    // As an older build wrote it: the OpenRouter account's default under its harness.
    rusqlite::Connection::open(d.join("data").join("accounts.db"))
        .unwrap()
        .execute(
            "INSERT INTO account_defaults VALUES('global', 'codex', ?1)",
            [&r2.id],
        )
        .unwrap();
    assert_eq!(
        shown(&s, &group),
        r2.id,
        "Settings marks the legacy default"
    );
    assert_eq!(s.default_for(&global, &group).unwrap(), Some(r2.id.clone()));
    assert_eq!(
        (shown(&s, "codex"), s.default_for(&global, "codex").unwrap()),
        (cli.id.clone(), None)
    );
    // Setting a Codex default must preserve the legacy OpenRouter default rather than overwriting it.
    s.set_default("global", "codex", &cli.id).unwrap();
    assert_eq!(shown(&s, &group), r2.id);
    assert_eq!(s.default_for(&global, &group).unwrap(), Some(r2.id.clone()));
    assert_eq!(
        s.default_for(&global, "codex").unwrap(),
        Some(cli.id.clone())
    );
    // Re-insert a stale legacy row alongside an explicit one, then clear the explicit default: the legacy row must not reappear.
    s.set_default("global", &group, &r1.id).unwrap();
    assert_eq!(shown(&s, &group), r1.id);
    assert_eq!(s.default_for(&global, &group).unwrap(), Some(r1.id.clone()));
    rusqlite::Connection::open(d.join("data").join("accounts.db"))
        .unwrap()
        .execute(
            "INSERT OR REPLACE INTO account_defaults VALUES('global', 'codex', ?1)",
            [&r2.id],
        )
        .unwrap();
    assert!(s.clear_default("global", &group).unwrap());
    assert_eq!(s.default_for(&global, &group).unwrap(), None);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_unreadable_usage_ledger_does_not_hide_existing_accounts() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    rusqlite::Connection::open(data.join("accounts.db")).unwrap().execute_batch(
        "CREATE TABLE accounts(id TEXT PRIMARY KEY, provider TEXT NOT NULL, label TEXT NOT NULL,
         color TEXT NOT NULL, home TEXT NOT NULL, imported INTEGER NOT NULL);
         INSERT INTO accounts VALUES('acc_claude_first','claude','First','#1','/tmp/a',0);"
    ).unwrap();
    std::fs::write(data.join("usage.db"), "invalid").unwrap();
    let accounts = Accounts::open(data, data.join("home")).unwrap();
    assert_eq!(accounts.get("acc_claude_first").unwrap().label, "First");
    assert!(accounts.add("claude", "Work", None, false).is_err());
}
