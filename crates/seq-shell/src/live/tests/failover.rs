//! Failover candidates, preemption on a full plan, and what a failover carries.
use super::*;

fn setup(tag: &str) -> Env {
    let dir = std::env::temp_dir().join(format!("seq-fo-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let guard = Dir(dir.clone());
    let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
    Env {
        dir,
        accounts,
        _guard: guard,
    }
}

fn fake_cli(kind: &str) -> DetectedCli {
    DetectedCli {
        kind: kind.into(),
        name: kind.into(),
        path: PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins")
            .join(format!("fake-{kind}"))
            .with_extension(if cfg!(windows) { "cmd" } else { "" }),
    }
}

fn sign_in(a: &seq_accounts::Account) {
    std::fs::write(a.home.join(".signed-in"), "").unwrap();
}

const NOW: i64 = 1_800_000_000_000;

/// The person-driven provider rule applies to failover too: a self-signing agent Nova has no added account for
/// stays off, even when the fallback order names it. An old CLI sign-in Nova never imported never runs.
#[tokio::test]
async fn an_unadded_self_signing_agent_is_never_offered() {
    let e = setup("cands-agy");
    let mut agy = fake_cli("acp");
    agy.kind = "antigravity".into();
    agy.name = "antigravity".into();
    let found = [fake_cli("claude"), agy.clone()];
    let named = vec!["antigravity".to_string()];
    let cands = |order: Option<&[String]>| {
        failover_candidates_scoped(
            &e.accounts,
            &|_| false,
            &found,
            "claude",
            &[1],
            &["global".to_string()],
            order,
        )
        .into_iter()
        .map(|c| c.agent)
        .collect::<Vec<String>>()
    };
    assert!(cands(None).is_empty(), "not named: not offered");
    assert!(
        cands(Some(&named)).is_empty(),
        "named but never added: still never offered"
    );
}

#[tokio::test]
async fn removing_a_provider_during_another_status_probe_prevents_its_probe() {
    use sequence_core::accounts::SignIn;
    let e = setup("remove-between-probes");
    sign_in(&e.accounts.add("claude", "First", None, false).unwrap());
    let codex = e.accounts.add("codex", "Second", None, false).unwrap();
    sign_in(&codex);
    let probed = e.dir.join("data/first-probed");
    let first = fake_with_env(
        &e.dir,
        "fake-claude",
        &[("FAKE_HOME_CAPTURE", probed.display().to_string())],
    );
    let second = fake_cli("codex").path;
    let app = live_app(&e.dir, vec![("claude", first), ("codex", second.clone())]);
    let live = &app.live;
    let api = Arc::new(crate::Api {
        store: live.store.clone(),
        trace_db_path: None,
        hub: live.hub.clone(),
        socket: e.dir.join("approvals.sock"),
        runs: live.run_ids.clone(),
        events: Arc::new(crate::NoEvents),
        live: std::sync::OnceLock::from(live.clone()),
    });
    live.api.set(Arc::downgrade(&api)).ok();
    // Both are selected at discovery. The first status command marks the removal of the second.
    live.provider_choices
        .set(|api| {
            let mut ids = vec!["claude".to_owned()];
            if !api.live.get().unwrap().data.join("first-probed").exists() {
                ids.push("codex".to_owned());
            }
            Ok(ids)
        })
        .unwrap();
    let state = || {
        e.accounts
            .by_provider()
            .unwrap()
            .into_iter()
            .flat_map(|p| p.accounts)
            .find(|a| a.id == codex.id)
            .unwrap()
            .sign_in
    };
    assert_eq!(state(), SignIn::SignedOut);
    // Another slow account lookup must not put an unbounded wait between consent and a probe.
    let tid = thread_of(live, "gemini");
    std::thread::scope(|scope| {
        let busy = live.accounts.db.lock().unwrap();
        let (done, wait) = std::sync::mpsc::channel();
        scope.spawn(move || {
            let _ = live.failover_candidates("gemini", tid);
            let _ = done.send(());
        });
        let finished = wait.recv_timeout(std::time::Duration::from_secs(10));
        drop(busy);
        finished.expect("status waited for the shared accounts lock after reading consent");
    });
    assert!(probed.exists());
    assert_eq!(state(), SignIn::SignedOut, "the withdrawn CLI was probed");
    e.accounts.status(&codex.id, Some(&second)).unwrap();
    assert_eq!(state(), SignIn::SignedIn);
}

#[test]
fn failover_candidates_are_other_signed_in_providers() {
    let e = setup("cands");
    let found = [fake_cli("claude"), fake_cli("codex")];
    let codex = e.accounts.add("codex", "Work", None, false).unwrap();
    // Positive control is below; first, signed out means no candidate.
    assert!(failover_candidates(&e.accounts, None, &found, "claude", 1, NOW).is_empty());
    sign_in(&codex);
    let c = failover_candidates(&e.accounts, None, &found, "claude", 1, NOW);
    assert_eq!(agents(&c), ["codex"]);
    assert_eq!(c[0].program, found[1].path);
    // The agent that hit its limit is never its own candidate, and claude has no account here.
    assert!(failover_candidates(&e.accounts, None, &found, "codex", 1, NOW).is_empty());
    // A CLI that is not installed cannot be a candidate.
    assert!(failover_candidates(&e.accounts, None, &found[..1], "claude", 1, NOW).is_empty());
    // A provider the live app cannot open in a chat is never offered, even when its account is
    // signed in (a custom provider always reads signed in) and the person named it in the order.
    e.accounts
        .add(
            seq_accounts::Provider::custom("Other", "https://llm.example/v1"),
            "X",
            None,
            false,
        )
        .unwrap();
    let found = [fake_cli("custom_other")];
    let o = order(&["custom_other"]);
    assert!(failover_candidates_scoped(
        &e.accounts,
        &|_| false,
        &found,
        "claude",
        &[1],
        &["global".to_string()],
        Some(&o)
    )
    .is_empty());
}

#[test]
fn a_signed_in_acp_agent_is_a_failover_candidate() {
    let e = setup("acp");
    let found = [fake_cli("gemini"), fake_cli("opencode")];
    // No account and no login in a default home: not signed in, not a candidate.
    assert!(failover_candidates(&e.accounts, None, &found, "claude", 1, NOW).is_empty());
    // Gemini and opencode have no CLI status command, so their login marker's existence
    // decides (oauth_creds.json, auth.json; the file itself is never opened).
    let gemini = e.accounts.add("gemini", "G", None, false).unwrap();
    std::fs::create_dir_all(gemini.home.join(".gemini")).unwrap();
    std::fs::write(gemini.home.join(".gemini/oauth_creds.json"), "").unwrap();
    let opencode = e.accounts.add("opencode", "O", None, false).unwrap();
    std::fs::write(opencode.home.join("auth.json"), "").unwrap();
    assert_eq!(
        agents(&failover_candidates(
            &e.accounts,
            None,
            &found,
            "claude",
            1,
            NOW
        )),
        ["gemini", "opencode"]
    );
    // Either can also take over for the other.
    assert_eq!(
        agents(&failover_candidates(
            &e.accounts,
            None,
            &found,
            "gemini",
            1,
            NOW
        )),
        ["opencode"]
    );
}

fn scoped(
    e: &Env,
    found: &[DetectedCli],
    current: &str,
    order: Option<&[String]>,
) -> Vec<Candidate> {
    failover_candidates_scoped(
        &e.accounts,
        &|_| false,
        found,
        current,
        &[1],
        &["global".to_string()],
        order,
    )
}

#[test]
fn failover_candidates_follow_the_users_order() {
    let e = setup("order");
    // Three fake CLIs; the one that hit its limit is gemini, claude and codex are signed in.
    let found = [fake_cli("codex"), fake_cli("claude"), fake_cli("gemini")];
    sign_in(&e.accounts.add("claude", "C", None, false).unwrap());
    let codex = e.accounts.add("codex", "X", None, false).unwrap();
    sign_in(&codex);
    // No order: detection order, as before.
    assert_eq!(
        agents(&scoped(&e, &found, "gemini", None)),
        ["codex", "claude"]
    );
    // The user's order wins.
    let o = order(&["claude", "codex"]);
    assert_eq!(
        agents(&scoped(&e, &found, "gemini", Some(&o))),
        ["claude", "codex"]
    );
    // Kinds not listed go last, in detection order.
    let o = order(&["claude"]);
    assert_eq!(
        agents(&scoped(&e, &found, "gemini", Some(&o))),
        ["claude", "codex"]
    );
    // Listed but not detected, or not signed in: skipped, not an error.
    let o = order(&["gemini", "codex", "claude"]);
    assert_eq!(
        agents(&scoped(&e, &found[1..], "gemini", Some(&o))),
        ["claude"]
    );
    std::fs::remove_file(codex.home.join(".signed-in")).unwrap();
    let o = order(&["codex", "claude"]);
    assert_eq!(agents(&scoped(&e, &found, "gemini", Some(&o))), ["claude"]);
}

#[test]
fn failover_candidates_skip_a_paid_endpoint_account_unless_the_order_names_it() {
    let e = setup("paid");
    let found = [fake_cli("claude"), fake_cli("codex")];
    e.accounts
        .add_endpoint("codex", "Proxy", "https://proxy.example", None)
        .unwrap();
    assert!(scoped(&e, &found, "claude", None).is_empty());
    let other = order(&["claude"]);
    assert!(scoped(&e, &found, "claude", Some(&other)).is_empty());
    let named = order(&["codex"]);
    assert_eq!(
        agents(&scoped(&e, &found, "claude", Some(&named))),
        ["codex"]
    );
}

#[test]
fn failover_never_falls_through_to_a_second_account_of_a_provider() {
    let e = setup("noswitch");
    let found = [fake_cli("claude"), fake_cli("codex")];
    let first = e.accounts.add("codex", "First", None, false).unwrap();
    let second = e.accounts.add("codex", "Second", None, false).unwrap();
    sign_in(&second);
    // The thread would run on the first codex account; it is signed out, so codex is not a
    // candidate even though another codex account is signed in.
    assert!(failover_candidates(&e.accounts, None, &found, "claude", 1, NOW).is_empty());
    // The user's own pin of the thread to the second account is honoured (manual choice).
    e.accounts.pin_thread(1, &second.id).unwrap();
    assert_eq!(
        agents(&failover_candidates(
            &e.accounts,
            None,
            &found,
            "claude",
            1,
            NOW
        )),
        ["codex"]
    );
    // A thread without that pin still uses the first account.
    assert!(failover_candidates(&e.accounts, None, &found, "claude", 2, NOW).is_empty());
    sign_in(&first);
    assert_eq!(
        agents(&failover_candidates(
            &e.accounts,
            None,
            &found,
            "claude",
            2,
            NOW
        )),
        ["codex"]
    );
}

#[test]
fn a_candidate_whose_own_window_is_full_is_skipped() {
    let e = setup("spent");
    let found = [fake_cli("claude"), fake_cli("codex")];
    let codex = e.accounts.add("codex", "Work", None, false).unwrap();
    sign_in(&codex);
    let usage = seq_usage::Usage::memory(jiff::tz::TimeZone::UTC).unwrap();
    let limits = |pct: u32| {
        format!(
            r#"{{"rateLimits":{{"primary":{{"usedPercent":{pct},"windowDurationMins":300,"resetsAt":4102444800}}}}}}"#
        )
    };
    usage
        .ingest_codex_live(&limits(40), &codex.id, NOW - 1000)
        .unwrap();
    assert_eq!(
        agents(&failover_candidates(
            &e.accounts,
            Some(&usage),
            &found,
            "claude",
            1,
            NOW
        )),
        ["codex"],
        "positive control: 40 % used"
    );
    usage
        .ingest_codex_live(&limits(100), &codex.id, NOW)
        .unwrap();
    assert!(failover_candidates(&e.accounts, Some(&usage), &found, "claude", 1, NOW).is_empty());
}

#[test]
fn the_limits_check_runs_per_signed_in_account_so_a_caller_can_lock_only_there() {
    let e = setup("lockscope");
    let found = [fake_cli("claude"), fake_cli("codex")];
    let codex = e.accounts.add("codex", "Work", None, false).unwrap();
    let asked = sequence_core::sync::Mutex::new(vec![]);
    let spent = |id: &str| {
        asked.lock().unwrap().push(id.to_string());
        false
    };
    // Negative control: signed out, so the check (the only place a caller locks) never runs.
    assert!(failover_candidates_with(&e.accounts, &spent, &found, "claude", &[1]).is_empty());
    assert!(asked.lock().unwrap().is_empty());
    sign_in(&codex);
    let got = failover_candidates_with(&e.accounts, &spent, &found, "claude", &[1]);
    assert_eq!(agents(&got), ["codex"]);
    assert_eq!(
        asked.lock().unwrap().as_slice(),
        std::slice::from_ref(&codex.id)
    );
}

#[test]
fn without_a_registered_account_the_login_marker_never_counts() {
    let e = setup("marker");
    let found = [fake_cli("claude"), fake_cli("codex")];
    let codex_home = e.dir.join("home/.codex");
    std::fs::create_dir_all(&codex_home).unwrap();
    assert!(failover_candidates(&e.accounts, None, &found, "claude", 1, NOW).is_empty());
    std::fs::write(codex_home.join("auth.json"), "").unwrap();
    std::fs::write(codex_home.join(".signed-in"), "").unwrap();
    assert!(
        failover_candidates(&e.accounts, None, &found, "claude", 1, NOW).is_empty(),
        "an unadded old config stays off"
    );
    // Once the person has added Codex, that same sign-in can be the failover candidate.
    let codex = e.accounts.add("codex", "Work", None, true).unwrap();
    assert!(
        codex.imported,
        "the default-home sign-in is the added account"
    );
    assert_eq!(
        agents(&failover_candidates(
            &e.accounts,
            None,
            &found,
            "claude",
            1,
            NOW
        )),
        ["codex"]
    );
}

#[tokio::test]
async fn after_a_failover_the_pump_records_events_and_usage_for_the_new_agent() {
    let db = Arc::new(Mutex::new(
        seq_usage::Usage::memory(jiff::tz::TimeZone::UTC).unwrap(),
    ));
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let thread_id = store
        .lock()
        .unwrap()
        .create_thread("t", "claude", None)
        .unwrap();
    let usage = |n| AgentEvent::Usage {
        input_tokens: n,
        output_tokens: 1,
        cache_read_tokens: 0,
        cache_creation_tokens: 0,
        reasoning_tokens: 0,
        context_tokens: 0,
        context_window: 0,
        calls: Default::default(),
        cost_micro_usd: None,
    };
    let session = |id: &str| AgentEvent::Session {
        session_id: id.into(),
        model: "m".into(),
    };
    let (tx, rx) = mpsc::channel(8);
    for ev in [
        session("claude-s1"),
        usage(10),
        AgentEvent::Failover {
            from: "claude".into(),
            to: "codex".into(),
            note: sequence_core::failover::note("claude", "codex"),
        },
        session("thr_1"),
        usage(20),
    ] {
        tx.send(ev).await.unwrap();
    }
    drop(tx);
    let seen = Arc::new(Mutex::new(vec![]));
    let seen2 = seen.clone();
    pump_events(
        store.clone(),
        Some(db.clone()),
        thread_id,
        "claude".into(),
        "acc_claude".into(),
        |agent| format!("acc_{agent}"),
        rx,
        move |ev| {
            seen2.lock().unwrap().push(ev);
            true
        },
    )
    .await;
    let rows = db.lock().unwrap().events(0, None).unwrap();
    let by: Vec<(&str, &str, u64)> = rows
        .iter()
        .map(|r| (r.provider.as_str(), r.account_id.as_str(), r.input))
        .collect();
    assert_eq!(
        by,
        [("claude", "acc_claude", 10), ("codex", "acc_codex", 20)]
    );
    assert_eq!(rows[1].session_id, "thr_1");
    assert_eq!(seen.lock().unwrap().len(), 5, "the UI gets every event");
    let kinds: Vec<String> = store
        .lock()
        .unwrap()
        .messages(thread_id, 0, 10)
        .unwrap()
        .into_iter()
        .map(|m| m.kind)
        .collect();
    assert_eq!(kinds, ["failover"], "the note stays in the thread");
}

#[test]
fn a_failover_carries_the_effort_and_only_a_model_the_next_agent_lists() {
    let claude = ["--model", "sonnet", "--effort", "high"].map(String::from);
    assert_eq!(
        asked_in_args("claude", &claude),
        (Some("sonnet".into()), Some("high".into()))
    );
    let codex = ["-c", "model=gpt-6-luna", "-c", "model_reasoning_effort=low"].map(String::from);
    assert_eq!(
        asked_in_args("codex", &codex),
        (Some("gpt-6-luna".into()), Some("low".into()))
    );
    assert_eq!(asked_in_args("claude", &[]), (None, None));
    assert_eq!(asked_in_args("codex", &claude), (None, None));
    assert_eq!(
        asked_in_args("claude", &["--effort".to_string(), "low".to_string()]),
        (None, Some("low".into()))
    );
    // Codex has no Claude model: its own model at the asked effort; Claude taking over from Codex, the same.
    assert_eq!(
        failover_args("codex", Some("sonnet"), Some("high")),
        ["-c", "model_reasoning_effort=high"]
    );
    assert_eq!(
        failover_args("claude", Some("gpt-6-luna"), Some("low")),
        ["--effort", "low"]
    );
    // A model the next agent lists is kept, with the effort it takes.
    assert_eq!(
        failover_args("codex", Some("GPT-6 Luna"), Some("high")),
        [
            "-c",
            "model=gpt-6-luna",
            "-c",
            "model_reasoning_effort=high"
        ]
    );
    assert!(failover_args("codex", None, None).is_empty());
    // An unlisted name never passes through to a CLI that would refuse it, and an unknown level is dropped.
    assert!(failover_args("codex", Some("claude-opus-5-5"), None).is_empty());
    assert!(failover_args("codex", None, Some("turbo")).is_empty());
}

/// A session opens only for a run a start seated: an unseated run id is refused before anything starts, with the
/// hub's sentence, and no agent is launched. Control: the same run seated opens.
#[tokio::test]
async fn a_session_opens_only_for_a_run_a_start_seated() {
    let dir = scratch("open-unseated");
    let launches = dir.join("launches");
    let claude = fake_with_env(
        &dir,
        "fake-claude",
        &[("FAKE_LAUNCHES", launches.to_string_lossy().into_owned())],
    );
    let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
    accounts.add("claude", "Main", None, false).unwrap();
    drop(accounts);
    let app = live_app(&dir, vec![("claude", claude.clone())]);
    let live = &app.live;
    let thread = live
        .store
        .lock()
        .unwrap()
        .create_thread("t", "claude", None)
        .unwrap();
    let run_id = live.run_ids.run_id(thread, "claude");
    let refused = live
        .open_chat("claude", claude.clone(), thread, &run_id, vec![], None)
        .await;
    assert_eq!(
        refused.err(),
        Some(sequence_core::refusal::Refusal::Unseated.message())
    );
    assert!(!launches.exists(), "no agent was launched");
    live.hub.set_run_mode(&run_id, Mode::Auto);
    let opened = live
        .open_chat("claude", claude, thread, &run_id, vec![], None)
        .await;
    assert!(opened.is_ok(), "a seated run opens");
    let _ = std::fs::remove_dir_all(dir);
}

/// The limit card's "Switch now" binds the turn it starts to the account its target was checked on: an open on any
/// other account (a pin or default changed in between) is refused, as a take-over's is. A failed switch drops only its
/// own binding, never a newer one, and a binding no turn took within its time has lapsed. Control: the checked account
/// opens, and the binding is used once.
#[tokio::test]
async fn a_switch_opens_on_the_account_it_was_checked_on_or_not_at_all() {
    let dir = scratch("switch-checked");
    let launches = dir.join("launches");
    let claude = fake_with_env(
        &dir,
        "fake-claude",
        &[("FAKE_LAUNCHES", launches.to_string_lossy().into_owned())],
    );
    let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
    let account = accounts.add("claude", "Main", None, false).unwrap();
    drop(accounts);
    let app = live_app(&dir, vec![("claude", claude.clone())]);
    let live = &app.live;
    let thread = live
        .store
        .lock()
        .unwrap()
        .create_thread("t", "claude", None)
        .unwrap();
    let run_id = live.run_ids.run_id(thread, "claude");
    live.hub.set_run_mode(&run_id, Mode::Auto);
    live.bind_switch(thread, "claude", "another-account".into());
    let refused = live
        .open_chat("claude", claude.clone(), thread, &run_id, vec![], None)
        .await;
    assert!(
        refused
            .as_ref()
            .err()
            .is_some_and(|e| e.contains("account changed")),
        "{:?}",
        refused.err()
    );
    assert!(!launches.exists(), "no agent was launched");
    let stale = live.bind_switch(thread, "claude", "another-account".into());
    live.bind_switch(thread, "claude", account.id.clone());
    live.unbind_switch(thread, stale);
    assert!(
        (live.switch_checked.guard().get(&thread)).is_some_and(|b| b.account == account.id),
        "an older switch's failure leaves the newer binding"
    );
    let run_id = live.run_ids.run_id(thread, "claude");
    live.hub.set_run_mode(&run_id, Mode::Auto);
    let opened = live
        .open_chat("claude", claude.clone(), thread, &run_id, vec![], None)
        .await;
    assert!(opened.is_ok(), "the checked account opens");
    assert!(live.switch_checked.guard().is_empty(), "used once");

    live.bind_switch(thread, "claude", "another-account".into());
    if let Some(b) = live.switch_checked.guard().get_mut(&thread) {
        b.at = (b.at.checked_sub(SWITCH_BINDING_TTL)).unwrap();
    }
    let run_id = live.run_ids.run_id(thread, "claude");
    live.hub.set_run_mode(&run_id, Mode::Auto);
    let later = live
        .open_chat("claude", claude, thread, &run_id, vec![], None)
        .await;
    assert!(later.is_ok(), "a lapsed binding binds nothing");
    assert!(live.switch_checked.guard().is_empty(), "and is dropped");
    let _ = std::fs::remove_dir_all(dir);
}

/// "Switch now" on a turn waiting in its pause opens its target on the account it was checked on just now: the turn's
/// own runs take it, another thread's do not, and a thread with no run waiting is refused.
#[tokio::test]
async fn a_paused_switch_takes_the_account_checked_now() {
    let dir = scratch("switch-paused");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let (thread, other, idle) = {
        let s = live.store.lock().unwrap();
        (
            s.create_thread("t", "claude", None).unwrap(),
            s.create_thread("o", "claude", None).unwrap(),
            s.create_thread("i", "claude", None).unwrap(),
        )
    };
    let mine = live.run_ids.run_id(thread, "claude");
    let theirs = live.run_ids.run_id(other, "claude");
    for run in [&mine, &theirs] {
        let mut start = TurnStart::default();
        start
            .checked
            .insert("codex".into(), "checked-at-pause".into());
        live.starts.guard().insert(run.clone(), start);
    }
    assert!(live.recheck_switch(thread, "codex", "checked-now"));
    let checked = |run: &str| live.starts.guard()[run].checked["codex"].clone();
    assert_eq!(checked(&mine), "checked-now");
    assert_eq!(checked(&theirs), "checked-at-pause");
    assert!(!live.recheck_switch(idle, "codex", "checked-now"));
    let _ = std::fs::remove_dir_all(dir);
}

/// Polish plan 0.3: a turn that hits its limit on Claude goes on with Codex in the same project folder (it opened in
/// the app's working folder before, with write access there), at the effort it asked for and without Claude's model
/// name (Codex lists no such model). When the project folder is gone the failover is refused with the reason, and
/// Codex is not started.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn failover_keeps_the_project_folder_and_the_effort() {
    let dir = scratch("failover-project");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let start = dir.join("codex-start.json");
    let args_file = dir.join("codex-args.txt");
    let claude = fake_with_env(&dir, "fake-claude", &[("FAKE_LIMIT", "1".into())]);
    let codex = fake_with_env(
        &dir,
        "fake-codex",
        &[
            ("FAKE_CODEX_START", start.to_string_lossy().into_owned()),
            ("FAKE_ARG_CAPTURE", args_file.to_string_lossy().into_owned()),
        ],
    );
    let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
    accounts.add("claude", "Main", None, false).unwrap();
    let codex_account = accounts.add("codex", "Work", None, false).unwrap();
    sign_in(&codex_account);
    drop(accounts);
    let app = live_app(
        &dir,
        vec![("claude", claude.clone()), ("codex", codex.clone())],
    );
    let live = &app.live;
    let thread = live
        .store
        .lock()
        .unwrap()
        .create_thread_as(
            "t",
            "claude",
            None,
            "chat",
            Some(&project.to_string_lossy()),
        )
        .unwrap();
    let run_id = live.run_ids.run_id(thread, "claude");
    // A session opens only for a run a start seated (`open_with`), so the test seats it as a turn does.
    live.hub.set_run_mode(&run_id, Mode::Auto);
    let extra = sequence_core::providers::registry()
        .provider("claude")
        .unwrap()
        .args("sonnet", Some("high"));
    assert_eq!(extra, ["--model", "sonnet", "--effort", "high"]);
    let opened = live
        .open_in_with_resume(
            "claude",
            claude,
            thread,
            &run_id,
            0,
            extra,
            Some(project.clone()),
        )
        .await
        .unwrap();
    let failover = live.failover(thread, vec![], vec![], "hello".into());
    let (tx, mut rx) = mpsc::channel(256);
    let drain = tokio::spawn(async move { while rx.recv().await.is_some() {} });
    let (_stop, stop_rx) = oneshot::channel();
    let (text, outcome) = tokio::time::timeout(
        std::time::Duration::from_secs(60),
        live.drive_outcome(
            opened.session,
            "claude",
            thread,
            run_id.clone(),
            "hello".into(),
            Some(failover),
            tx,
            stop_rx,
        ),
    )
    .await
    .expect("the turn ended");
    let _ = drain.await;
    assert!(
        matches!(outcome, fo::Outcome::Finished),
        "{outcome:?}: {text}"
    );
    assert!(
        text.contains("codex_home="),
        "Codex did not take the turn over: {text}"
    );
    let got: Value = crate::json_from_str(&std::fs::read_to_string(&start).unwrap()).unwrap();
    let cwd = PathBuf::from(got["cwd"].as_str().unwrap());
    assert_eq!(
        std::fs::canonicalize(&cwd).unwrap(),
        std::fs::canonicalize(&project).unwrap(),
        "Codex started in {}",
        cwd.display()
    );
    let args = std::fs::read_to_string(&args_file).unwrap();
    let args: Vec<&str> = args.lines().collect();
    assert!(
        args.windows(2)
            .any(|w| w == ["-c", "model_reasoning_effort=high"]),
        "the effort was not kept: {args:?}"
    );
    assert!(
        !args
            .iter()
            .any(|a| a.contains("sonnet") || *a == "--model" || *a == "--effort"),
        "Claude's flags reached Codex: {args:?}"
    );
    // The project folder is gone: the failover is refused with the reason, and Codex does not start anywhere.
    // (Windows: the folder is locked until the closed Codex process, whose working folder it was, has exited.)
    let mut removed = std::fs::remove_dir_all(&project);
    for _ in 0..100 {
        if removed.is_ok() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        removed = std::fs::remove_dir_all(&project);
    }
    removed.unwrap();
    std::fs::remove_file(&start).unwrap();
    let host = LiveHost {
        live: live.clone(),
        thread_id: thread,
        run_id: run_id.clone(),
    };
    let err = fo::Host::open(&host, "codex", &codex)
        .await
        .err()
        .expect("a failover into a missing folder is refused");
    assert!(
        err.contains("project folder") && err.contains("no longer exists"),
        "{err}"
    );
    assert!(
        !start.exists(),
        "Codex was started although the project folder is gone"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A plan-window reading in `live`'s usage store, `age_ms` old: `pick_start` reads the worst
/// fresh one, and [`seq_usage::Freshness`] decides fresh from `observed_at`.
fn plan_reading(live: &Live, account_id: &str, provider: &str, used_pct: f64, age_ms: i64) {
    let now = seq_accounts::now_ms();
    live.usage_db()
        .unwrap()
        .lock()
        .unwrap()
        .insert_limit(&seq_usage::LimitSnapshot {
            provider: provider.into(),
            account_id: account_id.into(),
            window: seq_usage::WindowKind::FiveHour,
            used_pct,
            resets_at: Some(now + seq_usage::BLOCK),
            source: seq_usage::Source::Server,
            observed_at: now - age_ms,
            freshness: seq_usage::Freshness::Live,
            via: None,
            note: None,
            scope: None,
        })
        .unwrap();
}

/// A chat turn on `agent` of a fresh thread, with failover on (`live.failover`, the project's
/// opt-in): the reply text, the outcome and whether a warm session was kept at the end.
async fn preempt_turn(
    live: &Arc<Live>,
    agent: &str,
    program: &std::path::Path,
) -> (i64, String, fo::Outcome, bool) {
    let thread = live
        .store
        .lock()
        .unwrap()
        .create_thread("t", agent, None)
        .unwrap();
    let run_id = live.run_ids.run_id(thread, agent);
    live.hub.set_run_mode(&run_id, Mode::Auto);
    let opened = live
        .open_chat(agent, program.to_path_buf(), thread, &run_id, vec![], None)
        .await
        .unwrap();
    let failover = live.failover(thread, vec![], vec![], "hello".into());
    let (tx, mut rx) = mpsc::channel(256);
    let drain = tokio::spawn(async move { while rx.recv().await.is_some() {} });
    let (_stop, stop_rx) = oneshot::channel();
    let (text, outcome, parked) = tokio::time::timeout(
        std::time::Duration::from_secs(60),
        live.drive_chat(
            opened.session,
            opened.keep,
            agent,
            thread,
            run_id,
            "hello".into(),
            Some(failover),
            tx,
            stop_rx,
        ),
    )
    .await
    .expect("the turn ended");
    let _ = drain.await;
    (thread, text, outcome, parked.is_some())
}

/// The plan-aware start: a fresh reading that puts the chosen agent's worst plan window at or
/// over `PREEMPT_AT` starts the turn on the candidate with the most room instead — the same
/// take-over and packed handoff a mid-turn limit uses, and the switched session is never kept
/// warm under the first agent's key.
#[tokio::test]
async fn a_full_plan_starts_on_the_next_candidate() {
    let dir = scratch("preempt-full");
    let claude = fake_with_env(&dir, "fake-claude", &[]);
    let codex = fake_with_env(&dir, "fake-codex", &[]);
    let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
    let main = accounts.add("claude", "Main", None, false).unwrap();
    let work = accounts.add("codex", "Work", None, false).unwrap();
    sign_in(&work);
    drop(accounts);
    let app = live_app(
        &dir,
        vec![("claude", claude.clone()), ("codex", codex.clone())],
    );
    let live = &app.live;
    plan_reading(live, &main.id, "claude", 99.0, 0);
    plan_reading(live, &work.id, "codex", 10.0, 0);
    let (_thread, text, outcome, kept) = preempt_turn(live, "claude", &claude).await;
    assert_eq!(outcome, fo::Outcome::Finished, "{text}");
    assert!(
        text.contains("codex_home="),
        "the turn started on the candidate with room: {text}"
    );
    assert!(!text.contains("config_dir="), "{text}");
    assert!(
        text.contains("hello"),
        "the handoff carried the ask: {text}"
    );
    assert!(
        !kept,
        "a switched turn's session is not kept under the first agent's key"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Two turns moving at once on a full pool both move: each chosen agent's session gives its slot
/// back before the candidate opens, as at a limit. Held across the open, each turn kept one slot
/// and waited for the other's (Windows, Nov 24 2026: both preempt tests hung to their cap).
#[tokio::test]
async fn two_turns_moving_at_once_on_a_full_pool_both_move() {
    let dir = scratch("preempt-pool");
    let claude = fake_with_env(&dir, "fake-claude", &[]);
    let codex = fake_with_env(&dir, "fake-codex", &[]);
    let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
    let main = accounts.add("claude", "Main", None, false).unwrap();
    let work = accounts.add("codex", "Work", None, false).unwrap();
    sign_in(&work);
    drop(accounts);
    let app = live_app(
        &dir,
        vec![("claude", claude.clone()), ("codex", codex.clone())],
    );
    let live = &app.live;
    plan_reading(live, &main.id, "claude", 99.0, 0);
    plan_reading(live, &work.id, "codex", 10.0, 0);
    let mut turns = vec![];
    for _ in 0..2 {
        let thread = live
            .store
            .lock()
            .unwrap()
            .create_thread("t", "claude", None)
            .unwrap();
        let run_id = live.run_ids.run_id(thread, "claude");
        live.hub.set_run_mode(&run_id, Mode::Auto);
        let opened = live
            .open_chat("claude", claude.clone(), thread, &run_id, vec![], None)
            .await
            .unwrap();
        turns.push((thread, run_id, opened));
    }
    // Both chosen sessions hold a slot; every top-level slot still free is taken.
    let pool = sequence_core::agent_slots::global();
    let _held: Vec<_> = std::iter::from_fn(|| pool.try_acquire(0)).collect();
    let drives = turns.into_iter().map(|(thread, run_id, opened)| {
        let failover = live.failover(thread, vec![], vec![], "hello".into());
        let (tx, mut rx) = mpsc::channel(256);
        tokio::spawn(async move { while rx.recv().await.is_some() {} });
        let (stop, stop_rx) = oneshot::channel::<()>();
        async move {
            let _stop = stop;
            live.drive_chat(
                opened.session,
                opened.keep,
                "claude",
                thread,
                run_id,
                "hello".into(),
                Some(failover),
                tx,
                stop_rx,
            )
            .await
        }
    });
    let mut drives: Vec<_> = drives.collect();
    let (second, first) = (drives.pop().unwrap(), drives.pop().unwrap());
    let (a, b) = tokio::time::timeout(std::time::Duration::from_secs(20), async {
        tokio::join!(first, second)
    })
    .await
    .expect("both turns ended: neither waits on the other's slot");
    for (text, outcome, _) in [a, b] {
        assert_eq!(outcome, fo::Outcome::Finished, "{text}");
        assert!(text.contains("codex_home="), "the turn moved: {text}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// Anything not known for sure keeps the chosen agent: a stale reading is no reason to move (the
/// window may have rolled over since), and a missing one is none either.
#[tokio::test]
async fn stale_readings_keep_the_chosen_agent() {
    let dir = scratch("preempt-stale");
    let claude = fake_with_env(&dir, "fake-claude", &[]);
    let codex = fake_with_env(&dir, "fake-codex", &[]);
    let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
    let main = accounts.add("claude", "Main", None, false).unwrap();
    let work = accounts.add("codex", "Work", None, false).unwrap();
    sign_in(&work);
    drop(accounts);
    let app = live_app(
        &dir,
        vec![("claude", claude.clone()), ("codex", codex.clone())],
    );
    let live = &app.live;
    plan_reading(live, &work.id, "codex", 10.0, 0);
    // Nothing fresh on the chosen agent at all: fail closed to it.
    let (_t, text, outcome, _kept) = preempt_turn(live, "claude", &claude).await;
    assert_eq!(outcome, fo::Outcome::Finished, "{text}");
    assert!(text.contains("config_dir="), "missing stays put: {text}");
    assert!(!text.contains("codex_home="), "{text}");
    // A reading two hours old is `Freshness::Stale`, ignored like a missing one.
    plan_reading(live, &main.id, "claude", 99.0, 2 * seq_usage::HOUR);
    let (_t, text, outcome, _kept) = preempt_turn(live, "claude", &claude).await;
    assert_eq!(outcome, fo::Outcome::Finished, "{text}");
    assert!(text.contains("config_dir="), "stale stays put: {text}");
    assert!(!text.contains("codex_home="), "{text}");
    let _ = std::fs::remove_dir_all(dir);
}

/// Failover on, a full plan, and no other signed-in agent installed: there is no one to move to,
/// so the turn stays on the chosen agent.
#[tokio::test]
async fn no_candidates_keeps_the_chosen_agent() {
    let dir = scratch("preempt-none");
    let claude = fake_with_env(&dir, "fake-claude", &[]);
    let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
    let main = accounts.add("claude", "Main", None, false).unwrap();
    drop(accounts);
    let app = live_app(&dir, vec![("claude", claude.clone())]);
    let live = &app.live;
    plan_reading(live, &main.id, "claude", 99.0, 0);
    let (_t, text, outcome, _kept) = preempt_turn(live, "claude", &claude).await;
    assert_eq!(outcome, fo::Outcome::Finished, "{text}");
    assert!(
        text.contains("config_dir="),
        "no candidate, no move: {text}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The reason reaches the thread as the agent note the UI shows, and the provider-switch row
/// says `preempt` — the same records a mid-turn limit writes.
#[tokio::test]
async fn the_reason_is_noted() {
    let dir = scratch("preempt-note");
    let claude = fake_with_env(&dir, "fake-claude", &[]);
    let codex = fake_with_env(&dir, "fake-codex", &[]);
    let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
    let main = accounts.add("claude", "Main", None, false).unwrap();
    let work = accounts.add("codex", "Work", None, false).unwrap();
    sign_in(&work);
    drop(accounts);
    let app = live_app(
        &dir,
        vec![("claude", claude.clone()), ("codex", codex.clone())],
    );
    let live = &app.live;
    plan_reading(live, &main.id, "claude", 99.0, 0);
    plan_reading(live, &work.id, "codex", 10.0, 0);
    let thread = live
        .store
        .lock()
        .unwrap()
        .create_thread("t", "claude", None)
        .unwrap();
    let run_id = live.run_ids.run_id(thread, "claude");
    live.hub.set_run_mode(&run_id, Mode::Auto);
    let opened = live
        .open_chat("claude", claude.clone(), thread, &run_id, vec![], None)
        .await
        .unwrap();
    let failover = live.failover(thread, vec![], vec![], "hello".into());
    let (tx, rx) = mpsc::channel(256);
    let (_stop, stop_rx) = oneshot::channel();
    {
        let s = live.store.lock().unwrap();
        crate::record_turn_for_run(&s, thread, "claude", "hello", &run_id).unwrap();
    }
    let pumped = live.pump_with_resume(
        PumpRun {
            run_id: run_id.clone(),
            thread_id: thread,
            agent: "claude".into(),
            class: seq_usage::RunClass::ChatTurn,
        },
        rx,
        |_| true,
        |_| {},
        opened.resume.clone(),
    );
    let (text, outcome, _parked) = tokio::time::timeout(
        std::time::Duration::from_secs(60),
        live.drive_chat(
            opened.session,
            opened.keep,
            "claude",
            thread,
            run_id,
            "hello".into(),
            Some(failover),
            tx,
            stop_rx,
        ),
    )
    .await
    .expect("the turn ended");
    assert_eq!(outcome, fo::Outcome::Finished, "{text}");
    pumped.await.unwrap().expect("the pump stored the turn");
    let notes: Vec<String> = live
        .store
        .lock()
        .unwrap()
        .messages(thread, 0, 50)
        .unwrap()
        .into_iter()
        .filter(|m| m.kind == "failover")
        .map(|m| m.body)
        .collect();
    assert_eq!(notes.len(), 1, "one note for the move: {notes:?}");
    assert!(notes[0].contains("Claude"), "{}", notes[0]);
    assert!(notes[0].contains("Starting on Codex"), "{}", notes[0]);
    let switches = live
        .store
        .lock()
        .unwrap()
        .provider_switches(Some(thread))
        .unwrap();
    assert_eq!(switches.len(), 1, "{switches:?}");
    assert_eq!(switches[0]["reason"], "preempt");
    let _ = std::fs::remove_dir_all(dir);
}

fn owned(c: &[Candidate]) -> Vec<String> {
    c.iter().map(|c| c.agent.clone()).collect()
}

/// A pin that cannot be read is no pin and no fallback: the thread's provider is not a candidate, whatever other
/// account of it is signed in. A thread with no pin at all still takes the provider's first account.
#[test]
fn a_pin_that_cannot_be_read_offers_no_other_account() {
    let e = setup("cands-badpin");
    let found = [fake_cli("claude"), fake_cli("codex")];
    let work = e.accounts.add("codex", "Work", None, false).unwrap();
    let other = e.accounts.add("codex", "Other", None, false).unwrap();
    sign_in(&work);
    sign_in(&other);
    e.accounts.pin_thread(1, &work.id).unwrap();
    let cands = |thread: i64| {
        owned(&failover_candidates(
            &e.accounts,
            None,
            &found,
            "claude",
            thread,
            NOW,
        ))
    };
    assert_eq!(cands(1), ["codex"], "a readable pin is a candidate");
    let db = rusqlite::Connection::open(e.dir.join("data").join("accounts.db")).unwrap();
    db.execute_batch(
        "PRAGMA foreign_keys=OFF; UPDATE thread_pins SET account_id='gone' WHERE thread_id=1;",
    )
    .unwrap();
    assert!(
        cands(1).is_empty(),
        "the pinned account cannot be read: no fallback to another"
    );
    assert_eq!(
        cands(2),
        ["codex"],
        "an unpinned thread still runs on the first account"
    );
}

/// Usage that cannot be read is not usage left: a provider whose limits query fails is not a candidate. No
/// reading at all (nothing recorded yet) still is.
#[test]
fn a_limits_read_that_fails_is_not_room_to_fail_over_into() {
    let e = setup("cands-badusage");
    let found = [fake_cli("claude"), fake_cli("codex")];
    sign_in(&e.accounts.add("codex", "Work", None, false).unwrap());
    let path = e.dir.join("usage.db");
    let usage = seq_usage::Usage::open(&path, jiff::tz::TimeZone::UTC).unwrap();
    let cands = || {
        owned(&failover_candidates(
            &e.accounts,
            Some(&usage),
            &found,
            "claude",
            1,
            NOW,
        ))
    };
    assert_eq!(cands(), ["codex"], "no reading yet: a candidate");
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch("DROP TABLE limit_snapshots")
        .unwrap();
    assert!(
        cands().is_empty(),
        "a failed limits read counted as unspent"
    );
}

/// The account a failover candidate was checked on is the one it opens on: a default changed between the check and
/// the open refuses the take-over, and a fresh check on the new account opens. A turn whose start was never recorded
/// cannot be taken over at all.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn a_failover_opens_only_on_the_account_it_was_checked_on() {
    let dir = scratch("failover-checked");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let claude = fake_with_env(&dir, "fake-claude", &[]);
    let codex = fake_with_env(&dir, "fake-codex", &[]);
    let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
    sign_in(&accounts.add("claude", "Main", None, false).unwrap());
    let work = accounts.add("codex", "Work", None, false).unwrap();
    let other = accounts.add("codex", "Other", None, false).unwrap();
    sign_in(&work);
    sign_in(&other);
    accounts.set_default("global", "codex", &work.id).unwrap();
    let app = live_app(
        &dir,
        vec![("claude", claude.clone()), ("codex", codex.clone())],
    );
    let live = &app.live;
    let thread = live
        .store
        .lock()
        .unwrap()
        .create_thread_as(
            "t",
            "claude",
            None,
            "chat",
            Some(&project.to_string_lossy()),
        )
        .unwrap();
    let run_id = live.run_ids.run_id(thread, "claude");
    live.hub.set_run_mode(&run_id, Mode::Auto);
    let opened = live
        .open_in_with_resume(
            "claude",
            claude,
            thread,
            &run_id,
            0,
            vec![],
            Some(project.clone()),
        )
        .await
        .unwrap();
    let host = LiveHost {
        live: live.clone(),
        thread_id: thread,
        run_id: run_id.clone(),
    };
    assert_eq!(
        agents(&fo::Host::candidates(&host, "claude").await),
        ["codex"]
    );
    // The person moves the default to another account after the check, before the open.
    accounts.set_default("global", "codex", &other.id).unwrap();
    let err = fo::Host::open(&host, "codex", &codex)
        .await
        .err()
        .expect("a take-over on an account nobody checked is refused");
    assert!(err.contains("account"), "{err}");
    // Checked again, on the account it now runs on, it opens.
    assert_eq!(
        agents(&fo::Host::candidates(&host, "claude").await),
        ["codex"]
    );
    let mut next = fo::Host::open(&host, "codex", &codex).await.unwrap();
    next.close().await;
    let mut first = opened.session;
    first.close().await;
    // A run whose start was never recorded is not taken over with a guessed folder and depth.
    let unknown = LiveHost {
        live: live.clone(),
        thread_id: thread,
        run_id: "never-started".into(),
    };
    live.hub.set_run_mode("never-started", Mode::Auto);
    assert!(fo::Host::open(&unknown, "codex", &codex).await.is_err());
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn brain_v2_switch_reads_evidence_after_the_turn_started() {
    let dir = scratch("switch-evidence");
    let app = live_app(&dir, vec![]);
    let live = app.live;
    let t = thread_of(&live, "claude");
    let add = |role, kind, text| {
        live.store
            .lock()
            .unwrap()
            .add_message(t, role, kind, text)
            .unwrap()
    };
    add("user", "text", "fix build");
    let switch = live.turn_failover(t, vec![], None, "fix build".into());
    add("user", "text", "only the library");
    add(
        "agent",
        "step",
        r#"{"type":"step","kind":"edit","label":"Edited","target":"src/lib.rs","status":"done"}"#,
    );
    add(
        "agent",
        "step",
        r#"{"type":"step","kind":"term","label":"Ran","target":"cargo test","status":"done","exit_code":1}"#,
    );
    let packet = (switch.handoff)("claude", "partial reply");
    for needle in [
        "fix build",
        "only the library",
        "partial reply",
        "src/lib.rs",
        "cargo test (exit 1)",
        "check failed",
    ] {
        assert!(packet.contains(needle), "{packet}");
    }
    live.close_sessions();
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn hotswap_checked_account_survives_missing_or_replaced_card_binding() {
    let dir = scratch("swap-account");
    let launches = dir.join("launches");
    let claude = fake_with_env(
        &dir,
        "fake-claude",
        &[("FAKE_LAUNCHES", launches.to_string_lossy().into_owned())],
    );
    let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
    let account = accounts.add("claude", "Main", None, false).unwrap();
    drop(accounts);
    let app = live_app(&dir, vec![("claude", claude.clone())]);
    let live = &app.live;
    let thread = live
        .store
        .lock()
        .unwrap()
        .create_thread("t", "claude", None)
        .unwrap();
    for overwrite in [false, true] {
        if overwrite {
            live.bind_switch(thread, "claude", account.id.clone());
        }
        let run = live.run_ids.run_id(thread, "claude");
        live.hub.set_run_mode(&run, Mode::Auto);
        let (_tx, mut rx) = tokio::sync::oneshot::channel();
        let refused = live
            .open_chat_stoppable(
                "claude",
                claude.clone(),
                thread,
                &run,
                0,
                vec![],
                None,
                None,
                &mut rx,
                Some("other-account"),
            )
            .await;
        assert!(refused.err().is_some_and(|e| e.contains("account changed")));
        assert!(!launches.exists());
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// A take-over runs in the thread's permission pick as a chat turn on that agent would ([`thread_mode`]): the same
/// agent resuming after its reset keeps Claude's Plan, and Codex is refused, never started in its own full auto. A
/// background run never took the pick, so its take-over does not either.
#[tokio::test]
async fn a_take_over_keeps_the_threads_permission_pick_or_is_refused() {
    let dir = scratch("failover-mode");
    let claude_args = dir.join("claude-args.txt");
    let codex_start = dir.join("codex-start.json");
    let claude = fake_with_env(
        &dir,
        "fake-claude",
        &[(
            "FAKE_ARG_CAPTURE",
            claude_args.to_string_lossy().into_owned(),
        )],
    );
    let codex = fake_with_env(
        &dir,
        "fake-codex",
        &[(
            "FAKE_CODEX_START",
            codex_start.to_string_lossy().into_owned(),
        )],
    );
    let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
    sign_in(&accounts.add("claude", "Main", None, false).unwrap());
    sign_in(&accounts.add("codex", "Work", None, false).unwrap());
    drop(accounts);
    let app = live_app(
        &dir,
        vec![("claude", claude.clone()), ("codex", codex.clone())],
    );
    let live = &app.live;
    let thread = live
        .store
        .guard()
        .create_thread("t", "claude", None)
        .unwrap();
    (live.store.guard())
        .set_thread_permission_mode(thread, "claude", "plan")
        .unwrap();
    // The fake writes its arguments once its process is up, which may be after the open returns.
    let started_in = |args: PathBuf| async move {
        for _ in 0..200 {
            if let Ok(args) = std::fs::read_to_string(&args) {
                let args: Vec<&str> = args.lines().collect();
                return args
                    .windows(2)
                    .find(|w| w[0] == "--permission-mode")
                    .map(|w| w[1].to_string());
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        panic!("Claude never started");
    };
    // The thread's chat turn on Claude starts in Plan.
    let run_id = live.run_ids.run_id(thread, "claude");
    live.hub.set_run_mode(&run_id, Mode::Auto);
    let mut first = live
        .open_chat("claude", claude.clone(), thread, &run_id, vec![], None)
        .await
        .unwrap()
        .session;
    assert_eq!(
        started_in(claude_args.clone()).await.as_deref(),
        Some("plan")
    );
    first.close().await;
    std::fs::remove_file(&claude_args).unwrap();
    let host = LiveHost {
        live: live.clone(),
        thread_id: thread,
        run_id: run_id.clone(),
    };
    // Claude again after its reset: still Plan, never its full auto.
    let mut same = fo::Host::open(&host, "claude", &claude).await.unwrap();
    assert_eq!(
        started_in(claude_args.clone()).await.as_deref(),
        Some("plan")
    );
    same.close().await;
    // Codex has no Plan of its own: the take-over is refused and Codex never starts.
    assert_eq!(
        agents(&fo::Host::candidates(&host, "claude").await),
        ["codex"]
    );
    let err = fo::Host::open(&host, "codex", &codex)
        .await
        .err()
        .expect("Claude's Plan is never run as Codex's full auto");
    assert!(err.contains("permission mode for codex"), "{err}");
    assert!(!codex_start.exists(), "Codex started although refused");
    // A background run on the same thread never took the pick: its take-over opens Codex as it would have.
    let background = "background-run";
    live.hub.set_run_mode(background, Mode::Auto);
    let mut bg = live
        .open_in_with_resume("claude", claude, thread, background, 0, vec![], None)
        .await
        .unwrap()
        .session;
    bg.close().await;
    let host = LiveHost {
        live: live.clone(),
        thread_id: thread,
        run_id: background.into(),
    };
    let mut next = fo::Host::open(&host, "codex", &codex).await.unwrap();
    next.close().await;
    let _ = std::fs::remove_dir_all(dir);
}
