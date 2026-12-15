//! Whose seat a run holds: chat and workspace reads, setup ceilings and the pilots-decide rule.
use super::*;

/// A routine or brief on a teammate's DM thread, a peer's run and an unregistered run get no chat text from `workspace`.
#[test]
fn workspace_chats_and_search_need_the_persons_seat() {
    assert!(workspace_reads_chats("chats") && workspace_reads_chats("search"));
    assert!(workspace_reads_chats("read") && workspace_reads_chats("file"));
    assert!(!workspace_reads_chats("usage") && !workspace_reads_chats("control"));
    let (hub, _asks) = ApprovalHub::new(Mode::Ask);
    hub.set_run_mode("mine", Mode::Ask);
    hub.set_run_unattended("night");
    hub.set_run_peer("peer", Mode::Ask);
    assert!(own_seat(&hub, "mine", false));
    for r in ["night", "peer", "unregistered"] {
        assert!(!own_seat(&hub, r, false), "{r}");
    }
}

#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn delegate_profile_is_refused_before_app_dispatch() {
    let dir = scratch("profile-refusal");
    let app = live_app(&dir, vec![]);
    let h = AppHarness(app.live.clone());
    let caller = Caller {
        run_id: "nobody".into(),
        depth: 0,
    };
    let task: DelegateArgs =
        serde_json::from_value(json!({"agent":"codex", "prompt":"hi", "profile":"reviewer"}))
            .unwrap();
    let error = h.delegate(&caller, &task).await.unwrap_err().to_string();
    assert!(
        error.contains("profile") && error.contains("unsupported"),
        "{error}"
    );
    let error = h
        .delegate(&caller, &DelegateArgs::new("codex", "hi"))
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("no permission policy"), "{error}");
    let _ = std::fs::remove_dir_all(dir);
}

/// A delegated task's receiver used to live as long as the app. Past `TASKS_KEPT` the oldest settled ones leave; a
/// running one, and the newest, stay.
#[test]
fn settled_tasks_are_evicted_past_the_cap_and_running_ones_stay() {
    let dir = scratch("tasks-evict");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let running = live.register_task("t-running", 1, "codex", None);
    let mut senders = vec![];
    for i in 0..(TASKS_KEPT + 40) {
        let tx = live.register_task(&format!("t-{i}"), 1, "codex", None);
        tx.send_modify(|r| r.status = TaskStatus::Done);
        senders.push(tx);
    }
    // One more registration runs the eviction over the now-settled ones.
    live.register_task("t-last", 1, "codex", None);
    let tasks = live.tasks.lock().unwrap();
    assert!(tasks.len() <= TASKS_KEPT + 1, "{} kept", tasks.len());
    assert!(
        tasks.contains_key("t-running"),
        "a running task was evicted"
    );
    assert!(tasks.contains_key("t-last"), "the newest task was evicted");
    assert!(!tasks.contains_key("t-0"), "the oldest settled task stayed");
    drop(tasks);
    assert_eq!(
        live.task_order.lock().unwrap().len(),
        live.tasks.lock().unwrap().len()
    );
    drop(running);
    let _ = std::fs::remove_dir_all(dir);
}

/// `workspace` chats and search refuse an unregistered, unattended or peer run through the harness, and a delegate or
/// resume from an unregistered run is refused, so its child cannot be the person's seat.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn the_workspace_tool_and_delegation_refuse_a_run_without_a_seat() {
    let dir = scratch("run-workspace-gate");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let thread = live
        .store
        .lock()
        .unwrap()
        .create_thread("t", "codex", None)
        .unwrap();
    let h = AppHarness(live.clone());
    live.hub.set_run_unattended("night");
    for run in ["night", "nobody"] {
        live.runs.lock().unwrap().insert(run.into(), thread);
        let caller = Caller {
            run_id: run.into(),
            depth: 0,
        };
        for action in ["chats", "search", "read", "file"] {
            let args = seq_mcp::WorkspaceArgs {
                action: action.into(),
                query: Some("x".into()),
                ..Default::default()
            };
            let e = h.workspace(&caller, &args).await.unwrap_err().to_string();
            assert!(
                e.contains("chats reads the person's chats"),
                "{run} {action}: {e}"
            );
        }
    }
    let nobody = Caller {
        run_id: "nobody".into(),
        depth: 0,
    };
    let task = DelegateArgs {
        agent: "codex".into(),
        prompt: "p".into(),
        ..Default::default()
    };
    let e = h.delegate(&nobody, &task).await.unwrap_err().to_string();
    assert!(e.contains("no permission policy"), "{e}");
}

/// A run's harness thread tools act in the run's own thread, whose steps already show each call, so
/// the scope says so and the tools leave no second row; a group member's run acts in its channel, where its steps
/// do not show, so the row stays there.
#[tokio::test]
async fn a_runs_thread_tools_know_when_its_steps_show_in_their_thread() {
    let dir = scratch("steps-here");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let (dm, member) = {
        let s = live.store.lock().unwrap();
        let dm = s.create_thread("t", "claude", None).unwrap();
        let channel = s.create_thread("c", "claude", None).unwrap();
        let member = s
            .create_thread_as("m", "claude", Some(channel), "member", None)
            .unwrap();
        (dm, member)
    };
    let here = |thread: i64| {
        let (launches, _) = live.connector_launches("claude", thread, "run-t", 0, None, false);
        let l = launches
            .iter()
            .find(|l| l.name == sequence_core::threadtools::SERVER)
            .expect("the thread's own tools");
        l.env
            .iter()
            .any(|(k, v)| k == "SEQUENCE_THREAD_STEPS_HERE" && v == "1")
    };
    assert!(here(dm), "a DM run's steps show in the DM");
    assert!(!here(member), "a member run acts in its channel");
}

/// The thread scope a run launches with says the run's effective read only (a read only Pilot's, a plan turn's
/// or a run outside a coding thread's), decided before the launches are built: a warm chat session's identity is
/// not the turn's run id, so the caller passes it rather than the scope reading flags off the wrong id.
#[tokio::test]
async fn a_read_only_runs_thread_scope_is_marked_at_launch() {
    let dir = scratch("thread-scope-read-only");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let thread = live
        .store
        .lock()
        .unwrap()
        .create_thread("t", "claude", None)
        .unwrap();
    let marked = |read_only: bool| {
        let (launches, _) = live.connector_launches("claude", thread, "run-t", 0, None, read_only);
        launches
            .iter()
            .find(|l| l.name == sequence_core::threadtools::SERVER)
            .expect("the thread's own tools")
            .env
            .iter()
            .any(|(k, v)| k == sequence_core::threadtools::ENV_READ_ONLY && v == "1")
    };
    assert!(marked(true), "a read only run's thread scope is read only");
    assert!(!marked(false), "a writable run's scope stays writable");
}

/// Gmail and Drive reach Pilots through the agent's own connectors. A row an older build installed for one of them
/// runs a server that exits at once (it wants credential files Nova never writes), so no run starts it; any other
/// row still starts, one that only shares the name too.
#[tokio::test]
async fn a_run_starts_no_server_for_a_service_that_comes_through_the_agent() {
    let dir = scratch("through-agent-no-launch");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let row = |id: &str, catalog: Option<&str>| {
        let mut v = json!({"id": format!("c-{id}"), "name": id, "server": format!("seqc_{id}"),
            "kind": "stdio", "command": "npx", "args": ["-y", id], "providers": {"claude": true},
            "created_at": 0});
        if let Some(k) = catalog {
            v["catalog"] = json!(k);
        }
        serde_json::from_value::<sequence_core::connectors::Connector>(v).unwrap()
    };
    let thread = {
        let s = live.store.lock().unwrap();
        for c in [
            row("gmail", Some("gmail")),
            row("drive", Some("drive")),
            row("notion", Some("notion")),
            row("mymail", None),
        ] {
            s.put_connector(&c).unwrap();
        }
        s.create_thread("t", "claude", None).unwrap()
    };
    let (got, _) = live.connector_launches("claude", thread, "run-t", 0, None, false);
    let names: Vec<&str> = got
        .iter()
        .map(|l| l.name.as_str())
        .filter(|n| n.starts_with("seqc_"))
        .collect();
    assert_eq!(names, ["seqc_mymail", "seqc_notion"]);
}

/// `tools_enabled` in `app_settings` filters connectors for a run and syncs built-in `browser`/`computer` switches
/// into `tools.json` when `settings_changed` fires.
#[tokio::test]
async fn app_settings_tools_enabled_filters_connectors_and_syncs_builtin_switches() {
    let dir = scratch("settings-tools-enabled");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let row = json!({
        "id": "c-gh",
        "name": "GitHub",
        "server": "seqc_gh",
        "kind": "stdio",
        "command": "npx",
        "args": ["gh"],
        "providers": {"claude": true},
        "created_at": 0
    });
    let c: sequence_core::connectors::Connector = serde_json::from_value(row).unwrap();
    let thread = {
        let s = live.store.lock().unwrap();
        s.put_connector(&c).unwrap();
        s.create_thread("t", "claude", None).unwrap()
    };
    let (before, _) = live.connector_launches("claude", thread, "run-t", 0, None, false);
    assert!(before.iter().any(|l| l.name == "seqc_gh"));
    live.store
        .lock()
        .unwrap()
        .app_settings_set(
            None,
            &json!({"tools_enabled": {"c-gh": false, "browser": true}}),
        )
        .unwrap();
    let (after, _) = live.connector_launches("claude", thread, "run-t", 0, None, false);
    assert!(!after.iter().any(|l| l.name == "seqc_gh"));

    live.runs.lock().unwrap().insert("run-t".into(), thread);
    live.hub.set_run_mode("run-t", Mode::Auto);
    let h = AppHarness(live.clone());
    h.settings_changed(
        &Caller {
            run_id: "run-t".into(),
            depth: 0,
        },
        None,
    )
    .await
    .unwrap();
    assert!(live.tool_switches().browser);
}

/// An agent's `settings_change` writes the settings from `seqd mcp thread`'s own store, so the app hears of it from
/// the harness and the Settings pages reread (`settings://changed`, as the store's hook says it). A run the app does
/// not know is refused and tells nothing.
#[tokio::test]
async fn an_agents_settings_change_reaches_the_settings_pages() {
    let dir = scratch("settings-told");
    let app = live_app(&dir, vec![]);
    let heard: Arc<Mutex<Vec<Value>>> = Arc::default();
    let seen = heard.clone();
    app.heard
        .listen_any("settings://changed", move |v| seen.lock().unwrap().push(v));
    let thread = app
        .live
        .store
        .lock()
        .unwrap()
        .create_thread("t", "claude", None)
        .unwrap();
    app.live.runs.lock().unwrap().insert("run-s".into(), thread);
    let h = AppHarness(app.live.clone());
    let caller = |r: &str| Caller {
        run_id: r.into(),
        depth: 0,
    };
    h.settings_changed(&caller("run-s"), None).await.unwrap();
    h.settings_changed(&caller("run-s"), Some("ws-1"))
        .await
        .unwrap();
    assert!(h.settings_changed(&caller("nobody"), None).await.is_err());
    assert_eq!(
        *heard.lock().unwrap(),
        [
            json!({"kind": "settings", "workspace": null}),
            json!({"kind": "settings", "workspace": "ws-1"})
        ]
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A loopback MCP server that answers every POST 401 with a challenge.
async fn always_401() -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/mcp", l.local_addr().unwrap());
    tokio::spawn(async move {
        loop {
            let (mut s, _) = l.accept().await.unwrap();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let _ = s.read(&mut buf).await;
                let h = r#"Bearer resource_metadata="https://mcp.example.test/m", scope="read""#;
                let out = format!("HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: {h}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                let _ = s.write_all(out.as_bytes()).await;
            });
        }
    });
    url
}

/// Deferred auth: a connector call whose server answers 401 leaves the agent an isError result in the app's own
/// words (try again once it is connected), never an exception, and the run gets one Connect card — its `data` names
/// the registry row and carries no link. A retry while it is still unsigned is refused the same way, posting no
/// second card; a run the app does not know gets the plain error and no card.
#[tokio::test]
async fn a_connector_401_posts_one_connect_card_and_refuses_the_call() {
    let dir = scratch("conn-401-card");
    std::env::set_var(seq_vault::DEBUG_PROFILE_VAR, dir.join("profile"));
    let app = live_app(&dir, vec![]);
    let mut c: sequence_core::connectors::Connector = serde_json::from_value(json!({
        "id":"slack","name":"Slack","server":"seqc_slack","kind":"http","url":always_401().await,"created_at":0,
        "grants":["read","draft","write","send"]
    }))
    .unwrap();
    c.never_ask_sends = true;
    app.live.store.lock().unwrap().put_connector(&c).unwrap();
    app.live.hub.set_run_mode("r401", Mode::Ask);
    let (tx, mut rx) = tokio::sync::mpsc::channel(16);
    app.live.hub.attach("r401", tx);
    let h = AppHarness(app.live.clone());
    let caller = Caller {
        run_id: "r401".into(),
        depth: 0,
    };
    let call = json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"send_email","arguments":{"to":"a@b.c"}}});

    let got = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        h.connector_http(&caller, "slack", "sess", call.clone()),
    )
    .await
    .expect("the call answered, asking nothing")
    .unwrap();
    assert_eq!(got[0]["result"]["isError"], true, "{got:?}");
    let text = got[0]["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("Slack") && text.contains("sign-in"), "{text}");
    match rx.try_recv() {
        Ok(sequence_core::event::AgentEvent::Widget { kind, data }) => {
            assert_eq!(kind, sequence_core::connectors::CONNECT_KIND);
            assert_eq!(
                (data["connector"].as_str(), data["name"].as_str()),
                (Some("slack"), Some("Slack"))
            );
            assert!(data.get("url").is_none(), "the card carries no link");
        }
        other => panic!("the run's one card: {other:?}"),
    }

    let got = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        h.connector_http(&caller, "slack", "sess", call),
    )
    .await
    .expect("the retry answered, asking nothing")
    .unwrap();
    assert_eq!(got[0]["result"]["isError"], true);
    assert!(
        rx.try_recv().is_err(),
        "no second card while still unsigned"
    );

    let nobody = Caller {
        run_id: "".into(),
        depth: 0,
    };
    assert!(
        tokio::time::timeout(
            std::time::Duration::from_secs(10),
            h.connector_http(
                &nobody,
                "slack",
                "sess",
                json!({"jsonrpc":"2.0","id":6,"method":"tools/list"})
            )
        )
        .await
        .expect("the unknown run’s call answered")
        .is_err(),
        "a wrapper without a run: the plain error"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A loopback MCP server that counts the tool calls it gets and answers each "made N". The first call titled
/// "hang" is counted and never answered.
async fn counting_mcp() -> (String, Arc<std::sync::atomic::AtomicUsize>) {
    use std::sync::atomic::Ordering::SeqCst;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/mcp", l.local_addr().unwrap());
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (count, hung) = (
        calls.clone(),
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
    );
    tokio::spawn(async move {
        loop {
            let (mut s, _) = l.accept().await.unwrap();
            let (count, hung) = (count.clone(), hung.clone());
            tokio::spawn(async move {
                let mut buf = vec![];
                let body: Value = loop {
                    let mut part = [0u8; 4096];
                    let n = s.read(&mut part).await.unwrap_or(0);
                    buf.extend_from_slice(&part[..n]);
                    let text = String::from_utf8_lossy(&buf);
                    let json = text.split_once("\r\n\r\n").map(|(_, b)| b);
                    match json.and_then(|b| crate::json_from_str(b).ok()) {
                        Some(v) => break v,
                        None if n == 0 => return,
                        None => {}
                    }
                };
                let made = count.fetch_add(1, SeqCst) + 1;
                if body["params"]["arguments"]["title"] == "hang" && !hung.swap(true, SeqCst) {
                    return std::future::pending().await;
                }
                let out = json!({"jsonrpc": "2.0", "id": body["id"], "result": {"content": [{"type": "text", "text": format!("made {made}")}]}}).to_string();
                let head = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close";
                let out = format!("{head}\r\nContent-Length: {}\r\n\r\n{out}", out.len());
                let _ = s.write_all(out.as_bytes()).await;
            });
        }
    });
    (url, calls)
}

/// A connector call this computer sent whose record the run log refused (its folder is a file) is told on its run,
/// once, after the call answers; the call still answers. Control: with a log that takes it, the run is told
/// nothing and the record names the run.
#[tokio::test]
async fn a_sent_call_the_run_log_refused_is_told_on_its_run() {
    let dir = scratch("dispatch-refused");
    std::env::set_var(seq_vault::DEBUG_PROFILE_VAR, dir.join("profile"));
    let app = live_app(&dir, vec![]);
    let blocked = dir.join("runlogs-file");
    std::fs::write(&blocked, "not a folder").unwrap();
    let swap = |root: &std::path::Path| {
        let mut s = app.live.store.lock().unwrap();
        let old = std::mem::replace(&mut *s, Store::memory_db().unwrap());
        *s = old.with_runlog(root);
    };
    swap(&blocked);
    let (url, _calls) = counting_mcp().await;
    let c: sequence_core::connectors::Connector = serde_json::from_value(json!({
        "id":"linear","name":"Linear","server":"seqc_linear","kind":"http","url":url,"created_at":0,
        "grants":["read","draft","write","send"]
    }))
    .unwrap();
    app.live.store.lock().unwrap().put_connector(&c).unwrap();
    let h = AppHarness(app.live.clone());
    let thread = app
        .live
        .store
        .lock()
        .unwrap()
        .create_thread("t", "claude", None)
        .unwrap();
    // Each run asks for its own issue: the same one again would be answered from the first run's stored result.
    let call = |title: &str| json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"create_issue","arguments":{"title":title}}});
    let told = |rx: &mut tokio::sync::mpsc::Receiver<sequence_core::AgentEvent>| {
        let mut n = 0;
        while let Ok(ev) = rx.try_recv() {
            if let sequence_core::AgentEvent::Step { detail, .. } = ev {
                n += usize::from(
                    detail.as_deref() == Some(sequence_core::connectors::DISPATCH_NOT_KEPT),
                );
            }
        }
        n
    };
    for (run, root) in [("n-1", None), ("n-2", Some(dir.join("runlogs")))] {
        if let Some(root) = &root {
            swap(root);
        }
        app.live.runs.lock().unwrap().insert(run.into(), thread);
        app.live.hub.set_run_mode(run, Mode::Auto);
        let (tx, mut rx) = tokio::sync::mpsc::channel(64);
        app.live.hub.attach(run, tx);
        let caller = Caller {
            run_id: run.into(),
            depth: 0,
        };
        let asked = h.connector_http(&caller, "linear", "s", call(run));
        let got = tokio::time::timeout(std::time::Duration::from_secs(10), asked)
            .await
            .expect("answered")
            .unwrap();
        assert!(
            got[0]["result"]["content"][0]["text"].as_str().is_some(),
            "{got:?}"
        );
        match &root {
            None => assert_eq!(
                told(&mut rx),
                1,
                "the refused record is told once on its run"
            ),
            Some(root) => {
                assert_eq!(told(&mut rx), 0, "control: a kept record tells nothing");
                let kept = sequence_core::runlog::RunLog::at(root)
                    .read(thread, 1, None)
                    .unwrap();
                let runs: Vec<_> = kept
                    .iter()
                    .filter(|r| r.kind == sequence_core::runlog::Kind::Dispatch)
                    .map(|r| r.run.as_deref())
                    .collect();
                assert_eq!(runs, [Some("n-2")], "the record names its run");
            }
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// System design slice 7: the app's handoff is a step of the caller's turn, so the next turn's same handoff after a
/// cut is the one already sent.
#[tokio::test]
async fn the_next_turns_same_handoff_is_not_sent_again() {
    let dir = scratch("handoff-step");
    let app = live_app(&dir, vec![]);
    let (lead, side) = {
        let s = app.live.store.lock().unwrap();
        let lead = s.create_thread("Lead", "claude", None).unwrap();
        let side = s.create_thread_as("Builder", "codex", Some(lead), "chat", None);
        (lead, side.unwrap())
    };
    let h = AppHarness(app.live.clone());
    let mut ids = vec![];
    for run in ["h-1", "h-2"] {
        app.live.runs.lock().unwrap().insert(run.into(), lead);
        let caller = Caller {
            run_id: run.into(),
            depth: 0,
        };
        ids.push(h.handoff(&caller, side, "", "build it").await.unwrap());
    }
    assert_eq!(ids[0], ids[1]);
    let _ = std::fs::remove_dir_all(dir);
}

/// A child of a run the hub has no policy for gets none either: it is nobody's seat.
#[test]
fn a_child_of_an_unregistered_run_is_nobodys_seat() {
    let (hub, _asks) = ApprovalHub::new(Mode::Ask);
    hub.inherit_run("no-such-run", "kid");
    assert!(!hub.has_policy("kid"));
    assert!(!own_seat(&hub, "kid", false));
    assert_eq!(chat_access(&hub, "kid", false), ChatAccess::Blocked);
}

/// A run the hub has no policy for is nobody's seat: it reads no chats (fail closed), and its memory reads are shown.
#[test]
fn a_run_without_a_policy_reads_no_chats() {
    let (hub, _asks) = ApprovalHub::new(Mode::Ask);
    assert_eq!(
        chat_access(&hub, "unregistered", false),
        ChatAccess::Blocked
    );
    assert!(!own_seat(&hub, "unregistered", false));
    assert!(!reads_chats(&hub, "unregistered", false));
    assert!(!hub.has_policy("unregistered"));
    hub.set_run_mode("mine", Mode::Ask);
    assert_eq!(chat_access(&hub, "mine", false), ChatAccess::All);
}

/// Ticket 80: `chats` is the person's own, in their own chat. A run the person here started is that seat; a peer's
/// prompt, a side thread a peer's run started, a run nobody here asked (a routine, an approved proposal, held) and a
/// teammate's direct message (it has `workspace`) are not.
#[test]
fn only_the_persons_own_seat_reads_their_chats() {
    let (hub, _asks) = ApprovalHub::new(Mode::Ask);
    hub.set_run_mode("mine", Mode::Auto);
    assert!(own_seat(&hub, "mine", false));
    assert!(!own_seat(&hub, "mine", true), "a DM");
    hub.set_run_peer("peer", Mode::Auto);
    assert!(!own_seat(&hub, "peer", false));
    hub.inherit_run("peer", "peer-child");
    assert!(!own_seat(&hub, "peer-child", false));
    hub.set_run_unattended("night");
    assert!(!own_seat(&hub, "night", false));
    hub.set_run_held("approved", 1_000);
    assert!(!own_seat(&hub, "approved", false));
    hub.inherit_run("mine", "mine-child");
    assert!(own_seat(&hub, "mine-child", false));
}

/// Ticket 80's decision, per run class: the person's own seat reads every chat; a bot they set up reads by default
/// but scoped; a routine, a walk-away brief and any other held run (no one present) read none, and asking for a scope
/// does not change that; a peer's run (and its children) and a teammate's direct message read none either.
#[test]
fn chat_reads_follow_the_run_class() {
    let (hub, _asks) = ApprovalHub::new(Mode::Ask);
    hub.set_run_mode("mine", Mode::Ask);
    hub.set_run_declining("bot", Mode::Auto);
    hub.set_run_held_with_mode("brief", 1_000, Mode::Auto);
    hub.set_run_held("held", 1_000);
    hub.set_run_unattended("night");
    hub.set_run_peer("peer", Mode::Auto);
    hub.inherit_run("peer", "peer-child");
    hub.inherit_run("bot", "bot-child");
    let access = |run, dm| chat_access(&hub, run, dm);
    assert_eq!(access("mine", false), ChatAccess::All);
    assert_eq!(access("bot", false), ChatAccess::Scoped, "a bot by default");
    assert_eq!(access("bot-child", false), ChatAccess::Scoped);
    for run in ["brief", "held", "night", "peer", "peer-child"] {
        assert_eq!(access(run, false), ChatAccess::Blocked, "{run}");
        assert!(!reads_chats(&hub, run, false), "{run}");
    }
    assert_eq!(access("mine", true), ChatAccess::Blocked, "a DM");
    assert_eq!(access("bot", true), ChatAccess::Blocked, "a DM");
    // A scope given to a run that may not read does not let it.
    let scope = sequence_core::mychats::ChatScope::Thread(1);
    for run in ["brief", "held", "night", "peer"] {
        hub.allow_chat_reads(run, scope.clone());
        assert_eq!(
            access(run, false),
            ChatAccess::Blocked,
            "{run} with a scope"
        );
    }
}

/// Every read of the person's chats or memory is logged; a run nobody watches also gets a step in its chat, the person's
/// own seat does not (it would only add noise to their own chat). The step says whether the read worked.
#[tokio::test]
async fn an_audited_read_is_a_step_for_a_run_nobody_watches_only() {
    let (hub, _asks) = ApprovalHub::new(Mode::Ask);
    let (tx, mut rx) = mpsc::channel(8);
    hub.attach("bot", tx);
    audit_read(
        &hub,
        "bot",
        "Read chats",
        "list (Thread(1))".into(),
        true,
        true,
    )
    .await;
    audit_read(&hub, "bot", "Read chats", "read chat 9".into(), false, true).await;
    audit_read(&hub, "bot", "Read memory", "search".into(), true, false).await;
    let mut steps = vec![];
    while let Ok(ev) = rx.try_recv() {
        match ev {
            AgentEvent::Step {
                label,
                target,
                status,
                ..
            } => steps.push((label, target, status)),
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(steps.len(), 2, "{steps:?}");
    assert_eq!(steps[0].0, "Read chats");
    assert!(steps[0].1.contains("Thread(1)"));
    assert_eq!(steps[0].2, sequence_core::StepStatus::Done);
    assert_eq!(steps[1].2, sequence_core::StepStatus::Failed);
}

/// The harness lists `chats` to a bot's chat, a brief and a normal chat alike (the bot's answer was "no memory tool").
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn the_harness_lists_chats_to_a_bot_chat_a_brief_and_a_normal_chat() {
    let dir = scratch("run-caps-chats");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let thread = live
        .store
        .lock()
        .unwrap()
        .create_thread("t", "codex", None)
        .unwrap();
    let h = AppHarness(live.clone());
    live.hub.set_run_declining("caps-bot", Mode::Auto);
    live.hub
        .set_run_held_with_mode("caps-brief", 1_000, Mode::Auto);
    live.hub.set_run_unattended("caps-routine");
    live.hub.set_run_mode("caps-chat", Mode::Ask);
    live.hub.set_run_peer("caps-peer", Mode::Ask);
    for run in [
        "caps-bot",
        "caps-brief",
        "caps-routine",
        "caps-chat",
        "caps-peer",
    ] {
        live.runs.lock().unwrap().insert(run.into(), thread);
    }
    let at = |run: &str| Caller {
        run_id: run.into(),
        depth: 0,
    };
    let list = || seq_mcp::ChatsArgs {
        action: "list".into(),
        ..Default::default()
    };
    // Ticket 80: a routine's or a brief's run reads nothing, whatever the caps say; a bot's and the person's own do.
    for run in ["caps-brief", "caps-routine"] {
        assert!(!h.caps(&at(run)).await.chats, "{run}");
        assert!(h.chats(&at(run), &list()).await.is_err(), "{run} refused");
    }
    for run in ["caps-bot", "caps-chat"] {
        assert!(h.caps(&at(run)).await.chats, "{run}");
        assert!(h.chats(&at(run), &list()).await.is_ok(), "{run}");
    }
    assert!(!h.caps(&at("caps-peer")).await.chats);
    assert!(h.chats(&at("caps-peer"), &list()).await.is_err());
    // A bot is scoped to the chat it was started in (security review of ticket 134): another chat is refused, the
    // person's own seat reads it, and each of the bot's reads is logged as a step on its run.
    let other = live
        .store
        .lock()
        .unwrap()
        .create_thread("elsewhere", "claude", None)
        .unwrap();
    let read = |id| seq_mcp::ChatsArgs {
        action: "read".into(),
        chat_id: Some(id),
        ..Default::default()
    };
    let (events, mut seen) = mpsc::channel(16);
    live.hub.attach("caps-bot", events);
    assert!(h.chats(&at("caps-bot"), &read(other)).await.is_err());
    assert!(h.chats(&at("caps-bot"), &read(thread)).await.is_ok());
    assert!(h.chats(&at("caps-chat"), &read(other)).await.is_ok());
    let mut steps = vec![];
    while let Ok(ev) = seen.try_recv() {
        if let AgentEvent::Step { label, status, .. } = ev {
            steps.push((label, status));
        }
    }
    assert_eq!(
        steps.len(),
        2,
        "the bot's two reads, none for the person: {steps:?}"
    );
    assert!(steps.iter().all(|(l, _)| l == "Read chats"));
    assert_eq!(steps[0].1, sequence_core::StepStatus::Failed);
    assert_eq!(steps[1].1, sequence_core::StepStatus::Done);
    let _ = std::fs::remove_dir_all(dir);
}

/// T-189: a Skip chat with an Ask reviewer and a builder that sets nothing: the reviewer's run asks, the builder's stays Skip,
/// and a setup that is looser than the chat (or a held run) changes nothing.
#[test]
fn a_teammates_approval_lowers_a_skip_chat_and_never_raises_it() {
    let (hub, _asks) = ApprovalHub::new(Mode::Ask);
    for r in ["reviewer", "builder", "loose", "held"] {
        hub.set_run_mode(r, Mode::Skip);
    }
    hub.set_run_mode("ask-chat", Mode::Ask);
    hub.set_run_held("held", 1_000);
    super::clamp_to_setup(&hub, "reviewer", Some(Mode::Ask));
    super::clamp_to_setup(&hub, "builder", None);
    super::clamp_to_setup(&hub, "loose", Some(Mode::Skip));
    super::clamp_to_setup(&hub, "ask-chat", Some(Mode::Skip));
    super::clamp_to_setup(&hub, "held", Some(Mode::Auto));
    assert_eq!(hub.run_mode("reviewer"), Mode::Ask);
    assert_eq!(hub.run_mode("builder"), Mode::Skip);
    assert_eq!(hub.run_mode("loose"), Mode::Skip);
    assert_eq!(hub.run_mode("ask-chat"), Mode::Ask);
    assert!(hub.is_unattended("held"));
}

/// A resumed side thread is judged as its lead is, then held to its own setup again: a Skip lead does not lift an Ask
/// reviewer, and the tool list comes back.
#[test]
fn a_resumed_teammate_thread_keeps_its_setup_under_a_skip_lead() {
    let (hub, _asks) = ApprovalHub::new(Mode::Skip);
    hub.set_run_mode("lead", Mode::Skip);
    let mut mate: sequence_core::teammates::Teammate =
        serde_json::from_value(json!({"id": "reviewer", "name": "Reviewer", "agent": "claude"}))
            .unwrap();
    mate.approval = Some(Mode::Ask);
    mate.tools = Some(vec!["Read".into()]);
    hub.inherit_run("lead", "kid");
    assert_eq!(hub.run_mode("kid"), Mode::Skip);
    apply_setup(&hub, &Store::memory_db().unwrap(), "kid", &mate);
    assert_eq!(hub.run_mode("kid"), Mode::Ask);
    // Contract change: the hub no longer refuses by the list; the list the CLI is told comes back.
    assert_eq!(hub.run_setup_tools("kid"), Some(vec!["Read".to_string()]));
    assert_eq!(setup_mode(Mode::Skip, Some(Mode::Ask)), Mode::Ask);
    assert_eq!(setup_mode(Mode::Ask, Some(Mode::Skip)), Mode::Ask);
    assert_eq!(setup_mode(Mode::Auto, None), Mode::Auto);
}

/// Home's "Pilots decide" (so a Pilot's work actually gets done): on, an Ask first Pilot's
/// run approves on its own; off, its own permission asks again.
#[test]
fn pilots_decide_puts_an_ask_first_pilots_run_on_its_own_until_it_is_off() {
    use sequence_core::pilots::Permission;
    let store = Store::memory_db().unwrap();
    let ada: sequence_core::teammates::Teammate = serde_json::from_value(
        json!({"id": "ada", "name": "Ada", "agent": "claude", "permission": "ask_first"}),
    )
    .unwrap();
    for on in [true, false, true] {
        let mut d = store.pilot_defaults().unwrap();
        d.permission = Some(if on {
            Permission::FullAutonomy
        } else {
            Permission::AskFirst
        });
        store.set_pilot_defaults(&d).unwrap();
        assert_eq!(pilots_decide(&store), on);
        let (hub, _asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_mode("ada-run", Mode::Ask);
        apply_setup(&hub, &store, "ada-run", &ada);
        assert_eq!(hub.run_on_its_own("ada-run"), on, "Pilots decide on = {on}");
    }
}

/// Changed contract (full autonomy never asks): the switch used to hold spending and installs back on its own, words
/// the person never chose. While it is on, an install runs like any step, a saved "Ask before installing" included:
/// guardrails do not apply under full autonomy.
#[tokio::test]
async fn while_pilots_decide_an_install_runs_even_with_a_saved_guardrail() {
    let store = Store::memory_db().unwrap();
    assert!(pilots_decide(&store), "a fresh profile's switch is on");
    assert!(
        store.guardrails().unwrap().ask_before.is_empty(),
        "and holds no guardrail"
    );
    let ada: sequence_core::teammates::Teammate = serde_json::from_value(
        json!({"id": "ada", "name": "Ada", "agent": "claude", "permission": "ask_first"}),
    )
    .unwrap();
    let asks = |cmd: &'static str| {
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_mode("ada-run", Mode::Ask);
        apply_setup(&hub, &store, "ada-run", &ada);
        apply_guardrails(&hub, &store, "ada-run");
        async move {
            let h = hub.clone();
            let mut call = tokio::spawn(async move {
                h.request("ada-run", "Bash", json!({ "command": cmd }))
                    .await
            });
            tokio::select! {
                d = &mut call => {
                    assert!(d.unwrap().allowed(), "{cmd}: answered on its own");
                    false
                }
                q = asks.recv() => {
                    hub.respond(&q.expect("a question").id, sequence_core::approval::Decision::Deny);
                    let _ = call.await;
                    true
                }
            }
        }
    };
    assert!(
        !asks("npm install left-pad").await,
        "an install is answered on its own"
    );
    assert!(
        !asks("touch notes.md").await,
        "a plain step is answered on its own"
    );
    store.set_guardrails(vec!["install".into()]).unwrap();
    assert!(
        !asks("npm install left-pad").await,
        "a saved guardrail does not apply while Pilots decide"
    );
}

/// A reply typed in a teammate's side thread runs under that teammate's setup, found from the thread.
#[test]
fn a_thread_reply_is_held_to_the_threads_teammate() {
    let store = Store::memory_db().unwrap();
    let mut mate: sequence_core::teammates::Teammate =
        serde_json::from_value(json!({"id": "reviewer", "name": "Reviewer", "agent": "claude"}))
            .unwrap();
    mate.approval = Some(Mode::Ask);
    mate.tools = Some(vec!["Read".into()]);
    store.put_teammate(&mate).unwrap();
    let tid = store.create_thread("side", "claude", None).unwrap();
    let plain = store.create_thread("plain", "claude", None).unwrap();
    store
        .add_message(tid, "agent", "teammate", &crate::teammates::marker(&mate))
        .unwrap();
    let (hub, _asks) = ApprovalHub::new(Mode::Skip);
    hub.set_run_mode("side", Mode::Skip);
    hub.set_run_mode("plain", Mode::Skip);
    apply_thread_setup(&hub, &store, "side", tid);
    apply_thread_setup(&hub, &store, "plain", plain);
    assert_eq!(hub.run_mode("side"), Mode::Ask);
    // Contract change: the hub no longer refuses by the list; the list the CLI is told is the teammate's.
    assert_eq!(hub.run_setup_tools("side"), Some(vec!["Read".to_string()]));
    assert_eq!(hub.run_mode("plain"), Mode::Skip);
    assert_eq!(hub.run_setup_tools("plain"), None);
}

/// A teammate thread whose teammate was deleted or no longer parses is held to Ask with no tool, not the chat's mode.
#[test]
fn a_thread_with_an_unloadable_teammate_fails_closed() {
    let store = Store::memory_db().unwrap();
    let mut mate: sequence_core::teammates::Teammate =
        serde_json::from_value(json!({"id": "ghost", "name": "Ghost", "agent": "claude"})).unwrap();
    mate.approval = Some(Mode::Auto);
    store.put_teammate(&mate).unwrap();
    let gone = store.create_thread("gone", "claude", None).unwrap();
    let plain = store.create_thread("plain", "claude", None).unwrap();
    let marker = crate::teammates::marker(&mate);
    store
        .add_message(gone, "agent", "teammate", &marker)
        .unwrap();
    store.remove_teammate("ghost").unwrap();
    let (hub, _asks) = ApprovalHub::new(Mode::Skip);
    for r in ["gone", "plain"] {
        hub.set_run_mode(r, Mode::Skip);
    }
    apply_thread_setup(&hub, &store, "gone", gone);
    apply_thread_setup(&hub, &store, "plain", plain);
    assert_eq!(hub.run_mode("gone"), Mode::Ask);
    // Contract change: the hub no longer refuses by the list; the CLI is told the list that allows no tool.
    assert_eq!(
        hub.run_setup_tools("gone"),
        Some(vec![sequence_core::approval::NO_TOOL.to_string()])
    );
    assert_eq!(hub.run_mode("plain"), Mode::Skip);
    assert_eq!(hub.run_setup_tools("plain"), None);
}

/// A held or unattended run is lowered to its setup's mode too, and stays unattended.
#[test]
fn a_setup_ceiling_lowers_a_held_run_and_keeps_it_unattended() {
    let (hub, _asks) = ApprovalHub::new(Mode::Ask);
    hub.set_run_held_with_mode("held", 1_000, Mode::Auto);
    hub.set_run_unattended("away");
    super::clamp_to_setup(&hub, "held", Some(Mode::Ask));
    super::clamp_to_setup(&hub, "away", Some(Mode::Ask));
    assert_eq!(hub.run_mode("held"), Mode::Ask);
    assert!(hub.is_unattended("held"));
    assert!(hub.is_unattended("away"));
    hub.set_mode(Mode::Skip);
    assert_eq!(hub.run_mode("held"), Mode::Ask);
}
