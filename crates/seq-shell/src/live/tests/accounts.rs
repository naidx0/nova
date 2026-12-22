//! Side threads, accounts and the provider environment a run starts with.
use super::*;

/// Polish plan 0.8: a side thread runs on its lead's account. Two Claude accounts, the lead pinned to the second:
/// the child it delegates starts with the second account's CLAUDE_CONFIG_DIR (before, it got the provider's first
/// account), and so does a child of that child. A pin of the child's own still wins, and another provider's
/// account is never the lead's Claude pin.
/// T50 (a Pilot set to Claude Opus 5.5 medium was talking to Codex): a Pilot's direct
/// thread on claude-opus-5-5 runs Claude Code even when its profile still names Codex; with Claude Code missing the
/// turn ends with one plain line and starts nothing, never Codex.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn a_direct_thread_on_a_claude_model_runs_claude_and_never_codex() {
    async fn dm_turn(
        dir: &std::path::Path,
        with_claude: bool,
    ) -> (Result<(), String>, bool, bool, usize) {
        let project = dir.join("project");
        std::fs::create_dir_all(&project).unwrap();
        let folder = project.to_string_lossy().into_owned();
        let (claude_args, codex_args) = (dir.join("claude-args"), dir.join("codex-args"));
        let codex = fake_with_env(
            dir,
            "fake-codex",
            &[(
                "FAKE_ARG_CAPTURE",
                codex_args.to_string_lossy().into_owned(),
            )],
        );
        let mut clis = vec![("codex", codex)];
        if with_claude {
            let claude = fake_with_env(
                dir,
                "fake-claude",
                &[(
                    "FAKE_ARG_CAPTURE",
                    claude_args.to_string_lossy().into_owned(),
                )],
            );
            clis.push(("claude", claude));
        }
        let TestApp { live, .. } = live_app(dir, clis);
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
        let thread = {
            let s = live.store.lock().unwrap();
            let t: sequence_core::teammates::Teammate = serde_json::from_value(
                json!({ "id": "opal", "name": "Opal", "agent": "codex", "model": "claude-opus-5-5" }),
            )
            .unwrap();
            s.put_teammate(&t).unwrap();
            crate::dm::open(&s, &t, Some(&folder)).unwrap()
        };
        let (tx, rx) = oneshot::channel();
        let t = crate::Turn {
            thread_id: thread,
            prompt: "hi how are you".into(),
            agent: "codex".into(),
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
        let started = crate::start_turn(
            &api,
            t,
            Arc::new(|_| true),
            Some(Box::new(move |o| {
                let _ = tx.send(o);
            })),
        )
        .await;
        if started.is_ok() {
            tokio::time::timeout(std::time::Duration::from_secs(60), rx)
                .await
                .expect("the turn ended")
                .unwrap();
        }
        let stored = live
            .store
            .lock()
            .unwrap()
            .messages(thread, 0, 200)
            .unwrap()
            .len();
        (started, claude_args.exists(), codex_args.exists(), stored)
    }
    let dir = scratch("dm-claude-model");
    let (started, claude, codex, _) = dm_turn(&dir, true).await;
    assert_eq!(started, Ok(()));
    assert!(claude, "the Claude model ran on Claude Code");
    assert!(!codex, "Codex never started");
    let _ = std::fs::remove_dir_all(&dir);
    let dir = scratch("dm-claude-missing");
    let (started, claude, codex, stored) = dm_turn(&dir, false).await;
    assert_eq!(
        started,
        Err("Claude Code is not connected: connect it in Settings > Providers".to_string())
    );
    assert!(!claude && !codex, "nothing started");
    assert_eq!(stored, 0, "nothing stored");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Nova MCP slice 2: `agent_spawn` starts the thread's own agent (the fake CLI) in a sub-thread under it, its handle
/// is what `await` waits on and the turn's answer comes back; a spawn from depth 2 is refused in one line; a write by
/// `seqd mcp thread` is told to the open thread as `thread://tools`.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn agent_spawn_runs_a_sub_thread_whose_answer_wait_returns_and_depth_two_is_refused() {
    let dir = scratch("spawn-member");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let app = live_app(&dir, vec![("claude", fake_bin("fake-claude"))]);
    let live = &app.live;
    let told = Arc::new(Mutex::new(Vec::new()));
    let t2 = told.clone();
    app.heard
        .listen_any("thread://tools", move |v| t2.lock().unwrap().push(v));
    let parent = live
        .store
        .lock()
        .unwrap()
        .create_thread_as(
            "launch",
            "claude",
            None,
            "chat",
            Some(&project.to_string_lossy()),
        )
        .unwrap();
    let v = live
        .spawn_member(
            parent,
            "check the pricing page",
            None,
            Judge::Mode(Mode::Auto),
            1,
        )
        .unwrap();
    assert_eq!(
        (v["pilot"].as_str(), v["agent"].as_str()),
        (Some("claude"), Some("claude"))
    );
    let child = v["thread_id"].as_i64().unwrap();
    let sub = live.store.lock().unwrap().thread(child).unwrap().unwrap();
    assert_eq!(
        sub.parent_id,
        Some(parent),
        "the sub-thread folds under its parent"
    );
    let handle = v["handle"].as_str().unwrap().to_string();
    live.runs
        .lock()
        .unwrap()
        .insert("spawn-lead".into(), parent);
    let done = AppHarness(live.clone())
        .await_task(
            &Caller {
                run_id: "spawn-lead".into(),
                depth: 0,
            },
            &handle,
            60_000,
        )
        .await
        .unwrap();
    assert_ne!(
        done.status,
        TaskStatus::Running,
        "the wait is bounded and the turn ended"
    );
    assert!(
        !done.result.trim().is_empty(),
        "the sub-thread's answer comes back"
    );
    let (one, two) = {
        let s = live.store.lock().unwrap();
        let one = s
            .create_thread_as("one", "claude", Some(parent), "handoff", None)
            .unwrap();
        (
            one,
            s.create_thread_as("two", "claude", Some(one), "handoff", None)
                .unwrap(),
        )
    };
    assert!(live
        .spawn_member(one, "deeper", None, Judge::Mode(Mode::Auto), 2)
        .is_ok());
    let e = live
        .spawn_member(two, "too deep", None, Judge::Mode(Mode::Auto), 3)
        .unwrap_err();
    assert_eq!(
        e,
        "Sub-threads nest at most 2 deep; this one would be depth 3."
    );
    live.thread_tools_changed(parent, 4, 6);
    assert_eq!(
        told.lock().unwrap().as_slice(),
        [json!({"thread_id": parent, "after": 4, "upto": 6})]
    );
}

/// A Pilot's side thread kept its task's first words as its name ("In the Harbor site folder, make a
/// simple..."): one titled from its task is named once made, as a new thread is (the fake namer takes the task's
/// first words that say what the work is). Control: a title its lead gave stays.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn a_side_thread_titled_from_its_task_gets_a_short_name() {
    let dir = scratch("side-named");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let app = live_app(&dir, vec![("claude", fake_bin("fake-claude"))]);
    let live = &app.live;
    let lead = live
        .store
        .lock()
        .unwrap()
        .create_thread_as(
            "lead",
            "claude",
            None,
            "chat",
            Some(&project.to_string_lossy()),
        )
        .unwrap();
    let spawn = |title: Option<&str>, prompt: &str| {
        live.spawn_side(SideSpawn {
            parent: lead,
            agent: "claude".into(),
            run: Default::default(),
            prompt: prompt.into(),
            title: title.map(Into::into),
            depth: 1,
            judge: Judge::Mode(Mode::Auto),
            teammate: None,
            capped: false,
        })
        .unwrap()
        .0
    };
    let task = "In the Harbor site folder, make a simple page that shows the research document.";
    // A friend's side thread is named from its task's words alone: the namer is the person's agent in full auto,
    // and a friend's words never reach it.
    live.hub.set_run_peer("friend-lead", Mode::Ask);
    let friends = live
        .spawn_side(SideSpawn {
            parent: lead,
            agent: "claude".into(),
            run: Default::default(),
            prompt: task.into(),
            title: None,
            depth: 1,
            judge: Judge::Inherit("friend-lead".into()),
            teammate: None,
            capped: false,
        })
        .unwrap()
        .0;
    let named = spawn(None, task);
    let kept = spawn(
        Some("Viewer page"),
        "Build the viewer page for the research document.",
    );
    let title = |t: i64| live.store.lock().unwrap().thread(t).unwrap().unwrap().title;
    assert_eq!(
        title(named),
        delegation_title(task),
        "control: made from the task's first words"
    );
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while title(named) == delegation_title(task) && std::time::Instant::now() < until {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert_eq!(
        title(named),
        "Harbor site folder make",
        "named as a new thread is"
    );
    assert_eq!(title(kept), "Viewer page", "a title the lead gave stays");
    assert_eq!(
        title(friends),
        delegation_title(task),
        "a friend's task went through the namer"
    );
}

#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn a_side_thread_runs_on_its_leads_account() {
    let dir = scratch("child-account");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
    let first = accounts.add("claude", "First", None, false).unwrap();
    let second = accounts.add("claude", "Second", None, false).unwrap();
    let app = live_app(&dir, vec![("claude", fake_bin("fake-claude"))]);
    let live = &app.live;
    let lead = live
        .store
        .lock()
        .unwrap()
        .create_thread_as(
            "lead",
            "claude",
            None,
            "chat",
            Some(&project.to_string_lossy()),
        )
        .unwrap();
    accounts.pin_thread(lead, &second.id).unwrap();
    assert_eq!(live.account_for(lead, "claude").config_dir, second.home);
    let (child, task_id) = live
        .spawn_side(SideSpawn {
            parent: lead,
            agent: "claude".into(),
            run: Default::default(),
            prompt: "which account".into(),
            title: None,
            depth: 1,
            judge: Judge::Mode(Mode::Auto),
            teammate: None,
            capped: false,
        })
        .unwrap();
    let env = live.account_for(child, "claude");
    assert_eq!(env.config_dir, second.home);
    assert!(
        env.env.contains(&(
            "CLAUDE_CONFIG_DIR".to_string(),
            second.home.to_string_lossy().into_owned()
        )),
        "{:?}",
        env.env
    );
    // The fake child prints the CLAUDE_CONFIG_DIR it was started with. (Its status is not read: the harness
    // preamble names the delegate tool, which makes the fake call the harness server this test does not run.)
    let mut rx = live.tasks.lock().unwrap().get(&task_id).unwrap().rx.clone();
    let done = tokio::time::timeout(
        std::time::Duration::from_secs(60),
        rx.wait_for(|r| r.status != TaskStatus::Running),
    )
    .await
    .expect("the child finished")
    .unwrap()
    .clone();
    assert!(
        done.result
            .contains(&format!("config_dir={}", second.home.display())),
        "the child ran on another account: {}",
        done.result
    );
    assert!(
        !done
            .result
            .contains(&first.home.to_string_lossy().into_owned()),
        "{}",
        done.result
    );
    // A grandchild inherits through its parent; the child's own pin wins over the lead's.
    let grandchild = live
        .store
        .lock()
        .unwrap()
        .create_thread_as("g", "claude", Some(child), "chat", None)
        .unwrap();
    assert_eq!(
        live.account_for(grandchild, "claude").config_dir,
        second.home
    );
    accounts.pin_thread(child, &first.id).unwrap();
    assert_eq!(
        live.account_for(grandchild, "claude").config_dir,
        first.home
    );
    assert_eq!(live.account_for(lead, "claude").config_dir, second.home);
    // Another provider: its own first account, not the lead's Claude pin.
    let codex = accounts.add("codex", "Work", None, false).unwrap();
    assert_eq!(live.account_for(child, "codex").config_dir, codex.home);
    drop(accounts);
    let _ = std::fs::remove_dir_all(dir);
}

/// PLAN-account-pool step 2: a run takes the person's default account (the nearest scope: the thread's project, then
/// the workspaces that project is linked into, then global) before the provider's first account, and a thread's pin
/// wins over every default. Never from usage.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn a_run_takes_the_persons_default_before_the_first_account_and_a_pin_wins() {
    let dir = scratch("default-account");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let folder = project.to_string_lossy().into_owned();
    let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
    let first = accounts.add("claude", "First", None, false).unwrap();
    let second = accounts.add("claude", "Second", None, false).unwrap();
    let third = accounts.add("claude", "Third", None, false).unwrap();
    let app = live_app(&dir, vec![("claude", fake_bin("fake-claude"))]);
    let live = &app.live;
    let (in_project, bare, ws) = {
        let s = live.store.lock().unwrap();
        s.add_project("p1", "Project", &folder).unwrap();
        let ws = s.create_workspace("Work", "max").unwrap();
        s.workspace_link(
            &ws.id,
            "max",
            sequence_core::workspaces::LinkKind::Project,
            "p1",
        )
        .unwrap();
        let a = s
            .create_thread_as("a", "claude", None, "chat", Some(&folder))
            .unwrap();
        let b = s
            .create_thread_as("b", "claude", None, "chat", None)
            .unwrap();
        (a, b, ws.id)
    };
    let on = |t: i64| live.account_for(t, "claude").account_id;
    // Negative control: no default, the provider's first account, as before.
    assert_eq!(on(bare), first.id);
    assert_eq!(on(in_project), first.id);
    accounts
        .set_default("global", "claude", &second.id)
        .unwrap();
    assert_eq!(on(bare), second.id, "the global default");
    assert_eq!(on(in_project), second.id);
    accounts
        .set_default(&format!("workspace:{ws}"), "claude", &third.id)
        .unwrap();
    assert_eq!(
        on(in_project),
        third.id,
        "the project's workspace is nearer than global"
    );
    assert_eq!(on(bare), second.id, "a chat in no project keeps global");
    accounts
        .set_default("project:p1", "claude", &first.id)
        .unwrap();
    assert_eq!(on(in_project), first.id, "the project is nearest");
    accounts.clear_default("project:p1", "claude").unwrap();
    assert_eq!(on(in_project), third.id);
    // A pin wins over every default, and a side thread runs on its lead's pin before any default.
    accounts.pin_thread(bare, &first.id).unwrap();
    assert_eq!(on(bare), first.id);
    let child = live
        .store
        .lock()
        .unwrap()
        .create_thread_as("c", "claude", Some(bare), "chat", None)
        .unwrap();
    assert_eq!(on(child), first.id);
    // A default of another provider is never taken.
    let codex = accounts.add("codex", "Codex", None, false).unwrap();
    assert_eq!(live.account_for(bare, "codex").account_id, codex.id);

    // Whether a chat is billed by the token is said of the account it runs on, with a plan beside it.
    use seq_accounts::AccountKind::{Cli, Endpoint};
    let billed = accounts
        .add_endpoint("claude", "Mine", "http://127.0.0.1:8317", None)
        .unwrap();
    let kind = |t: i64| live.account_kind(t, "claude");
    assert_eq!((kind(bare), kind(in_project)), (Some(Cli), Some(Cli)));
    let store = live.store.clone();
    let start = |title: &str, lead| {
        let store = store.lock().unwrap();
        let id = store.create_thread_as(title, "claude", lead, "chat", None);
        id.unwrap()
    };
    let own = start("d", None);
    accounts.pin_thread(own, &billed.id).unwrap();
    let side = start("e", Some(own));
    assert_eq!((kind(own), kind(side)), (Some(Endpoint), Some(Endpoint)));
    drop(accounts);
    let _ = std::fs::remove_dir_all(dir);
}

/// The app links a project into a workspace by its folder (App.tsx `wsLink` passes the project's path), not by the
/// store's project id: the workspace default must still apply to a chat in that folder, however the folder is spelled.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn a_workspace_default_applies_when_the_app_linked_the_project_by_its_folder() {
    let dir = scratch("default-account-ws-folder");
    let project = dir.join("Project");
    std::fs::create_dir_all(&project).unwrap();
    let folder = project.to_string_lossy().into_owned();
    let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
    let first = accounts.add("claude", "First", None, false).unwrap();
    let work = accounts.add("claude", "Work", None, false).unwrap();
    let third = accounts.add("claude", "Third", None, false).unwrap();
    let app = live_app(&dir, vec![("claude", fake_bin("fake-claude"))]);
    let live = &app.live;
    let (chat, other) = {
        let s = live.store.lock().unwrap();
        // The id the UI gives a project (projects.ts `projectId`): the folder, forward slashes, lower case.
        let id = folder.replace('\\', "/").to_lowercase();
        s.add_project(&id, "Project", &folder).unwrap();
        let ws = s.create_workspace("Work", "max").unwrap();
        let elsewhere = s.create_workspace("Elsewhere", "max").unwrap();
        s.workspace_link(
            &ws.id,
            "max",
            sequence_core::workspaces::LinkKind::Project,
            &folder.replace('\\', "/"),
        )
        .unwrap();
        let chat = s
            .create_thread_as("a", "claude", None, "chat", Some(&folder))
            .unwrap();
        let other = s
            .create_thread_as("b", "claude", None, "chat", None)
            .unwrap();
        drop(s);
        accounts
            .set_default(&format!("workspace:{}", ws.id), "claude", &work.id)
            .unwrap();
        // Negative control: a default of a workspace the project is not in is never taken.
        accounts
            .set_default(&format!("workspace:{}", elsewhere.id), "claude", &third.id)
            .unwrap();
        (chat, other)
    };
    let on = |t: i64| live.account_for(t, "claude").account_id;
    assert_eq!(on(chat), work.id, "the project's workspace default");
    assert_eq!(on(other), first.id, "a chat in no project has no workspace");
    drop(accounts);
    let _ = std::fs::remove_dir_all(dir);
}

/// PLAN-account-pool step 2: a Codex account that is the person's own proxy (opt-in custom endpoint) names its
/// provider in `-c` overrides on the spawn (Nova never writes Codex's config files); an ordinary account adds none.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn a_codex_endpoint_account_reaches_the_spawn_as_c_overrides() {
    let dir = scratch("codex-endpoint");
    let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
    let plain = accounts.add("codex", "Plain", None, false).unwrap();
    let proxy = accounts
        .add_endpoint("codex", "My proxy", "http://127.0.0.1:8317/v1", None)
        .unwrap();
    let logs = FakeLogs::new(&dir);
    let codex = fake_with_env(&dir, "fake-codex", &logs.env());
    let app = live_app(&dir, vec![("codex", codex.clone())]);
    let live = &app.live;
    let (on_plain, on_proxy) = (thread_of(live, "codex"), thread_of(live, "codex"));
    accounts.pin_thread(on_plain, &plain.id).unwrap();
    accounts.set_default("global", "codex", &proxy.id).unwrap();
    let argv = |i: usize| -> Vec<String> {
        logs.spawns()[i]["argv"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap().to_string())
            .collect()
    };
    let t = chat_turn(live, on_plain, "codex", &codex, "plain", vec![]).await;
    assert_eq!(t.outcome, fo::Outcome::Finished, "{}", t.text);
    assert!(
        !argv(0).iter().any(|a| a.contains("cliproxyapi")),
        "{:?}",
        argv(0)
    );
    let t = chat_turn(live, on_proxy, "codex", &codex, "proxy", vec![]).await;
    assert_eq!(t.outcome, fo::Outcome::Finished, "{}", t.text);
    let a = argv(logs.spawns().len() - 1);
    // #557: the override is named after the account the person sees ("My proxy"), never CLIProxyAPI.
    for want in [
        "model_provider=my_proxy",
        "model_providers.my_proxy.base_url=http://127.0.0.1:8317/v1",
        "model_providers.my_proxy.wire_api=responses",
    ] {
        let at = a.iter().position(|x| x == want);
        assert!(
            at.is_some_and(|i| i > 0 && a[i - 1] == "-c"),
            "{want} in {a:?}"
        );
    }
    drop(accounts);
    let _ = std::fs::remove_dir_all(dir);
}

/// #557, the done-when: Add provider on OpenRouter makes an endpoint account on the installed harness
/// (fake-codex); one turn carries the provider override and the model the server listed in `-c` args, the key
/// rides the environment only (never argv, never the run's records), and the answer arrives.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn an_added_provider_runs_a_turn_on_its_harness_with_the_key_in_the_env_only() {
    let dir = scratch("provider-turn");
    let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home"))
        .unwrap()
        .with_store(Box::new(seq_vault::MemStore::default()));
    let acc = crate::accounts::add_custom_provider(
        &accounts,
        "OpenRouter",
        "https://openrouter.ai/api/v1",
        Some("sk-or-fake"),
        &|p| p == "codex",
        &|_| {
            Ok(crate::accounts::EndpointModels {
                models: vec!["openai/gpt-oss-20b".into()],
                anthropic: false,
            })
        },
    )
    .unwrap();
    assert_eq!(acc.provider, "codex");
    assert_eq!(acc.label, "OpenRouter");
    // The key reaches only the spawn's environment.
    assert!(accounts
        .run_env(&acc.id)
        .unwrap()
        .env
        .iter()
        .any(|(k, v)| k == seq_accounts::ENDPOINT_KEY_VAR && v == "sk-or-fake"));
    let logs = FakeLogs::new(&dir);
    let codex = fake_with_env(&dir, "fake-codex", &logs.env());
    let app = live_app(&dir, vec![("codex", codex.clone())]);
    let live = &app.live;
    let tid = thread_of(live, "codex");
    accounts.pin_thread(tid, &acc.id).unwrap();
    // The turn's Accounts is this one (its test-only credential store), so the env the spawn gets is the one
    // asserted above.
    *live.accounts.db.lock().unwrap() = Some(accounts);
    let t = chat_turn(live, tid, "codex", &codex, "hi", vec![]).await;
    assert_eq!(t.outcome, fo::Outcome::Finished, "{}", t.text);
    assert!(
        t.text.contains("codex_home="),
        "the answer arrives: {}",
        t.text
    );
    let a: Vec<String> = logs.spawns().last().unwrap()["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect();
    for want in [
        "model_provider=openrouter",
        "model_providers.openrouter.name=OpenRouter",
        "model_providers.openrouter.base_url=https://openrouter.ai/api/v1",
        "model_providers.openrouter.wire_api=chat",
        "model_providers.openrouter.env_key=NOVA_PROXY_KEY",
        "model=openai/gpt-oss-20b",
    ] {
        let at = a.iter().position(|x| x == want);
        assert!(
            at.is_some_and(|i| i > 0 && a[i - 1] == "-c"),
            "{want} in {a:?}"
        );
    }
    // Nowhere a command line or a record can be read does the key appear.
    let logged = std::fs::read_to_string(&logs.spawns).unwrap_or_default()
        + &std::fs::read_to_string(&logs.prompts).unwrap_or_default();
    assert!(!logged.contains("sk-or-fake") && !t.text.contains("sk-or-fake"));
    let _ = std::fs::remove_dir_all(dir);
}

/// #1221 slice C: through the fake CLIs' own MCP client launch, the harness server child gets the configured
/// run token but none of the provider account keys or config-home variables the CLI itself needed. The parent
/// captures prove the keys really were present to inherit, so the absence in the child is the scrub being tested.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_mcp_child_started_by_a_fake_cli_gets_no_account_key_or_config_home() {
    let dir = scratch("mcp-child-env-1221");
    let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home"))
        .unwrap()
        .with_store(Box::new(seq_vault::MemStore::default()));
    let claude_account = accounts
        .add_key(
            "claude",
            "Claude key",
            "sk-ant-fake-1221".to_string().into(),
        )
        .unwrap();
    let codex_account = accounts
        .add_key("codex", "Codex key", "sk-nova-fake-1221".to_string().into())
        .unwrap();
    let server_py = dir.join("mini-harness-mcp.py");
    std::fs::write(
        &server_py,
        r#"import json, sys
for line in sys.stdin:
    try: m = json.loads(line)
    except ValueError: continue
    if "id" not in m: continue
    if m.get("method") == "initialize":
        result = {"protocolVersion": "2025-06-18", "capabilities": {"tools": {}}, "serverInfo": {"name": "mini", "version": "1"}}
    elif m.get("method") == "tools/list":
        result = {"tools": [{"name": "artifact", "inputSchema": {"type": "object"}}, {"name": "show", "inputSchema": {"type": "object"}}]}
    elif m.get("method") == "tools/call":
        result = {"content": [{"type": "text", "text": json.dumps({"tool": m["params"]["name"], "ok": True})}]}
    else:
        result = {}
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": m["id"], "result": result}) + "\n")
    sys.stdout.flush()
"#,
    )
    .unwrap();
    let seqd = dir.join("seqd-not-built.exe");
    let launcher =
        "#!/bin/sh\nexec python3 '".to_string() + &server_py.display().to_string() + "' \"$@\"\n";
    std::fs::write(&seqd, launcher).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&seqd, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let logs = FakeLogs::new(&dir);
    let claude_capture = dir.join("claude-mcp-env.json");
    let codex_capture = dir.join("codex-mcp-env.json");
    let mut env = logs.env();
    env.push((
        "FAKE_ENV_NAMES",
        "ANTHROPIC_API_KEY,NOVA_PROXY_KEY,CLAUDE_CONFIG_DIR,CODEX_HOME".into(),
    ));
    let mut claude_env = env.clone();
    claude_env.push((
        "FAKE_MCP_CHILD_ENV_CAPTURE",
        claude_capture.to_string_lossy().into_owned(),
    ));
    let mut codex_env = env;
    codex_env.push((
        "FAKE_MCP_CHILD_ENV_CAPTURE",
        codex_capture.to_string_lossy().into_owned(),
    ));
    let claude = fake_with_env(&dir, "fake-claude", &claude_env);
    let codex = fake_with_env(&dir, "fake-codex", &codex_env);
    let app = live_app(
        &dir,
        vec![("claude", claude.clone()), ("codex", codex.clone())],
    );
    let live = &app.live;
    let claude_thread = thread_of(live, "claude");
    let codex_thread = thread_of(live, "codex");
    accounts
        .pin_thread(claude_thread, &claude_account.id)
        .unwrap();
    accounts
        .pin_thread(codex_thread, &codex_account.id)
        .unwrap();
    *live.accounts.db.lock().unwrap() = Some(accounts);

    for (agent, program, thread) in [
        ("claude", &claude, claude_thread),
        ("codex", &codex, codex_thread),
    ] {
        let t = chat_turn(live, thread, agent, program, "publish", vec![]).await;
        assert_eq!(t.outcome, fo::Outcome::Finished, "{agent}: {}", t.text);
    }
    let spawns = logs.spawns();
    assert!(
        spawns
            .iter()
            .any(|s| s["env"]["ANTHROPIC_API_KEY"] == "sk-ant-fake-1221"
                && s["env"]["CLAUDE_CONFIG_DIR"].is_string()),
        "positive control: Claude itself got its key and config home: {spawns:?}"
    );
    assert!(
        spawns
            .iter()
            .any(|s| s["env"]["NOVA_PROXY_KEY"] == "sk-nova-fake-1221"
                && s["env"]["CODEX_HOME"].is_string()),
        "positive control: Codex itself got its key and config home: {spawns:?}"
    );
    for (agent, path) in [("claude", &claude_capture), ("codex", &codex_capture)] {
        let child: Value = crate::json_from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        for key in [
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
            "NOVA_PROXY_KEY",
            "GEMINI_API_KEY",
            "GOOGLE_OAUTH_ACCESS_TOKEN",
            "CLAUDE_CONFIG_DIR",
            "CODEX_HOME",
            "GEMINI_CLI_HOME",
            "GEMINI_HOME",
            "GROK_HOME",
            "AGY_ACP_FORCE_FILE_STORAGE",
        ] {
            assert!(
                child.get(key).is_none(),
                "{agent}: {key} reached the MCP child: {child}"
            );
        }
        assert!(
            child["SEQ_RUN_TOKEN"]
                .as_str()
                .is_some_and(|t| !t.is_empty()),
            "{agent}: the configured run token did reach its harness server: {child}"
        );
    }
    live.close_sessions();
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn unavailable_titler_publishes_a_topic_only_while_the_placeholder_survives() {
    let dir = Dir(scratch("title-fallback"));
    let app = live_app(&dir.0, vec![("codex", dir.0.join("missing-cli"))]);
    let prompt = "new project scope 100% new - we want to build a neural net for a small";
    let make = |title| {
        app.live
            .store
            .guard()
            .create_thread(title, "codex", None)
            .unwrap()
    };
    let tid = make(prompt);
    let manual = make("My own title");
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    app.heard.listen_any("thread://renamed", move |e| {
        tx.send(e).unwrap();
    });
    app.live
        .name_new_thread(manual, prompt.into(), prompt.into());
    app.live.name_new_thread(tid, prompt.into(), prompt.into());
    let event = tokio::time::timeout(std::time::Duration::from_secs(5), rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(event, json!({"thread_id":tid,"title":"Build neural net"}));
    let s = app.live.store.guard();
    assert_eq!(s.thread(tid).unwrap().unwrap().title, "Build neural net");
    assert_eq!(s.thread(manual).unwrap().unwrap().title, "My own title");
}

#[tokio::test]
async fn failed_preferred_namer_retries_on_the_threads_lightweight_model() {
    let dir = Dir(scratch("title-retry"));
    let db = seq_accounts::Accounts::open(dir.0.join("data"), dir.0.join("home")).unwrap();
    let claude = db.add("claude", "Title", None, false).unwrap();
    db.set_signed_in(&claude.id).unwrap();
    let app = live_app(
        &dir.0,
        vec![
            ("claude", dir.0.join("missing-cli")),
            ("codex", fake_bin("fake-codex")),
        ],
    );
    let tid = thread_of(&app.live, "codex");
    app.live
        .store
        .guard()
        .set_kv(crate::naming::NAMER, "claude")
        .unwrap();
    let name = crate::naming::name_on(&app.live, tid, "please fix the login redirect", "").await;
    assert_eq!(name.title.as_deref(), Some("Fix Login Redirect"));
}
