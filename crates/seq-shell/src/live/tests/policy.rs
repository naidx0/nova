//! Workspace policy and pilot profiles.
use super::*;

/// Slice B wired: a Pilot's run obeys its profile through the shell's own turn start (`start_turn`, fake CLIs). In
/// Skip a read only Pilot's Edit is refused without a question and its file is unchanged: its CLI starts without its
/// shell and edit tools and refuses the call itself (full auto; it was the hub's READ_ONLY_PILOT refusal, and
/// `claude::tests::a_run_outside_a_coding_thread_lists_no_shell_or_edit_tool` pins the flags). A plain Pilot's Edit, push,
/// publish and merge all run with no question. Changed contract (full autonomy never asks): the publish guardrail
/// and the Pilot's own merge word used to ask in Skip; they stay saved and do not apply. A read only Pilot on Codex
/// starts in Codex's read-only sandbox.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_pilots_run_obeys_its_profile_through_the_shell() {
    let dir = scratch("pilot-profile");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let asks = dir.join("asks.json");
    let calls = json!([
        ["Edit", { "file_path": "{ROOT}/notes.md", "content": "new\n" }],
        ["Bash", { "command": "npm publish" }],
        ["Bash", { "command": "git merge feature" }],
        ["Bash", { "command": "git push origin HEAD" }],
    ]);
    std::fs::write(&asks, calls.to_string()).unwrap();
    let claude = fake_with_env(
        &dir,
        "fake-claude",
        &[("FAKE_ASKS_FILE", asks.to_string_lossy().into_owned())],
    );
    let start = dir.join("codex-start.json");
    let codex = fake_with_env(
        &dir,
        "fake-codex",
        &[("FAKE_CODEX_START", start.to_string_lossy().into_owned())],
    );
    let TestApp {
        live,
        _asks: mut questions,
        ..
    } = live_app(&dir, vec![("claude", claude), ("codex", codex)]);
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
    live.api.set(Arc::downgrade(&api)).ok();
    // Every question is recorded and answered no, so a run never waits on one.
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let (log, hub) = (asked.clone(), live.hub.clone());
    tokio::spawn(async move {
        while let Some(q) = questions.recv().await {
            log.lock()
                .unwrap()
                .push(format!("{} {}", q.run_id, q.input));
            hub.respond(&q.id, sequence_core::approval::Decision::Deny);
        }
    });
    {
        let s = live.store.lock().unwrap();
        for (id, agent) in [("scout", "claude"), ("ada", "claude"), ("iris", "codex")] {
            let t: sequence_core::teammates::Teammate =
                serde_json::from_value(json!({ "id": id, "name": id, "agent": agent })).unwrap();
            s.put_teammate(&t).unwrap();
        }
        for id in ["scout", "iris"] {
            s.pilot_set(id, &json!({ "permission": "read_only" }))
                .unwrap();
        }
        // B15: nothing asks by default; the person's publish guardrail and Ada's own merge word do.
        s.set_guardrails(vec!["publish".into()]).unwrap();
        s.pilot_set("ada", &json!({ "ask_before": ["merge"] }))
            .unwrap();
    }
    let turn = |id: &'static str| {
        let (api, folder) = (api.clone(), project.to_string_lossy().into_owned());
        async move {
            std::fs::write(project_file(&folder), "old\n").unwrap();
            let thread = api
                .store
                .lock()
                .unwrap()
                .create_thread_as(id, "claude", None, "chat", Some(&folder))
                .unwrap();
            let (tx, rx) = oneshot::channel();
            let t = crate::Turn {
                thread_id: thread,
                prompt: "tidy the notes".into(),
                agent: "claude".into(),
                mode: Mode::Skip,
                model: None,
                effort: None,
                project: Some(folder.clone()),
                unattended: false,
                role: None,
                peer: false,
                device: false,
                teammate: Some(id.into()),
                class: seq_usage::RunClass::ChatTurn,
            };
            crate::start_turn(
                &api,
                t,
                Arc::new(|_| true),
                Some(Box::new(move |o| {
                    let _ = tx.send(o);
                })),
            )
            .await
            .unwrap();
            tokio::time::timeout(std::time::Duration::from_secs(60), rx)
                .await
                .expect("the turn ended")
                .unwrap();
            let said: Vec<String> = api
                .store
                .lock()
                .unwrap()
                .messages(thread, 0, 200)
                .unwrap()
                .into_iter()
                .map(|m| m.body)
                .collect();
            (
                said.join("\n"),
                std::fs::read_to_string(project_file(&folder)).unwrap(),
            )
        }
    };
    fn project_file(folder: &str) -> PathBuf {
        std::path::Path::new(folder).join("notes.md")
    }
    let (said, notes) = turn("scout").await;
    assert_eq!(notes, "old\n", "a read only Pilot wrote: {said}");
    assert!(said.contains("call 0 Edit: deny"), "{said}");
    assert!(
        said.contains("told 0: Edit is not available"),
        "its CLI refused it: {said}"
    );
    assert!(
        !asked.lock().unwrap().iter().any(|q| q.contains("notes.md")),
        "refused, never asked: {:?}",
        asked.lock().unwrap()
    );
    let (said, notes) = turn("ada").await;
    assert_eq!(notes, "new\n", "Skip runs a plain Pilot's edit: {said}");
    let seen = asked.lock().unwrap().clone();
    assert!(seen.is_empty(), "full autonomy asks nothing: {seen:?}");
    assert!(
        said.contains("call 1 Bash: allow"),
        "the publish ran: {said}"
    );
    assert!(said.contains("call 2 Bash: allow"), "the merge ran: {said}");
    assert!(said.contains("call 3 Bash: allow"), "the push ran: {said}");
    // A read only Pilot on Codex: its thread starts in the read-only sandbox.
    let _ = turn("iris").await;
    let started: Value = crate::json_from_str(&std::fs::read_to_string(&start).unwrap()).unwrap();
    assert_eq!(started["sandbox"], "read-only", "{started}");
    let _ = std::fs::remove_dir_all(dir);
}

/// Lane p7 at the seams the run path calls: `workspace_policy_of` reads the policy of the thread's own workspace
/// (the trigger's placement), and it names the agent it bars. A thread whose workspace has no policy bars nothing.
/// Contract change (full auto): the policy is no longer pinned to the run, since nothing on the hub reads it.
#[test]
fn workspace_policy_of_reads_the_threads_workspace() {
    use sequence_core::workspace_policy::WorkspacePolicy;
    use sequence_core::workspaces::LinkKind;
    let s = Store::memory_db().unwrap();
    let ws = s.create_workspace("Team", "ana").unwrap().id;
    s.workspace_link(&ws, "ana", LinkKind::Project, "/repo")
        .unwrap();
    let t = s
        .create_thread_as("t", "claude", None, "chat", Some("/repo"))
        .unwrap();
    let bare = s
        .create_thread_as("b", "claude", None, "chat", None)
        .unwrap();
    assert!(workspace_policy_of(&s, t).is_none(), "no policy set");
    let p = WorkspacePolicy {
        allowed_agents: Some(vec!["codex".into()]),
    };
    s.set_workspace_policy(&ws, "ana", &p).unwrap();
    assert_eq!(workspace_policy_of(&s, t), Some(p));
    assert!(
        workspace_policy_of(&s, bare).is_none(),
        "Personal's admins set none"
    );
    let p = workspace_policy_of(&s, t).unwrap();
    assert!(p.agent_denial("claude").is_some(), "not in the list");
    assert!(p.agent_denial("codex").is_none(), "in the list");
}

/// A workspace's agent list binds every run started beside a chat, whoever started it (rules map,
/// Nov 20 2026): an agent the workspace does not list never gets a thread. A chat in no limited
/// workspace starts any agent (negative control). Contract change (full auto 2e): the policy has
/// no mode cap, so a session opened in the person's Skip keeps Skip inside the workspace too.
#[tokio::test]
async fn a_barred_agent_never_starts_a_side_run_in_a_limited_workspace() {
    use sequence_core::workspace_policy::WorkspacePolicy;
    use sequence_core::workspaces::LinkKind;
    let dir = scratch("side-limits");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let folder = project.to_string_lossy().into_owned();
    let app = live_app(
        &dir,
        vec![
            ("claude", fake_bin("fake-claude")),
            ("codex", fake_bin("fake-codex")),
        ],
    );
    let live = &app.live;
    let (lead, free) = {
        let s = live.store.lock().unwrap();
        let ws = s.create_workspace("Team", "ana").unwrap().id;
        s.workspace_link(&ws, "ana", LinkKind::Project, &folder)
            .unwrap();
        let p = WorkspacePolicy {
            allowed_agents: Some(vec!["claude".into()]),
        };
        s.set_workspace_policy(&ws, "ana", &p).unwrap();
        (
            s.create_thread_as("lead", "claude", None, "chat", Some(&folder))
                .unwrap(),
            s.create_thread_as("free", "claude", None, "chat", None)
                .unwrap(),
        )
    };
    let side = |parent: i64, agent: &str, judge: Judge| SideSpawn {
        parent,
        agent: agent.into(),
        run: Default::default(),
        prompt: "look".into(),
        title: None,
        depth: 1,
        judge,
        teammate: None,
        capped: false,
    };
    let mode_of = |tid: i64| {
        let run = live.child_runs.lock().unwrap().get(&tid).cloned().unwrap();
        live.hub.run_mode(&run)
    };
    let made = || live.store.lock().unwrap().threads().unwrap().len();
    let (tid, _) = live
        .spawn_side(side(lead, "claude", Judge::Mode(Mode::Skip)))
        .unwrap();
    assert_eq!(
        mode_of(tid),
        Mode::Skip,
        "a listed agent keeps the person's Skip"
    );
    let before = made();
    let no = live
        .spawn_side(side(lead, "codex", Judge::Mode(Mode::Auto)))
        .expect_err("codex is not on the workspace's list");
    assert!(
        no.contains("codex") && no.contains("policy"),
        "{no} names the agent and the policy"
    );
    assert_eq!(made(), before, "a barred agent gets no thread");
    let (tid, _) = live
        .spawn_side(side(free, "claude", Judge::Mode(Mode::Skip)))
        .unwrap();
    assert_eq!(mode_of(tid), Mode::Skip, "no workspace limit, no cap");
    assert!(
        live.spawn_side(side(free, "codex", Judge::Mode(Mode::Auto)))
            .is_ok(),
        "and any agent starts"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A turn that runs out of usage never carries on with an agent the workspace bars: in a
/// workspace that lists Claude only, a signed-in Gemini is no candidate; in a chat with no
/// limited workspace the same Gemini is (positive control).
#[test]
fn failover_never_offers_an_agent_the_workspace_bars() {
    use sequence_core::workspace_policy::WorkspacePolicy;
    use sequence_core::workspaces::LinkKind;
    let dir = scratch("failover-limits");
    let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
    // Gemini has no status command: its login marker's existence is "signed in".
    let gemini = accounts.add("gemini", "G", None, false).unwrap();
    std::fs::create_dir_all(gemini.home.join(".gemini")).unwrap();
    std::fs::write(gemini.home.join(".gemini/oauth_creds.json"), "").unwrap();
    let app = live_app(
        &dir,
        vec![
            ("claude", fake_bin("fake-claude")),
            ("gemini", fake_bin("fake-acp")),
        ],
    );
    let live = &app.live;
    let (limited, free) = {
        let s = live.store.lock().unwrap();
        let ws = s.create_workspace("Team", "ana").unwrap().id;
        s.workspace_link(&ws, "ana", LinkKind::Project, "/repo")
            .unwrap();
        let p = WorkspacePolicy {
            allowed_agents: Some(vec!["claude".into()]),
        };
        s.set_workspace_policy(&ws, "ana", &p).unwrap();
        (
            s.create_thread_as("t", "claude", None, "chat", Some("/repo"))
                .unwrap(),
            s.create_thread_as("f", "claude", None, "chat", None)
                .unwrap(),
        )
    };
    let names = |tid: i64| {
        live.failover_candidates("claude", tid)
            .into_iter()
            .map(|(c, _)| c.agent)
            .collect::<Vec<_>>()
    };
    assert_eq!(names(free), ["gemini"], "signed in, so it is offered");
    assert!(names(limited).is_empty(), "the workspace lists Claude only");
    let _ = std::fs::remove_dir_all(dir);
}

/// Lane p7 wired to `start_turn`: a policy that bars the turn's agent refuses the turn before a session starts, naming
/// the agent in the thread. Replaces `a_workspaces_policy_caps_and_bars_a_turn_through_the_shell`, whose Ask cap held
/// the turn's edit to a question: in full auto the person's own turn asks nothing under a cap, inside the policy's
/// workspace or outside it.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn a_workspaces_policy_bars_a_turn_through_the_shell_and_its_cap_asks_nothing() {
    use sequence_core::workspace_policy::WorkspacePolicy;
    use sequence_core::workspaces::LinkKind;
    let dir = scratch("ws-policy-turn");
    let project = dir.join("project");
    let open = dir.join("open");
    for p in [&project, &open] {
        std::fs::create_dir_all(p).unwrap();
        std::fs::write(p.join("notes.md"), "old\n").unwrap();
    }
    let asks = dir.join("asks.json");
    std::fs::write(
        &asks,
        json!([["Edit", { "file_path": "{ROOT}/notes.md", "content": "new\n" }]]).to_string(),
    )
    .unwrap();
    let claude = fake_with_env(
        &dir,
        "fake-claude",
        &[("FAKE_ASKS_FILE", asks.to_string_lossy().into_owned())],
    );
    let TestApp {
        live,
        _asks: mut questions,
        ..
    } = live_app(&dir, vec![("claude", claude)]);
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
    live.api.set(Arc::downgrade(&api)).ok();
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let (log, hub) = (asked.clone(), live.hub.clone());
    tokio::spawn(async move {
        while let Some(q) = questions.recv().await {
            log.lock().unwrap().push(q.input.to_string());
            hub.respond(&q.id, sequence_core::approval::Decision::Deny);
        }
    });
    let (folder, open_path) = (
        project.to_string_lossy().into_owned(),
        open.to_string_lossy().into_owned(),
    );
    let (inside, outside, ws) = {
        let s = live.store.lock().unwrap();
        let ws = s.create_workspace("Team", "ana").unwrap().id;
        s.workspace_link(&ws, "ana", LinkKind::Project, &folder)
            .unwrap();
        let a = s
            .create_thread_as("capped", "claude", None, "chat", Some(&folder))
            .unwrap();
        let b = s
            .create_thread_as("open", "claude", None, "chat", Some(&open_path))
            .unwrap();
        (a, b, ws)
    };
    let policy = |agents: &[&str]| WorkspacePolicy {
        allowed_agents: Some(agents.iter().map(|a| a.to_string()).collect()),
    };
    let turn = |thread: i64, folder: &str| {
        let (api, folder) = (api.clone(), folder.to_string());
        async move {
            let (tx, rx) = oneshot::channel();
            let t = crate::Turn {
                thread_id: thread,
                prompt: "tidy the notes".into(),
                agent: "claude".into(),
                mode: Mode::Skip,
                model: None,
                effort: None,
                project: Some(folder),
                unattended: false,
                role: None,
                peer: false,
                device: false,
                teammate: None,
                class: seq_usage::RunClass::ChatTurn,
            };
            let start = crate::start_turn(
                &api,
                t,
                Arc::new(|_| true),
                Some(Box::new(move |o| {
                    let _ = tx.send(o);
                })),
            )
            .await;
            if start.is_ok() {
                tokio::time::timeout(std::time::Duration::from_secs(60), rx)
                    .await
                    .expect("the turn ended")
                    .unwrap();
            }
            start
        }
    };
    // A policy that lists the agent: the person's own turn asks nothing, and its edit runs.
    {
        let s = live.store.lock().unwrap();
        s.set_workspace_policy(&ws, "ana", &policy(&["claude"]))
            .unwrap();
    }
    turn(inside, &folder).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(project.join("notes.md")).unwrap(),
        "new\n",
        "the edit in the workspace ran"
    );
    // A thread whose workspace has no policy runs the same turn.
    turn(outside, &open_path).await.unwrap();
    assert!(
        asked.lock().unwrap().is_empty(),
        "nobody was asked: {:?}",
        asked.lock().unwrap()
    );
    assert_eq!(
        std::fs::read_to_string(open.join("notes.md")).unwrap(),
        "new\n",
        "the un-capped edit ran"
    );
    // An agent the policy does not list is refused before a session starts, said in the thread.
    {
        let s = live.store.lock().unwrap();
        s.set_workspace_policy(&ws, "ana", &policy(&["codex"]))
            .unwrap();
    }
    let why = turn(inside, &folder).await.unwrap_err();
    assert!(why.contains("claude") && why.contains("policy"), "{why}");
    let said: Vec<String> = {
        let s = live.store.lock().unwrap();
        s.messages(inside, 0, 200)
            .unwrap()
            .into_iter()
            .map(|m| m.body)
            .collect()
    };
    assert!(said.iter().any(|m| m == &why), "{said:?}");
    assert!(
        asked.lock().unwrap().is_empty(),
        "the refusal asked nobody either"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Slice A wired: the app's Host keeps a finished run's completion record, its settle summary stores it and
/// `thread://settlement` carries it. A turn that edited and never ran a check (the gate sent it back once, the fake
/// ran none) is Not verified with the reason; one whose last edit was followed by the project's tests names that check.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_that_edits_without_a_check_settles_not_verified_with_the_reason() {
    let dir = scratch("completion");
    let claude = fake_bin("fake-claude");
    let app = live_app(&dir, vec![("claude", claude.clone())]);
    let live = &app.live;
    let settled: Arc<Mutex<Vec<Value>>> = Arc::default();
    let seen = settled.clone();
    app.heard.listen_any("thread://settlement", move |v| {
        seen.lock().unwrap().push(v);
    });
    let thread = thread_of(live, "claude");
    let edit = r#"TOOL Edit {"file_path": "src/a.rs", "old_string": "a", "new_string": "b"}"#;
    let t = chat_turn(
        live,
        thread,
        "claude",
        &claude,
        &format!("fix the parser\n{edit}"),
        vec![],
    )
    .await;
    assert_eq!(t.outcome, fo::Outcome::Finished, "{}", t.text);
    let notice = live
        .settle_turn(thread, &t.run_id, None, &t.outcome, &t.text, None)
        .await;
    let c = notice.summary.completion.clone().expect("the run's record");
    assert!(!c.verified, "{c:?}");
    assert!(
        c.reason.as_deref().is_some_and(|r| r.contains("never ran")),
        "{c:?}"
    );
    let stored = live
        .store
        .lock()
        .unwrap()
        .latest_settle_summary(thread)
        .unwrap()
        .unwrap();
    assert_eq!(stored.summary.completion.as_ref(), Some(&c));
    assert_eq!(
        settled.lock().unwrap()[0]["summary"]["completion"]["verified"],
        false
    );
    let checked = format!("fix it again\n{edit}\nTOOL Bash {{\"command\": \"cargo test\"}}");
    let t = chat_turn(live, thread, "claude", &claude, &checked, vec![]).await;
    let notice = live
        .settle_turn(thread, &t.run_id, None, &t.outcome, &t.text, None)
        .await;
    let c = notice.summary.completion.expect("the run's record");
    assert!(c.verified && c.reason.is_none(), "{c:?}");
    assert_eq!(c.last_check.as_deref(), Some("cargo test"));
    let _ = std::fs::remove_dir_all(dir);
}

/// Thread `tid` moved into a new workspace. Returns the workspace.
fn in_workspace(store: &Store, tid: i64) -> String {
    let ws = store.create_workspace("Studio", "me").unwrap().id;
    store.set_thread_workspace(tid, &ws).unwrap();
    ws
}

/// Workspace `ws`'s admins' policy, written past the store at `db`: a row that does not parse when `unreadable`,
/// else no row.
fn policy_row(db: &std::path::Path, ws: &str, unreadable: bool) {
    let raw = rusqlite::Connection::open(db).unwrap();
    raw.execute("DELETE FROM workspace_policies WHERE workspace=?1", [ws])
        .unwrap();
    if unreadable {
        raw.execute(
            "INSERT INTO workspace_policies(workspace, policy, updated_at) VALUES(?1, '{not json', 0)",
            [ws],
        )
        .unwrap();
    }
}

/// A side thread is not started beside a lead whose workspace's policy cannot be read: the lead is told why and no
/// thread is made. Control: beside a lead in no workspace it starts.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_side_thread_does_not_start_while_its_leads_policy_cannot_be_read() {
    let dir = scratch("unreadable-side");
    let db = dir.join("sequence.db");
    let store = Arc::new(Mutex::new(Store::open(&db).unwrap()));
    let app = live_app_on(&dir, store, vec![("claude", fake_bin("fake-claude"))]);
    let live = &app.live;
    let (lead, free) = (thread_of(live, "claude"), thread_of(live, "claude"));
    policy_row(&db, &in_workspace(&live.store.lock().unwrap(), lead), true);
    let side = |parent: i64| SideSpawn {
        parent,
        agent: "claude".into(),
        run: Default::default(),
        prompt: "look".into(),
        title: None,
        depth: 1,
        judge: Judge::Mode(Mode::Skip),
        teammate: None,
        capped: false,
    };
    let made = || live.store.lock().unwrap().threads().unwrap().len();
    let before = made();
    let no = live
        .spawn_side(side(lead))
        .expect_err("nothing starts there");
    assert_eq!(no, sequence_core::workspace_rules::UNREADABLE);
    assert_eq!(made(), before, "no thread was made");
    assert!(live.spawn_side(side(free)).is_ok(), "control: no workspace");
    live.close_sessions();
    let _ = std::fs::remove_dir_all(dir);
}

/// A cold fork does not start while its thread's workspace policy cannot be read: no CLI is started. Control: the
/// same fork starts once the row reads again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_fork_does_not_start_while_its_threads_policy_cannot_be_read() {
    let dir = scratch("unreadable-fork");
    native_resume(&dir, Some(true));
    let logs = FakeLogs::new(&dir);
    let codex = fake_with_env(&dir, "fake-codex", &logs.env());
    let db = dir.join("sequence.db");
    let store = Arc::new(Mutex::new(Store::open(&db).unwrap()));
    let app = live_app_on(&dir, store, vec![("codex", codex.clone())]);
    let live = app.live.clone();
    let thread = thread_of(&live, "codex");
    let ws = in_workspace(&live.store.lock().unwrap(), thread);
    let first = chat_turn(&live, thread, "codex", &codex, "first ask", vec![]).await;
    assert_eq!(first.outcome, fo::Outcome::Finished, "{}", first.text);
    live.close_sessions();
    policy_row(&db, &ws, true);
    let spawned = logs.spawns().len();
    let no = live.fork_thread(thread).await.expect_err("nothing starts");
    assert_eq!(no, sequence_core::workspace_rules::UNREADABLE);
    assert_eq!(logs.spawns().len(), spawned, "no CLI was started");
    policy_row(&db, &ws, false);
    live.fork_thread(thread)
        .await
        .expect("control: the row reads again");
    live.close_sessions();
    let _ = std::fs::remove_dir_all(dir);
}

/// A group chat teammate does not start while the chat's workspace policy cannot be read: the reply says why, her CLI
/// never starts and the hub hears nothing. Control: she starts once the row reads again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_group_chat_teammate_does_not_start_while_the_policy_cannot_be_read() {
    let calls = json!([["Bash", { "command": "git fetch" }]]);
    let mut g = group_fake_in("unreadable-group", Mode::Ask, "claude", calls, true);
    let db = g.dir.join("sequence.db");
    let ws = in_workspace(&g.live.store.lock().unwrap(), g.thread);
    policy_row(&db, &ws, true);
    let argv = g.dir.join("argv");
    let reply = |g: &GroupFake| {
        let (_heard, turn) = group_reply(g, "@Ada clean up");
        async move {
            let r = tokio::time::timeout(std::time::Duration::from_secs(60), turn)
                .await
                .expect("the reply ends")
                .unwrap();
            format!("{r:?}")
        }
    };
    let said = reply(&g).await;
    assert!(
        said.contains(sequence_core::workspace_rules::UNREADABLE),
        "{said}"
    );
    assert!(!argv.exists(), "her CLI never started");
    assert!(g.questions.try_recv().is_err(), "the hub heard nothing");
    policy_row(&db, &ws, false);
    let said = reply(&g).await;
    assert!(argv.exists(), "control: she starts once it reads: {said}");
    g.live.close_sessions();
    let _ = std::fs::remove_dir_all(&g.dir);
}
