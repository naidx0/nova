//! Chat turns on warm sessions: reuse, forks, idle timeouts and the session cap.
use super::*;

#[cfg(windows)]
fn alive(pid: u32) -> bool {
    use windows::Win32::{
        Foundation::{CloseHandle, STILL_ACTIVE},
        System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    };
    // SAFETY: the handle is closed before returning (a held handle keeps a pid reading as alive).
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut code = 0;
        let running = GetExitCodeProcess(h, &mut code).is_ok() && code == STILL_ACTIVE.0 as u32;
        let _ = CloseHandle(h);
        running
    }
}

#[cfg(not(windows))]
fn alive(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .is_ok_and(|s| s.split_whitespace().nth(2) != Some("Z"))
}

/// Whether `pid` ends within a generous bound (a closed session's tree is killed, not waited for).
async fn ends(pid: u32) -> bool {
    for _ in 0..200 {
        if !alive(pid) {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    false
}

/// Wait (bounded) until no warm session is kept: the idle reaper has closed them.
async fn until_cold(live: &Live) {
    for _ in 0..200 {
        if live.sessions.len() == 0 {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("the idle session was never closed");
}

/// The Windows gate's 600 s tests (Nov 24): a session kept warm held the app that keeps it, so the app was never
/// freed, its CLI stayed up, and a test's runtime waited on that CLI's pipe until the ten-minute idle close.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_warm_session_does_not_keep_the_app_alive() {
    let dir = scratch("warm-drop");
    let claude = fake_bin("fake-claude");
    let app = live_app(&dir, vec![("claude", claude.clone())]);
    let thread = thread_of(&app.live, "claude");
    let t = chat_turn(&app.live, thread, "claude", &claude, "a plain ask", vec![]).await;
    assert_eq!(t.outcome, fo::Outcome::Finished, "{}", t.text);
    assert_eq!(app.live.sessions.len(), 1, "the turn's session is kept");
    let live = Arc::downgrade(&app.live);
    drop(app);
    // A finished turn's own tasks may still hold the app for a moment.
    let freed = tokio::time::timeout(std::time::Duration::from_secs(30), async {
        while live.strong_count() > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .is_ok();
    if let Some(live) = live.upgrade() {
        // So a failing run ends now rather than at the idle close.
        let kept = live.sessions.drain();
        live.close_warm(kept).await;
    }
    assert!(freed, "a kept session still holds the app");
    let _ = std::fs::remove_dir_all(dir);
}

/// Ticket 32: what Nova's usage database holds for the runs so far, oldest first.
fn recorded(live: &Live) -> Vec<seq_usage::UsageEvent> {
    live.usage_db()
        .unwrap()
        .lock()
        .unwrap()
        .events(0, None)
        .unwrap()
}

/// Ticket 32 (cost proposal 3): every run Nova starts leaves its usage under the class it ran as. One run of the fake
/// Claude each: a chat turn, a turn in a research-topic chat, and a side thread the lead started. The rows come back
/// in the order the runs ran, each with its own class, and none is left `unknown`. Nothing is written before a run.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn chat_turns_research_chats_and_side_threads_record_their_run_class() {
    use seq_usage::RunClass;
    let dir = scratch("run-class");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let claude = fake_bin("fake-claude");
    let app = live_app(&dir, vec![("claude", claude.clone())]);
    let live = &app.live;
    assert!(recorded(live).is_empty(), "no run, no row");

    let chat = thread_of(live, "claude");
    let t = chat_turn(live, chat, "claude", &claude, "a plain ask", vec![]).await;
    assert_eq!(t.outcome, fo::Outcome::Finished, "{}", t.text);
    let rows = recorded(live);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].task_class, RunClass::ChatTurn);
    assert_eq!(rows[0].source, seq_usage::Source::Run);

    // The same turn in a chat the person's work made a research chat.
    let research = thread_of(live, "claude");
    assert!(live
        .store
        .lock()
        .unwrap()
        .set_thread_topic(research, "research")
        .unwrap());
    let t = chat_turn(
        live,
        research,
        "claude",
        &claude,
        "find the sources",
        vec![],
    )
    .await;
    assert_eq!(t.outcome, fo::Outcome::Finished, "{}", t.text);
    let rows = recorded(live);
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(rows[1].task_class, RunClass::Research);

    // A side thread of the lead.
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
    let (_, task_id) = live
        .spawn_side(SideSpawn {
            parent: lead,
            agent: "claude".into(),
            run: Default::default(),
            prompt: "read the diff".into(),
            title: None,
            depth: 1,
            judge: Judge::Mode(Mode::Auto),
            teammate: None,
            capped: false,
        })
        .unwrap();
    let mut rx = live.tasks.lock().unwrap().get(&task_id).unwrap().rx.clone();
    tokio::time::timeout(
        std::time::Duration::from_secs(60),
        rx.wait_for(|r| r.status != TaskStatus::Running),
    )
    .await
    .expect("the child finished")
    .unwrap();
    let mut rows = recorded(live);
    for _ in 0..100 {
        if rows.len() >= 3 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        rows = recorded(live);
    }
    assert_eq!(rows.len(), 3, "{rows:?}");
    assert_eq!(rows[2].task_class, RunClass::Child);
    assert!(
        rows.iter().all(|r| r.task_class != RunClass::Unknown),
        "{rows:?}"
    );
    // The matrix over those rows: one run in each of three classes, the rest empty.
    let m = seq_usage::by_class(&rows);
    let runs = |c: RunClass| m.iter().find(|r| r.class == c).unwrap().runs;
    assert_eq!(
        [
            runs(RunClass::ChatTurn),
            runs(RunClass::Research),
            runs(RunClass::Child),
            runs(RunClass::Bot)
        ],
        [1, 1, 1, 0]
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Ticket 32: the pump writes the class it was given on every usage event of a run, whatever the class; derived from
/// the set, so a class added later is covered. A run with no usage event writes nothing (negative control).
#[tokio::test]
async fn the_pump_stamps_every_usage_row_with_the_runs_class() {
    for class in seq_usage::RunClass::ALL {
        let db = Arc::new(Mutex::new(
            seq_usage::Usage::memory(jiff::tz::TimeZone::UTC).unwrap(),
        ));
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let thread_id = store
            .lock()
            .unwrap()
            .create_thread("t", "claude", None)
            .unwrap();
        let run = |with_usage: bool| {
            let (tx, rx) = mpsc::channel(8);
            tx.try_send(AgentEvent::Session {
                session_id: "s1".into(),
                model: "claude-sonnet-4-5".into(),
            })
            .unwrap();
            if with_usage {
                tx.try_send(AgentEvent::Usage {
                    input_tokens: 10,
                    output_tokens: 5,
                    cache_read_tokens: 100,
                    cache_creation_tokens: 0,
                    reasoning_tokens: 0,
                    context_tokens: 0,
                    context_window: 0,
                    calls: Default::default(),
                    cost_micro_usd: None,
                })
                .unwrap();
            }
            rx
        };
        pump_events_hiding_for_run(
            "run-silent".into(),
            class,
            store.clone(),
            Some(db.clone()),
            thread_id,
            "claude".into(),
            "acc".into(),
            |_| "acc".into(),
            run(false),
            |_| true,
            crate::peers::sanitize::Hide::default(),
            None,
            None,
        )
        .await
        .unwrap();
        assert!(
            db.lock().unwrap().events(0, None).unwrap().is_empty(),
            "{class:?}: no usage event, no row"
        );
        pump_events_hiding_for_run(
            "run-1".into(),
            class,
            store,
            Some(db.clone()),
            thread_id,
            "claude".into(),
            "acc".into(),
            |_| "acc".into(),
            run(true),
            |_| true,
            crate::peers::sanitize::Hide::default(),
            None,
            None,
        )
        .await
        .unwrap();
        let rows = db.lock().unwrap().events(0, None).unwrap();
        assert_eq!(rows.len(), 1, "{class:?}");
        assert_eq!(rows[0].task_class, class);
        assert_eq!(rows[0].source, seq_usage::Source::Run);
    }
}

/// A side thread's own usage report (a fake child's stream-json `result`, with and without
/// `total_cost_usd`) lands on its thread; a chat turn keeps none, and a report without a cost never gets one.
#[tokio::test]
async fn a_fake_childs_usage_report_lands_on_its_thread() {
    let result = |cost: &str| {
        format!(
            r#"{{"type":"result","subtype":"success","is_error":false,"result":"ok",{cost}"usage":{{"input_tokens":10,"output_tokens":5,"cache_read_input_tokens":100,"cache_creation_input_tokens":20}}}}"#
        )
    };
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let mut ran = Vec::new();
    for (class, line) in [
        (
            seq_usage::RunClass::Child,
            result(r#""total_cost_usd":0.0421,"#),
        ),
        (seq_usage::RunClass::Child, result("")),
        (
            seq_usage::RunClass::ChatTurn,
            result(r#""total_cost_usd":0.5,"#),
        ),
    ] {
        let thread_id = store
            .lock()
            .unwrap()
            .create_thread("t", "claude", None)
            .unwrap();
        let (tx, rx) = mpsc::channel(8);
        for ev in AgentEvent::parse_lines(&line) {
            tx.try_send(ev).unwrap();
        }
        drop(tx);
        pump_events_hiding_for_run(
            "run".into(),
            class,
            store.clone(),
            None,
            thread_id,
            "claude".into(),
            "acc".into(),
            |_| "acc".into(),
            rx,
            |_| true,
            crate::peers::sanitize::Hide::default(),
            None,
            None,
        )
        .await
        .unwrap();
        ran.push(store.lock().unwrap().thread_spend(thread_id).unwrap());
    }
    assert_eq!(
        ran[0],
        Some(sequence_core::store::ThreadSpend {
            input_tokens: 130,
            output_tokens: 5,
            cost_micro_usd: Some(42_100)
        })
    );
    assert_eq!(
        ran[1],
        Some(sequence_core::store::ThreadSpend {
            input_tokens: 130,
            output_tokens: 5,
            cost_micro_usd: None
        }),
        "no reported cost stays unknown"
    );
    assert_eq!(ran[2], None, "a chat turn is not a side thread");
}

/// A bot's chat on Codex (a declining run) asked "which chats are open", and for a screenshot: Codex's question to run a
/// `seq` tool is the hub's `mcp__seq__chats`, a read that is allowed in a run that refuses everything else, and the
/// computer tool's question is the hub's `mcp__seq__computer`, denied in a run nobody watches. Before: both came back as a failed step
/// "Declined mcpServer/elicitation/request" and the agent said the workspace tool was rejected.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_bot_chat_on_codex_may_read_the_workspace_and_ask_for_a_screenshot() {
    let dir = scratch("bot-codex-tools");
    let codex = fake_with_env(&dir, "fake-codex", &[]);
    let app = live_app(&dir, vec![("codex", codex.clone())]);
    let live = &app.live;
    let thread = thread_of(live, "codex");
    let bot = |run: &str| live.hub.set_run_declining(run, Mode::Auto);
    let turn = chat_turn_with(
        live,
        thread,
        "codex",
        &codex,
        "can you see my memory and see which chats or threads are open, and take a screenshot",
        vec![],
        false,
        Some(&bot),
    )
    .await;
    assert_eq!(turn.outcome, fo::Outcome::Finished, "{}", turn.text);
    assert!(turn.text.contains("chats=accept"), "{}", turn.text);
    // Inverted (security review of ticket 134): the hub denies computer use in a bot's run; it is no longer accepted
    // below the hub by the Codex driver.
    assert!(turn.text.contains("computer=decline"), "{}", turn.text);
    assert!(!turn.text.contains("computer=accept"), "{}", turn.text);
    assert!(
        live.hub.take_declined(thread).is_empty(),
        "no refusal for a card"
    );
    let said: String = live
        .store
        .lock()
        .unwrap()
        .messages(thread, 0, 100)
        .unwrap()
        .into_iter()
        .map(|m| m.body)
        .collect();
    assert!(!said.contains("Declined"), "no failed step: {said}");
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn codex_cli_default_leaves_the_turn_model_and_effort_alone() {
    let dir = scratch("codex-default");
    let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
    let a = crate::accounts::use_default(&accounts, "codex", "Codex", "default").unwrap();
    let logs = FakeLogs::new(&dir);
    let codex = fake_with_env(&dir, "fake-codex", &logs.env());
    let app = live_app(&dir, vec![("codex", codex.clone())]);
    let live = &app.live;
    let thread = thread_of(live, "codex");
    accounts.pin_thread(thread, &a.id).unwrap();
    let args = sequence_core::providers::registry()
        .provider("codex")
        .unwrap()
        .args("gpt-6.1-sol", Some("high"));
    let turn = chat_turn(live, thread, "codex", &codex, "hello", args).await;
    assert_eq!(turn.outcome, fo::Outcome::Finished, "{}", turn.text);
    let spawns = logs.spawns();
    let argv = spawns[0]["argv"].as_array().unwrap();
    let overrides = |key: &str| {
        argv.iter()
            .filter_map(Value::as_str)
            .filter(|arg| arg.starts_with(key))
            .collect::<Vec<_>>()
    };
    assert_eq!(overrides("model="), ["model=gpt-6.1-sol"]);
    assert_eq!(
        overrides("model_reasoning_effort="),
        ["model_reasoning_effort=high"]
    );
    live.close_sessions();
    drop(accounts);
    let _ = std::fs::remove_dir_all(dir);
}

/// D1 acceptance: two turns on fake-codex are 1 spawn, 1 `thread/start` and 2 `turn/start`, and the second turn's input
/// is its own request with no `<history>` and no second tools note. The session's harness identity (the run id its
/// `seqd mcp` was started with) serves each turn while it runs and is refused between turns. Control: with no warm
/// session kept (cap 0) the same chat spawns twice and the second turn replays its history.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_codex_turns_share_one_process_and_the_second_sends_only_its_request() {
    let dir = scratch("warm-codex");
    native_resume(&dir, Some(true));
    let logs = FakeLogs::new(&dir);
    let start = dir.join("codex-start.json");
    let mut env = logs.env();
    env.push(("FAKE_CODEX_START", start.to_string_lossy().into_owned()));
    let codex = fake_with_env(&dir, "fake-codex", &env);
    let app = live_app(&dir, vec![("codex", codex.clone())]);
    let live = &app.live;
    let thread = thread_of(live, "codex");
    let first = chat_turn(live, thread, "codex", &codex, "first ask", vec![]).await;
    assert_eq!(first.outcome, fo::Outcome::Finished, "{}", first.text);
    assert!(!first.warm && !first.resumed);
    assert_eq!(
        live.sessions.len(),
        1,
        "the finished turn's session stays warm"
    );
    // The session's `seqd mcp` was started with an identity of its own; between turns it is refused.
    let started: Value = crate::json_from_str(&std::fs::read_to_string(&start).unwrap()).unwrap();
    let seq = &started["config"]["mcp_servers.seq"];
    let args: Vec<&str> = seq["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap())
        .collect();
    let identity = args[args.iter().position(|a| *a == "--run").unwrap() + 1].to_string();
    let token = seq["env"]["SEQ_RUN_TOKEN"].as_str().unwrap().to_string();
    assert_ne!(identity, first.run_id);
    let harness = AppHarness(live.clone());
    assert!(harness.begin_run_call(&identity, &token).is_err());
    // The second turn's vendor session id reaches its records though the CLI announced it once, in turn 1.
    live.store.lock().unwrap().clear_resume(thread).unwrap();

    let during = |run: &str| {
        assert!(harness.begin_run_call(&identity, &token).is_ok());
        assert!(harness.begin_run_call(&identity, "wrong").is_err());
        assert_eq!(live.current_run(&identity), run);
        let caller = harness.at(&Caller {
            run_id: identity.clone(),
            depth: 0,
        });
        assert_eq!(caller.run_id, run);
        assert_eq!(harness.lead_of(&caller).unwrap(), thread);
    };
    let second = chat_turn_with(
        live,
        thread,
        "codex",
        &codex,
        "second ask",
        vec![],
        false,
        Some(&during),
    )
    .await;
    assert_eq!(second.outcome, fo::Outcome::Finished, "{}", second.text);
    assert!(second.warm, "the second turn took the warm session");
    assert_eq!(logs.spawns().len(), 1, "one process for both turns");
    assert_eq!(logs.requests("thread/start"), 1);
    assert_eq!(logs.requests("turn/start"), 2);
    assert_eq!(logs.requests("thread/resume"), 0);
    let prompts = logs.prompts();
    assert_eq!(prompts.len(), 2);
    assert_eq!(
        prompts[1], second.prompt,
        "turn 2 is exactly its own prompt"
    );
    assert!(!prompts[1].contains("<history>"), "{}", prompts[1]);
    assert!(prompts[1].contains("second ask") && !prompts[1].contains("first ask"));
    // The environment notice is told once per session, in `thread/start`'s developer channel; no prompt repeats it.
    assert!(
        started["developerInstructions"]
            .as_str()
            .is_some_and(|n| n.contains(sequence_core::context::HARNESS_TOOLS_NOTE)),
        "{started}"
    );
    assert!(
        prompts
            .iter()
            .all(|p| !p.contains(sequence_core::context::HARNESS_TOOLS_NOTE)),
        "the notice is sent once per session, not in a prompt"
    );
    assert!(second.text.contains("got:") && second.text.contains("second ask"));
    assert!(harness.begin_run_call(&identity, &token).is_err());
    let resumable = live
        .store
        .lock()
        .unwrap()
        .kv(&format!("resume.{thread}"))
        .unwrap()
        .unwrap_or_default();
    assert!(resumable.ends_with("\tthr_1"), "{resumable:?}");

    // Control, as before D1: no warm session kept (cap 0) and no native resume, so each turn spawns and the second
    // replays the history.
    live.sessions.set_limits(crate::sessions::IDLE, 0);
    native_resume(&dir, Some(false));
    let cold = thread_of(live, "codex");
    let spawned = logs.spawns().len();
    chat_turn(live, cold, "codex", &codex, "first ask", vec![]).await;
    let again = chat_turn(live, cold, "codex", &codex, "second ask", vec![]).await;
    assert!(!again.warm);
    assert_eq!(logs.spawns().len(), spawned + 2);
    assert!(again.prompt.contains("<history>"), "{}", again.prompt);
    assert_eq!(logs.prompts().last(), Some(&again.prompt));
    live.close_sessions();
    let _ = std::fs::remove_dir_all(dir);
}

/// The same for fake-claude: one process, and the second turn's stdin line is only the new message (its role lines and
/// the request; Claude reads the tools note in the MCP instructions, never in a prompt). The app closing closes it.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_claude_turns_share_one_process_and_stdin_carries_only_the_new_message() {
    let dir = scratch("warm-claude");
    let logs = FakeLogs::new(&dir);
    let claude = fake_with_env(&dir, "fake-claude", &logs.env());
    let app = live_app(&dir, vec![("claude", claude.clone())]);
    let live = &app.live;
    let thread = thread_of(live, "claude");
    let first = chat_turn(live, thread, "claude", &claude, "first ask", vec![]).await;
    assert_eq!(first.outcome, fo::Outcome::Finished, "{}", first.text);
    let second = chat_turn(live, thread, "claude", &claude, "second ask", vec![]).await;
    assert_eq!(second.outcome, fo::Outcome::Finished, "{}", second.text);
    assert!(second.warm);
    assert_eq!(logs.spawns().len(), 1, "one process for both turns");
    let prompts = logs.prompts();
    assert_eq!(prompts.len(), 2);
    let lead = sequence_core::context::brief_in(sequence_core::context::Setting::Chat, None);
    assert_eq!(
        prompts[1],
        format!("<sequence>\n{lead}\n</sequence>\nsecond ask"),
        "only the new message"
    );
    assert!(second.text.contains("got: ") && second.text.contains("second ask"));
    let pid = logs.pids()[0];
    assert!(alive(pid), "positive control: the warm process runs");
    live.close_sessions();
    assert_eq!(live.sessions.len(), 0);
    assert!(ends(pid).await, "the app closing closes the warm process");
    let _ = std::fs::remove_dir_all(dir);
}

/// Settings, Providers, "Launch arguments" on a chat turn: saved for Codex, they reach `codex app-server` after
/// Sequence's own arguments. Changed contract (Dec 4, full auto): Codex's own approval flag is the person's setting
/// for their agent and passes; a line Sequence cannot pass on (a control character) is not passed. Was the same
/// test with `--yolo` refused.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_turn_starts_codex_with_its_launch_arguments() {
    let dir = scratch("codex-launch-args");
    let logs = FakeLogs::new(&dir);
    let codex = fake_with_env(&dir, "fake-codex", &logs.env());
    let app = live_app(&dir, vec![("codex", codex.clone())]);
    let live = &app.live;
    live.store
        .lock()
        .unwrap()
        .set_kv(&crate::commands::launch_args_key("codex"), "--profile work")
        .unwrap();
    let thread = thread_of(live, "codex");
    let t = chat_turn(live, thread, "codex", &codex, "hello", vec![]).await;
    assert_eq!(t.outcome, fo::Outcome::Finished, "{}", t.text);
    let argv: Vec<String> = logs.spawns()[0]["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        argv.first().map(String::as_str),
        Some("app-server"),
        "{argv:?}"
    );
    assert_eq!(
        argv[argv.len() - 2..],
        ["--profile", "work"],
        "after Sequence's own: {argv:?}"
    );
    live.store
        .lock()
        .unwrap()
        .set_kv(&crate::commands::launch_args_key("codex"), "--yolo")
        .unwrap();
    assert_eq!(
        crate::commands::launch_args_of(&live.store.lock().unwrap(), "codex"),
        ["--yolo"]
    );
    // A saved line that is no longer valid is not passed on.
    live.store
        .lock()
        .unwrap()
        .set_kv(
            &crate::commands::launch_args_key("codex"),
            "--profile wo\u{7}rk",
        )
        .unwrap();
    assert!(crate::commands::launch_args_of(&live.store.lock().unwrap(), "codex").is_empty());
    live.close_sessions();
    let _ = std::fs::remove_dir_all(dir);
}

/// Settings, Providers, "Environment variables" on a chat turn: Codex's process gets the plain and the secret
/// variable; the secret is in no stored record (the device's store, the thread's messages).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_turn_starts_codex_with_its_environment_variables() {
    let dir = scratch("codex-provider-env");
    let logs = FakeLogs::new(&dir);
    let mut env = logs.env();
    env.push(("FAKE_ENV_NAMES", "OPENAI_BASE_URL,OPENAI_API_KEY".into()));
    let codex = fake_with_env(&dir, "fake-codex", &env);
    let app = live_app(&dir, vec![("codex", codex.clone())]);
    let live = &app.live;
    let vault = Arc::new(sequence_core::connectors::MemSecrets::default());
    live.set_provider_vault(vault.clone());
    {
        let s = live.store.lock().unwrap();
        crate::provider_env::set(
            &s,
            vault.as_ref(),
            "codex",
            "OPENAI_BASE_URL",
            Some("https://p.example/v1"),
            false,
        )
        .unwrap();
        crate::provider_env::set(
            &s,
            vault.as_ref(),
            "codex",
            "OPENAI_API_KEY",
            Some("planted-codex-secret"),
            false,
        )
        .unwrap();
    }
    let thread = thread_of(live, "codex");
    let t = chat_turn(live, thread, "codex", &codex, "hello", vec![]).await;
    assert_eq!(t.outcome, fo::Outcome::Finished, "{}", t.text);
    let seen = &logs.spawns()[0]["env"];
    assert_eq!(seen["OPENAI_BASE_URL"], "https://p.example/v1");
    assert_eq!(seen["OPENAI_API_KEY"], "planted-codex-secret");
    let s = live.store.lock().unwrap();
    let kv = s.kv("provider_env.codex").unwrap().unwrap_or_default();
    assert!(!kv.contains("planted-codex-secret"), "{kv}");
    let said = serde_json::to_string(&s.messages(thread, 0, 1000).unwrap()).unwrap();
    assert!(!said.contains("planted-codex-secret"));
    drop(s);
    live.close_sessions();
    let _ = std::fs::remove_dir_all(dir);
}

fn attach_api(live: &Arc<Live>, dir: &std::path::Path) -> Arc<crate::Api> {
    let api = Arc::new(crate::Api {
        store: live.store.clone(),
        trace_db_path: None,
        hub: live.hub.clone(),
        socket: dir.join("approvals.sock"),
        runs: live.run_ids.clone(),
        events: Arc::new(crate::NoEvents),
        live: std::sync::OnceLock::from(live.clone()),
    });
    live.api.set(Arc::downgrade(&api)).ok();
    api
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restart_between_acceptance_and_launch_shows_waiting_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("sequence.db");
    let app = live_app_on(
        dir.path(),
        Arc::new(Mutex::new(Store::open(&db).unwrap())),
        vec![("claude", fake_bin("fake-claude"))],
    );
    let api = attach_api(&app.live, dir.path());
    let tid = thread_of(&app.live, "claude");
    let tail = app.live.turn_tail(tid, "prior");
    api.store
        .guard()
        .add_run_message("prior", tid, "agent", "exit", "{}")
        .unwrap();
    let request = |text: &str| {
        serde_json::from_value(json!({
            "thread_id":tid.to_string(), "project":dir.path(), "model":"", "effort":"", "text":text
        }))
        .unwrap()
    };
    api.store.guard().set_status(tid, "queued").unwrap();
    for text in ["first", "second"] {
        api.v2_send_prompt_with_queue(request(text)).unwrap();
    }
    api.store.guard().set_status(tid, "done").unwrap();
    for _ in 0..200 {
        if api.queue_list(tid).unwrap().len() == 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(api.queue_list(tid).unwrap().len(), 1);
    let copy = dir.path().join("restart.db");
    rusqlite::Connection::open(&db)
        .unwrap()
        .execute("VACUUM INTO ?1", [copy.to_str().unwrap()])
        .unwrap();
    api.v2_stop_thread(tid.to_string()).unwrap();
    drop(tail);
    let restarted = live_app_on(
        dir.path(),
        Arc::new(Mutex::new(Store::open(copy).unwrap())),
        vec![],
    );
    let rows = restarted.live.store.guard().queue_list(tid).unwrap();
    assert_eq!(
        rows.iter().map(|q| q.text.as_str()).collect::<Vec<_>>(),
        ["first", "second"]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stop_when_queued_cancels_only_the_desktop_receipt() {
    let dir = tempfile::tempdir().unwrap();
    let app = live_app(dir.path(), vec![("claude", fake_bin("fake-claude"))]);
    let api = attach_api(&app.live, dir.path());
    let tid = thread_of(&app.live, "claude");
    api.store.guard().set_status(tid, "queued").unwrap();
    let other = api.queue_add(tid, "same words").unwrap();
    let req = serde_json::from_value(json!({
        "thread_id": tid.to_string(), "project": dir.path(), "model": "", "effort": "", "text": "same words"
    })).unwrap();
    assert!(api.v2_send_prompt_with_queue(req).unwrap().1.is_some());
    assert_eq!(api.queue_list(tid).unwrap().len(), 2);
    api.v2_stop_thread(tid.to_string()).unwrap();
    let rows = api.queue_list(tid).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, other.id);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stop_after_a_desktop_claim_before_registration_prevents_launch() {
    let dir = tempfile::tempdir().unwrap();
    let logs = FakeLogs::new(dir.path());
    let claude = fake_with_env(dir.path(), "fake-claude", &logs.env());
    let app = live_app(dir.path(), vec![("claude", claude)]);
    let api = attach_api(&app.live, dir.path());
    let tid = thread_of(&app.live, "claude");
    let tail = app.live.turn_tail(tid, "prior");
    {
        let s = api.store.guard();
        s.add_run_message("prior", tid, "agent", "exit", "{}")
            .unwrap();
        s.set_status(tid, "queued").unwrap();
    }
    let req = serde_json::from_value(json!({
        "thread_id": tid.to_string(), "project": dir.path(), "model": "", "effort": "", "text": "cancel me"
    })).unwrap();
    assert!(api.v2_send_prompt_with_queue(req).unwrap().1.is_some());
    api.store.guard().set_status(tid, "done").unwrap();
    // The prior turn's tail holds the next start between dequeue and registration.
    for _ in 0..200 {
        if api.queue_list(tid).unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(api.queue_list(tid).unwrap().is_empty());
    assert!(api.runs.reserve_start(tid).is_err());
    api.v2_stop_thread(tid.to_string()).unwrap();
    drop(tail);
    for _ in 0..200 {
        if api.runs.reserve_start(tid).is_ok() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(api.runs.reserve_start(tid).is_ok());
    assert!(app.live.steer_target(tid).is_none());
    assert!(logs.spawns().is_empty());
    assert!(logs.prompts().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stop_before_open_revokes_the_run_policy() {
    let dir = tempfile::tempdir().unwrap();
    let claude = fake_with_env(
        dir.path(),
        "fake-claude",
        &[("FAKE_VERSION", "1.0.0".into())],
    );
    let app = live_app(dir.path(), vec![("claude", claude)]);
    let api = attach_api(&app.live, dir.path());
    let project = dir.path().to_string_lossy().into_owned();
    let tid = api
        .store
        .guard()
        .create_thread_as("t", "claude", None, "chat", Some(&project))
        .unwrap();
    let live = app.live.clone();
    let stopped = Arc::new(Mutex::new(None));
    let seen = stopped.clone();
    // The version warning is emitted after registration and before opening the session.
    let emit = Arc::new(move |event| {
        if matches!(event, AgentEvent::Step { .. }) {
            let run = live.steer_target(tid).unwrap();
            assert!(live.hub.has_policy(&run));
            assert!(live.hub.run_root(&run).is_some());
            assert!(live.run_ids.stop_run(&run));
            *seen.guard() = Some(run);
        }
        true
    });
    api.run_agent(
        tid,
        "hello".into(),
        "claude".into(),
        Mode::Ask,
        None,
        None,
        Some(project),
        None,
        None,
        None,
        emit,
    )
    .await
    .unwrap();
    let run = stopped.guard().take().expect("stopped before open");
    assert!(!api.hub.has_policy(&run));
    assert!(api.hub.run_root(&run).is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn headless_provider_limits_refuse_a_run_even_when_the_program_is_supplied() {
    let dir = tempfile::tempdir().unwrap();
    let logs = FakeLogs::new(dir.path());
    let codex = fake_with_env(dir.path(), "fake-codex", &logs.env());
    let app = live_app(dir.path(), vec![("codex", codex.clone())]);
    let live = &app.live;
    let _api = attach_api(live, dir.path());
    live.headless_providers.set(vec!["claude".into()]).unwrap();
    assert!(live.require_provider("claude").is_ok());
    assert!(live.program_for("codex").is_none());
    let thread = thread_of(live, "codex");
    // The host refuses before a turn exists. The chat_turn fixture requires a successful open.
    let run = live.run_ids.run_id(thread, "codex");
    // Seat the run as chat_turn does, or the missing run policy rejects it first.
    live.hub.set_run_mode(&run, Mode::Auto);
    let opened = live
        .open_chat("codex", codex, thread, &run, vec![], None)
        .await;
    assert!(opened.is_err_and(|e| e.contains("codex") && e.contains("--providers")));
    assert!(logs.spawns().is_empty());
    assert!(logs.prompts().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn removing_a_provider_after_warm_checkout_keeps_the_follow_up_local() {
    let dir = tempfile::tempdir().unwrap();
    let logs = FakeLogs::new(dir.path());
    let codex = fake_with_env(dir.path(), "fake-codex", &logs.env());
    let app = live_app(dir.path(), vec![("codex", codex.clone())]);
    let live = &app.live;
    let _api = attach_api(live, dir.path());
    let thread = thread_of(live, "codex");
    let first = chat_turn(live, thread, "codex", &codex, "first ask", vec![]).await;
    assert_eq!(first.outcome, fo::Outcome::Finished);
    let withdraw = |_: &str| live.provider_choices.set(|_| Ok(vec![])).unwrap();
    let second = chat_turn_with(
        live,
        thread,
        "codex",
        &codex,
        "private follow-up",
        vec![],
        false,
        Some(&withdraw),
    )
    .await;
    let parked = live.sessions.len();
    live.close_sessions();
    assert!(second.warm);
    assert_eq!(logs.prompts(), [first.prompt]);
    assert!(matches!(second.outcome, fo::Outcome::Failed(e) if e.contains("Add codex")));
    assert_eq!(parked, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_fork_checks_the_warm_provider_even_if_the_original_is_still_selected() {
    let dir = scratch("fork-removed");
    native_resume(&dir, Some(true));
    let logs = FakeLogs::new(&dir);
    let codex = fake_with_env(&dir, "fake-codex", &logs.env());
    let app = live_app(&dir, vec![("codex", codex.clone())]);
    let live = &app.live;
    let thread = thread_of(live, "claude");
    let first = chat_turn(live, thread, "codex", &codex, "follow-up", vec![]).await;
    assert_eq!(first.outcome, fo::Outcome::Finished, "{}", first.text);
    assert_eq!(live.sessions.len(), 1);
    let _api = attach_api(live, &dir);
    live.provider_choices
        .set(|_| Ok(vec!["claude".into()]))
        .unwrap();
    let fork = live.fork_thread(thread).await;
    assert_eq!(logs.requests("thread/fork"), 0);
    assert!(fork.unwrap_err().contains("Add codex"));
    assert_eq!(live.sessions.len(), 0);
    live.close_sessions();
    let _ = std::fs::remove_dir_all(dir);
}

/// `thread_fork` (PARITY-GATE "Branch / fork"): the thread's warm session forks at the vendor; the branch it
/// continues on becomes a new stored thread, kept warm and resumable by its own session id, while the original
/// keeps its old session id and still resumes it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_warm_session_forks_into_a_new_stored_thread() {
    let dir = scratch("fork-warm");
    native_resume(&dir, Some(true));
    let logs = FakeLogs::new(&dir);
    let codex = fake_with_env(&dir, "fake-codex", &logs.env());
    let app = live_app(&dir, vec![("codex", codex.clone())]);
    let live = &app.live;
    let thread = thread_of(live, "codex");
    let first = chat_turn(live, thread, "codex", &codex, "first ask", vec![]).await;
    assert_eq!(first.outcome, fo::Outcome::Finished, "{}", first.text);
    assert_eq!(live.sessions.len(), 1, "the turn's session is warm");

    let forked = live.fork_thread(thread).await.unwrap();
    assert_ne!(forked, thread);
    assert_eq!(logs.requests("thread/fork"), 1);
    assert_eq!(
        live.sessions.len(),
        1,
        "the session stayed warm, on the new thread"
    );
    let t = live.store.lock().unwrap().thread(forked).unwrap().unwrap();
    assert_eq!(t.agent, "codex");
    // The new thread resumes the fork's own vendor session id; the original keeps its old one.
    let sid = live
        .store
        .lock()
        .unwrap()
        .kv(&format!("resume.{forked}"))
        .unwrap()
        .unwrap();
    assert!(sid.ends_with("\tthr_2"), "{sid}");
    let old = live
        .store
        .lock()
        .unwrap()
        .kv(&format!("resume.{thread}"))
        .unwrap()
        .unwrap();
    assert!(old.ends_with("\tthr_1"), "{old}");
    // A turn on the new thread is warm on the fork: no new process, no packed history.
    let next = chat_turn(live, forked, "codex", &codex, "after the fork", vec![]).await;
    assert_eq!(next.outcome, fo::Outcome::Finished, "{}", next.text);
    assert!(next.warm, "the fork is the new thread's warm session");
    assert_eq!(logs.spawns().len(), 1);
    live.close_sessions();
    let _ = std::fs::remove_dir_all(dir);
}

/// `thread_fork` with no warm session kept: the thread's stored vendor session is reopened (native resume),
/// forked there, and the original's resume record survives the reopen (it was consumed by it) for its own
/// next turn.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cold_thread_forks_through_its_stored_vendor_session() {
    let dir = scratch("fork-cold");
    native_resume(&dir, Some(true));
    let logs = FakeLogs::new(&dir);
    let codex = fake_with_env(&dir, "fake-codex", &logs.env());
    let app = live_app(&dir, vec![("codex", codex.clone())]);
    let live = &app.live;
    let thread = thread_of(live, "codex");
    let first = chat_turn(live, thread, "codex", &codex, "first ask", vec![]).await;
    assert_eq!(first.outcome, fo::Outcome::Finished, "{}", first.text);
    live.close_sessions();
    let spawns = logs.spawns().len();

    let forked = live.fork_thread(thread).await.unwrap();
    assert_eq!(logs.spawns().len(), spawns + 1, "one reopen to fork in");
    assert_eq!(
        logs.requests("thread/resume"),
        1,
        "the stored session resumed"
    );
    assert_eq!(logs.requests("thread/fork"), 1);
    let sid = live
        .store
        .lock()
        .unwrap()
        .kv(&format!("resume.{forked}"))
        .unwrap()
        .unwrap();
    assert!(sid.ends_with("\tthr_2"), "{sid}");
    let old = live
        .store
        .lock()
        .unwrap()
        .kv(&format!("resume.{thread}"))
        .unwrap()
        .unwrap();
    assert!(old.ends_with("\tthr_1"), "{old}");
    assert_eq!(live.sessions.len(), 1, "the fork is kept warm");
    live.close_sessions();
    let _ = std::fs::remove_dir_all(dir);
}

/// `thread_fork` of a thread that never ran: a plain error, nothing written, no CLI started.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_thread_with_no_session_cannot_fork() {
    let dir = scratch("fork-none");
    let logs = FakeLogs::new(&dir);
    let codex = fake_with_env(&dir, "fake-codex", &logs.env());
    let app = live_app(&dir, vec![("codex", codex)]);
    let live = &app.live;
    let thread = thread_of(live, "codex");
    let err = live.fork_thread(thread).await.unwrap_err();
    assert!(err.contains("no session"), "{err}");
    assert_eq!(
        live.store.lock().unwrap().threads().unwrap().len(),
        1,
        "no second thread was written"
    );
    assert!(logs.spawns().is_empty(), "no CLI was started");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_team_check_goes_back_to_the_agent_at_most_twice_and_a_clean_settle_resets() {
    let dir = scratch("check-fix");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let project = dir.to_string_lossy().into_owned();
    let thread = thread_of(live, "claude");
    let gate = |command: &str| sequence_core::control::Gate {
        id: "rules".into(),
        name: "Team rules".into(),
        event: "push".into(),
        branch: "*".into(),
        command: command.into(),
        timeout_secs: 20,
        blocking: true,
        enabled: true,
        run_on_settle: true,
    };
    live.store
        .lock()
        .unwrap()
        .gate_put(
            &project,
            &gate("echo src changed with no test change; exit 3"),
        )
        .unwrap();
    let queued = || -> Vec<String> {
        live.store
            .lock()
            .unwrap()
            .queue_list(thread)
            .unwrap()
            .into_iter()
            .map(|q| q.text)
            .collect()
    };
    let at = Some(project.clone());
    // Three failing settles: two fix turns (the app has no idle session here, so they queue), then only the report.
    for _ in 0..3 {
        live.settle_turn(thread, "run", at.clone(), &fo::Outcome::Finished, "", None)
            .await;
    }
    let q = queued();
    assert_eq!(q.len(), 2, "{q:?}");
    assert!(
        q[0].contains("- Team rules (exit 3):\nsrc changed with no test change"),
        "{}",
        q[0]
    );
    // Negative control: a stopped run sends nothing even below the cap.
    let other = thread_of(live, "claude");
    live.settle_turn(
        other,
        "run2",
        Some(dir.to_string_lossy().into_owned()),
        &fo::Outcome::Stopped,
        "",
        None,
    )
    .await;
    assert!(live
        .store
        .lock()
        .unwrap()
        .queue_list(other)
        .unwrap()
        .is_empty());
    // Green settles reset the count; the next red one fixes again.
    live.store
        .lock()
        .unwrap()
        .gate_put(&dir.to_string_lossy(), &gate("exit 0"))
        .unwrap();
    live.settle_turn(thread, "run", at.clone(), &fo::Outcome::Finished, "", None)
        .await;
    assert_eq!(
        live.store
            .lock()
            .unwrap()
            .kv(&crate::check_fix::key(thread))
            .unwrap()
            .as_deref(),
        Some("0")
    );
    live.store
        .lock()
        .unwrap()
        .gate_put(&dir.to_string_lossy(), &gate("exit 1"))
        .unwrap();
    live.settle_turn(thread, "run", at.clone(), &fo::Outcome::Finished, "", None)
        .await;
    assert_eq!(queued().len(), 3);
    let _ = std::fs::remove_dir_all(dir);
}

/// docs/repo-to-app-plan.md, slice 2's open item: a chat gets the app rule as a brief does. A message that asks for a new
/// app ends its turn's prompt with the rule, as the CLI receives it (here a warm session's new message), and the reply's
/// `App:` line comes back on the turn's `thread://settlement` as `app_url`. Any other message's prompt is the turn
/// prompt it always was, byte for byte, and its settlement has no `app_url`. A failover's handoff of an app turn (the
/// next agent's first prompt) ends with the rule too, and that of any other turn is unchanged.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_that_asks_for_an_app_gets_the_app_rule_and_its_app_line_reaches_the_settlement() {
    use seq_providers::brief::APP_RULE;
    use sequence_core::context::{brief_in, pack, with_noted_preamble, Setting};
    let dir = scratch("app-chat");
    let logs = FakeLogs::new(&dir);
    let claude = fake_with_env(&dir, "fake-claude", &logs.env());
    let app = live_app(&dir, vec![("claude", claude.clone())]);
    let live = &app.live;
    let settled: Arc<Mutex<Vec<Value>>> = Arc::default();
    let seen = settled.clone();
    app.heard.listen_any("thread://settlement", move |v| {
        seen.lock().unwrap().push(v);
    });
    let lead = brief_in(Setting::Chat, None);
    let thread = thread_of(live, "claude");
    let key = app_url_key(&live.store.lock().unwrap(), thread).unwrap();
    // About an app that exists: the turn prompt it always was (a fresh session, no history yet).
    let fix = "Fix a bug in the app: the total is off by one.";
    let first = chat_turn(live, thread, "claude", &claude, fix, vec![]).await;
    assert_eq!(first.outcome, fo::Outcome::Finished, "{}", first.text);
    assert_eq!(
        logs.prompts(),
        [turn_prompt(
            "claude",
            false,
            Some(&lead),
            &pack(&[], &[], fix, 24_000).prompt
        )]
    );
    // Asks for a new app: the warm session's new message, then the rule as its last paragraph. The fake CLI echoes its
    // input, so its reply carries the App line written here.
    let ask = "Turn this repository into an app I can use on my phone. Do not ask me anything.\n\
                   App: http://localhost:4391/";
    let second = chat_turn(live, thread, "claude", &claude, ask, vec![]).await;
    assert_eq!(second.outcome, fo::Outcome::Finished, "{}", second.text);
    assert!(second.warm);
    assert_eq!(
        logs.prompts()[1],
        format!("<sequence>\n{lead}\n</sequence>\n{ask}\n\n{APP_RULE}")
    );
    // A later message about the app it made: unchanged again.
    let more = "Make the buttons in the app bigger.";
    let third = chat_turn(live, thread, "claude", &claude, more, vec![]).await;
    assert_eq!(third.outcome, fo::Outcome::Finished, "{}", third.text);
    assert_eq!(
        logs.prompts()[2],
        format!("<sequence>\n{lead}\n</sequence>\n{more}")
    );
    // The turns end as `start_turn` ends them: the page hears the settlement, with the reply's App line.
    for t in [&first, &second, &third] {
        live.settle_turn(thread, &t.run_id, None, &t.outcome, &t.text, Some(&key))
            .await;
    }
    for _ in 0..200 {
        if settled.lock().unwrap().len() >= 3 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let settled = settled.lock().unwrap().clone();
    assert_eq!(settled.len(), 3, "{settled:?}");
    assert!(
        settled.iter().all(|s| s["thread_id"] == thread),
        "{settled:?}"
    );
    assert_eq!(
        settled[1]["app_url"], "http://localhost:4391/",
        "{settled:?}"
    );
    for s in [&settled[0], &settled[2]] {
        assert!(s.get("app_url").is_none(), "no App line, no app_url: {s}");
    }
    // The store keeps the announced URL for the preview after a restart; the later turn without one leaves it.
    assert_eq!(
        thread_app_url(&live.store.lock().unwrap(), thread).as_deref(),
        Some("http://localhost:4391/")
    );
    assert_eq!(
        thread_app_url(&live.store.lock().unwrap(), thread + 1),
        None
    );
    // A failover hands the turn to the next agent with the same rule; any other turn's handoff is as it was.
    let handoff =
        |user: &str| (live.failover(thread, vec![], vec![], user.into()).handoff)("claude", "");
    let log = live
        .data
        .join("runlogs")
        .join(format!("{thread}.jsonl"))
        .to_string_lossy()
        .replace('\\', "/");
    let plain = |user: &str| {
        with_noted_preamble(
            None,
            &sequence_core::context::pack_handoff_at(
                &[],
                &[],
                user,
                &sequence_core::failover::agent_label("claude"),
                "",
                24_000,
                Some(&log),
            )
            .prompt,
        )
    };
    assert_eq!(handoff(ask), format!("{}\n\n{APP_RULE}", plain(ask)));
    assert_eq!(handoff(fix), plain(fix));
    live.close_sessions();
    let _ = std::fs::remove_dir_all(dir);
}

/// After the idle timeout the warm process closes by itself, and the thread's next turn resumes natively in a new
/// process: `thread/resume` for Codex, `--resume <id>` for Claude, with no packed history either way.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn after_the_idle_timeout_the_process_closes_and_the_next_turn_resumes_natively() {
    let dir = scratch("warm-idle");
    native_resume(&dir, Some(true));
    // Claude resumes only a session whose transcript its account folder shows: an account with its own folder.
    let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
    accounts.add("claude", "Main", None, false).unwrap();
    drop(accounts);
    let (codex_dir, claude_dir) = (dir.join("codex"), dir.join("claude"));
    std::fs::create_dir_all(&codex_dir).unwrap();
    std::fs::create_dir_all(&claude_dir).unwrap();
    let codex_logs = FakeLogs::new(&codex_dir);
    let claude_logs = FakeLogs::new(&claude_dir);
    let codex = fake_with_env(&codex_dir, "fake-codex", &codex_logs.env());
    let claude = fake_with_env(&claude_dir, "fake-claude", &claude_logs.env());
    let app = live_app(
        &dir,
        vec![("codex", codex.clone()), ("claude", claude.clone())],
    );
    let live = &app.live;
    live.sessions
        .set_limits(std::time::Duration::from_millis(300), crate::sessions::CAP);
    for (agent, program, logs) in [
        ("codex", &codex, &codex_logs),
        ("claude", &claude, &claude_logs),
    ] {
        let thread = thread_of(live, agent);
        let first = chat_turn(live, thread, agent, program, "first ask", vec![]).await;
        assert_eq!(
            first.outcome,
            fo::Outcome::Finished,
            "{agent}: {}",
            first.text
        );
        until_cold(live).await;
        assert!(
            ends(logs.pids()[0]).await,
            "{agent}: the idle process was closed"
        );
        let second = chat_turn(live, thread, agent, program, "second ask", vec![]).await;
        assert_eq!(
            second.outcome,
            fo::Outcome::Finished,
            "{agent}: {}",
            second.text
        );
        assert!(!second.warm && second.resumed, "{agent}: resumed natively");
        assert_eq!(logs.spawns().len(), 2, "{agent}");
        assert!(
            !second.prompt.contains("<history>"),
            "{agent}: {}",
            second.prompt
        );
        assert_eq!(logs.prompts().last(), Some(&second.prompt), "{agent}");
        until_cold(live).await;
    }
    assert_eq!(codex_logs.requests("thread/start"), 1);
    assert_eq!(codex_logs.requests("thread/resume"), 1);
    let argv = |n: usize| -> Vec<String> {
        claude_logs.spawns()[n]["argv"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap().to_string())
            .collect()
    };
    assert!(!argv(0).contains(&"--resume".to_string()), "{:?}", argv(0));
    assert!(
        argv(1).windows(2).any(|w| w == ["--resume", "claude-s1"]),
        "{:?}",
        argv(1)
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Native resume is the default (decision D1): with no agent settings at all, a thread whose warm session closed
/// continues in the vendor's own session (`thread/resume`) without packed history. An explicit `false` still turns it
/// off, and the turn then replays the history.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn with_no_settings_a_thread_past_its_warm_session_resumes_natively() {
    let dir = scratch("warm-default-resume");
    let logs = FakeLogs::new(&dir);
    let codex = fake_with_env(&dir, "fake-codex", &logs.env());
    let app = live_app(&dir, vec![("codex", codex.clone())]);
    let live = &app.live;
    assert!(!dir.join("data").join("agent-settings.json").exists());
    live.sessions.set_limits(crate::sessions::IDLE, 0);
    let thread = thread_of(live, "codex");
    chat_turn(live, thread, "codex", &codex, "first ask", vec![]).await;
    let second = chat_turn(live, thread, "codex", &codex, "second ask", vec![]).await;
    assert_eq!(second.outcome, fo::Outcome::Finished, "{}", second.text);
    assert!(
        second.resumed && !second.warm,
        "resumed natively by default"
    );
    assert_eq!(logs.requests("thread/resume"), 1);
    assert!(!second.prompt.contains("<history>"), "{}", second.prompt);
    // The escape hatch.
    native_resume(&dir, Some(false));
    let third = chat_turn(live, thread, "codex", &codex, "third ask", vec![]).await;
    assert!(!third.resumed && !third.warm);
    assert_eq!(logs.requests("thread/resume"), 1);
    assert!(third.prompt.contains("<history>"), "{}", third.prompt);
    let _ = std::fs::remove_dir_all(dir);
}

/// A vendor session recorded before the harness contract version is never resumed: its pre-contract fingerprint
/// cannot match the current identity, the incompatible record is consumed, and the next turn starts fresh with
/// packed history. Positive control: the record that fresh turn writes does resume.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_recorded_before_the_harness_contract_version_is_not_resumed() {
    let dir = scratch("stale-harness-resume");
    let logs = FakeLogs::new(&dir);
    let codex = fake_with_env(&dir, "fake-codex", &logs.env());
    let app = live_app(&dir, vec![("codex", codex.clone())]);
    let live = &app.live;
    live.sessions.set_limits(crate::sessions::IDLE, 0);
    let thread = thread_of(live, "codex");
    let first = chat_turn(live, thread, "codex", &codex, "first ask", vec![]).await;
    assert_eq!(first.outcome, fo::Outcome::Finished, "{}", first.text);
    let key = format!("resume.{thread}");
    let line = live.store.lock().unwrap().kv(&key).unwrap().unwrap();
    let mut parts: Vec<&str> = line.split('\t').collect();
    assert_eq!(parts.len(), 5, "{line}");
    let pre_contract = parts[3]
        .strip_suffix(&format!(":harness-v{}", seq_mcp::HARNESS_CONTRACT_VERSION))
        .unwrap_or(parts[3])
        .to_string();
    parts[3] = Box::leak(pre_contract.into_boxed_str());
    live.store
        .lock()
        .unwrap()
        .set_kv(&key, &parts.join("\t"))
        .unwrap();

    let second = chat_turn(live, thread, "codex", &codex, "second ask", vec![]).await;
    assert_eq!(second.outcome, fo::Outcome::Finished, "{}", second.text);
    assert!(
        !second.resumed && !second.warm,
        "the pre-contract session is not resumed"
    );
    assert_eq!(logs.spawns().len(), 2, "a fresh process started");
    assert_eq!(
        logs.requests("thread/resume"),
        0,
        "the vendor id was not replayed"
    );
    assert!(second.prompt.contains("<history>"), "{}", second.prompt);

    let third = chat_turn(live, thread, "codex", &codex, "third ask", vec![]).await;
    assert_eq!(third.outcome, fo::Outcome::Finished, "{}", third.text);
    assert!(third.resumed && !third.warm, "the current contract resumes");
    assert_eq!(logs.requests("thread/resume"), 1);
    let _ = std::fs::remove_dir_all(dir);
}

/// The WorkingSet of `pid` (the fake CLI) and of its parent (the launcher it runs under), from PowerShell's Get-Process.
#[cfg(windows)]
fn working_set(pid: u32) -> Option<(u64, u64)> {
    let script = format!(
        "$p = Get-Process -Id {pid}; $q = Get-Process -Id (Get-CimInstance Win32_Process -Filter \"ProcessId={pid}\").ParentProcessId; \"$($p.WorkingSet64) $($q.WorkingSet64)\""
    );
    let mut c = std::process::Command::new("powershell");
    sequence_core::process::hide_console(&mut c);
    let out = c
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut n = text.split_whitespace().map(|x| x.parse::<u64>().ok());
    Some((n.next()??, n.next()??))
}

#[cfg(not(windows))]
fn working_set(_pid: u32) -> Option<(u64, u64)> {
    None
}

/// D1 scorecard: the bytes Nova sends on turn 2 of a 2-turn chat, as each fake records them, in three arms: before D1
/// (a fresh process and packed history), native resume alone (cap 0), and a warm session; and the processes each arm
/// starts. With `SEQ_WARM_REPORT` naming a file (`node scripts/measure-warm-sessions.mjs`), it also measures the
/// WorkingSet a warm fake session holds after its two turns and writes every row there as JSON.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn warm_sessions_scorecard() {
    const FIRST: &str =
        "Read src/parser.rs and say why the tokenizer drops the last line of a file.";
    const SECOND: &str = "Fix it the way you described and add a regression test for it.";
    let report = std::env::var_os("SEQ_WARM_REPORT").map(PathBuf::from);
    let mut rows = vec![];
    for agent in ["codex", "claude"] {
        for (arm, cap, resume) in [
            ("before", 0, Some(false)),
            ("native resume", 0, None),
            ("warm", crate::sessions::CAP, None),
        ] {
            let dir = scratch(&format!("warm-score-{agent}-{}", arm.replace(' ', "-")));
            native_resume(&dir, resume);
            // Claude resumes only a session its account folder shows a transcript of.
            let accounts =
                seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
            accounts.add(agent, "Main", None, false).unwrap();
            drop(accounts);
            let logs = FakeLogs::new(&dir);
            let program = fake_with_env(&dir, &format!("fake-{agent}"), &logs.env());
            let app = live_app(&dir, vec![(agent, program.clone())]);
            let live = &app.live;
            live.sessions.set_limits(crate::sessions::IDLE, cap);
            let thread = thread_of(live, agent);
            let first = chat_turn(live, thread, agent, &program, FIRST, vec![]).await;
            let second = chat_turn(live, thread, agent, &program, SECOND, vec![]).await;
            assert_eq!(second.outcome, fo::Outcome::Finished, "{agent} {arm}");
            let sent = logs.prompts();
            assert_eq!(sent.len(), 2, "{agent} {arm}");
            assert_eq!(sent[1], second.prompt, "{agent} {arm}");
            let ram = match (&report, arm) {
                (Some(_), "warm") => working_set(logs.pids()[0]),
                _ => None,
            };
            rows.push(json!({
                "agent": agent,
                "arm": arm,
                "turn1_bytes": sent[0].len(),
                "turn2_bytes": sent[1].len(),
                "turn2_tokens_est": sequence_core::context::estimate_tokens(&sent[1]),
                "turn2_history": sent[1].contains("<history>"),
                "turn2_warm": second.warm,
                "turn2_resumed": second.resumed,
                "spawns": logs.spawns().len(),
                "warm_fake_working_set": ram.map(|r| r.0),
                "warm_launcher_working_set": ram.map(|r| r.1),
            }));
            assert!(!first.warm);
            live.close_sessions();
            drop(app);
            let _ = std::fs::remove_dir_all(dir);
        }
    }
    let cell = |agent: &str, arm: &str, k: &str| {
        rows.iter()
            .find(|r| r["agent"] == agent && r["arm"] == arm)
            .unwrap()[k]
            .clone()
    };
    for agent in ["codex", "claude"] {
        let bytes = |arm| cell(agent, arm, "turn2_bytes").as_u64().unwrap();
        assert!(bytes("warm") < bytes("before"), "{agent}: {rows:?}");
        assert!(
            bytes("native resume") < bytes("before"),
            "{agent}: {rows:?}"
        );
        assert_eq!(cell(agent, "before", "turn2_history"), json!(true));
        assert_eq!(cell(agent, "native resume", "turn2_history"), json!(false));
        assert_eq!(cell(agent, "warm", "turn2_history"), json!(false));
        assert_eq!(cell(agent, "native resume", "turn2_resumed"), json!(true));
        assert_eq!(cell(agent, "warm", "turn2_warm"), json!(true));
        assert_eq!(cell(agent, "before", "spawns"), json!(2));
        assert_eq!(cell(agent, "native resume", "spawns"), json!(2));
        assert_eq!(cell(agent, "warm", "spawns"), json!(1));
    }
    if let Some(path) = report {
        std::fs::write(path, crate::json_to_string_pretty(&rows).unwrap()).unwrap();
    }
}

/// A changed model is another session: the warm one closes, the turn starts fresh with packed history, and a turn on
/// the same new model takes the new warm session.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_changed_model_closes_the_warm_session_and_starts_another() {
    let dir = scratch("warm-model");
    let logs = FakeLogs::new(&dir);
    let codex = fake_with_env(&dir, "fake-codex", &logs.env());
    let app = live_app(&dir, vec![("codex", codex.clone())]);
    let live = &app.live;
    let model = |m: &str| {
        sequence_core::providers::registry()
            .provider("codex")
            .unwrap()
            .args(m, None)
    };
    assert!(!model("gpt-6-luna").is_empty());
    let thread = thread_of(live, "codex");
    chat_turn(
        live,
        thread,
        "codex",
        &codex,
        "first ask",
        model("gpt-6-luna"),
    )
    .await;
    let second = chat_turn(
        live,
        thread,
        "codex",
        &codex,
        "second ask",
        model("gpt-6.1-sol"),
    )
    .await;
    assert_eq!(second.outcome, fo::Outcome::Finished, "{}", second.text);
    assert!(!second.warm, "another model never reuses the session");
    assert_eq!(logs.spawns().len(), 2);
    assert!(
        ends(logs.pids()[0]).await,
        "the old model's process was closed"
    );
    assert!(second.prompt.contains("<history>"), "{}", second.prompt);
    let third = chat_turn(
        live,
        thread,
        "codex",
        &codex,
        "third ask",
        model("gpt-6.1-sol"),
    )
    .await;
    assert!(third.warm);
    assert_eq!(logs.spawns().len(), 2);
    live.close_sessions();
    let _ = std::fs::remove_dir_all(dir);
}

/// Changed contract (Dec 4, full auto: a friend's run is the one run whose agent asks). A session keeps the mode it
/// started with, so the session key carries it: a friend's turn does not take the person's warm session (it starts
/// Claude anew in `default`), the friend's next turn takes that one, and the person's next turn never takes the
/// friend's. Control: two of the person's turns share one process on `bypassPermissions`. Ran on Codex until a
/// friend's Codex run was refused (Dec 5); was a_turn_that_holds_an_ask_rule_does_not_take_a_session_started_without_one
/// (#210's network pin).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_friends_turn_does_not_take_the_persons_warm_session() {
    let dir = scratch("warm-claude-friend");
    native_resume(&dir, Some(false));
    let logs = FakeLogs::new(&dir);
    let claude = fake_with_env(&dir, "fake-claude", &logs.env());
    let app = live_app(&dir, vec![("claude", claude.clone())]);
    let live = &app.live;
    let thread = thread_of(live, "claude");
    let seat = |friend: bool| {
        let run = live.run_ids.run_id(thread, "claude");
        if friend {
            live.hub.set_run_peer(&run, Mode::Auto);
        } else {
            live.hub.set_run_mode(&run, Mode::Auto);
        }
        run
    };
    // The newest process's `--permission-mode`.
    let policy = || {
        let spawns = logs.spawns();
        let argv: Vec<String> = spawns.last().unwrap()["argv"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|a| a.as_str().map(str::to_string))
            .collect();
        argv.iter()
            .position(|a| a == "--permission-mode")
            .and_then(|i| argv.get(i + 1).cloned())
            .unwrap_or_default()
    };
    let turn = |friend: bool, ask: &'static str| {
        let run = seat(friend);
        chat_turn_as(
            live,
            run,
            thread,
            "claude",
            &claude,
            ask,
            vec![],
            false,
            None,
        )
    };
    let first = turn(false, "ask 1").await;
    assert_eq!(first.outcome, fo::Outcome::Finished, "{}", first.text);
    let second = turn(false, "ask 2").await;
    assert!(second.warm, "control: the person's turns share one process");
    assert_eq!(logs.spawns().len(), 1);
    assert_eq!(policy(), "bypassPermissions");
    let third = turn(true, "ask 3").await;
    assert_eq!(third.outcome, fo::Outcome::Finished, "{}", third.text);
    assert!(
        !third.warm,
        "a friend's turn does not take the person's session"
    );
    assert_eq!(logs.spawns().len(), 2);
    assert_eq!(policy(), "default");
    // With no project folder, the person's run works in the app's folder and the friend's in an empty one of its
    // own, never the app's.
    let cwd = |i: usize| {
        let at = logs.spawns()[i]["cwd"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        std::fs::canonicalize(&at).unwrap_or_else(|_| PathBuf::from(at))
    };
    let app_cwd = std::fs::canonicalize(std::env::current_dir().unwrap()).unwrap();
    assert_eq!(cwd(0), app_cwd, "control: the person's run");
    assert_ne!(cwd(1), app_cwd, "a friend's run worked in the app's folder");
    assert!(
        cwd(1)
            .parent()
            .and_then(|p| p.parent())
            .is_some_and(|p| p.ends_with("nova-friend")),
        "{}",
        cwd(1).display()
    );
    let fourth = turn(true, "ask 4").await;
    assert!(
        fourth.warm,
        "the friend's next turn takes the friend's session"
    );
    assert_eq!(logs.spawns().len(), 2);
    let fifth = turn(false, "ask 5").await;
    assert_eq!(fifth.outcome, fo::Outcome::Finished, "{}", fifth.text);
    assert!(
        !fifth.warm,
        "the person's turn does not take the friend's session"
    );
    assert_eq!(logs.spawns().len(), 3);
    assert_eq!(policy(), "bypassPermissions");
    live.close_sessions();
    let _ = std::fs::remove_dir_all(dir);
}

/// A turn that failed leaves nothing warm: its process closes, and the next turn starts another.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_turns_session_is_not_reused() {
    let dir = scratch("warm-failed");
    let logs = FakeLogs::new(&dir);
    let mut env = logs.env();
    env.push(("FAKE_ERROR", "1".into()));
    let codex = fake_with_env(&dir, "fake-codex", &env);
    let app = live_app(&dir, vec![("codex", codex.clone())]);
    let live = &app.live;
    let thread = thread_of(live, "codex");
    let first = chat_turn(live, thread, "codex", &codex, "first ask", vec![]).await;
    assert!(
        matches!(first.outcome, fo::Outcome::Failed(_)),
        "{:?}",
        first.outcome
    );
    assert_eq!(live.sessions.len(), 0);
    assert!(
        ends(logs.pids()[0]).await,
        "the failed turn's process was closed"
    );
    let second = chat_turn(live, thread, "codex", &codex, "second ask", vec![]).await;
    assert!(!second.warm);
    assert_eq!(logs.spawns().len(), 2);
    let _ = std::fs::remove_dir_all(dir);
}

/// At most the cap of warm sessions stay open: the least recently used one closes, its thread's next turn starts
/// another process, and a thread still warm reuses its own.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn past_the_cap_the_least_recently_used_session_closes() {
    let dir = scratch("warm-cap");
    let logs = FakeLogs::new(&dir);
    let codex = fake_with_env(&dir, "fake-codex", &logs.env());
    let app = live_app(&dir, vec![("codex", codex.clone())]);
    let live = &app.live;
    live.sessions.set_limits(crate::sessions::IDLE, 2);
    let threads: Vec<i64> = (0..3).map(|_| thread_of(live, "codex")).collect();
    for t in &threads {
        chat_turn(live, *t, "codex", &codex, "first ask", vec![]).await;
    }
    assert_eq!(live.sessions.len(), 2);
    let pids = logs.pids();
    assert!(
        ends(pids[0]).await,
        "the least recently used session was closed"
    );
    assert!(alive(pids[1]) && alive(pids[2]));
    let newest = chat_turn(live, threads[2], "codex", &codex, "again", vec![]).await;
    assert!(newest.warm);
    let oldest = chat_turn(live, threads[0], "codex", &codex, "again", vec![]).await;
    assert!(!oldest.warm);
    assert_eq!(logs.spawns().len(), 4);
    live.close_sessions();
    let _ = std::fs::remove_dir_all(dir);
}

/// A warm CLI whose slot comes back a while after it closes, as a real one's does: the slot frees at the CLI's
/// `Exit`, which its event task reads after `close` returns.
struct LateExit {
    events: mpsc::Receiver<AgentEvent>,
    slot: Option<sequence_core::agent_slots::Slot>,
}

#[async_trait]
impl Session for LateExit {
    fn id(&self) -> Option<String> {
        None
    }
    fn events(&mut self) -> &mut mpsc::Receiver<AgentEvent> {
        &mut self.events
    }
    async fn prompt(&mut self, _text: &str) -> seq_providers::Result<()> {
        Ok(())
    }
    async fn steer(&mut self, _text: &str) -> seq_providers::Result<()> {
        Ok(())
    }
    async fn interrupt(&mut self) -> seq_providers::Result<()> {
        Ok(())
    }
    async fn respond(
        &mut self,
        _id: &str,
        _d: seq_providers::Decision,
    ) -> seq_providers::Result<()> {
        Ok(())
    }
    async fn fork(&mut self) -> seq_providers::Result<String> {
        Ok(String::new())
    }
    async fn close(&mut self) {
        let slot = self.slot.take();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await; // wait: the CLI's exit, read late
            drop(slot);
        });
    }
}

/// A turn waiting for a slot closes one warm session and waits for its slot, however late the CLI's exit frees it.
/// It never closes a second one meanwhile: on a 4-core runner the freed slot came a moment after `close` returned,
/// and the turn closed the next warm session too.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_waiting_for_a_slot_closes_one_warm_session_however_late_its_slot_frees() {
    let dir = scratch("warm-slot-late");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let slots = sequence_core::agent_slots::global();
    // The smallest machine's cap: a turn at the top takes a slot only while the deeper levels keep their reserve.
    slots.set_cap(sequence_core::agent_slots::MIN_CAP);
    let mut thread = 0;
    while let Some(slot) = slots.try_acquire(0) {
        thread += 1;
        let warm = crate::sessions::Warm {
            key: crate::sessions::Key {
                thread_id: thread,
                agent: "codex".into(),
                account_id: "acc".into(),
                cwd: dir.display().to_string(),
                config_id: String::new(),
            },
            session: Box::new(LateExit {
                events: mpsc::channel(1).1,
                slot: Some(slot),
            }),
            identity: format!("warm-{thread}"),
            session_event: None,
            last_used: std::time::Instant::now(),
        };
        assert!(live
            .sessions
            .put(warm, std::time::Instant::now())
            .is_empty());
    }
    assert!(
        thread >= 2,
        "control: every slot a turn may take is held by a warm session"
    );
    let slot = live
        .agent_slot(thread + 1, 0, None, None)
        .await
        .expect("the turn gets the closed session's slot");
    assert_eq!(
        live.sessions.len(),
        thread as usize - 1,
        "one warm session closed for the one turn"
    );
    drop(slot);
    live.close_sessions();
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn first_sync_while_waiting_for_a_slot_restores_the_local_status() {
    let dir = scratch("warm-slot-sync");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let slots = sequence_core::agent_slots::global();
    let held: Vec<_> = std::iter::from_fn(|| slots.try_acquire(0)).collect();
    let id = live
        .store
        .guard()
        .create_thread("Local", "claude", None)
        .unwrap();
    // The turn receipt marks it running before a slot wait. Queued -> idle is an illegal status move.
    let status = || live.store.guard().thread(id).unwrap().unwrap().status;
    assert_eq!(status(), "idle");
    live.store.guard().set_status(id, "running").unwrap();
    assert_eq!(status(), "running");
    assert_eq!(live.store.guard().thread_uid(id).unwrap(), None);
    let waiting = live.agent_slot(id, 0, None, None);
    tokio::pin!(waiting);
    tokio::select! {
        biased;
        _ = &mut waiting => panic!("no slot is free"),
        _ = tokio::task::yield_now() => {}
    }
    assert_eq!(status(), "queued");
    live.store
        .guard()
        .sync_uid("thread", &id.to_string())
        .unwrap();
    assert!(live.store.guard().thread_uid(id).unwrap().is_some());
    drop(held);
    drop(waiting.await.unwrap());
    assert_eq!(status(), "running");
    let _ = std::fs::remove_dir_all(dir);
}

/// Stop closes the session: a turn stopped while it runs never leaves it warm, and Stop on an idle thread closes its
/// warm session.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stop_closes_the_session() {
    let dir = scratch("warm-stop");
    let logs = FakeLogs::new(&dir);
    let codex = fake_with_env(&dir, "fake-codex", &logs.env());
    let app = live_app(&dir, vec![("codex", codex.clone())]);
    let live = &app.live;
    // fake-codex never completes a turn that says "hold".
    let held = thread_of(live, "codex");
    let stopped = chat_turn_with(live, held, "codex", &codex, "hold on", vec![], true, None).await;
    assert_eq!(stopped.outcome, fo::Outcome::Stopped);
    assert_eq!(live.sessions.len(), 0);
    assert!(
        ends(logs.pids()[0]).await,
        "the stopped turn's process was closed"
    );
    let idle = thread_of(live, "codex");
    chat_turn(live, idle, "codex", &codex, "first ask", vec![]).await;
    assert_eq!(live.sessions.len(), 1);
    let pid = logs.pids()[1];
    assert!(alive(pid), "positive control: the warm process runs");
    live.close_thread_session(idle).await;
    assert_eq!(live.sessions.len(), 0);
    assert!(
        ends(pid).await,
        "Stop on an idle thread closed its warm process"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// An idle warm process is no run a CLI update waits for, yet it holds the program's files open (on Windows a running
/// program cannot be replaced): updating or resolving a CLI closes that agent's warm sessions first, and only them.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cli_update_closes_that_agents_warm_sessions_first() {
    let dir = scratch("warm-update");
    let (codex_dir, claude_dir) = (dir.join("codex"), dir.join("claude"));
    std::fs::create_dir_all(&codex_dir).unwrap();
    std::fs::create_dir_all(&claude_dir).unwrap();
    let (codex_logs, claude_logs) = (FakeLogs::new(&codex_dir), FakeLogs::new(&claude_dir));
    let codex = fake_with_env(&codex_dir, "fake-codex", &codex_logs.env());
    let claude = fake_with_env(&claude_dir, "fake-claude", &claude_logs.env());
    let app = live_app(
        &dir,
        vec![("codex", codex.clone()), ("claude", claude.clone())],
    );
    let live = &app.live;
    let (a, b) = (thread_of(live, "codex"), thread_of(live, "claude"));
    chat_turn(live, a, "codex", &codex, "first ask", vec![]).await;
    chat_turn(live, b, "claude", &claude, "first ask", vec![]).await;
    assert_eq!(live.sessions.len(), 2);
    let (codex_pid, claude_pid) = (codex_logs.pids()[0], claude_logs.pids()[0]);
    assert!(alive(codex_pid), "positive control: the warm process runs");
    live.close_agent_sessions("codex").await;
    assert!(
        ends(codex_pid).await,
        "the updated CLI's warm process was closed"
    );
    assert!(alive(claude_pid), "another agent's warm session stays");
    assert_eq!(live.sessions.len(), 1);
    live.close_sessions();
    let _ = std::fs::remove_dir_all(dir);
}

/// A warm session whose CLI ended or spoke while it waited is not given a turn: it is closed and the turn opens fresh.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_warm_session_whose_process_ended_is_closed_not_reused() {
    struct Ended {
        events: mpsc::Receiver<AgentEvent>,
        closed: Arc<std::sync::atomic::AtomicBool>,
    }
    #[async_trait]
    impl Session for Ended {
        fn id(&self) -> Option<String> {
            None
        }
        fn events(&mut self) -> &mut mpsc::Receiver<AgentEvent> {
            &mut self.events
        }
        async fn prompt(&mut self, _text: &str) -> seq_providers::Result<()> {
            Err(seq_providers::Error::Closed)
        }
        async fn steer(&mut self, _text: &str) -> seq_providers::Result<()> {
            Ok(())
        }
        async fn interrupt(&mut self) -> seq_providers::Result<()> {
            Ok(())
        }
        async fn respond(
            &mut self,
            _id: &str,
            _d: sequence_core::approval::Decision,
        ) -> seq_providers::Result<()> {
            Ok(())
        }
        async fn fork(&mut self) -> seq_providers::Result<String> {
            Ok(String::new())
        }
        async fn close(&mut self) {
            self.closed.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }
    let dir = scratch("warm-ended");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let key = crate::sessions::Key {
        thread_id: 7,
        agent: "codex".into(),
        account_id: "acc".into(),
        cwd: "C:/p".into(),
        config_id: "cfg".into(),
    };
    for last in [
        AgentEvent::Exit {
            code: None,
            duration_ms: 0,
            stderr_tail: String::new(),
            termination: Some(seq_providers::ExitTermination::Unexpected),
        },
        AgentEvent::Error {
            message: "late".into(),
        },
    ] {
        let (tx, events) = mpsc::channel(4);
        tx.send(last).await.unwrap();
        let closed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        live.sessions.put(
            crate::sessions::Warm {
                key: key.clone(),
                session: Box::new(Ended {
                    events,
                    closed: closed.clone(),
                }),
                identity: "t7-codex-warm".into(),
                session_event: None,
                last_used: std::time::Instant::now(),
            },
            std::time::Instant::now(),
        );
        live.secret_for("t7-codex-warm");
        assert!(live.take_warm(&key, "t7-run", None).await.is_none());
        assert!(closed.load(std::sync::atomic::Ordering::SeqCst));
        assert_eq!(live.sessions.len(), 0);
        assert!(
            live.secrets.lock().unwrap().get("t7-codex-warm").is_none(),
            "its harness identity is released"
        );
    }
    // Control: a quiet one is taken, with the usage it reported after its turn carried into the next.
    let (tx, events) = mpsc::channel(4);
    let usage = AgentEvent::Usage {
        input_tokens: 1,
        output_tokens: 1,
        cache_read_tokens: 0,
        cache_creation_tokens: 0,
        reasoning_tokens: 0,
        context_tokens: 0,
        context_window: 0,
        calls: Default::default(),
        cost_micro_usd: None,
    };
    tx.send(usage).await.unwrap();
    live.sessions.put(
        crate::sessions::Warm {
            key: key.clone(),
            session: Box::new(Ended {
                events,
                closed: Arc::default(),
            }),
            identity: "t7-codex-warm".into(),
            session_event: None,
            last_used: std::time::Instant::now(),
        },
        std::time::Instant::now(),
    );
    let opened = live.take_warm(&key, "t7-run", None).await.unwrap();
    assert!(opened.warm);
    assert_eq!(opened.keep.as_ref().unwrap().carry.len(), 1);
    assert_eq!(live.current_run("t7-codex-warm"), "t7-run");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn late_app_line_cannot_announce_a_preview_for_a_replacement_thread() {
    let dir = scratch("late-app");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let old = thread_of(live, "claude");
    let key = app_url_key(&live.store.lock().unwrap(), old).unwrap();
    assert!(live.store.lock().unwrap().discard_thread(old).unwrap());
    let new = thread_of(live, "claude");
    assert_eq!(new, old);
    assert_ne!(app_url_key(&live.store.lock().unwrap(), new).unwrap(), key);
    let notice = live
        .settle_turn(
            old,
            "late",
            None,
            &fo::Outcome::Finished,
            "App: http://localhost:4391/",
            Some(&key),
        )
        .await;
    assert_eq!(notice.app_url, None);
    assert_eq!(thread_app_url(&live.store.lock().unwrap(), new), None);
    let _ = std::fs::remove_dir_all(dir);
}
