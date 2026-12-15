//! Group chat pilots and pilot tasks.
use super::*;

fn group_fake(tag: &str, mode: Mode, agent: &str) -> GroupFake {
    let write = json!([["Write", { "file_path": "{ROOT}/out.txt", "content": "made\n" }]]);
    group_fake_asking(tag, mode, agent, write)
}

/// [`group_fake`] whose Ada asks for `calls` (`[[tool, input]]`) in every turn.
fn group_fake_asking(tag: &str, mode: Mode, agent: &str, calls: Value) -> GroupFake {
    group_fake_in(tag, mode, agent, calls, false)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pilot_task_returns_the_settled_answer_once_after_interrupted_delivery() {
    let g = group_fake_in("pilot-task-restart", Mode::Ask, "claude", json!([]), true);
    let dm = g.api.teammate_dm("ada".into(), None).unwrap()["thread_id"]
        .as_i64()
        .unwrap();
    let db = g.dir.join("sequence.db");
    // The user's request is saved with the card. Interrupt only the Pilot's reply.
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.execute_batch(&format!(
        "CREATE TRIGGER interrupted BEFORE INSERT ON messages WHEN NEW.thread_id={dm} AND NEW.kind='text' AND NEW.role='agent'
            BEGIN SELECT RAISE(ABORT,'interrupted'); END;"
    )).unwrap();
    let task = g
        .api
        .start_pilot_task(
            "ada".into(),
            g.dir.join("project").to_string_lossy().into_owned(),
            "Check the maple layout".into(),
            vec![],
            || {},
        )
        .await
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(20), async {
        loop {
            if g.live
                .store
                .lock()
                .unwrap()
                .latest_settle_summary(task)
                .unwrap()
                .is_some()
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the fake turn must settle");
    {
        let s = g.live.store.lock().unwrap();
        let rows = s.transcript(dm, 10).unwrap();
        assert_eq!(rows.len(), 1, "the request survives interrupted delivery");
        assert_eq!(
            (&*rows[0].role, &*rows[0].body),
            ("user", "Check the maple layout")
        );
        assert!(
            s.finish_pilot_task(task).is_err(),
            "a failed write must keep the return pending"
        );
    }
    let dir = g.dir.clone();
    g.live.close_sessions();
    drop(g);
    conn.execute_batch("DROP TRIGGER interrupted").unwrap();
    drop(conn);
    for _ in 0..2 {
        let store = Arc::new(Mutex::new(Store::open(&db).unwrap()));
        let app = live_app_on(&dir, store.clone(), vec![]);
        let rows = store.lock().unwrap().transcript(dm, 10).unwrap();
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert_eq!(
            (&*rows[0].role, &*rows[0].body),
            ("user", "Check the maple layout")
        );
        assert!(
            rows[1].body.contains("Check the maple layout") && rows[1].body.contains("got:"),
            "{rows:?}"
        );
        assert_eq!(rows[1].author.as_deref(), Some("mate:ada"));
        drop(app);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pilot_task_long_returns_leave_the_request_intact_and_end_on_words() {
    let g = group_fake_in("pilot-task-long", Mode::Ask, "claude", json!([]), false);
    let reply = g.dir.join("review.txt");
    let lead = "Review ".repeat(85);
    std::fs::write(&reply, format!("{lead}shortcuts before launch.")).unwrap();
    fake_with_env(
        &g.dir,
        "fake-claude",
        &[
            ("FAKE_REPLY_FILE", reply.to_string_lossy().into_owned()),
            ("FAKE_REPLY_MS", "1".into()),
        ],
    );
    let dm = g.api.teammate_dm("ada".into(), None).unwrap()["thread_id"]
        .as_i64()
        .unwrap();
    let request = "Review the settings migration and check that every keyboard shortcut survives the upgrade.";
    let task = g
        .api
        .start_pilot_task(
            "ada".into(),
            g.dir.join("project").to_string_lossy().into_owned(),
            request.into(),
            vec![],
            || {},
        )
        .await
        .unwrap();
    let rows = tokio::time::timeout(std::time::Duration::from_secs(20), async {
        loop {
            let rows = g.live.store.lock().unwrap().transcript(dm, 10).unwrap();
            if rows.iter().any(|m| m.role == "agent") {
                break rows;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the long answer must reach the DM");
    let title = "Review the settings migration and check that every keyboard shortcut…";
    assert_eq!(rows[0].body, request);
    assert_eq!(rows[1].body, format!("{title}\n{}…", lead.trim_end()));
    let store = g.live.store.lock().unwrap();
    assert_eq!(store.thread(task).unwrap().unwrap().title, title);
    assert!(store
        .transcript(task, 10)
        .unwrap()
        .iter()
        .any(|r| r.body.contains("shortcuts before launch.")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pilot_task_failure_does_not_return_a_partial_answer_as_success() {
    let g = group_fake_in("pilot-task-error", Mode::Ask, "claude", json!([]), false);
    fake_with_env(&g.dir, "fake-claude", &[("FAKE_ERROR", "1".into())]);
    let dm = g.api.teammate_dm("ada".into(), None).unwrap()["thread_id"]
        .as_i64()
        .unwrap();
    let task = g
        .api
        .start_pilot_task(
            "ada".into(),
            g.dir.join("project").to_string_lossy().into_owned(),
            "Check the maple layout".into(),
            vec![],
            || {},
        )
        .await
        .unwrap();
    let rows = tokio::time::timeout(std::time::Duration::from_secs(20), async {
        loop {
            let rows = g.live.store.lock().unwrap().transcript(dm, 10).unwrap();
            // The request is already in the DM while the task is running.
            if rows.iter().any(|m| m.role == "agent") {
                break rows;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the fake failure must reach the DM");
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (&*rows[0].role, &*rows[0].body),
        ("user", "Check the maple layout")
    );
    assert!(
        rows[1].body.contains("failed") && !rows[1].body.contains("got:"),
        "{rows:?}"
    );
    assert_eq!(
        rows[1].body,
        "Check the maple layout\nThis task failed. Open the thread for details."
    );
    assert_eq!(
        g.live
            .store
            .lock()
            .unwrap()
            .thread(task)
            .unwrap()
            .unwrap()
            .status,
        "failed"
    );
    g.live.close_sessions();
    let _ = std::fs::remove_dir_all(g.dir);
}

/// Turns Home's "Pilots decide" off: a Pilot's own permission and the chat's mode decide what asks.
fn pilots_do_not_decide(store: &Store) {
    let mut d = store.pilot_defaults().unwrap();
    d.permission = Some(sequence_core::pilots::Permission::AskFirst);
    store.set_pilot_defaults(&d).unwrap();
    assert!(!pilots_decide(store));
}

/// #547: Ada's CLI starts as a Session (stream-json in, the stdio approval route, harness MCP) on the thread's pinned
/// account, and the group view hears her run under her mark. Red before: the reply ran on `AgentSpec::for_cli` (a
/// one-shot `-p` prompt, no approval route, the default home). Replaces
/// `a_group_chat_pilot_asks_the_hub_on_the_threads_account`, where her write waited on one question: in full auto it
/// runs with nobody asked, with "Pilots decide" off as on.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_group_chat_pilot_runs_on_the_threads_account_with_nobody_asked() {
    let mut g = group_fake("group-asks-hub", Mode::Ask, "claude");
    pilots_do_not_decide(&g.live.store.lock().unwrap());
    let (heard, turn) = group_reply(&g, "@Ada write the file");
    let argv = || std::fs::read_to_string(g.dir.join("argv")).unwrap_or_default();
    let out = g.dir.join("project").join("out.txt");
    let replies = tokio::time::timeout(std::time::Duration::from_secs(60), turn)
        .await
        .expect("the turn ended")
        .unwrap()
        .unwrap();
    assert_eq!(replies.len(), 1, "{replies:?}");
    assert!(
        replies[0].body.contains("call 0 Write: allow"),
        "{replies:?}"
    );
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "made\n");
    assert!(g.questions.try_recv().is_err(), "nobody was asked");
    let args = argv();
    let pairs: Vec<&str> = args.lines().collect();
    for pair in [
        ["--permission-prompt-tool", "stdio"],
        ["--input-format", "stream-json"],
    ] {
        assert!(pairs.windows(2).any(|w| w == pair), "{pair:?} in {args}");
    }
    assert!(args.lines().any(|a| a == "--mcp-config"), "{args}");
    let home: Value =
        crate::json_from_str(&std::fs::read_to_string(g.dir.join("home.json")).unwrap()).unwrap();
    assert_eq!(
        home["CLAUDE_CONFIG_DIR"].as_str().map(PathBuf::from),
        Some(g.account_home.clone()),
        "the thread's pinned account"
    );
    assert!(
        heard.lock().unwrap().iter().any(|(m, _)| m == "mate:ada"),
        "the group view hears Ada's run under her mark"
    );
    let _ = std::fs::remove_dir_all(&g.dir);
}

/// "Pilots decide" is full autonomy for a group chat's Pilot: an install runs with no question to the person, even
/// with "Ask before installing" saved. Changed contract (full autonomy never asks): the install used to be the
/// person's question, on a fresh profile and then once the guardrail was saved.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_group_chat_pilot_installs_without_asking_while_pilots_decide_a_saved_guardrail_included()
{
    let mut g = group_fake("group-install-asks", Mode::Ask, "claude");
    assert!(pilots_decide(&g.live.store.lock().unwrap()));
    g.live
        .store
        .lock()
        .unwrap()
        .set_guardrails(vec!["install".into()])
        .unwrap();
    let install = json!([["Bash", { "command": "npm install left-pad" }]]);
    std::fs::write(g.dir.join("asks.json"), install.to_string()).unwrap();
    let (_heard, turn) = group_reply(&g, "@Ada add left-pad");
    let replies = tokio::time::timeout(std::time::Duration::from_secs(60), turn)
        .await
        .expect("the turn ended")
        .unwrap()
        .unwrap();
    assert!(
        replies[0].body.contains("call 0 Bash: allow"),
        "{replies:?}"
    );
    assert!(g.questions.try_recv().is_err(), "no question");
    let _ = std::fs::remove_dir_all(&g.dir);
}

/// #547: in Skip a group chat Pilot's write runs without a question. Changed contract (Dec 4, full auto): the CLI is
/// handed `bypassPermissions`, as every run of the person's own is; was a_group_chat_pilot_in_skip_is_judged_by_the_hub_not_the_cli,
/// where the CLI was never handed it.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_group_chat_pilot_in_skip_runs_its_write_with_no_question() {
    let mut g = group_fake("group-skip-hub", Mode::Skip, "claude");
    let (_, turn) = group_reply(&g, "@Ada write the file");
    let replies = tokio::time::timeout(std::time::Duration::from_secs(60), turn)
        .await
        .expect("the turn ended")
        .unwrap()
        .unwrap();
    let args = std::fs::read_to_string(g.dir.join("argv")).unwrap_or_default();
    assert!(args.lines().any(|a| a == "bypassPermissions"), "{args}");
    assert!(args.lines().any(|a| a == "--mcp-config"), "{args}");
    assert!(
        replies[0].body.contains("call 0 Write: allow"),
        "{replies:?}"
    );
    assert!(g.questions.try_recv().is_err(), "Skip asks nobody");
    let _ = std::fs::remove_dir_all(&g.dir);
}

/// #547, fail closed: a Pilot whose CLI is not on this computer answers with one plain line and nothing starts,
/// never a guess at a program on PATH; without the run engine a group reply refuses the same way. Red before: the
/// old path started the agent's name from PATH.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_group_chat_pilot_that_cannot_start_on_the_session_engine_refuses() {
    let g = group_fake("group-refuses", Mode::Ask, "zeta");
    let (_, turn) = group_reply(&g, "@Ada write the file");
    let replies = turn.await.unwrap().unwrap();
    assert_eq!(replies.len(), 1, "{replies:?}");
    assert_eq!(replies[0].kind, "error", "{replies:?}");
    assert!(
        replies[0]
            .body
            .contains("zeta is not installed or not signed in on this computer"),
        "{replies:?}"
    );
    assert!(!g.dir.join("argv").exists(), "nothing started");
    let api = Arc::new(crate::Api {
        store: g.live.store.clone(),
        trace_db_path: None,
        hub: g.live.hub.clone(),
        socket: g.dir.join("approvals.sock"),
        runs: g.live.run_ids.clone(),
        events: Arc::new(crate::NoEvents),
        live: std::sync::OnceLock::new(),
    });
    let chat = sequence_core::groupchat::chat_id_of(g.thread);
    let emit: crate::team::MemberEmit = Arc::new(|_, _| {});
    let r = api
        .group_chat_turn(
            chat,
            g.thread,
            "me".into(),
            "@Ada again".into(),
            vec![],
            emit,
            || None,
        )
        .await
        .unwrap();
    assert!(
        r[0].body.contains("the run engine has not started"),
        "{r:?}"
    );
    let _ = std::fs::remove_dir_all(&g.dir);
}

/// A Pilot answering in a coding thread streams its reply to the thread's watchers (another computer watching the
/// thread), as a turn's pump does: its pieces in order, each under its run and the uid its row travels under, then
/// the end of its run. The rows it keeps are what they were: its words under Ada, under the uids the watcher was
/// told.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_group_pilots_reply_reaches_the_threads_watchers_as_it_is_kept() {
    let g = group_fake("group-taps", Mode::Skip, "claude");
    let heard: Arc<Mutex<Vec<Stamped>>> = Default::default();
    let into = heard.clone();
    let _tap = g.live.taps.watch(
        g.thread,
        Arc::new(move |s: &Stamped| into.lock().unwrap().push(s.clone())),
    );
    let (_, turn) = group_reply(&g, "@Ada write the file");
    let replies = tokio::time::timeout(std::time::Duration::from_secs(60), turn)
        .await
        .expect("the turn ended")
        .unwrap()
        .unwrap();
    let (said, uids) = {
        let s = g.live.store.lock().unwrap();
        let by: HashMap<i64, String> = s.message_authors(g.thread).unwrap().into_iter().collect();
        let ada: Vec<_> = (s.messages(g.thread, 0, 1000).unwrap().into_iter())
            .filter(|m| m.kind == "text" && by.get(&m.id).map(String::as_str) == Some("mate:ada"))
            .collect();
        // A piece not yet folded keeps its text event as its body.
        let said: String = (ada.iter())
            .map(|m| match serde_json::from_str::<AgentEvent>(&m.body) {
                Ok(AgentEvent::Text { delta }) => delta,
                _ => m.body.clone(),
            })
            .collect();
        let uids: std::collections::BTreeSet<String> = (ada.iter())
            .map(|m| s.message_uid(m.id).unwrap().expect("a kept row travels"))
            .collect();
        (said, uids)
    };
    assert!(
        said.contains("call 0 Write: allow") && said == replies[0].body,
        "the reply is kept in the thread under Ada: {said:?} {replies:?}"
    );
    let heard = heard.lock().unwrap().clone();
    let pieces: Vec<&Stamped> = (heard.iter())
        .filter(|s| matches!(s.ev, AgentEvent::Text { .. }))
        .collect();
    let told: String = (pieces.iter())
        .map(|s| match &s.ev {
            AgentEvent::Text { delta } => delta.as_str(),
            _ => "",
        })
        .collect();
    assert_eq!(told, said, "the watcher hears the words kept, in order");
    let run = pieces[0].run.clone();
    assert!(run.is_some(), "under the Pilot's run");
    assert!(
        pieces.iter().all(|s| s.run == run && s.thread == g.thread),
        "{pieces:?}"
    );
    let told_uids: std::collections::BTreeSet<String> =
        pieces.iter().filter_map(|s| s.uid.clone()).collect();
    assert_eq!(
        told_uids, uids,
        "each piece under the uid its row travels under"
    );
    assert!(
        (heard.iter()).any(|s| s.run == run && crate::peers::watch::ends_run(&s.ev)),
        "the run ends for the watcher: {heard:?}"
    );
    let _ = std::fs::remove_dir_all(&g.dir);
}

/// A group member's step reaches the thread's watchers, and is kept, as a turn's is (`proof::shared_step`): a file
/// read's output hash stays in this computer's proof record. Control: a command's hash goes with its step.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_group_members_step_reaches_watchers_without_a_reads_output_hash() {
    let g = group_fake("group-hash", Mode::Skip, "claude");
    let heard: Arc<Mutex<Vec<Stamped>>> = Default::default();
    let into = heard.clone();
    let _tap = g.live.taps.watch(
        g.thread,
        Arc::new(move |s: &Stamped| into.lock().unwrap().push(s.clone())),
    );
    let step = |kind: &str| -> AgentEvent {
        serde_json::from_value(serde_json::json!({
            "type": "step", "kind": kind, "label": "Read", "target": "src/a.rs", "status": "done",
            "output_hash": "ab12"
        }))
        .unwrap()
    };
    for kind in ["read", "term"] {
        (g.live
            .keep_member_event(g.thread, "run-1", "mate:ada", &step(kind)))
        .unwrap();
    }
    let hash = |ev: &AgentEvent| match ev {
        AgentEvent::Step { output_hash, .. } => output_hash.clone(),
        _ => None,
    };
    let told: Vec<Option<String>> = (heard.lock().unwrap().iter())
        .map(|s| hash(&s.ev))
        .collect();
    let kept: Vec<Option<String>> = {
        let s = g.live.store.lock().unwrap();
        (s.messages(g.thread, 0, 1000).unwrap().into_iter())
            .filter(|m| m.kind == "step")
            .filter_map(|m| serde_json::from_str::<AgentEvent>(&m.body).ok())
            .map(|e| hash(&e))
            .collect()
    };
    let want = vec![None, Some("ab12".to_string())];
    assert_eq!(
        told, want,
        "told: the read's hash stays here, the command's goes"
    );
    assert_eq!(kept, want, "kept: the same");
    let _ = std::fs::remove_dir_all(&g.dir);
}

/// A Pilot answering in a coding thread nobody watches looks up no uid for what it keeps; watched, it looks them up
/// for its watcher, as a turn's pump does. Control: the watched reply is told under uids.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_group_pilots_reply_looks_up_uids_only_for_a_watcher() {
    let lookups = |g: &GroupFake| {
        g.live
            .taps
            .lookups
            .load(std::sync::atomic::Ordering::Relaxed)
    };
    let reply = |g: &GroupFake| {
        let (_, turn) = group_reply(g, "@Ada write the file");
        async move {
            tokio::time::timeout(std::time::Duration::from_secs(60), turn)
                .await
                .expect("the turn ended")
                .unwrap()
                .unwrap()
        }
    };
    let alone = group_fake("group-unwatched", Mode::Skip, "claude");
    reply(&alone).await;
    assert_eq!(lookups(&alone), 0, "nobody watches: no uid is looked up");

    let watched = group_fake("group-watched", Mode::Skip, "claude");
    let heard: Arc<Mutex<Vec<Stamped>>> = Default::default();
    let into = heard.clone();
    let _tap = watched.live.taps.watch(
        watched.thread,
        Arc::new(move |s: &Stamped| into.lock().unwrap().push(s.clone())),
    );
    reply(&watched).await;
    assert!(
        (heard.lock().unwrap().iter()).any(|s| s.uid.is_some()),
        "control: the watcher is told uids"
    );
    assert!(lookups(&watched) > 0, "a watcher's uids are looked up");
    for g in [alone, watched] {
        let _ = std::fs::remove_dir_all(&g.dir);
    }
}

/// #568: a session's own server list (the init line's `mcp_servers`) lands on the account's `brought`
/// record — names and statuses only, replaced on each session start — and reaches the catalogue as
/// `brought_by` "claude" only with the "Through Claude" guard on. A key account reports none.
#[tokio::test]
async fn a_claude_sessions_own_server_list_lands_on_the_account_record() {
    use crate::connectors::ToolState;
    use sequence_core::connectors::BroughtServer;
    let dir = scratch("brought-568");
    let mcp = r#"[{"name":"seq","status":"connected"},{"name":"seqc_github","status":"connected"},{"name":"claude_ai_Gmail","status":"connected"},{"name":"claude_ai_Slack","status":"needs-auth"}]"#;
    let claude = fake_with_env(&dir, "fake-claude", &[("FAKE_CLAUDE_MCP", mcp.into())]);
    let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home"))
        .unwrap()
        .with_store(Box::new(seq_vault::MemStore::default()));
    let acc = accounts.add("claude", "Main", None, false).unwrap();
    let key = accounts
        .add_key("claude", "Key", "sk-ant-test-568".to_string().into())
        .unwrap();
    let TestApp { live, .. } = live_app(&dir, vec![("claude", claude.clone())]);
    let api = Arc::new(crate::Api {
        store: live.store.clone(),
        trace_db_path: None,
        hub: live.hub.clone(),
        socket: dir.join("approvals.sock"),
        runs: live.run_ids.clone(),
        events: Arc::new(crate::NoEvents),
        live: std::sync::OnceLock::new(),
    });
    api.live.set(live.clone()).ok();
    let thread = {
        let s = live.store.lock().unwrap();
        s.create_thread_as("cli", "claude", None, "chat", None)
            .unwrap()
    };
    let key_thread = {
        let s = live.store.lock().unwrap();
        s.create_thread_as("key", "claude", None, "chat", None)
            .unwrap()
    };
    accounts.pin_thread(thread, &acc.id).unwrap();
    accounts.pin_thread(key_thread, &key.id).unwrap();
    accounts
        .set_brought(
            &acc.id,
            &[BroughtServer {
                name: "stale".into(),
                status: "connected".into(),
            }],
        )
        .unwrap();
    let turn = chat_turn(&live, thread, "claude", &claude, "hi", vec![]).await;
    assert_eq!(turn.outcome, fo::Outcome::Finished);
    assert_eq!(
        accounts.get(&acc.id).unwrap().brought,
        vec![
            BroughtServer {
                name: "claude_ai_Gmail".into(),
                status: "connected".into()
            },
            BroughtServer {
                name: "claude_ai_Slack".into(),
                status: "needs-auth".into()
            },
        ],
        "the session's own list replaced the record (stale is gone, Nova's own names are filtered)"
    );
    chat_turn(&live, key_thread, "claude", &claude, "hi", vec![]).await;
    assert!(
        accounts.get(&key.id).unwrap().brought.is_empty(),
        "a key account reports none"
    );
    let off = api.tools_catalog_gated(false).unwrap();
    let on = api.tools_catalog_gated(true).unwrap();
    fn row<'a>(
        rows: &'a [crate::connectors::CatalogRow],
        id: &str,
    ) -> &'a crate::connectors::CatalogRow {
        rows.iter().find(|r| r.known.id == id).unwrap()
    }
    assert_eq!(
        row(&off, "gmail").state,
        ToolState::Available,
        "the guard keeps the record out of the catalogue"
    );
    assert_eq!(
        (
            row(&on, "gmail").state,
            row(&on, "gmail").brought_by.as_deref()
        ),
        (ToolState::Connected, Some("claude"))
    );
    assert_eq!(row(&on, "slack").state, ToolState::NeedsSignIn);
    live.close_sessions();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Nov 20: Devin brought its account's own connectors into a Pilot run and the app never showed them. An ACP
/// agent's step titles land on its `brought` record (Devin has no Nova account, so the record is kept by its
/// name; Nova's `seq` left out) and reach the catalogue as
/// `brought_by` "devin"; a server still waiting for a sign-in reads NeedsSignIn.
#[tokio::test]
async fn a_devin_sessions_own_connectors_reach_the_catalogue() {
    use crate::connectors::ToolState;
    let dir = scratch("brought-devin");
    let titles = "Called memory from seq|Listed MCP tools for notion|Waiting for auth for slack";
    let devin = fake_with_env(&dir, "fake-acp", &[("FAKE_ACP_TITLES", titles.into())]);
    let TestApp { live, .. } = live_app(&dir, vec![("devin", devin.clone())]);
    let api = Arc::new(crate::Api {
        store: live.store.clone(),
        trace_db_path: None,
        hub: live.hub.clone(),
        socket: dir.join("approvals.sock"),
        runs: live.run_ids.clone(),
        events: Arc::new(crate::NoEvents),
        live: std::sync::OnceLock::new(),
    });
    api.live.set(live.clone()).ok();
    let thread = {
        let s = live.store.lock().unwrap();
        s.create_thread_as("d", "devin", None, "chat", None)
            .unwrap()
    };
    let turn = chat_turn(&live, thread, "devin", &devin, "hi", vec![]).await;
    assert_eq!(turn.outcome, fo::Outcome::Finished);
    let record: Vec<(String, String)> = crate::connectors::agent_brought_all(&live.data)
        .into_iter()
        .map(|(agent, b)| {
            assert_eq!(agent, "devin");
            (b.name, b.status)
        })
        .collect();
    assert_eq!(
        record,
        [
            ("notion".to_string(), "connected".to_string()),
            ("slack".to_string(), "needs-auth".to_string())
        ]
    );
    let on = api.tools_catalog_gated(true).unwrap();
    let row = |id: &str| {
        let r = on.iter().find(|r| r.known.id == id).unwrap();
        (r.state, r.brought_by.clone())
    };
    assert_eq!(
        row("notion"),
        (ToolState::Connected, Some("devin".to_string()))
    );
    assert_eq!(
        row("slack"),
        (ToolState::NeedsSignIn, Some("devin".to_string()))
    );
    assert_eq!(row("gmail"), (ToolState::Available, None));
    // The "Through Claude" guard covers Claude's rows only: Devin's own connectors show with it off too.
    let off = api.tools_catalog_gated(false).unwrap();
    let notion = off.iter().find(|r| r.known.id == "notion").unwrap();
    assert_eq!(
        (notion.state, notion.brought_by.as_deref()),
        (ToolState::Connected, Some("devin"))
    );
    live.close_sessions();
    let _ = std::fs::remove_dir_all(&dir);
}
