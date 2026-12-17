//! Delegation: connected providers, awaiting tasks, task ids across restarts.
use super::*;

/// A signed-in provider account in this test app's own accounts db (no credential is written).
fn connect_provider(dir: &std::path::Path, provider: &str) {
    let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
    let account = accounts.add(provider, "Test", None, false).unwrap();
    accounts.set_signed_in(&account.id).unwrap();
}

/// A lead may name a model only on a provider that is connected now. An unconnected or unknown one is
/// refused before a thread exists, with the connected choices named.
#[tokio::test]
async fn delegate_refuses_an_unconnected_provider_and_lists_the_connected_ones() {
    let dir = scratch("delegate-connected");
    connect_provider(&dir, "claude");
    let app = live_app(
        &dir,
        vec![
            ("claude", fake_bin("fake-claude")),
            ("codex", fake_bin("fake-codex")),
        ],
    );
    let live = &app.live;
    let dm = {
        let s = live.store.lock().unwrap();
        let mate: sequence_core::teammates::Teammate = serde_json::from_value(
            serde_json::json!({ "id": "lead", "name": "Lead", "agent": "claude" }),
        )
        .unwrap();
        s.put_teammate(&mate).unwrap();
        crate::dm::open(&s, &mate, None).unwrap()
    };
    live.runs.lock().unwrap().insert("dm-run".into(), dm);
    live.hub.set_run_mode("dm-run", Mode::Auto);
    let dm_caller = Caller {
        run_id: "dm-run".into(),
        depth: 0,
    };
    let h = AppHarness(live.clone());
    for agent in ["codex", "not-a-provider"] {
        let err = h
            .delegate(&dm_caller, &DelegateArgs::new(agent, "draw a tree"))
            .await
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("is not connected") && err.contains("claude"),
            "{agent}: {err}"
        );
    }
    // The refusals made no thread: the DM is the only one.
    assert_eq!(live.store.lock().unwrap().threads().unwrap().len(), 1);
    // A coding thread's lead delegates as it always did: no signed-in account row ever refused it.
    let lead = live
        .store
        .lock()
        .unwrap()
        .create_thread("lead", "claude", None)
        .unwrap();
    live.runs.lock().unwrap().insert("lead-run".into(), lead);
    live.hub.set_run_mode("lead-run", Mode::Auto);
    let lead_caller = Caller {
        run_id: "lead-run".into(),
        depth: 0,
    };
    assert!(
        h.delegate(&lead_caller, &DelegateArgs::new("codex", "draw a tree"))
            .await
            .is_ok(),
        "a lead's delegate starts without an account row, as on main"
    );
    let id = h
        .delegate(
            &dm_caller,
            &DelegateArgs {
                title: Some("tree drawing".into()),
                model: Some("Sonnet 5.5".into()),
                ..DelegateArgs::new("claude", "draw a tree")
            },
        )
        .await
        .unwrap();
    let done = h.await_task(&dm_caller, &id, 30_000).await.unwrap();
    assert_eq!(done.status, TaskStatus::Done, "{done:?}");
    let child = done.thread_id.unwrap();
    let child_row = live.store.lock().unwrap().thread(child).unwrap().unwrap();
    assert_eq!(child_row.title, "tree drawing");
    assert_eq!(done.model.as_deref(), Some("Sonnet 5.5"));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn live_await_checks_the_lead_for_exact_and_alias_ids() {
    let dir = scratch("await-live-owner");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let h = AppHarness(live.clone());
    let (lead, other, child) = {
        let s = live.store.lock().unwrap();
        let lead = s.create_thread("lead", "claude", None).unwrap();
        let other = s.create_thread("other", "claude", None).unwrap();
        let child = s
            .create_thread_as("child", "claude", Some(lead), "chat", None)
            .unwrap();
        (lead, other, child)
    };
    let caller = |run: &str, thread| {
        live.runs.lock().unwrap().insert(run.into(), thread);
        Caller {
            run_id: run.into(),
            depth: 0,
        }
    };
    let owner = caller("owner", lead);
    let stranger = caller("stranger", other);
    let exact = format!("remote-{child}");
    let alias = sequence_core::team::task_id(child);
    let tx = live.register_task(&exact, child, "claude", None);
    for status in [TaskStatus::Running, TaskStatus::Done] {
        tx.send_modify(|r| r.status = status);
        for id in [&exact, &alias] {
            let got = h.await_task(&owner, id, 0).await.unwrap();
            assert_eq!(got.status, status);
            assert_eq!(got.thread_id, Some(child));
            assert!(matches!(
                h.await_task(&stranger, id, 0).await,
                Err(HarnessError::UnknownTask(ref denied)) if denied == id
            ));
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn live_await_routes_only_the_room_runs_own_dm_turn() {
    let dir = scratch("await-room-dm");
    let app = live_app(&dir, vec![("codex", fake_bin("fake-codex"))]);
    let live = &app.live;
    let h = AppHarness(live.clone());
    let (room, dm) = {
        let s = live.store.lock().unwrap();
        let mate = serde_json::from_value(json!({
            "id": "birch", "name": "Birch", "agent": "codex"
        }))
        .unwrap();
        s.put_teammate(&mate).unwrap();
        let room = s
            .create_thread_as("room", "codex", None, "project", None)
            .unwrap();
        (room, crate::dm::open(&s, &mate, None).unwrap())
    };
    let caller = Caller {
        run_id: "await-room-birch".into(),
        depth: 0,
    };
    let run = &caller.run_id;
    live.runs.lock().unwrap().insert(run.clone(), room);
    live.hub.set_run_mode(run, Mode::Auto);
    live.hub.set_run_codes_elsewhere(run);
    crate::teammates::bind_run(
        run,
        crate::teammates::MateRun {
            teammate: "birch".into(),
            project: None,
            chat: Some(room),
        },
    );
    let task = DelegateArgs {
        folder: Some(dir.to_string_lossy().into_owned()),
        model: Some("gpt-6-luna".into()),
        ..DelegateArgs::new("codex", "check the notes")
    };
    let id = h.delegate(&caller, &task).await.unwrap();
    let child = sequence_core::team::task_thread(&id).unwrap();
    assert!(sequence_core::team::owned(&live.store.lock().unwrap(), dm, child).is_ok());
    let done = h.await_task(&caller, &id, 60_000).await.unwrap();
    assert_eq!(done.status, TaskStatus::Done, "{done:?}");
    let other = Caller {
        run_id: "await-room-other".into(),
        depth: 0,
    };
    live.runs.lock().unwrap().insert(other.run_id.clone(), room);
    assert!(matches!(
        h.await_task(&other, &id, 0).await,
        Err(HarnessError::UnknownTask(_))
    ));
    // A later DM turn replaces the receiver under the same id.
    let _next = live.register_task(&id, child, "codex", None);
    assert!(matches!(
        h.await_task(&caller, &id, 0).await,
        Err(HarnessError::UnknownTask(_))
    ));
    crate::teammates::unbind_run(run);
    let _ = std::fs::remove_dir_all(dir);
}

/// Nova closed while a Pilot waited on its sub-thread (Dec 2). Back up, its `await` said "unknown task": the id
/// lived only in the closed process, so the Pilot started the same work again in a new thread. After a restart an id
/// still answers from the store: a child that finished gives its own result, a linked computer's says its result
/// was never confirmed. The new process's ids never repeat an old one, and another lead's thread does not answer.
#[tokio::test]
async fn a_task_id_answers_after_the_app_restarts() {
    let dir = scratch("await-restart");
    let app = live_app(&dir, vec![("claude", fake_bin("fake-claude"))]);
    let live = app.live.clone();
    let (lead, other) = {
        let s = live.store.lock().unwrap();
        let lead = s.create_thread("lead", "claude", None).unwrap();
        (lead, s.create_thread("other", "claude", None).unwrap())
    };
    let lead_run = |live: &Arc<Live>, run: &str, thread: i64| {
        live.runs.lock().unwrap().insert(run.into(), thread);
        live.hub.set_run_mode(run, Mode::Auto);
        Caller {
            run_id: run.into(),
            depth: 0,
        }
    };
    let caller = lead_run(&live, "lead-run", lead);
    let h = AppHarness(live.clone());
    let finished = h
        .delegate(
            &caller,
            &DelegateArgs {
                title: Some("viewer page".into()),
                ..DelegateArgs::new("claude", "make the viewer page")
            },
        )
        .await
        .unwrap();
    let before = h.await_task(&caller, &finished, 30_000).await.unwrap();
    assert_eq!(before.status, TaskStatus::Done, "{before:?}");
    // Two children still working when the app closed: one here, one on a linked computer.
    let (cut, remote) = {
        let s = live.store.lock().unwrap();
        let cut = s
            .create_thread_as("cut short", "claude", Some(lead), "chat", None)
            .unwrap();
        let said = json!({"type": "text", "delta": "Half the page is written."}).to_string();
        s.add_message(cut, "agent", "text", &said).unwrap();
        s.set_status(cut, "running").unwrap();
        let (side, remote) = s
            .create_remote_task(
                "on the laptop",
                "claude",
                lead,
                None,
                "make it there",
                "mate",
            )
            .unwrap();
        sequence_core::sessions::set_runs_on(&s, side, "Studio").unwrap();
        (cut, remote)
    };
    drop(h);

    // The app starts again on the same store; the person's Retry is a new run of the lead.
    let again = live_app_on(
        &dir,
        live.store.clone(),
        vec![("claude", fake_bin("fake-claude"))],
    )
    .live;
    let caller = lead_run(&again, "lead-run-2", lead);
    let h = AppHarness(again.clone());
    let after = h.await_task(&caller, &finished, 1_000).await;
    let after = after.unwrap_or_else(|e| panic!("{finished} after the restart: {e}"));
    assert_eq!(
        (after.status, &after.result, after.thread_id),
        (TaskStatus::Done, &before.result, before.thread_id),
        "the finished child's own result: {after:?}"
    );
    let unconfirmed = h.await_task(&caller, &remote, 1_000).await;
    let unconfirmed = unconfirmed.unwrap_or_else(|e| panic!("{remote} after the restart: {e}"));
    assert_eq!(after.machine, None);
    assert_eq!(unconfirmed.machine.as_deref(), Some("Studio"));
    assert_eq!(unconfirmed.status, TaskStatus::Failed, "{unconfirmed:?}");
    assert!(
        unconfirmed.result.contains("result was confirmed")
            && !unconfirmed.result.contains("thread_message"),
        "it says why, and a linked computer's thread is not messaged: {unconfirmed:?}"
    );
    let cut_id = sequence_core::team::task_id(cut);
    let stopped = h.await_task(&caller, &cut_id, 1_000).await.unwrap();
    assert_eq!(stopped.status, TaskStatus::Failed, "{stopped:?}");
    for said in [
        "This run ended when the app closed.",
        "Half the page is written.",
        "thread_message",
    ] {
        assert!(
            stopped.result.contains(said),
            "why, its last words and how to go on: {stopped:?}"
        );
    }
    let stranger = lead_run(&again, "other-run", other);
    assert!(
        h.await_task(&stranger, &finished, 1_000).await.is_err(),
        "another lead's thread does not answer"
    );
    let fresh = h
        .delegate(&caller, &DelegateArgs::new("claude", "another page"))
        .await
        .unwrap();
    assert_ne!(
        fresh, finished,
        "a new process never hands out an id it handed out before"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The linked computer finished the work the Pilot handed it (it made the page) while Nova closed and started again,
/// so its result reached a task the restart had marked unknown and was dropped: the Pilot never saw the page. A late
/// result naming the peer, chat, run and prompt the task was bound to settles it, and the lead's `await` reads it; one
/// naming anything else still does not.
#[tokio::test]
async fn a_linked_computers_result_after_a_restart_settles_its_task() {
    let dir = scratch("remote-late");
    let app = live_app(&dir, vec![("claude", fake_bin("fake-claude"))]);
    let (lead, remote) = {
        let s = app.live.store.lock().unwrap();
        let lead = s.create_thread("lead", "claude", None).unwrap();
        let (_, remote) = s
            .create_remote_task("viewer page", "claude", lead, None, "make the page", "mate")
            .unwrap();
        assert!(s
            .bind_remote_task(&remote, "peer-a", "chat-a", "run-a", "message-a")
            .unwrap());
        (lead, remote)
    };
    let again = live_app_on(
        &dir,
        app.live.store.clone(),
        vec![("claude", fake_bin("fake-claude"))],
    )
    .live;
    let finished = PeerOutcome {
        kind: PeerOutcomeKind::Finished,
        reason: None,
    };
    let said = "Made the model-factory page.";
    let end = |peer: &str, message: &str| {
        again.end_remote(
            &remote, peer, "chat-a", "run-a", message, None, &finished, said,
        )
    };
    assert_eq!(
        end("peer-b", "message-a"),
        Ok(false),
        "another peer's result"
    );
    assert_eq!(
        end("peer-a", "message-b"),
        Ok(false),
        "another prompt's result"
    );
    assert_eq!(
        end("peer-a", "message-a"),
        Ok(true),
        "the bound run's own result"
    );
    assert_eq!(
        end("peer-a", "message-a"),
        Ok(true),
        "the same receipt again"
    );
    again.runs.lock().unwrap().insert("lead-run".into(), lead);
    let caller = Caller {
        run_id: "lead-run".into(),
        depth: 0,
    };
    let got = AppHarness(again.clone())
        .await_task(&caller, &remote, 1_000)
        .await
        .unwrap();
    assert_eq!(got.status, TaskStatus::Done, "{got:?}");
    assert!(got.result.contains(said), "{got:?}");
    let _ = std::fs::remove_dir_all(dir);
}

/// A Pilot on Codex started a coding thread naming no agent, and the thread ran Claude Code.
/// Named no agent, the thread runs on the caller's own agent, model and effort, as its turn was opened.
#[tokio::test]
async fn a_delegate_naming_no_agent_runs_on_the_pilots_own_agent_and_model() {
    let dir = scratch("delegate-own-agent");
    connect_provider(&dir, "claude");
    connect_provider(&dir, "codex");
    let codex = fake_bin("fake-codex");
    let app = live_app(
        &dir,
        vec![
            ("claude", fake_bin("fake-claude")),
            ("codex", codex.clone()),
        ],
    );
    let live = &app.live;
    let dm = {
        let s = live.store.lock().unwrap();
        let mate: sequence_core::teammates::Teammate = serde_json::from_value(json!({
            "id": "nova", "name": "Nova", "agent": "codex", "model": "gpt-6-luna", "effort": "high"
        }))
        .unwrap();
        s.put_teammate(&mate).unwrap();
        crate::dm::open(&s, &mate, None).unwrap()
    };
    // The Pilot's turn opens as `start_turn` opens it: on its own agent, model and effort.
    let (pilot, run) =
        crate::teammates::direct_turn_in(&live.store.lock().unwrap(), "nova", Some(dm)).unwrap();
    live.hub.set_run_mode("dm-run", Mode::Auto);
    let mut opened = live
        .open_chat(&pilot.agent, codex, dm, "dm-run", run.args, None)
        .await
        .unwrap();
    let caller = Caller {
        run_id: "dm-run".into(),
        depth: 0,
    };
    let h = AppHarness(live.clone());
    let task = DelegateArgs::new("", "Start a coding thread for work on this computer");
    let id = h.delegate(&caller, &task).await.unwrap();
    let done = h.await_task(&caller, &id, 30_000).await.unwrap();
    assert_eq!(done.status, TaskStatus::Done, "{done:?}");
    let child = done.thread_id.unwrap();
    {
        let s = live.store.lock().unwrap();
        assert_eq!(s.thread(child).unwrap().unwrap().agent, "codex");
        assert_eq!(
            sequence_core::team::asked_of(&s, child),
            (Some("gpt-6-luna".into()), Some("high".into()))
        );
    }
    assert_eq!(done.model.as_deref(), Some("GPT-6 Luna"));
    // A model named alone runs on that model's own CLI.
    let task = DelegateArgs {
        model: Some("Haiku 5.5".into()),
        ..DelegateArgs::new("", "Summarize the diff")
    };
    let id = h.delegate(&caller, &task).await.unwrap();
    let done = h.await_task(&caller, &id, 30_000).await.unwrap();
    assert_eq!(done.status, TaskStatus::Done, "{done:?}");
    assert_eq!(
        (done.agent.as_deref(), done.model.as_deref()),
        (Some("claude"), Some("Haiku 5.5"))
    );
    opened.session.close().await;
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn linked_delegate_cannot_resume_here_after_receipt_eviction() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sequence.db");
    let store = Arc::new(Mutex::new(Store::open(&path).unwrap()));
    let app = live_app_on(dir.path(), store.clone(), vec![]);
    let parent = store
        .lock()
        .unwrap()
        .create_thread("Lead", "claude", None)
        .unwrap();
    let (tid, task) = app
        .live
        .open_remote_target(parent, "claude", None, Some("Studio"), "review", None)
        .unwrap();
    assert!(app.live.fail_remote(&task, "disconnected"));
    drop(app);
    // The history limit prunes terminal rows without deleting their threads.
    let db = rusqlite::Connection::open(&path).unwrap();
    assert_eq!(
        db.execute(
            "DELETE FROM remote_tasks WHERE task_id=?1 AND state='failed'",
            [&task]
        )
        .unwrap(),
        1
    );
    let app = live_app_on(dir.path(), store, vec![]);
    let caller = Caller {
        run_id: "lead".into(),
        depth: 0,
    };
    app.live.runs.lock().unwrap().insert("lead".into(), parent);
    app.live.hub.set_run_mode("lead", Mode::Auto);
    let h = AppHarness(app.live.clone());
    let why = h
        .thread_message(&caller, tid, "next step")
        .await
        .unwrap_err()
        .to_string();
    assert!(why.contains("ran on Studio"), "{why}");
    assert_eq!(
        app.live
            .store
            .lock()
            .unwrap()
            .thread(tid)
            .unwrap()
            .unwrap()
            .status,
        "failed"
    );
}

#[test]
fn linked_delegate_rolls_back_when_the_destination_write_fails() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sequence.db");
    let store = Arc::new(Mutex::new(Store::open(&path).unwrap()));
    let app = live_app_on(dir.path(), store.clone(), vec![]);
    let parent = store
        .lock()
        .unwrap()
        .create_thread("Lead", "claude", None)
        .unwrap();
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE TRIGGER reject_destination BEFORE INSERT ON app_kv
        WHEN NEW.key LIKE 'runs_on_machine:%' BEGIN SELECT RAISE(ABORT,'destination failed'); END;",
    )
    .unwrap();
    let open = || {
        app.live
            .open_remote_target(parent, "claude", None, Some("Studio"), "review", None)
    };
    assert!(open().unwrap_err().contains("destination failed"));
    assert_eq!(store.lock().unwrap().threads().unwrap().len(), 1);
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM remote_tasks", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    db.execute_batch("DROP TRIGGER reject_destination").unwrap();
    let (child, _) = open().unwrap();
    assert_eq!(
        sequence_core::sessions::runs_on(&store.lock().unwrap(), child).as_deref(),
        Some("Studio")
    );
}
