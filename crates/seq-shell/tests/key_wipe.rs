//! #948, #959: a key's buffer is wiped before it is freed, on every path that adds an account with one: a pasted API
//! key, a proxy's key and a custom provider's key, from `accounts::add` down to the store.
//! The allocator below counts every block freed with the fake key still in it; an in-memory store only.
use seq_accounts::{Account, Accounts, Zeroizing};
use seq_shell::accounts::{add, add_custom_provider, EndpointModels, Key, NewAccount};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

const KEY: &str = "sk-test-FAKE-948-not-a-real-key";
static ARMED: AtomicBool = AtomicBool::new(false);
static FREED_WITH_KEY: AtomicUsize = AtomicUsize::new(0);
/// One test at a time: the count is the whole process's.
static ONE: sequence_core::sync::Mutex<()> = sequence_core::sync::Mutex::new(());

/// The system allocator, counting the blocks freed with [`KEY`] still in them while armed.
struct Watch;

unsafe impl GlobalAlloc for Watch {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if ARMED.load(SeqCst) && l.size() >= KEY.len() {
            let block = std::slice::from_raw_parts(p, l.size());
            if block.windows(KEY.len()).any(|w| w == KEY.as_bytes()) {
                FREED_WITH_KEY.fetch_add(1, SeqCst);
            }
        }
        System.dealloc(p, l)
    }
}

#[global_allocator]
static WATCH: Watch = Watch;

/// The blocks freed with the key in them while `f` ran.
fn freed_with_key<T>(f: impl FnOnce() -> T) -> (usize, T) {
    FREED_WITH_KEY.store(0, SeqCst);
    ARMED.store(true, SeqCst);
    let out = f();
    ARMED.store(false, SeqCst);
    (FREED_WITH_KEY.load(SeqCst), out)
}

type Opened = (
    std::sync::MutexGuard<'static, ()>,
    tempfile::TempDir,
    Accounts,
);

/// An accounts database of its own over an in-memory store, and the turn to use the watch.
fn open() -> Opened {
    open_over(Box::new(seq_vault::MemStore::default()))
}

fn open_over(store: Box<dyn seq_vault::Store + Send + Sync>) -> Opened {
    let one = ONE.lock().unwrap_or_else(|p| p.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let db = Accounts::open(dir.path().join("data"), dir.path().join("home"))
        .unwrap()
        .with_store(store);
    (one, dir, db)
}

/// A store that keeps nothing: every put is refused.
struct Refuses;

impl seq_vault::Store for Refuses {
    fn get(&self, _: &seq_vault::Name) -> Result<Option<Vec<u8>>, seq_vault::VaultError> {
        Ok(None)
    }
    fn put(&self, _: &seq_vault::Name, _: &[u8]) -> Result<(), seq_vault::VaultError> {
        Err(seq_vault::VaultError::Failed("refused".into()))
    }
    fn delete(&self, _: &seq_vault::Name) -> Result<(), seq_vault::VaultError> {
        Ok(())
    }
}

/// No 6-byte piece of the key in `shown`.
fn no_piece(shown: &str) {
    let leaked: Vec<&str> = (0..KEY.len() - 5)
        .map(|i| &KEY[i..i + 6])
        .filter(|p| shown.contains(p))
        .collect();
    assert!(leaked.is_empty(), "{shown:?} carries {leaked:?}");
}

fn proxy(key: String) -> NewAccount {
    NewAccount::Proxy {
        base_url: "http://127.0.0.1:8317".into(),
        key: Some(key.into()),
    }
}

fn one_model(_: &str) -> Result<EndpointModels, String> {
    Ok(EndpointModels {
        models: vec!["m-1".into()],
        anthropic: false,
    })
}

#[test]
fn a_pasted_key_is_wiped_before_its_buffer_is_freed() {
    let (_one, _dir, db) = open();
    // Control: a plain String dropped with the key in it is seen.
    let plain = String::from(KEY);
    assert_eq!(
        freed_with_key(move || drop(plain)).0,
        1,
        "the watch sees an unwiped free"
    );
    let how = NewAccount::ApiKey(String::from(KEY).into());
    let (freed, account) = freed_with_key(|| add(&db, "claude", "Key", how));
    let account = account.unwrap();
    assert_eq!(freed, 0, "no buffer is freed with the key still in it");
    assert_eq!(
        db.endpoint_key(&account.id).as_ref().map(|k| k.expose()),
        Some(KEY),
        "and the store has the key whole"
    );
}

/// #959: the proxy's key through `accounts::add`, kept and refused.
#[test]
fn a_proxy_key_is_wiped_before_its_buffer_is_freed() {
    let (_one, _dir, db) = open();
    let proxy = || NewAccount::Proxy {
        base_url: "http://127.0.0.1:8317".into(),
        key: Some(String::from(KEY).into()),
    };
    let how = proxy();
    let (freed, account) = freed_with_key(|| add(&db, "codex", "Proxy", how));
    assert_eq!(freed, 0, "no buffer is freed with the key still in it");
    assert_eq!(
        db.endpoint_key(&account.unwrap().id)
            .as_ref()
            .map(|k| k.expose()),
        Some(KEY),
        "and the store has the key whole"
    );
    let how = proxy();
    let (freed, refused) = freed_with_key(|| add(&db, "gemini", "Proxy", how));
    assert!(refused.is_err(), "Gemini takes no base URL");
    assert_eq!(freed, 0, "a refused key is wiped too");
}

/// One of the store's own add paths, run under the watch with a key it owns (the caller turns the wiping buffer into
/// the store's `Key` under the watch too): no buffer is freed with the key in it, and the store has the key whole.
fn wiped(
    db: &Accounts,
    add: impl FnOnce(Option<Zeroizing<String>>) -> seq_accounts::Result<Account>,
) {
    let key = Some(Zeroizing::new(String::from(KEY)));
    let (freed, account) = freed_with_key(|| add(key));
    assert_eq!(freed, 0, "no buffer is freed with the key still in it");
    assert_eq!(
        db.endpoint_key(&account.unwrap().id)
            .as_ref()
            .map(|k| k.expose()),
        Some(KEY),
        "and the store has the key whole"
    );
}

/// The same for a call the store refuses: the key it was handed is wiped all the same.
fn wiped_when_refused(
    add: impl FnOnce(Option<Zeroizing<String>>) -> seq_accounts::Result<Account>,
) {
    let key = Some(Zeroizing::new(String::from(KEY)));
    let (freed, refused) = freed_with_key(|| add(key));
    assert!(refused.is_err());
    assert_eq!(freed, 0, "a refused key is wiped too");
}

#[test]
fn add_endpoint_wipes_the_key_it_is_given() {
    let (_one, _dir, db) = open();
    wiped(&db, |k| {
        db.add_endpoint(
            "claude",
            "Proxy",
            "http://127.0.0.1:8317",
            k.map(Into::into),
        )
    });
    wiped_when_refused(|k| {
        db.add_endpoint(
            "gemini",
            "Proxy",
            "http://127.0.0.1:8317",
            k.map(Into::into),
        )
    });
    wiped_when_refused(|k| db.add_endpoint("claude", "Proxy", "http://a b", k.map(Into::into)));
}

#[test]
fn add_provider_endpoint_wipes_the_key_it_is_given() {
    let (_one, _dir, db) = open();
    wiped(&db, |k| {
        db.add_provider_endpoint(
            "codex",
            "Mine",
            "https://llm.example/v1",
            k.map(Into::into),
            "m-1",
            "chat",
        )
    });
    wiped_when_refused(|k| {
        db.add_provider_endpoint(
            "gemini",
            "Mine",
            "https://llm.example/v1",
            k.map(Into::into),
            "m-1",
            "chat",
        )
    });
}

#[test]
fn add_custom_wipes_the_key_it_is_given() {
    let (_one, _dir, db) = open();
    wiped(&db, |k| {
        db.add_custom("Mine", "https://llm.example/v1", "Work", k.map(Into::into))
    });
    wiped_when_refused(|k| {
        db.add_custom("Mine", "https://exa mple.com", "Work", k.map(Into::into))
    });
}

/// Add provider borrows the key from its caller: the copy it hands the store is a wiping one.
#[test]
fn add_custom_provider_wipes_its_copy_of_the_key() {
    let (_one, _dir, db) = open();
    let listed = |_: &str| {
        Ok(EndpointModels {
            models: vec!["m-1".into()],
            anthropic: false,
        })
    };
    let (freed, account) = freed_with_key(|| {
        add_custom_provider(
            &db,
            "Mine",
            "https://llm.example/v1",
            Some(KEY),
            &|p| p == "codex",
            &listed,
        )
    });
    assert_eq!(freed, 0, "no buffer is freed with the key still in it");
    assert_eq!(
        db.endpoint_key(&account.unwrap().id)
            .as_ref()
            .map(|k| k.expose()),
        Some(KEY)
    );
}

/// #965: a new account that is never added (the database did not open, `Api::accounts_add`) still wipes
/// its key: `Key` itself is the wiping owner.
#[test]
fn a_new_account_dropped_unadded_wipes_its_key() {
    let _one = ONE.lock().unwrap_or_else(|p| p.into_inner());
    let plain = String::from(KEY);
    assert_eq!(freed_with_key(move || drop(plain)).0, 1, "control");
    let a = NewAccount::ApiKey(String::from(KEY).into());
    assert_eq!(
        freed_with_key(move || drop(a)).0,
        0,
        "ApiKey dropped unadded"
    );
    let p = proxy(String::from(KEY));
    assert_eq!(
        freed_with_key(move || drop(p)).0,
        0,
        "Proxy dropped unadded"
    );
    let s = NewAccount::ApiKey(KEY.into());
    assert_eq!(
        freed_with_key(move || drop(s)).0,
        0,
        "From<&str> dropped unadded"
    );
}

/// A key pasted with whitespace round it: the whole buffer is wiped and the store has the trimmed key.
#[test]
fn a_padded_key_is_wiped_whole_and_kept_trimmed() {
    let (_one, _dir, db) = open();
    let kept = |a: Result<Account, String>| {
        let id = a.unwrap().id;
        assert_eq!(db.endpoint_key(&id).as_ref().map(|k| k.expose()), Some(KEY));
    };
    let how = proxy(format!("  \t{KEY} \r\n"));
    let (freed, a) = freed_with_key(|| add(&db, "claude", "P", how));
    assert_eq!(freed, 0);
    kept(a);
    let how = NewAccount::ApiKey(format!("\n{KEY}\n").into());
    let (freed, a) = freed_with_key(|| add(&db, "gemini", "K", how));
    assert_eq!(freed, 0);
    kept(a);
    let key = Some(Zeroizing::new(format!(" {KEY} ")));
    let (freed, a) = freed_with_key(|| {
        db.add_custom("Mine", "https://llm.example/v1", "W", key.map(Into::into))
    });
    assert_eq!(freed, 0);
    kept(a.map_err(|e| e.to_string()));
    let padded = format!(" {KEY} ");
    let (freed, a) = freed_with_key(|| {
        add_custom_provider(
            &db,
            "Two",
            "https://llm.example/v1",
            Some(&padded),
            &|p| p == "codex",
            &one_model,
        )
    });
    assert_eq!(freed, 0);
    kept(a);
}

/// The credential store refuses: the key is wiped, the error does not carry it, no half-made account stays.
#[test]
fn a_refusing_store_wipes_the_key_and_says_nothing_of_it() {
    let (_one, _dir, db) = open_over(Box::new(Refuses));
    let how = proxy(String::from(KEY));
    let (freed, r) = freed_with_key(|| add(&db, "claude", "P", how));
    assert_eq!(freed, 0);
    no_piece(&r.unwrap_err());
    let how = NewAccount::ApiKey(String::from(KEY).into());
    let (freed, r) = freed_with_key(|| add(&db, "claude", "K", how));
    assert_eq!(freed, 0);
    no_piece(&r.unwrap_err());
    let key = Some(Zeroizing::new(String::from(KEY)));
    let (freed, r) = freed_with_key(|| {
        db.add_custom("Mine", "https://llm.example/v1", "W", key.map(Into::into))
    });
    assert_eq!(freed, 0);
    no_piece(&r.unwrap_err().to_string());
    let (freed, r) = freed_with_key(|| {
        add_custom_provider(
            &db,
            "Two",
            "https://llm.example/v1",
            Some(KEY),
            &|p| p == "codex",
            &one_model,
        )
    });
    assert_eq!(freed, 0);
    no_piece(&r.unwrap_err());
    assert!(db.list().unwrap().is_empty(), "no half-made account stays");
}

/// Every refusal with a key in hand: wiped, and the message has no piece of it.
#[test]
fn refusals_wipe_the_key_and_do_not_quote_it() {
    let (_one, _dir, db) = open();
    let at = |base_url: &str| NewAccount::Proxy {
        base_url: base_url.into(),
        key: Some(String::from(KEY).into()),
    };
    let cases: Vec<(&str, NewAccount)> = vec![
        ("gemini", proxy(String::from(KEY))),
        ("nope", NewAccount::ApiKey(String::from(KEY).into())),
        ("nope", proxy(String::from(KEY))),
        ("claude", at("http://a b")),
        ("claude", at("file:///x")),
        // Longer than the store takes (2560 bytes).
        ("claude", proxy(KEY.repeat(100))),
        ("claude", NewAccount::ApiKey(KEY.repeat(100).into())),
    ];
    for (provider, how) in cases {
        let shown = format!("{how:?}");
        let (freed, r) = freed_with_key(|| add(&db, provider, "X", how));
        assert_eq!(freed, 0, "{provider} {shown}");
        no_piece(&r.unwrap_err());
    }
    let key = Some(Zeroizing::new(KEY.repeat(100)));
    let (freed, r) = freed_with_key(|| {
        db.add_custom("Mine", "https://llm.example/v1", "W", key.map(Into::into))
    });
    assert_eq!(freed, 0);
    no_piece(&r.unwrap_err().to_string());
    assert!(db.list().unwrap().is_empty(), "no half-made account stays");
}

/// The redaction says nothing of the key: not a piece, not its length, in any wrapper.
#[test]
fn the_redaction_is_the_same_for_every_key() {
    let _one = ONE.lock().unwrap_or_else(|p| p.into_inner());
    assert_eq!(format!("{:?}", Key::from(KEY)), "<redacted>");
    assert_eq!(format!("{:#?}", Key::from(KEY)), "<redacted>");
    assert_eq!(format!("{:?}", Some(Key::from(KEY))), "Some(<redacted>)");
    assert_eq!(
        format!("{:?}", NewAccount::ApiKey("a".into())),
        format!("{:?}", NewAccount::ApiKey(KEY.into()))
    );
    assert_eq!(
        format!("{:#?}", proxy(String::new())),
        format!("{:#?}", proxy(KEY.repeat(3)))
    );
    no_piece(&format!(
        "{:?} {:#?}",
        proxy(String::from(KEY)),
        (1, vec![proxy(String::from(KEY))])
    ));
}

/// #959: a proxy's address prints its scheme, host, port and path, never the `user:password@` part (nor a query).
#[test]
fn a_proxy_address_never_prints_its_userinfo() {
    const USER: &str = "fakeuser959";
    const PASS: &str = "fakepass959";
    let shown = |base_url: String| {
        let a = NewAccount::Proxy {
            base_url,
            key: None,
        };
        format!("{a:?} {a:#?}")
    };
    // Changed contract (PR 987 review): a password typed with a `?` or a `#` in it cannot be told from an `@` inside
    // a query or a fragment, so such an address prints its scheme only (it used to keep host, port and path).
    for url in [
        format!("https://{USER}:p?{PASS}@llm.example:8443/v1"),
        format!("https://{USER}:p#{PASS}@llm.example:8443/v1"),
    ] {
        let s = shown(url.clone());
        assert!(!s.contains(USER) && !s.contains(PASS), "{url} prints {s}");
        assert!(
            s.contains(r#"base_url: "https://""#),
            "{url}: only the scheme stays: {s}"
        );
    }
    // Control: an address with no userinfo prints whole.
    let plain = shown("https://llm.example:8443/v1".into());
    assert!(
        plain.starts_with(r#"Proxy { base_url: "https://llm.example:8443/v1", key: None } "#),
        "{plain}"
    );
    for url in [
        format!("https://{USER}:{PASS}@llm.example:8443/v1"),
        format!("https://{USER}@llm.example:8443/v1"),
        // A password typed with a reserved character in it, and an address with no scheme.
        format!("https://{USER}:p@{PASS}@llm.example:8443/v1"),
        format!("https://{USER}:p/{PASS}@llm.example:8443/v1"),
        format!("{USER}:{PASS}@llm.example:8443/v1"),
        format!("https://llm.example:8443/v1?user={USER}&key={PASS}"),
    ] {
        let s = shown(url.clone());
        assert!(!s.contains(USER) && !s.contains(PASS), "{url} prints {s}");
        assert!(
            s.contains(r#"base_url: "https://llm.example:8443/v1""#) || !url.starts_with("https"),
            "{url}: the scheme, host, port and path stay: {s}"
        );
        assert!(s.contains("llm.example:8443/v1"), "{url} prints {s}");
    }
}

/// #959: the key the store hands back (for a spawn, for a connection test) is a wiping one, and the run's environment
/// takes that buffer itself: no copy is left behind.
#[test]
fn endpoint_key_hands_back_a_wiping_key() {
    let (_one, _dir, db) = open();
    let key = Some(Zeroizing::new(String::from(KEY)));
    let a = db
        .add_endpoint(
            "claude",
            "Proxy",
            "http://127.0.0.1:8317",
            key.map(Into::into),
        )
        .unwrap();
    let (freed, had) = freed_with_key(|| db.endpoint_key(&a.id).is_some());
    assert!(had, "the store has the key");
    assert_eq!(freed, 0, "the key handed back is wiped when it drops");
    let (freed, run) = freed_with_key(|| db.run_env(&a.id).unwrap());
    assert_eq!(freed, 0, "building the run's environment frees no copy");
    assert!(run
        .env
        .iter()
        .any(|(k, v)| k == "ANTHROPIC_AUTH_TOKEN" && v == KEY));
}

/// One account for each way `run_env` puts a key into the environment, with the variable the key travels in.
fn keyed(db: &Accounts) -> Vec<(Account, &'static str)> {
    let key = || Zeroizing::new(String::from(KEY));
    let mut out = vec![];
    for (provider, var) in [
        ("claude", "ANTHROPIC_AUTH_TOKEN"),
        ("codex", seq_accounts::ENDPOINT_KEY_VAR),
    ] {
        let a = db.add_endpoint(
            provider,
            "Proxy",
            "http://127.0.0.1:8317",
            Some(key().into()),
        );
        out.push((a.unwrap(), var));
    }
    for (provider, var) in [
        ("claude", "ANTHROPIC_API_KEY"),
        ("gemini", "GEMINI_API_KEY"),
        ("codex", seq_accounts::ENDPOINT_KEY_VAR),
    ] {
        out.push((db.add_key(provider, "Key", key().into()).unwrap(), var));
    }
    out
}

/// #959: a run's environment carries the key while it is alive (the child is given it) and wipes it when it drops.
#[test]
fn a_run_env_wipes_its_key_when_it_drops() {
    let (_one, _dir, db) = open();
    for (a, var) in keyed(&db) {
        let (freed, held) = freed_with_key(|| {
            let run = db.run_env(&a.id).unwrap();
            // Read the way a spawn reads it: borrowed names and values, as `Command::envs` takes them.
            run.env
                .iter()
                .filter(|(k, v)| k == var && v.as_str() == KEY)
                .count()
        });
        assert_eq!(held, 1, "{var}: alive, the environment carries the key");
        assert_eq!(freed, 0, "{var}: dropped, no freed block holds the key");
    }
}

/// #959: masking a run's environment for output wipes the key in place; the old buffer is never freed whole.
#[test]
fn redacting_a_run_env_wipes_the_key_it_replaces() {
    let (_one, _dir, db) = open();
    for (a, var) in keyed(&db) {
        let (freed, shown) = freed_with_key(|| {
            serde_json::to_string(&seq_accounts::redacted(db.run_env(&a.id).unwrap())).unwrap()
        });
        assert!(shown.contains(var), "{var} is still listed: {shown}");
        no_piece(&shown);
        assert_eq!(freed, 0, "{var}: the masked key was wiped, not freed");
    }
}

/// #959 (PR 999 review): the hand-off a real run uses. `into_account` moves the whole environment to the session, key
/// included and unwiped, and what is left behind is empty, so the wrapper's wipe on drop touches nothing handed off.
#[test]
fn the_hand_off_to_a_run_carries_the_whole_key() {
    let (_one, _dir, db) = open();
    for (a, var) in keyed(&db) {
        let seen = db.run_env(&a.id).unwrap().env.clone();
        let handed = db.run_env(&a.id).unwrap().into_account();
        assert_eq!(
            handed.env, seen,
            "{var}: the session gets what the run environment held"
        );
        assert!(
            handed.env.iter().any(|(k, v)| k == var && v == KEY),
            "{var} carries the whole key after the hand-off"
        );
    }
}

/// A session's account with the fake key in its environment, as a key account's spawn carries it.
fn account_with_key() -> seq_providers::AccountEnv {
    seq_providers::AccountEnv {
        account_id: "acc_fake".into(),
        provider: "claude".into(),
        config_dir: "/x".into(),
        env: vec![("ANTHROPIC_API_KEY".to_string(), String::from(KEY))].into(),
    }
}

/// How many of `accounts` carry the whole key.
fn carrying(accounts: &[&seq_providers::AccountEnv]) -> usize {
    accounts
        .iter()
        .filter(|a| a.env.iter().any(|(_, v)| v == KEY))
        .count()
}

/// #959: the environment a session spec holds for a whole run. The spec is cloned (ACP sign-in methods, a hand-over
/// to another agent): each copy wipes its own values when it drops.
#[test]
fn an_account_env_and_its_clone_wipe_the_key_when_they_drop() {
    let _one = ONE.lock().unwrap_or_else(|p| p.into_inner());
    let (freed, held) = freed_with_key(|| {
        let account = account_with_key();
        let copy = account.clone();
        carrying(&[&account, &copy])
    });
    assert_eq!(held, 2, "alive, both copies carry the key");
    assert_eq!(freed, 0, "dropped, no freed block holds the key");
}

/// #959: the main path. What `into_account` hands the session, and the copy a session spec's clone makes of it, wipe
/// the key when the run drops them.
#[test]
fn the_account_handed_to_a_run_wipes_its_key_when_it_drops() {
    let (_one, _dir, db) = open();
    for (a, var) in keyed(&db) {
        let (freed, held) = freed_with_key(|| {
            let handed = db.run_env(&a.id).unwrap().into_account();
            let spec = seq_providers::SessionSpec::new("fake-agent", handed.clone());
            carrying(&[&handed, &spec.account, &spec.clone().account])
        });
        assert_eq!(held, 3, "{var}: alive, the session carries the key");
        assert_eq!(freed, 0, "{var}: dropped, no freed block holds the key");
    }
}

/// #959: the copy a sign-in window holds (`LoginFlow::Pty`) wipes its values too.
#[test]
fn a_sign_in_flow_wipes_the_key_when_it_drops() {
    let _one = ONE.lock().unwrap_or_else(|p| p.into_inner());
    let (freed, held) = freed_with_key(|| {
        let flow = seq_providers::login_flow("claude", &account_with_key());
        let seq_providers::LoginFlow::Pty { env, .. } = &flow.clone();
        env.iter().filter(|(_, v)| v == KEY).count()
    });
    assert_eq!(held, 1, "alive, the sign-in carries the key");
    assert_eq!(freed, 0, "dropped, no freed block holds the key");
}

/// #959: printing an account, the spec that holds it or its sign-in flow names the variables and shows no value: not
/// a 4-character piece of the key, plain or pretty.
#[test]
fn an_account_env_prints_names_only() {
    // Plants KEY buffers without locking: its frees land in a parallel test's armed counter otherwise.
    let _one = ONE.lock().unwrap_or_else(|p| p.into_inner());
    let account = account_with_key();
    let flow = seq_providers::login_flow("claude", &account);
    let mut spec = seq_providers::SessionSpec::new("fake-agent", account.clone());
    // Not the folder the test runs in: its name is not this test's to print.
    spec.cwd = "/x".into();
    for shown in [
        format!("{account:?}"),
        format!("{account:#?}"),
        format!("{spec:?}"),
        format!("{spec:#?}"),
        format!("{flow:?}"),
        format!("{flow:#?}"),
    ] {
        assert!(shown.contains("ANTHROPIC_API_KEY"), "{shown}");
        let leaked: Vec<&str> = (0..KEY.len() - 3)
            .map(|i| &KEY[i..i + 4])
            .filter(|p| shown.contains(p))
            .collect();
        assert!(leaked.is_empty(), "{shown:?} carries {leaked:?}");
    }
}

/// #959: the wiping list has the plain list's JSON: an account and a sign-in flow read the same to the UI and the CLI,
/// and read back whole.
#[test]
fn an_account_env_and_a_sign_in_flow_keep_their_json_shape() {
    // Plants KEY buffers without locking: its frees land in a parallel test's armed counter otherwise.
    let _one = ONE.lock().unwrap_or_else(|p| p.into_inner());
    let account = account_with_key();
    let json = serde_json::to_string(&account).unwrap();
    assert_eq!(
        json,
        r#"{"account_id":"acc_fake","provider":"claude","config_dir":"/x","env":[["ANTHROPIC_API_KEY","sk-test-FAKE-948-not-a-real-key"]]}"#
    );
    let back: seq_providers::AccountEnv = serde_json::from_str(&json).unwrap();
    assert!(back == account, "an account reads back as it was written");
    let flow = seq_providers::login_flow("claude", &account);
    let json = serde_json::to_string(&flow).unwrap();
    assert_eq!(
        json,
        r#"{"kind":"pty","argv":["claude","auth","login"],"env":[["ANTHROPIC_API_KEY","sk-test-FAKE-948-not-a-real-key"]]}"#
    );
    let back: seq_providers::LoginFlow = serde_json::from_str(&json).unwrap();
    assert!(back == flow, "a sign-in flow reads back as it was written");
}

/// #959: the child still receives the whole key. The fake agent prints the variable's length, never its value.
#[cfg(unix)]
#[test]
fn a_spawn_given_a_run_env_receives_the_whole_key() {
    let (_one, dir, db) = open();
    let script = dir.path().join("fake-agent.sh");
    for (a, var) in keyed(&db) {
        std::fs::write(&script, format!("printf %s \"${{#{var}}}\"\n")).unwrap();
        let run = db.run_env(&a.id).unwrap();
        let mut sh = std::process::Command::new("sh");
        sequence_core::process::hide_console(&mut sh);
        sh.arg(&script)
            .envs(run.env.iter().map(|(k, v)| (k.as_str(), v.as_str())));
        let out = sh.output().unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            KEY.len().to_string(),
            "{var}"
        );
    }
}
