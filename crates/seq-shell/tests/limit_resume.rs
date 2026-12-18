//! 114: a turn a usage limit ended carries its reset into `turn_next.resume_at`, and
//! [`Api::resume_due`] (the services tick's one pass) starts its retry when that time comes — not a
//! moment before, never twice, and never on a thread the person stopped. Fake CLIs only.
#![cfg(unix)]
use seq_shell::live::Live;
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::detect::DetectedCli;
use sequence_core::sync::Mutex;
use sequence_core::threadstatus::ThreadStatus;
use sequence_core::Store;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The reset `fake-claude` reports with `FAKE_LIMIT` (epoch seconds), in the epoch ms `turn_next` keeps.
const RESET_MS: i64 = 1_893_456_000_000;

/// A launcher for the fake Claude with `env` exported (same shape as the other shell tests').
fn fake_with_env(dir: &Path, env: &[(&str, String)]) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-claude");
    let path = dir.join("fake-claude");
    let mut body = String::from("#!/bin/sh\n");
    for (k, v) in env {
        body.push_str(&format!("export {k}='{v}'\n"));
    }
    body.push_str(&format!("exec python3 '{}' \"$@\"\n", script.display()));
    std::fs::write(&path, body).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn boot(dir: &Path, claude: PathBuf) -> (Arc<Live>, Arc<seq_shell::Api>) {
    let (hub, _questions) = ApprovalHub::new(Mode::Skip);
    let detected = DetectedCli {
        kind: "claude".into(),
        name: "claude".into(),
        path: claude,
    };
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let runs = Arc::new(sequence_core::runs::RunRegistry::default());
    let live = Live::new_in(
        store.clone(),
        hub,
        runs.clone(),
        dir.join("approvals.sock"),
        dir.join("seqd-not-built"),
        Arc::new(seq_shell::NoEvents),
        dir.join("data"),
        dir.join("home"),
        Box::new(move || vec![detected.clone()]),
    );
    let api = Arc::new(seq_shell::Api {
        store,
        trace_db_path: None,
        hub: live.hub.clone(),
        socket: dir.join("approvals.sock"),
        runs,
        events: Arc::new(seq_shell::NoEvents),
        live: Default::default(),
    });
    api.live.set(live.clone()).ok();
    live.api.set(Arc::downgrade(&api)).ok();
    (live, api)
}

/// Nobody reads this turn's events; they are stored either way.
fn quiet() -> seq_shell::Emit {
    Arc::new(|_| false)
}

/// The thread's turn ends inside a generous bound (a fake CLI answers in ms; never a fixed sleep).
async fn wait_idle(api: &seq_shell::Api, thread: i64) {
    for _ in 0..600 {
        let busy = api
            .store
            .lock()
            .unwrap()
            .thread(thread)
            .unwrap()
            .is_some_and(|t| ThreadStatus::parse(&t.status).is_some_and(ThreadStatus::is_working));
        if !busy {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("the turn did not end");
}

/// The settle writes `resume_at` a tick after the thread's status flips: read it to the value wanted.
async fn wait_resume_at(api: &seq_shell::Api, thread: i64, want: Option<i64>) {
    for _ in 0..600 {
        if api.turn_next_get(thread).unwrap().resume_at == want {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("resume_at never became {want:?}");
}

fn user_turns(api: &seq_shell::Api, thread: i64) -> usize {
    api.store
        .lock()
        .unwrap()
        .messages(thread, 0, 1_000)
        .unwrap()
        .iter()
        .filter(|m| m.role == "user")
        .count()
}

#[tokio::test]
async fn a_limited_turn_resumes_itself_at_the_reset_and_a_stopped_threads_lapses() {
    let dir = std::env::temp_dir().join(format!("seq-limit-resume-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let claude = fake_with_env(&dir, &[("FAKE_LIMIT", "1".into())]);
    let (_live, api) = boot(&dir, claude);
    let t = {
        let s = api.store.lock().unwrap();
        s.create_thread_as(
            "t",
            "claude",
            None,
            "chat",
            Some(&project.to_string_lossy()),
        )
        .unwrap()
    };
    let (kept, gone, uid, old) = {
        let s = api.store.lock().unwrap();
        let kept = s.create_thread("Keep", "claude", None).unwrap();
        let gone = s.create_thread("Old", "claude", None).unwrap();
        let uid = |id| s.room_by_thread_id(id).unwrap().unwrap().room_uid;
        (kept, gone, uid(kept), uid(gone))
    };
    let request = serde_json::json!({
        "thread_id": t.to_string(), "model":"", "effort":"",
        "text": format!("settle @thread:{gone}"),
        "mentions":[{"thread_uid":uid},{"thread_uid":old}]
    });
    api.v2_send_prompt(serde_json::from_value(request).unwrap())
        .unwrap();
    wait_idle(&api, t).await;
    wait_resume_at(&api, t, Some(RESET_MS)).await;
    assert_eq!(user_turns(&api, t), 1, "the limited turn");

    {
        let s = api.store.lock().unwrap();
        assert!(s.owner_mentions_thread(t, kept).unwrap());
        assert!(s.owner_mentions_thread(t, gone).unwrap());
        assert_eq!(s.turn_retry(t).unwrap().mentions.len(), 2);
        assert!(s.discard_thread(gone).unwrap());
        assert_eq!(
            s.create_thread("Replacement", "claude", None).unwrap(),
            gone
        );
        assert!(!s.owner_mentions_thread(t, gone).unwrap());
    }
    // A pass a moment before the reset starts nothing.
    assert_eq!(api.resume_due(RESET_MS - 1).await.unwrap(), 0);
    assert_eq!(user_turns(&api, t), 1, "not yet");

    // At the reset exactly one turn runs; it ends limited again and re-arms, once.
    assert_eq!(api.resume_due(RESET_MS).await.unwrap(), 1);
    assert_eq!(user_turns(&api, t), 2, "the resume ran once");
    wait_resume_at(&api, t, Some(RESET_MS)).await;

    assert!(!api
        .store
        .lock()
        .unwrap()
        .owner_mentions_thread(t, gone)
        .unwrap());
    let replay = api.turn_retry(t).unwrap();
    assert_eq!(
        replay.mentions,
        [sequence_core::store::ThreadMention { thread_uid: uid }]
    );
    // A thread the person stopped is never resumed: its timer lapses (the live thread's re-armed
    // timer is cleared first, so only the stopped thread is due).
    api.turn_resume_at(t, None).unwrap();
    let stopped = {
        let s = api.store.lock().unwrap();
        let t = s
            .create_thread_as(
                "stopped",
                "claude",
                None,
                "chat",
                Some(&project.to_string_lossy()),
            )
            .unwrap();
        s.add_message(t, "user", "text", "again").unwrap();
        s.turn_resume_at(t, Some(RESET_MS)).unwrap();
        s.set_status(t, "stopped").unwrap();
        t
    };
    assert_eq!(api.resume_due(RESET_MS).await.unwrap(), 0, "{stopped}");
    assert_eq!(user_turns(&api, stopped), 1, "nothing started on it");
    wait_resume_at(&api, stopped, None).await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// Settings > Usage > Continuity with "Auto-resume" off: the limited turn ends as it was and arms no resume; turning it
/// back on arms the next limited turn again (the control).
#[tokio::test]
async fn with_auto_resume_off_a_limited_turn_arms_no_resume() {
    let dir = std::env::temp_dir().join(format!("seq-limit-noresume-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let claude = fake_with_env(&dir, &[("FAKE_LIMIT", "1".into())]);
    let (_live, api) = boot(&dir, claude);
    for (auto, want) in [(false, None), (true, Some(RESET_MS))] {
        api.store.lock().unwrap().set_auto_resume(auto).unwrap();
        let t = project_thread(&api, &project);
        api.run_agent(
            t,
            "say hi".into(),
            "claude".into(),
            Mode::Skip,
            None,
            None,
            Some(project.to_string_lossy().into_owned()),
            None,
            None,
            None,
            quiet(),
        )
        .await
        .unwrap();
        wait_idle(&api, t).await;
        for _ in 0..600 {
            if !(api.store.lock().unwrap().turn_outcomes(t).unwrap()).is_empty() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        wait_resume_at(&api, t, want).await;
        assert_eq!(
            api.turn_next_get(t).unwrap().resume_at,
            want,
            "auto-resume {auto}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn said(api: &seq_shell::Api, thread: i64) -> String {
    api.store
        .lock()
        .unwrap()
        .messages(thread, 0, 1_000)
        .unwrap()
        .into_iter()
        .map(|m| m.body)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The asks file every turn of these fakes asks: computer use, then a shell command.
fn asks_file(dir: &Path) -> String {
    let asks = dir.join("asks.json");
    std::fs::write(
        &asks,
        r#"[["mcp__seq__computer", {"action": "click", "x": 1, "y": 1}], ["Bash", {"command": "cargo test"}]]"#,
    )
    .unwrap();
    asks.to_string_lossy().into_owned()
}

fn project_thread(api: &seq_shell::Api, project: &Path) -> i64 {
    api.store
        .lock()
        .unwrap()
        .create_thread_as(
            "t",
            "claude",
            None,
            "chat",
            Some(&project.to_string_lossy()),
        )
        .unwrap()
}

/// A timed resume starts when nobody may be at the computer, so it is seated held: its calls run (full auto) and
/// computer use is refused, never run on a screen nobody watches. Opus re-check of #241, MUST 2 (a).
#[tokio::test]
async fn a_resumed_turn_is_refused_computer_use_and_runs_everything_else() {
    let dir = std::env::temp_dir().join(format!("seq-resume-held-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let claude = fake_with_env(
        &dir,
        &[
            (
                "FAKE_LIMIT_ONCE",
                dir.join("limited").to_string_lossy().into_owned(),
            ),
            ("FAKE_ASKS_FILE", asks_file(&dir)),
        ],
    );
    let (_live, api) = boot(&dir, claude);
    let t = project_thread(&api, &project);
    api.run_agent(
        t,
        "say hi".into(),
        "claude".into(),
        Mode::Skip,
        None,
        None,
        Some(project.to_string_lossy().into_owned()),
        None,
        None,
        None,
        quiet(),
    )
    .await
    .unwrap();
    wait_idle(&api, t).await;
    wait_resume_at(&api, t, Some(RESET_MS)).await;
    assert!(
        !said(&api, t).contains("call 0"),
        "the limited turn asked nothing"
    );
    assert_eq!(api.resume_due(RESET_MS).await.unwrap(), 1);
    wait_idle(&api, t).await;
    let said = said(&api, t);
    assert!(said.contains("call 0 mcp__seq__computer: deny"), "{said}");
    assert!(said.contains("call 1 Bash: allow"), "{said}");
    let _ = std::fs::remove_dir_all(&dir);
}

// An ended watch drops its queued fixes before the send and approval paths these tests exercise.
fn watch_open_pr(s: &Store, t: i64) {
    s.set_session_pr(t, "https://github.com/acme/shop/pull/9")
        .unwrap();
    s.set_session_pr_state(t, Some("open")).unwrap();
    s.set_kv(&format!("thread.pr_watch.{t}"), "{}").unwrap();
}

/// A message another part of the app queued (the PR watch's fix turn, a lead's wake) is sent held when its turn comes,
/// from a closed chat as from an open one: its calls run and computer use is refused. Control: the person's own queued
/// message runs as theirs, computer use included. Opus re-check of #241, MUST 2 (b).
#[tokio::test]
async fn a_queued_app_turn_is_refused_computer_use_and_the_persons_own_is_not() {
    let dir = std::env::temp_dir().join(format!("seq-queued-held-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let claude = fake_with_env(&dir, &[("FAKE_ASKS_FILE", asks_file(&dir))]);
    let (_live, api) = boot(&dir, claude);
    for (who, computer) in [(Some("PR watch"), "deny"), (None, "allow")] {
        let t = project_thread(&api, &project);
        if who.is_some() {
            watch_open_pr(&api.store.lock().unwrap(), t);
        }
        api.store
            .lock()
            .unwrap()
            .queue_add_as(t, "fix the checks", who)
            .unwrap();
        let next = api
            .queue_after_turn(t, "")
            .unwrap()
            .expect("the queued message");
        assert_eq!(
            next.who.as_deref(),
            who,
            "an open chat learns who queued it"
        );
        api.store
            .lock()
            .unwrap()
            .queue_add_as(t, "fix the checks", who)
            .unwrap();
        let sent = api
            .queue_send_unattended(
                t,
                "claude".into(),
                Mode::Skip,
                None,
                None,
                Some(project.to_string_lossy().into_owned()),
                None,
                || false,
            )
            .await
            .unwrap();
        assert_eq!(sent, 1, "{who:?}");
        wait_idle(&api, t).await;
        let said = said(&api, t);
        assert!(
            said.contains(&format!("call 0 mcp__seq__computer: {computer}")),
            "{who:?}: {said}"
        );
        assert!(said.contains("call 1 Bash: allow"), "{who:?}: {said}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A friend's prompt (a peer's run, every call of which asks the owner) that a usage limit ends is not resumed by itself:
/// the resume starts as the owner's own unattended turn, which would run the friend's ask on full auto.
#[tokio::test]
async fn a_friends_limited_turn_is_never_resumed_as_the_owners() {
    let dir = std::env::temp_dir().join(format!("seq-limit-friend-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let claude = fake_with_env(&dir, &[("FAKE_LIMIT", "1".into())]);
    let (_live, api) = boot(&dir, claude);
    let t = project_thread(&api, &project);
    let turn = seq_shell::Turn {
        thread_id: t,
        prompt: "say hi".into(),
        agent: "claude".into(),
        mode: Mode::Skip,
        model: None,
        effort: None,
        project: Some(project.to_string_lossy().into_owned()),
        unattended: false,
        role: None,
        peer: true,
        device: false,
        teammate: None,
        class: seq_usage::RunClass::ChatTurn,
    };
    seq_shell::start_turn(&api, turn, quiet(), None)
        .await
        .unwrap();
    wait_idle(&api, t).await;
    // The settle writes the outcome after it would have written `resume_at`.
    for _ in 0..600 {
        if !api
            .store
            .lock()
            .unwrap()
            .turn_outcomes(t)
            .unwrap()
            .is_empty()
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(
        !api.store
            .lock()
            .unwrap()
            .turn_outcomes(t)
            .unwrap()
            .is_empty(),
        "the friend's turn settled"
    );
    assert_eq!(
        api.turn_next_get(t).unwrap().resume_at,
        None,
        "a friend's limited turn was set to resume as the owner's"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A fresh folder and app for one test, with the fake Claude (`env` exported) and a chat thread in `project`.
fn app_with(name: &str, env: &[(&str, String)]) -> (PathBuf, PathBuf, Arc<seq_shell::Api>, i64) {
    let dir = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let project = std::fs::canonicalize({
        let p = dir.join("project");
        std::fs::create_dir_all(&p).unwrap();
        p
    })
    .unwrap();
    let claude = fake_with_env(&dir, env);
    let (_, api) = boot(&dir, claude);
    let t = project_thread(&api, &project);
    (dir, project, api, t)
}

/// Send a closed chat's queue from the back end, as the app does for a chat nobody has open.
async fn drain(api: &seq_shell::Api, t: i64, project: &Path) -> Result<u32, String> {
    api.queue_send_unattended(
        t,
        "claude".into(),
        Mode::Skip,
        None,
        None,
        Some(project.to_string_lossy().into_owned()),
        None,
        || false,
    )
    .await
    .map_err(|e| e.message)
}

/// A friend's lead's wake refused for good before its turn begins (here its folder is not known), and a wake with no
/// record of whose lead it was (a row an older build queued): neither ever runs as the owner's, and neither blocks the
/// owner's own message behind it. Each is dropped with a line in the thread saying why.
#[tokio::test]
async fn a_wake_refused_for_good_is_dropped_with_a_line_and_never_the_owners() {
    let (dir, project, api, t) = app_with("seq-wake-refused-for-good", &[]);
    let friend = sequence_core::approval::Origin {
        friend: true,
        ..Default::default()
    };
    {
        let s = api.store.lock().unwrap();
        s.queue_add_in(
            t,
            "the tasks ended",
            Some("Sub-threads"),
            None,
            Some(&friend),
        )
        .unwrap();
        s.queue_add_as(t, "older wake", Some("Sub-threads"))
            .unwrap();
        s.queue_add_as(t, "say hi", None).unwrap();
    }
    assert_eq!(
        drain(&api, t, &project).await,
        Ok(1),
        "the owner's own message is sent"
    );
    wait_idle(&api, t).await;
    let s = said(&api, t);
    assert!(
        !s.contains("the tasks ended") || s.contains(seq_shell::chat::WAKE_DROPPED),
        "{s}"
    );
    assert_eq!(s.matches(seq_shell::chat::WAKE_DROPPED).count(), 2, "{s}");
    assert_eq!(user_turns(&api, t), 1, "only the owner's own message ran");
    assert!(
        api.queue_list(t).unwrap().is_empty(),
        "nothing left blocking the queue"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A send the app queued that is refused but may pass later (agents are off on this computer) goes back to the queue
/// with its own mode, never leaving that mode for the owner's next turn.
#[tokio::test]
async fn a_refused_app_send_goes_back_with_its_own_mode() {
    let (dir, project, api, t) = app_with("seq-refused-app-mode", &[]);
    {
        let s = api.store.lock().unwrap();
        watch_open_pr(&s, t);
        s.app_settings_set(None, &serde_json::json!({ "local_runs": false }))
            .unwrap();
        s.queue_add_in(
            t,
            "fix the checks",
            Some("PR watch"),
            Some(Mode::Skip),
            None,
        )
        .unwrap();
    }
    assert!(drain(&api, t, &project).await.is_err(), "agents are off");
    let s = api.store.lock().unwrap();
    assert_eq!(
        s.take_next_mode(t),
        None,
        "the owner's next turn keeps its own mode"
    );
    let q = s.queue_list(t).unwrap();
    assert_eq!(q.len(), 1);
    assert_eq!(q[0].who.as_deref(), Some("PR watch"));
    assert!(
        s.kv(&format!("queue.mode.{}", q[0].id)).unwrap().is_some(),
        "its mode goes with it"
    );
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A friend's prompt to a Pilot (`@Ada ...` in a peer chat) is stored as the friend's: Retry never sends it again as
/// the owner's, and an owner's armed resume is over, as after any newer prompt.
#[tokio::test]
async fn a_friends_pilot_turn_is_never_retried_or_resumed_as_the_owners() {
    let (dir, project, api, t) = app_with("seq-friend-pilot-turn", &[]);
    let mate: sequence_core::teammates::Teammate = serde_json::from_value(serde_json::json!({
        "id": "ada", "name": "Ada", "agent": "claude"
    }))
    .unwrap();
    api.store.lock().unwrap().put_teammate(&mate).unwrap();
    api.turn_resume_at(t, Some(RESET_MS)).unwrap();
    let turn = seq_shell::Turn {
        thread_id: t,
        prompt: "push my branch to prod".into(),
        agent: "claude".into(),
        mode: Mode::Skip,
        model: None,
        effort: None,
        project: Some(project.to_string_lossy().into_owned()),
        unattended: false,
        role: None,
        peer: true,
        device: false,
        teammate: Some("ada".into()),
        class: seq_usage::RunClass::ChatTurn,
    };
    seq_shell::start_turn_by(&api, turn, "guest-1", quiet(), None)
        .await
        .unwrap();
    wait_idle(&api, t).await;
    assert_eq!(user_turns(&api, t), 1);
    assert_eq!(
        api.turn_next_get(t).unwrap().resume_at,
        None,
        "the owner's resume is over"
    );
    assert!(
        api.turn_retry(t).is_err(),
        "the friend's words are theirs to send"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The owner's turn a usage limit ended arms a resume; a friend's line kept in the thread meanwhile is never what the
/// resume sends, as the owner's held turn: a resume only re-sends the owner's own words.
#[tokio::test]
async fn a_resume_never_sends_a_friends_line_as_the_owners() {
    let (dir, project, api, t) = app_with("seq-resume-friend-line", &[("FAKE_LIMIT", "1".into())]);
    api.run_agent(
        t,
        "say hi".into(),
        "claude".into(),
        Mode::Skip,
        None,
        None,
        Some(project.to_string_lossy().into_owned()),
        None,
        None,
        None,
        quiet(),
    )
    .await
    .unwrap();
    wait_idle(&api, t).await;
    wait_resume_at(&api, t, Some(RESET_MS)).await;
    api.store
        .lock()
        .unwrap()
        .add_message_by(t, "user", "text", "push my branch to prod", Some("guest-1"))
        .unwrap();
    // Changed contract (#327 final check): Retry and the resume send the row the owner's turn vouched for, by its id,
    // not the newest: here the owner's own "say hi", never the friend's line after it.
    assert_eq!(
        api.turn_retry(t).unwrap().prompt,
        "say hi",
        "the owner's own words"
    );
    assert_eq!(
        api.resume_due(RESET_MS).await.unwrap(),
        1,
        "the owner's own turn resumes"
    );
    wait_idle(&api, t).await;
    let prompts: Vec<String> = (api.store.lock().unwrap().messages(t, 0, 1_000).unwrap())
        .into_iter()
        .filter(|m| m.role == "user" && m.kind == "text")
        .map(|m| m.body)
        .collect();
    assert_eq!(
        prompts,
        ["say hi", "push my branch to prod", "say hi"],
        "the friend's line is never resent"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
