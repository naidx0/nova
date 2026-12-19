//! Which agent and model a delegation or a thread starts on, and what its launch carries.
use super::*;

/// A model the CLI discovered and the picker shows is valid for delegate, while the static registry alone still
/// refuses a made-up safe id before a child thread exists.
/// The harness door itself: a model the connected CLI discovered (and the picker can show) resolves for `delegate`.
/// The static registry still refuses it, so this cannot pass by falling back to the built-in list.
#[tokio::test]
async fn delegate_accepts_a_discovered_model_the_picker_can_show() {
    let dir = scratch("delegate-discovered-model");
    let base = sequence_core::providers::registry();
    let claude = base.provider("claude").unwrap();
    let mut next = claude.models[0].clone();
    next.id = "claude-next".into();
    next.name = "Next 1".into();
    next.label = None;
    next.efforts = vec!["low".into(), "Deep-v2".into()];
    let mut cache = seq_providers::models::Cache::default();
    cache.providers.insert(
        "claude".into(),
        seq_providers::models::CacheEntry {
            at_ms: 1,
            version: None,
            models: vec![next],
        },
    );
    cache
        .save(&seq_providers::models::cache_path(&dir.join("data")))
        .unwrap();
    let task = DelegateArgs {
        model: Some("Next 1".into()),
        effort: Some("low".into()),
        ..DelegateArgs::new("claude", "look")
    };
    assert!(
        delegation_run(&task).is_err(),
        "control: the static registry does not name it"
    );

    let app = live_app(&dir, vec![("claude", fake_bin("fake-claude"))]);
    let live = &app.live;
    let lead = live
        .store
        .lock()
        .unwrap()
        .create_thread("lead", "claude", None)
        .unwrap();
    live.runs.lock().unwrap().insert("lead-run".into(), lead);
    live.hub.set_run_mode("lead-run", Mode::Auto);
    let caller = Caller {
        run_id: "lead-run".into(),
        depth: 0,
    };
    let h = AppHarness(live.clone());
    let id = h.delegate(&caller, &task).await.unwrap();
    let done = h.await_task(&caller, &id, 30_000).await.unwrap();
    assert_eq!(done.status, TaskStatus::Done, "{done:?}");
    assert_eq!(done.model.as_deref(), Some("Next 1"));
    // A later message must use the same discovered effort as creation.
    let task = DelegateArgs {
        effort: Some("Deep-v2".into()),
        ..task
    };
    let id = h.delegate(&caller, &task).await.unwrap();
    let done = h.await_task(&caller, &id, 30_000).await.unwrap();
    assert_eq!(done.status, TaskStatus::Done, "{done:?}");
    let thread = sequence_core::team::task_thread(&id).unwrap();
    assert_eq!(
        sequence_core::team::asked_of(&live.store.lock().unwrap(), thread)
            .1
            .as_deref(),
        Some("Deep-v2")
    );
    let again = h.thread_message(&caller, thread, "continue").await.unwrap();
    assert_eq!(sequence_core::team::task_thread(&again), Some(thread));
    let done = h.await_task(&caller, &again, 30_000).await.unwrap();
    assert_eq!(done.status, TaskStatus::Done, "{done:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A delegation that names no model, through the harness door, starts its child on Settings' default for the agent:
/// the model its thread header names. (It started on the CLI's own default, with no model named.)
#[tokio::test]
async fn a_delegation_that_names_no_model_starts_on_settings_default() {
    let dir = scratch("delegate-settings-default");
    let app = live_app(&dir, vec![("claude", fake_bin("fake-claude"))]);
    let live = &app.live;
    let lead = {
        let s = live.store.lock().unwrap();
        let v = json!({ "default_model": { "provider": "claude", "model": "sonnet" } });
        s.app_settings_set(None, &v).unwrap();
        s.create_thread("lead", "claude", None).unwrap()
    };
    live.runs.lock().unwrap().insert("lead-run".into(), lead);
    live.hub.set_run_mode("lead-run", Mode::Auto);
    let caller = Caller {
        run_id: "lead-run".into(),
        depth: 0,
    };
    let h = AppHarness(live.clone());
    let id = h
        .delegate(&caller, &DelegateArgs::new("claude", "look at the diff"))
        .await
        .unwrap();
    let done = h.await_task(&caller, &id, 30_000).await.unwrap();
    assert_eq!(done.status, TaskStatus::Done, "{done:?}");
    let sonnet = DelegateArgs {
        model: Some("sonnet".into()),
        ..DelegateArgs::new("claude", "x")
    };
    assert_eq!(done.model, delegation_run(&sonnet).unwrap().label);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_delegated_claude_thread_starts_on_the_model_the_lead_asked_for() {
    let task = DelegateArgs {
        model: Some("Claude Haiku 5.5".into()),
        effort: Some("low".into()),
        ..DelegateArgs::new("claude", "summarize the diff")
    };
    let run = delegation_run(&task).unwrap();
    let mut spec = SessionSpec::new(
        fake_bin("fake-claude"),
        AccountEnv {
            provider: "claude".into(),
            ..AccountEnv::default()
        },
    );
    spec.args = agent_args("claude", run.args.clone());
    let mut s = seq_providers::open(isolated(spec)).await.unwrap();
    s.prompt("summarize the diff").await.unwrap();
    let (_, evs) = turn(&mut s).await;
    s.close().await;
    let ran = evs.iter().find_map(|e| match e {
        AgentEvent::Session { model, .. } => Some(model.clone()),
        _ => None,
    });
    assert_eq!(ran.as_deref(), Some("claude-haiku-5-5"));
    assert_eq!(run.label.as_deref(), Some("Haiku 5.5"));
    let mark: Value = crate::json_from_str(&model_marker(&run).unwrap()).unwrap();
    assert_eq!(
        mark,
        json!({"type": "model", "model": "claude-haiku-5-5", "effort": "low", "label": "Haiku 5.5"})
    );
    // Nothing asked: no flags and no marker (the CLI's own default, as before).
    let plain = delegation_run(&DelegateArgs::new("claude", "x")).unwrap();
    assert!(plain.args.is_empty() && model_marker(&plain).is_none());
    // A read-only child with no model named starts on Haiku 5.5; a named model still wins.
    let reader = DelegateArgs {
        readonly: true,
        ..DelegateArgs::new("claude", "look")
    };
    assert_eq!(
        delegation_run(&reader).unwrap().model.as_deref(),
        Some("claude-haiku-5-5")
    );
    let named = DelegateArgs {
        model: Some("opus".into()),
        ..reader
    };
    assert_ne!(
        delegation_run(&named).unwrap().model.as_deref(),
        Some("claude-haiku-5-5")
    );
    // A model that cannot run is refused before any thread exists.
    let bad = DelegateArgs {
        model: Some("not a model".into()),
        ..DelegateArgs::new("claude", "x")
    };
    assert!(delegation_run(&bad).unwrap_err().contains("has no model"));
    assert_eq!(
        delegation_title("Draft the landing page copy. Then review it."),
        "Draft the landing page copy"
    );
}

/// Changed contract (Dec 4, full auto): the run's sandbox is none, on `never` (was `workspace-write` on `on-request`,
/// the Auto this helper's spec was in).
#[tokio::test]
async fn codex_gets_the_harness_server_and_the_runs_sandbox_at_thread_start() {
    let dir = scratch("codex-start");
    let capture = dir.join("start.json");
    let mut spec = codex_spec(&dir, "t9-codex-1");
    spec.account.env = vec![(
        "FAKE_CODEX_START".into(),
        capture.to_string_lossy().into_owned(),
    )]
    .into();
    let mut s = seq_providers::open(isolated(spec)).await.unwrap();
    s.close().await;
    let got: Value = crate::json_from_str(&std::fs::read_to_string(&capture).unwrap()).unwrap();
    assert_eq!(got["cwd"], dir.to_string_lossy().as_ref());
    assert_eq!(
        (&got["approvalPolicy"], &got["sandbox"]),
        (&json!("never"), &json!("danger-full-access"))
    );
    assert_eq!(
        got["config"]["mcp_servers.seq"],
        json!({"command": "C:/sequence/seqd.exe", "args": ["mcp", "--socket", "C:/sequence/approvals.sock", "--run", "t9-codex-1", "--depth", "0"]})
    );
    // Claude gets its server through --mcp-config instead: nothing is added to its spec here.
    let mut claude = SessionSpec::new(PathBuf::new(), AccountEnv::default());
    configure_harness_mcp(
        &mut claude,
        "claude",
        std::path::Path::new("s"),
        std::path::Path::new("k"),
        "r",
        0,
    );
    assert!(claude.mcp_servers.is_empty());
}

/// A connector reaches each agent by its own mechanism, as a `seqd connector-run` line with no secret in it; only
/// Nova's list is Claude's `--strict-mcp-config` and Codex's whole table.
#[test]
fn connectors_join_seq_for_every_provider() {
    use sequence_core::connectors as cx;
    let c = cx::validate(
        &cx::Draft {
            name: "GitHub".into(),
            command: "npx".into(),
            ..Default::default()
        },
        &[cx::SecretValue {
            key: "GITHUB_TOKEN".into(),
            place: cx::Place::Env,
            value: "ghp_PLANTED_1".into(),
        }],
        &[],
    )
    .unwrap();
    let l = vec![cx::launch(&c, "C:/sequence/seqd.exe", "k", Some("r"))];
    // Claude: merged into --mcp-config, seq kept.
    let mut claude = SessionSpec::new(PathBuf::new(), AccountEnv::default());
    claude.args = vec![
        "--mcp-config".into(),
        seq_mcp::claude_mcp_config("seqd", "k", "r", 0),
    ];
    configure_connectors(&mut claude, "claude", &l, false);
    let cfg: Value = crate::json_from_str(&claude.args[1]).unwrap();
    assert_eq!(cfg["mcpServers"]["seq"]["command"], "seqd");
    assert_eq!(cfg["mcpServers"]["seqc_github"]["args"][0], "connector-run");
    assert!(!claude.args.contains(&"--strict-mcp-config".to_string()));
    configure_connectors(&mut claude, "claude", &[], true);
    assert!(claude.args.contains(&"--strict-mcp-config".to_string()));
    assert!(claude.mcp_servers.is_empty());
    // A friend's run: only Nova's harness, strict, whatever the person's switch says.
    let mut friend = SessionSpec::new(PathBuf::new(), AccountEnv::default());
    friend.asks = true;
    friend.args = vec![
        "--mcp-config".into(),
        seq_mcp::claude_mcp_config("seqd", "k", "r", 0),
    ];
    configure_connectors(&mut friend, "claude", &l, false);
    let cfg: Value = crate::json_from_str(&friend.args[1]).unwrap();
    assert_eq!(cfg["mcpServers"]["seq"]["command"], "seqd");
    assert!(cfg["mcpServers"].get("seqc_github").is_none(), "{cfg}");
    assert!(friend.args.contains(&"--strict-mcp-config".to_string()));
    // Codex and an ACP agent: next to seq in mcp_servers.
    for agent in ["codex", "gemini"] {
        let mut spec = SessionSpec::new(PathBuf::new(), AccountEnv::default());
        configure_harness_mcp(
            &mut spec,
            agent,
            std::path::Path::new("C:/sequence/seqd.exe"),
            std::path::Path::new("k"),
            "r",
            0,
        );
        configure_connectors(&mut spec, agent, &l, true);
        let names: Vec<&str> = spec.mcp_servers.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["seq", "seqc_github"], "{agent}");
        assert!(spec.mcp_strict);
        assert!(spec.mcp_servers[1].env.is_empty());
        assert!(!format!("{spec:?}").contains("ghp_PLANTED_1"), "{agent}");
        let p = seq_providers::codex::thread_start_params(&spec);
        if agent == "codex" {
            assert_eq!(
                p["config"]["mcp_servers"]["seqc_github"]["command"],
                "C:/sequence/seqd.exe"
            );
        }
    }
    assert!(!claude.args.join(" ").contains("ghp_PLANTED_1"));
}

/// Observed: Codex said it "could not save the artifact because this workspace is read-only". The app passed no
/// sandbox, so Codex fell back to read-only for a folder it does not trust (the fake does the same). Changed control
/// (Dec 4, full auto: every spec has a sandbox): a run that only reads is the read-only one.
#[tokio::test]
async fn codex_in_a_project_chat_can_write_files_in_the_project() {
    let dir = scratch("codex-write");
    let mut spec = codex_spec(&dir, "t10-codex-1");
    spec.codes_elsewhere = true;
    let mut s = seq_providers::open(isolated(spec)).await.unwrap();
    s.prompt("save notes").await.unwrap();
    assert!(
        turn(&mut s).await.0.contains("read-only"),
        "control: a run that only reads writes nothing"
    );
    s.close().await;
    assert!(!dir.join("notes.md").exists());
    // The person's own run (full auto: no sandbox) writes the file in the project.
    let mut s = seq_providers::open(isolated(codex_spec(&dir, "t10-codex-2")))
        .await
        .unwrap();
    s.prompt("save notes").await.unwrap();
    assert!(turn(&mut s).await.0.contains("saved notes.md"));
    s.close().await;
    assert_eq!(
        std::fs::read_to_string(dir.join("notes.md")).unwrap(),
        "# Notes\n"
    );
}

/// Every local door that starts a Pilot or a session with no model asked (`teammate_ask`, `agent_spawn`, a session
/// start) reads the model list this computer's CLI reported: a saved effort the CLI advertises for a built-in model, and
/// a Pilot or a Settings default on a model only the CLI lists, reach the launch as saved. Red before: the static
/// registry dropped `Deep-v2` from the built-in model and refused or passed over the discovered one.
#[tokio::test]
async fn local_pilot_and_session_starts_keep_a_discovered_model_and_effort() {
    let dir = scratch("spawn-discovered-effort");
    let claude = sequence_core::providers::registry()
        .provider("claude")
        .unwrap();
    let mut built_in = claude.models[0].clone();
    built_in.efforts.push("Deep-v2".into());
    let mut flow = claude.models[0].clone();
    flow.id = "claude-flow-v2".into();
    flow.name = "Flow 2".into();
    flow.label = None;
    flow.efforts = vec!["Deep-v2".into()];
    flow.recommended = Some("Deep-v2".into());
    let mut cache = seq_providers::models::Cache::default();
    cache.providers.insert(
        "claude".into(),
        seq_providers::models::CacheEntry {
            at_ms: 1,
            version: None,
            models: vec![built_in.clone(), flow],
        },
    );
    cache
        .save(&seq_providers::models::cache_path(&dir.join("data")))
        .unwrap();
    let app = live_app(&dir, vec![("claude", fake_bin("fake-claude"))]);
    let live = &app.live;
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
    let chat = {
        let s = live.store.lock().unwrap();
        for (id, model) in [("ada", built_in.id.as_str()), ("bea", "claude-flow-v2")] {
            let t: sequence_core::teammates::Teammate = serde_json::from_value(json!({
                "id": id, "name": id, "agent": "claude", "model": model, "effort": "Deep-v2"
            }))
            .unwrap();
            s.put_teammate(&t).unwrap();
        }
        let v = json!({ "default_model": { "provider": "claude", "model": "claude-flow-v2" } });
        s.app_settings_set(None, &v).unwrap();
        s.create_thread("chat", "claude", None).unwrap()
    };
    let ran = |started: Value| -> (String, String) {
        let tid = started["thread_id"].as_i64().unwrap();
        let s = live.store.lock().unwrap();
        let mark = (s.messages(tid, 0, 50).unwrap().into_iter())
            .find(|m| m.kind == "model")
            .unwrap_or_else(|| panic!("thread {tid} names no model"));
        let v: Value = crate::json_from_str(&mark.body).unwrap();
        (
            v["model"].as_str().unwrap().into(),
            v["effort"].as_str().unwrap_or("").into(),
        )
    };
    let deep = |model: &str| (model.to_string(), "Deep-v2".to_string());
    for (id, model) in [("ada", built_in.id.as_str()), ("bea", "claude-flow-v2")] {
        let asked = api.teammate_ask(chat, id.into(), "look".into(), Mode::Auto);
        assert_eq!(ran(asked.unwrap()), deep(model), "teammate_ask {id}");
    }
    let member = live.spawn_member(chat, "look", Some("bea"), Judge::Mode(Mode::Auto), 1);
    assert_eq!(ran(member.unwrap()), deep("claude-flow-v2"), "agent_spawn");
    let session = api.session_start(chat, "claude", "look", None, Mode::Auto);
    assert_eq!(
        ran(session.unwrap()),
        deep("claude-flow-v2"),
        "session start"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A thread's kept pick as each agent's run takes it: its own agent's offered mode as is; another agent's full auto as
/// nothing (the new agent's own full auto); another agent's narrower mode, or a mode its own CLI no longer offers,
/// refused; an ACP agent whose modes this process has not learned gets its pick, for its session to set or refuse.
#[test]
fn a_threads_pick_holds_only_for_its_own_agent() {
    let s = sequence_core::Store::memory_db().unwrap();
    let t = s.create_thread("Rail", "claude", None).unwrap();
    let at = |p: &str, m: &str, agent: &str| {
        s.set_thread_permission_mode(t, p, m).unwrap();
        thread_mode(&s, t, agent)
    };
    assert_eq!(thread_mode(&s, t, "codex"), Ok(None), "no pick, no mode");
    assert_eq!(at("claude", "plan", "claude"), Ok(Some("plan".into())));
    assert_eq!(at("claude", "bypassPermissions", "codex"), Ok(None));
    assert_eq!(at("codex", "full-access", "claude"), Ok(None));
    for (p, m, agent) in [
        ("claude", "plan", "codex"),
        ("codex", "read-only", "claude"),
        ("claude", "dontAsk", "claude"),
        ("codex", "workspace-write", "codex"),
        ("claude", "acceptEdits", "pi"),
    ] {
        let refused = at(p, m, agent).unwrap_err();
        assert!(refused.contains(agent), "{p} {m} on {agent}: {refused}");
    }
    let acp = "fake-acp-thread-mode-test";
    assert_eq!(
        at(acp, "architect", acp),
        Ok(Some("architect".into())),
        "unlearned: the agent's session decides"
    );
    assert!(at(acp, "architect", "codex").is_err());
}
