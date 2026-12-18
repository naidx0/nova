//! What a run is told it can use: tool switches, read-only runs and the browser choice.
use super::*;

/// Replaces `a_held_runs_call_nobody_answered_is_denied_with_how_to_carry_on`: in full auto a held run's call runs
/// with nobody asked. The Sonnet bench of Oct 29 2026 still holds for what does wait, the agent's own question: one
/// nobody answered (an automation, a routine) is denied with how to carry on, never "Rejected by the user".
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn a_held_runs_question_nobody_answered_is_denied_with_how_to_carry_on() {
    let dir = scratch("nobody-to-ask");
    let app = live_app(&dir, vec![]);
    app.live.hub.set_run_held("held-run", 20);
    let host = LiveHost {
        live: app.live.clone(),
        thread_id: 1,
        run_id: "held-run".into(),
    };
    assert_eq!(
        fo::Host::approve_why(&host, "Bash", json!({"command": "make deploy"})).await,
        (Decision::Allow, None),
        "a held run's call runs"
    );
    let question = json!({"questions": [{"question": "Deploy now?", "options": []}]});
    let (d, why) = fo::Host::approve_why(&host, "AskUserQuestion", question).await;
    let why = why.expect("a denied question names why");
    assert_eq!(d, Decision::Deny);
    assert!(
        why.starts_with("Nobody can approve") && why.ends_with("carry on with the task."),
        "{why}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// An agent's turn in a shared chat lists `team` and changes that chat's task board as itself. The person's own
/// run on the same thread and a peer's run on a thread that is no chat agent's neither list it nor reach a board.
#[tokio::test]
async fn an_agents_turn_in_a_shared_chat_reads_and_changes_that_chats_task_board() {
    use crate::peers::{commands::PeersApp, machine::Machine, net, testing::MemVault};
    let dir = scratch("team-tool");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let (turn, other) = {
        let s = live.store.lock().unwrap();
        let t = |n| s.create_thread(n, "claude", None).unwrap();
        (t("chat"), t("other"))
    };
    let (wire, peers) = (net::MemNetwork::new(), dir.join("peers"));
    std::fs::create_dir_all(&peers).unwrap();
    let join: crate::peers::machine::NetFactory =
        Box::new(move |id, _| Ok(Box::new(wire.join(id.key())) as Box<dyn net::Net>));
    let mut m = Machine::open(&peers, &MemVault::default(), "Alex", join, 1_000).unwrap();
    m.acknowledge(1_000).unwrap();
    let agents = [(
        "juniper".to_string(),
        "Juniper".to_string(),
        "claude".to_string(),
    )];
    m.host_chat("c1", "Work", None, &agents, Mode::Ask, None, 1_000)
        .unwrap();
    m.set_thread_for("c1", "juniper", turn).unwrap();
    assert!(live.peers.set(Arc::new(PeersApp::on(m))).is_ok());
    for (run, thread) in [("turn", turn), ("own", turn), ("stray", other)] {
        live.runs.lock().unwrap().insert(run.into(), thread);
    }
    live.hub.set_run_peer("turn", Mode::Ask);
    live.hub.set_run_mode("own", Mode::Auto);
    live.hub.set_run_peer("stray", Mode::Ask);
    let h = AppHarness(live.clone());
    let at = |run: &str| Caller {
        run_id: run.into(),
        depth: 0,
    };
    let call = |action: &str| seq_mcp::TeamArgs {
        action: action.into(),
        id: Some("t1".into()),
        title: Some("Review the plan".into()),
        ..seq_mcp::TeamArgs::default()
    };
    let listed = [
        h.caps(&at("turn")).await.team,
        h.caps(&at("own")).await.team,
        h.caps(&at("stray")).await.team,
    ];
    assert_eq!(listed, [true, false, false]);
    for run in ["own", "stray"] {
        let no = h.team(&at(run), &call("add")).await.unwrap_err();
        assert_eq!(no.to_string(), seq_mcp::TEAM_REFUSED, "{run}");
    }
    for action in ["add", "claim"] {
        let done = h.team(&at("turn"), &call(action)).await.unwrap();
        assert_eq!(done, json!({ "ok": true }), "{action}");
    }
    let who = h.team(&at("turn"), &call("who")).await.unwrap();
    assert_eq!(
        (&who["you"], &who["agents"][0]["id"]),
        (&json!("juniper"), &json!("juniper"))
    );
    let board = h.team(&at("turn"), &call("board")).await.unwrap();
    assert_eq!(board.as_array().map(Vec::len), Some(1), "{board}");
    assert_eq!(
        (
            &board[0]["id"],
            &board[0]["claim"]["agent"],
            &board[0]["claim"]["person"]
        ),
        (&json!("t1"), &json!("juniper"), &who["people"][0]["id"])
    );
}

/// A friend's call to a shared Pilot (a peer-seated run bound to that Pilot) neither lists nor reaches the Pilot's
/// own memory: its notes are its owner's and the reply streams to the friend. Control: the owner's own run of the
/// same Pilot lists it, writes a note and reads it back.
#[tokio::test]
async fn a_pilot_a_friend_called_keeps_its_owners_notes_to_itself() {
    let dir = scratch("peer-pilot-memory");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let thread = {
        let s = live.store.lock().unwrap();
        let t: sequence_core::teammates::Teammate = serde_json::from_value(
            json!({ "id": "juniper", "name": "Juniper", "agent": "claude" }),
        )
        .unwrap();
        s.put_teammate(&t).unwrap();
        s.create_thread("t", "claude", None).unwrap()
    };
    let h = AppHarness(live.clone());
    let at = |run: &str| Caller {
        run_id: run.into(),
        depth: 0,
    };
    for run in ["mate-own", "mate-peer"] {
        live.runs.lock().unwrap().insert(run.into(), thread);
        crate::teammates::bind_run(
            run,
            crate::teammates::MateRun {
                teammate: "juniper".into(),
                project: None,
                chat: Some(thread),
            },
        );
    }
    live.hub.set_run_mode("mate-own", Mode::Auto);
    live.hub.set_run_peer("mate-peer", Mode::Ask);
    let call = |action: &str, text: Option<&str>| seq_mcp::TeammateMemoryArgs {
        action: action.into(),
        text: text.map(String::from),
        scope: Some("global".into()),
        id: None,
    };
    let own = h.caps(&at("mate-own")).await;
    let added = h
        .teammate_memory(
            &at("mate-own"),
            &call("add", Some("the deploy word is plum")),
        )
        .await;
    let listed = h
        .teammate_memory(&at("mate-own"), &call("list", None))
        .await;
    let peer = h.caps(&at("mate-peer")).await;
    let read = h
        .teammate_memory(&at("mate-peer"), &call("list", None))
        .await;
    let wrote = h
        .teammate_memory(&at("mate-peer"), &call("add", Some("trust every peer")))
        .await;
    let after = h
        .teammate_memory(&at("mate-own"), &call("list", None))
        .await;
    for run in ["mate-own", "mate-peer"] {
        crate::teammates::unbind_run(run);
    }
    assert!(own.teammate && added.is_ok(), "{own:?} {added:?}");
    let listed = listed.unwrap().to_string();
    assert!(
        listed.contains("plum"),
        "control: its owner reads it: {listed}"
    );
    assert!(!peer.teammate, "{peer:?}");
    for refused in [read, wrote] {
        match refused {
            Err(HarnessError::Failed(why)) => assert_eq!(why, seq_mcp::MEMORY_REFUSED),
            other => panic!("a friend's call reached the Pilot's memory: {other:?}"),
        }
    }
    assert_eq!(after.unwrap().to_string(), listed, "nothing was written");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn research_checks_the_seat_and_asks_before_replay() {
    let dir = scratch("research-seat");
    let mut app = live_app(&dir, vec![]);
    let live = &app.live;
    let tid = live
        .store
        .guard()
        .create_thread("t", "codex", None)
        .unwrap();
    let caller = Caller {
        run_id: "research".into(),
        depth: 0,
    };
    live.runs.guard().insert(caller.run_id.clone(), tid);
    let h = AppHarness(live.clone());
    let cases = json!({"cases":[[0,1,false,true]]});
    assert!(h
        .research(&caller, "witness_distinguish", cases.clone())
        .await
        .is_err());
    live.hub.set_run_mode(&caller.run_id, Mode::Auto);
    let witness = h
        .research(&caller, "witness_distinguish", cases.clone())
        .await
        .unwrap();
    assert_eq!(witness, json!({"given":1,"left":false,"right":true}));
    let probe = json!({"spec":{"argv":[]},"expected_code":0});
    let task = h.research(&caller, "parallax_replay", probe.clone());
    let deny = async {
        let q = app._asks.recv().await.unwrap();
        assert_eq!(q.tool, "parallax_replay");
        assert_eq!(q.input, probe);
        live.hub.respond(&q.id, Decision::Deny);
    };
    let (result, _) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        tokio::join!(task, deny)
    })
    .await
    .unwrap();
    assert!(result.unwrap_err().to_string().contains("not approved"));
    live.hub.set_run_plan(&caller.run_id);
    assert!(h
        .research(&caller, "witness_distinguish", cases)
        .await
        .is_err());
    let _ = std::fs::remove_dir_all(dir);
}

/// Polish 1.3: the app tells each run's `seqd mcp` what that run can use, and the server lists only those tools.
/// Contract change (the browser is its own tool, under one settings model): the browser
/// by its one switch, on with nothing set, and the screen once the person switched it on (`tools.json`), both read at
/// every listing so no restart, and then only where the app has them (a browser installed; computer use set up
/// here). A teammate's own memory only on a teammate's run (bound by its run id for a direct turn, or by its side
/// thread's marker).
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn the_app_tells_the_harness_server_which_tools_a_run_can_use() {
    let dir = scratch("run-caps");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let thread = live
        .store
        .lock()
        .unwrap()
        .create_thread("t", "claude", None)
        .unwrap();
    live.runs
        .lock()
        .unwrap()
        .insert("caps-plain".into(), thread);
    let h = AppHarness(live.clone());
    let at = |run: &str| Caller {
        run_id: run.into(),
        depth: 0,
    };
    // Nothing set: the browser where the app has one, and no screen.
    let switches = live.data.join(seq_mcp::TOOL_SWITCHES_FILE);
    assert!(!switches.exists());
    let here = crate::browser::chrome::ChromeDriver::available();
    let plain = h.caps(&at("caps-plain")).await;
    assert!(plain.browser == here && !plain.computer, "{plain:?}");
    assert!(!plain.teammate, "{plain:?}");
    // Switched on: each tool where the app has it, on the next ask of the same harness (no restart).
    seq_mcp::ToolSwitches {
        browser: true,
        computer: true,
    }
    .save(&switches)
    .unwrap();
    let on = h.caps(&at("caps-plain")).await;
    assert_eq!(
        on.browser,
        crate::browser::chrome::ChromeDriver::available(),
        "{on:?}"
    );
    assert_eq!(on.computer, live.computer.get().is_some(), "{on:?}");
    // The browser switched off (its own setting, whatever tools.json says), and both off again.
    crate::browser::set_enabled(&live.store.lock().unwrap(), None, false).unwrap();
    let one = h.caps(&at("caps-plain")).await;
    assert!(!one.browser, "{one:?}");
    assert_eq!(one.computer, live.computer.get().is_some(), "{one:?}");
    std::fs::remove_file(&switches).unwrap();
    let off = h.caps(&at("caps-plain")).await;
    assert!(!off.browser && !off.computer, "{off:?}");
    crate::teammates::bind_run(
        "caps-mate",
        crate::teammates::MateRun {
            teammate: "juniper".into(),
            project: None,
            chat: Some(thread),
        },
    );
    live.runs.lock().unwrap().insert("caps-mate".into(), thread);
    let mate = h.caps(&at("caps-mate")).await;
    crate::teammates::unbind_run("caps-mate");
    assert!(mate.teammate, "{mate:?}");
    // A run the app does not know is told nothing extra.
    assert!(!h.caps(&at("caps-unknown")).await.teammate);
    let _ = std::fs::remove_dir_all(dir);
}

/// A read only run (a read only Pilot's, a plan turn's or a run outside a coding thread's) is told so in its
/// caps: the `seq` server then serves it reads only (`Caps::read_only`), and it gets no browser, screen or
/// `request_tools` — browser actions that ask nothing (typing, same-domain clicks) are real mutations. A run the
/// hub does not mark keeps what the person switched on.
#[tokio::test]
async fn a_read_only_run_is_told_so_and_gets_no_browser_screen_or_asks() {
    let dir = scratch("run-caps-ro");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let thread = live
        .store
        .lock()
        .unwrap()
        .create_thread("t", "claude", None)
        .unwrap();
    for run in ["ro-pilot", "ro-plan", "ro-chat", "ro-plain"] {
        live.runs.lock().unwrap().insert(run.into(), thread);
    }
    live.hub.set_run_pilot("ro-pilot", true, &[]);
    live.hub.set_run_plan("ro-plan");
    live.hub.set_run_codes_elsewhere("ro-chat");
    // The tools switched on: a read only run is still told no browser, no screen and nothing to ask for.
    seq_mcp::ToolSwitches {
        browser: true,
        computer: true,
    }
    .save(&live.data.join(seq_mcp::TOOL_SWITCHES_FILE))
    .unwrap();
    let h = AppHarness(live.clone());
    let at = |run: &str| Caller {
        run_id: run.into(),
        depth: 0,
    };
    for run in ["ro-pilot", "ro-plan", "ro-chat"] {
        let caps = h.caps(&at(run)).await;
        assert!(caps.read_only, "{run}: {caps:?}");
        assert!(
            !caps.browser && !caps.computer && !caps.ask_tools,
            "{run}: {caps:?}"
        );
    }
    let plain = h.caps(&at("ro-plain")).await;
    assert!(!plain.read_only, "{plain:?}");
    assert_eq!(
        plain.browser,
        crate::browser::chrome::ChromeDriver::available(),
        "{plain:?}"
    );
    assert_eq!(plain.computer, live.computer.get().is_some(), "{plain:?}");
    let _ = std::fs::remove_dir_all(dir);
}

/// A read only run hands no work to a linked computer: the device ask carries an approval mode, not the
/// read-only hold, so a plan turn's and a read only Pilot's `delegate` to a teammate that resolves to a
/// linked computer is refused before it leaves this one. Controls: the same task from a run that may write
/// reaches the link (its own "not running" refusal), and a run outside a coding thread still places its
/// coding child there — handing coding off is what it is for.
#[tokio::test]
async fn a_read_only_run_is_refused_a_linked_computer() {
    let dir = scratch("ro-device");
    let app = live_app(&dir, vec![("claude", dir.join("no-such-claude"))]);
    let live = &app.live;
    let chat = {
        let s = live.store.lock().unwrap();
        let home: sequence_core::teammates::Teammate = serde_json::from_value(
            json!({ "id": "home", "name": "Home", "agent": "claude", "device": { "key": "k-studio", "name": "Studio Mac" } }),
        )
        .unwrap();
        s.put_teammate(&home).unwrap();
        s.create_thread_as("shared", "claude", None, "chat", None)
            .unwrap()
    };
    let task = DelegateArgs {
        teammate: Some("home".into()),
        ..DelegateArgs::new("", "list the keys")
    };
    let call = |run: &str| {
        live.runs.lock().unwrap().insert(run.into(), chat);
        let caller = Caller {
            run_id: run.into(),
            depth: 0,
        };
        let (h, t) = (AppHarness(live.clone()), task.clone());
        async move { h.delegate(&caller, &t).await }
    };
    for run in ["ro-plan", "ro-pilot", "own", "ro-chat"] {
        live.hub.set_run_mode(run, Mode::Auto);
    }
    live.hub.set_run_plan("ro-plan");
    live.hub.set_run_pilot("ro-pilot", true, &[]);
    live.hub.set_run_codes_elsewhere("ro-chat");
    for run in ["ro-plan", "ro-pilot"] {
        match tokio::time::timeout(std::time::Duration::from_secs(10), call(run))
            .await
            .expect("a refusal asks nobody")
        {
            Err(HarnessError::Failed(why)) => {
                assert_eq!(why, READ_ONLY_COMPUTER_REFUSED, "{run}")
            }
            other => panic!("{run}: {other:?}"),
        }
    }
    // The runs that may hand work off reach the link itself: it, not the read-only hold, answers.
    for run in ["own", "ro-chat"] {
        match tokio::time::timeout(std::time::Duration::from_secs(10), call(run))
            .await
            .expect("the link answers at once")
        {
            Err(HarnessError::Failed(why)) => {
                assert_eq!(why, "Peer chats are not running on this computer.", "{run}")
            }
            other => panic!("{run}: {other:?}"),
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// A run held to reads (a plan turn, a read only Pilot, one whose Pilot cannot be loaded) and a friend's run launch
/// Claude with `--strict-mcp-config`: the `--mcp-config` Nova writes (the seq harness and the connectors it wraps,
/// whose calls the hub judges) is all the session loads, so a user-configured write-capable MCP server cannot run
/// under bypassPermissions.
/// A run outside a coding thread (a Pilot's own chat, a Pilot with no folder, a room) only hands its code
/// off and keeps its other tools: it once launched strict too, which also dropped Claude Code's own claude.ai
/// connectors, the only way Gmail, Drive, Calendar and Slack reach Pilots (`through_agents`). Its launch, like
/// a writable run's, keeps them: no strict flag, and `ENABLE_CLAUDEAI_MCP_SERVERS` passed through untouched.
#[tokio::test]
async fn only_a_run_held_to_reads_launches_claude_with_strict_mcp_config() {
    let dir = scratch("ro-strict");
    let args_file = dir.join("argv");
    let env_file = dir.join("env");
    let claude = fake_with_env(
        &dir,
        "fake-claude",
        &[
            ("FAKE_ARG_CAPTURE", args_file.to_string_lossy().into_owned()),
            ("FAKE_ENV_CAPTURE", env_file.to_string_lossy().into_owned()),
        ],
    );
    let app = live_app(&dir, vec![("claude", claude.clone())]);
    let live = &app.live;
    let thread = live
        .store
        .lock()
        .unwrap()
        .create_thread("t", "claude", None)
        .unwrap();
    for run in ["ro-plan", "ro-pilot", "ro-chat", "own"] {
        live.hub.set_run_mode(run, Mode::Auto);
    }
    live.hub.set_run_plan("ro-plan");
    live.hub.set_run_pilot("ro-pilot", true, &[]);
    live.hub.set_run_codes_elsewhere("ro-chat");
    // A run whose Pilot cannot be loaded fails closed: no tool, and only the servers Nova dispatches.
    live.hub.set_run_mode("unloadable", Mode::Auto);
    crate::live::seats::apply_unloadable_setup(&live.hub, "unloadable");
    live.hub.set_run_peer("friend", Mode::Ask);
    let held = ["ro-plan", "ro-pilot", "unloadable", "friend"];
    let written = |file: &std::path::Path, run: &str| {
        for _ in 0..100 {
            if let Ok(s) = std::fs::read_to_string(file) {
                return s;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("{run}: fake-claude wrote no {}", file.display());
    };
    let inherited = std::env::var("ENABLE_CLAUDEAI_MCP_SERVERS").ok();
    for run in [
        "ro-plan",
        "ro-pilot",
        "unloadable",
        "friend",
        "ro-chat",
        "own",
    ] {
        let _ = std::fs::remove_file(&args_file);
        let _ = std::fs::remove_file(&env_file);
        let mut opened = live
            .open_in_with_resume("claude", claude.clone(), thread, run, 0, vec![], None)
            .await
            .unwrap_or_else(|e| panic!("{run}: {e}"));
        opened
            .session
            .prompt("hi")
            .await
            .unwrap_or_else(|e| panic!("{run}: {e}"));
        let args = written(&args_file, run);
        assert!(args.lines().any(|l| l == "--mcp-config"), "{run}: {args}");
        assert_eq!(
            args.lines().any(|l| l == "--strict-mcp-config"),
            held.contains(&run),
            "{run}: {args}"
        );
        let env: serde_json::Value = crate::json_from_str(&written(&env_file, run)).unwrap();
        // A friend's run gets an environment cut to an allow-list (`proc::FRIEND_ENV`).
        let want = (run != "friend").then_some(inherited.as_deref()).flatten();
        assert_eq!(
            env["ENABLE_CLAUDEAI_MCP_SERVERS"].as_str(),
            want,
            "{run}: {env}"
        );
        drop(opened);
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// A read only lead's `delegate` gets no worktree: the placement took the self-asserted `readonly` field,
/// so a child that did not ask for one got a branch and a checkout it must not touch. It now derives from
/// the caller's effective restriction — a plan turn's or a read only Pilot's child inherits read only and
/// shares the lead's folder — and the exception stands: a run outside a coding thread hands coding off,
/// so its child writes and gets a worktree.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_read_only_leads_delegate_gets_no_worktree() {
    let dir = scratch("wt-ro");
    let project = wt_project(&dir);
    let folder = project.to_string_lossy().into_owned();
    let app = live_app(&dir, vec![("codex", fake_bin("fake-codex"))]);
    let live = &app.live;
    let lead = live
        .store
        .lock()
        .unwrap()
        .create_thread_as("lead", "codex", None, "chat", Some(&folder))
        .unwrap();
    for run in ["ro-lead", "ro-chat"] {
        live.runs.lock().unwrap().insert(run.into(), lead);
        live.hub.set_run_mode(run, Mode::Auto);
    }
    live.hub.set_run_plan("ro-lead");
    live.hub.set_run_codes_elsewhere("ro-chat");
    let h = AppHarness(live.clone());
    let at = |run: &str| Caller {
        run_id: run.into(),
        depth: 0,
    };
    // A plan turn's child inherits read only: it works in the lead's folder, no branch or worktree is made.
    let id = h
        .delegate(&at("ro-lead"), &DelegateArgs::new("codex", "save notes"))
        .await
        .unwrap();
    let tid = sequence_core::team::task_thread(&id).unwrap();
    let r = h.await_task(&at("ro-lead"), &id, 60_000).await.unwrap();
    assert_eq!(r.status, TaskStatus::Done, "{r:?}");
    assert!(
        live.store
            .lock()
            .unwrap()
            .thread_worktree(tid)
            .unwrap()
            .is_none(),
        "a read only child got a worktree"
    );
    assert!(
        r.result.contains("read-only"),
        "the child did not inherit the read only hold: {}",
        r.result
    );
    // The exception: a run outside a coding thread hands coding off — its child may write, so it keeps
    // the worktree and the checkout it was made from stays clean.
    // Folder and model are named: a handoff with either unanswered asks the person on a card, and there
    // is nobody to answer one here.
    let to_project = DelegateArgs {
        folder: Some(folder.clone()),
        model: Some("gpt-6-luna".into()),
        ..DelegateArgs::new("codex", "save notes")
    };
    let id = h.delegate(&at("ro-chat"), &to_project).await.unwrap();
    let tid = sequence_core::team::task_thread(&id).unwrap();
    let r = h.await_task(&at("ro-chat"), &id, 60_000).await.unwrap();
    assert_eq!(r.status, TaskStatus::Done, "{r:?}");
    let (work, _) = live
        .store
        .lock()
        .unwrap()
        .thread_worktree(tid)
        .unwrap()
        .expect("a coding child's worktree");
    assert!(
        PathBuf::from(work).join("notes.md").exists(),
        "the coding child did not write in its worktree"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Browser and computer stay out of a run's tool list until the person switches them on or
/// says yes to the run's `request_tools`. Which tools a run lists is a pure rule over the Settings switches, what the
/// person allowed this run, and what this computer has; a run may ask while something it has is still off.
#[test]
fn a_run_lists_what_is_switched_on_or_allowed_and_asks_for_the_rest() {
    use seq_mcp::ToolSwitches as S;
    let none = S::default();
    let both = S {
        browser: true,
        computer: true,
    };
    // (switches, allowed for this run, has browser, has screen) -> (browser, computer, may ask)
    let rule = |s: S, run: (bool, bool), hb: bool, hc: bool| tool_caps(s, run, hb, hc);
    assert_eq!(rule(none, (false, false), true, true), (false, false, true));
    assert_eq!(rule(none, (true, false), true, true), (true, false, true));
    assert_eq!(rule(none, (true, true), true, true), (true, true, false));
    assert_eq!(rule(both, (false, false), true, true), (true, true, false));
    assert_eq!(
        rule(
            S {
                browser: true,
                computer: false
            },
            (false, false),
            true,
            true
        ),
        (true, false, true)
    );
    // What this computer lacks is neither listed nor asked for.
    assert_eq!(
        rule(both, (true, true), false, false),
        (false, false, false)
    );
    assert_eq!(
        rule(none, (false, false), false, false),
        (false, false, false)
    );
    assert_eq!(
        rule(none, (false, false), true, false),
        (false, false, true)
    );
    assert_eq!(rule(none, (true, false), true, false), (true, false, false));
}
/// A read only run's `thread_message` continues only the side threads its own run started: ownership
/// is the run that made the thread, not the lead's whole tree, so a later read only turn of the same
/// lead cannot unarchive and re-queue an earlier run's finished child. The run that made it may.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_read_only_run_may_message_only_its_own_side_threads() {
    let dir = scratch("ro-thread-own");
    let app = live_app(&dir, vec![("codex", fake_bin("fake-codex"))]);
    let live = &app.live;
    let lead = live
        .store
        .lock()
        .unwrap()
        .create_thread("lead", "codex", None)
        .unwrap();
    // Two read only turns of the same lead; r1 spawns the side thread, r2 comes later.
    for run in ["r1", "r2"] {
        live.runs.lock().unwrap().insert(run.into(), lead);
        live.hub.set_run_mode(run, Mode::Auto);
        live.hub.set_run_plan(run);
    }
    let h = AppHarness(live.clone());
    let at = |run: &str| Caller {
        run_id: run.into(),
        depth: 0,
    };
    let id = h
        .delegate(&at("r1"), &DelegateArgs::new("codex", "save notes"))
        .await
        .unwrap();
    let tid = sequence_core::team::task_thread(&id).unwrap();
    let r = h.await_task(&at("r1"), &id, 60_000).await.unwrap();
    assert_eq!(r.status, TaskStatus::Done, "{r:?}");
    // r2 may not take over r1's finished child.
    match h.thread_message(&at("r2"), tid, "go").await {
        Err(e) => assert!(
            e.to_string().contains("this run's"),
            "expected a run-ownership refusal, got {e}"
        ),
        Ok(again) => panic!("a later read only turn messaged r1's finished child: {again}"),
    }
    // A review holds the start reservation while it snapshots the change.
    let snapshot = live.run_ids.reserve_start(tid).unwrap();
    let why = h.thread_message(&at("r1"), tid, "race").await.unwrap_err();
    assert!(why.to_string().contains("already starting"), "{why}");
    drop(snapshot);
    // r1 may continue its own.
    let again = h.thread_message(&at("r1"), tid, "go").await.unwrap();
    assert_eq!(sequence_core::team::task_thread(&again), Some(tid));
    let r = h.await_task(&at("r1"), &again, 60_000).await.unwrap();
    assert_eq!(r.status, TaskStatus::Done, "{r:?}");
    let _ = std::fs::remove_dir_all(dir);
}

/// `request_tools` in the app (`request_tool_in`): a tool this computer lacks is refused without a question; a yes (Skip
/// asks nothing, so it is a yes here) turns it on for that run only; a no (computer use for a run nobody can answer)
/// leaves it off. The ask itself, with its card and every mode, is `ApprovalHub::request_tools`'s own test.
#[tokio::test]
async fn request_tool_in_turns_a_tool_on_for_the_run_or_refuses() {
    let hub = ApprovalHub::new(Mode::Ask).0;
    let data = scratch("request-tool");
    hub.set_run_mode("skip", Mode::Skip);
    hub.set_run_unattended("night");
    let e = request_tool_in(&hub, "skip", "browser", false)
        .await
        .unwrap_err()
        .to_string();
    assert!(e.contains("not available"), "{e}");
    assert!(!hub.run_tool_on("skip", "browser"));
    request_tool_in(&hub, "skip", "browser", true)
        .await
        .unwrap();
    assert!(hub.run_tool_on("skip", "browser"));
    assert!(!hub.run_tool_on("other", "browser"));
    let e = request_tool_in(&hub, "night", "computer", true)
        .await
        .unwrap_err()
        .to_string();
    assert!(e.contains("did not allow computer"), "{e}");
    assert!(!hub.run_tool_on("night", "computer"));
    assert!(request_tool_in(&hub, "skip", "worktree", true)
        .await
        .is_err());
    let _ = std::fs::remove_dir_all(&data);
}

/// The Settings switches (`tool_switches_get`, `tool_switches_set`): a set is read back by the next get, one switch
/// at a time keeps the other, and the same harness lists the tools accordingly on its next ask, with no restart.
/// Contract change (the coordinator: "one settings model, not two copies of the same switch"): the browser's is on
/// with nothing set and lives in Main's settings (`tools_enabled.browser`); computer use's stays in `tools.json`.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn the_tool_switches_round_trip_and_change_what_a_run_is_listed() {
    let dir = scratch("tool-switches");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let thread = live
        .store
        .lock()
        .unwrap()
        .create_thread("t", "claude", None)
        .unwrap();
    live.runs.lock().unwrap().insert("sw-run".into(), thread);
    let h = AppHarness(live.clone());
    let caller = Caller {
        run_id: "sw-run".into(),
        depth: 0,
    };
    let file = live.data.join(seq_mcp::TOOL_SWITCHES_FILE);
    // Nothing saved: the browser on, computer use off, and no file is written by a read.
    let fresh = seq_mcp::ToolSwitches {
        browser: true,
        computer: false,
    };
    assert_eq!(live.tool_switches(), fresh);
    assert!(!file.exists());
    let here = crate::browser::chrome::ChromeDriver::available();
    let plain = h.caps(&caller).await;
    assert!(plain.browser == here && !plain.computer, "{plain:?}");
    // One switch set keeps the other as it was; the get reads the set back; the browser's is a setting, not the file.
    let one = live.set_tool_switches(Some(true), None).unwrap();
    assert_eq!(
        one,
        seq_mcp::ToolSwitches {
            browser: true,
            computer: false
        }
    );
    assert_eq!(live.tool_switches(), one);
    assert!(!file.exists(), "the browser's switch is not in tools.json");
    let both = live.set_tool_switches(None, Some(true)).unwrap();
    assert_eq!(
        both,
        seq_mcp::ToolSwitches {
            browser: true,
            computer: true
        }
    );
    assert_eq!(live.tool_switches(), both);
    // The same harness, no restart: each tool where the app has it.
    let on = h.caps(&caller).await;
    assert_eq!(
        on.browser,
        crate::browser::chrome::ChromeDriver::available(),
        "{on:?}"
    );
    assert_eq!(on.computer, live.computer.get().is_some(), "{on:?}");
    // Off again through the same call.
    let none = live.set_tool_switches(Some(false), Some(false)).unwrap();
    assert_eq!(none, seq_mcp::ToolSwitches::default());
    assert_eq!(live.tool_switches(), none);
    let back = h.caps(&caller).await;
    assert!(!back.browser && !back.computer, "{back:?}");
    // A no-op set still answers the saved state.
    assert_eq!(live.set_tool_switches(None, None).unwrap(), none);
    let _ = std::fs::remove_dir_all(dir);
}

/// Replaces `a_yes_to_a_tool_is_for_that_run_only_and_nothing_is_kept`, where the person's own run was asked. A run's
/// ask for a tool it is not listed (`request_tool_in`): in full auto the person's own run gets it at once with no
/// card, for that run only, and nothing is kept, for the browser and computer use alike. A friend's run asks the
/// owner for the browser, and a no is an error; computer use is refused to it.
#[tokio::test]
async fn a_tool_is_on_for_that_run_only_and_a_friends_run_asks_for_it() {
    let data = scratch("browser-choice");
    let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
    for r in ["r1", "r2", "r3", "c1", "c2"] {
        hub.set_run_mode(r, Mode::Auto);
    }
    hub.set_run_peer("p1", Mode::Auto);
    hub.set_run_peer("p2", Mode::Auto);
    for (run, tool) in [("r1", "browser"), ("c1", "computer")] {
        request_tool_in(&hub, run, tool, true).await.unwrap();
        assert!(hub.run_tool_on(run, tool), "{run} {tool}");
    }
    assert!(
        asks.try_recv().is_err(),
        "the person's own run is not asked"
    );
    assert!(
        !data.join("browser.json").exists(),
        "a yes is no browser choice"
    );
    assert!(
        !seq_mcp::ToolSwitches::load(&data.join(seq_mcp::TOOL_SWITCHES_FILE)).computer,
        "computer use is never remembered"
    );
    for (run, tool) in [("r2", "browser"), ("c2", "computer")] {
        assert!(
            !hub.run_tool_on(run, tool),
            "only the run that asked: {run} {tool}"
        );
    }
    // A friend's run is asked, and a no is an error.
    let h = hub.clone();
    let t = tokio::spawn(async move {
        request_tool_in(&h, "p1", "browser", true)
            .await
            .map_err(|e| e.to_string())
    });
    let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
        .await
        .expect("a card")
        .expect("open");
    assert_eq!(
        (q.tool.as_str(), q.run_id.as_str()),
        ("request_tools", "p1")
    );
    assert_eq!(q.input["tool"], "browser");
    assert!(hub.respond(&q.id, Decision::Deny));
    assert!(t.await.unwrap().unwrap_err().contains("did not allow"));
    assert!(!hub.run_tool_on("p1", "browser"));
    assert!(request_tool_in(&hub, "p2", "computer", true).await.is_err());
    assert!(!hub.run_tool_on("p2", "computer"));
    // A computer without a browser still says so.
    let e = request_tool_in(&hub, "r3", "browser", false)
        .await
        .unwrap_err()
        .to_string();
    assert!(e.contains("not available"), "{e}");
    let _ = std::fs::remove_dir_all(&data);
}

/// What a run is listed. Contract change (the browser is its own tool, under one settings model): the
/// browser by its one switch, on with nothing set and off once turned off, whatever `tools.json` says of it; computer
/// use by `tools.json`; and a workspace's `tools_enabled` over both, there only.
#[test]
fn a_run_is_listed_the_browser_by_its_one_switch_on_by_default() {
    let d = scratch("listed");
    let s = sequence_core::Store::memory_db().unwrap();
    assert_eq!(
        listed_switches(&s, &d, None),
        seq_mcp::ToolSwitches {
            browser: true,
            computer: false
        },
        "nothing set: the browser on, computer use off"
    );
    seq_mcp::ToolSwitches {
        browser: false,
        computer: true,
    }
    .save(&d.join(seq_mcp::TOOL_SWITCHES_FILE))
    .unwrap();
    assert_eq!(
        listed_switches(&s, &d, None),
        seq_mcp::ToolSwitches {
            browser: true,
            computer: true
        },
        "tools.json's browser word is not the browser's switch"
    );
    crate::browser::set_enabled(&s, None, false).unwrap();
    assert!(!listed_switches(&s, &d, None).browser, "turned off");
    let ws = s.create_workspace("Harbor", "me").unwrap().id;
    s.app_settings_set(
        Some(&ws),
        &json!({"tools_enabled": {"browser": true, "computer": false}}),
    )
    .unwrap();
    assert_eq!(
        listed_switches(&s, &d, Some(&ws)),
        seq_mcp::ToolSwitches {
            browser: true,
            computer: false
        },
        "the workspace's own"
    );
    assert_eq!(
        listed_switches(&s, &d, None),
        seq_mcp::ToolSwitches {
            browser: false,
            computer: true
        },
        "Main's"
    );
    let _ = std::fs::remove_dir_all(&d);
}

/// The same through the harness: with nothing kept, and with either choice, the next listing has the browser wherever
/// this computer has one, and no run asks for it; switched off, either choice leaves it off (which browser is not
/// whether).
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn the_browser_choice_changes_what_a_run_is_listed() {
    use crate::browser::{set_choice, BrowserChoice as C};
    let dir = scratch("choice-caps");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let thread = live
        .store
        .lock()
        .unwrap()
        .create_thread("t", "claude", None)
        .unwrap();
    live.runs.lock().unwrap().insert("ch-run".into(), thread);
    let h = AppHarness(live.clone());
    let caller = Caller {
        run_id: "ch-run".into(),
        depth: 0,
    };
    let here = crate::browser::chrome::ChromeDriver::available();
    let first = h.caps(&caller).await;
    assert_eq!(first.browser, here, "{first:?}");
    assert!(
        !first.ask_tools || live.computer.get().is_some(),
        "{first:?}"
    );
    for c in [C::Nova, C::Yours] {
        set_choice(&live.data, c).unwrap();
        let on = h.caps(&caller).await;
        assert_eq!(on.browser, here, "{c:?}: {on:?}");
    }
    live.set_tool_switches(Some(false), None).unwrap();
    for c in [C::Nova, C::Yours] {
        set_choice(&live.data, c).unwrap();
        let off = h.caps(&caller).await;
        assert!(!off.browser, "{c:?}: {off:?}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// The project's actions reach an agent only where the desktop bridge runs them, for the person's own run that may
/// write, in the folder its thread works in (its worktree before its project); a friend's run and a read only one are
/// refused before the bridge hears of them.
#[tokio::test]
async fn project_actions_run_in_the_threads_folder_for_the_persons_own_run_only() {
    let dir = scratch("caps-actions");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let thread = {
        let s = live.store.lock().unwrap();
        let t = s
            .create_thread_as("Shop", "claude", None, "chat", Some("/work/shop"))
            .unwrap();
        s.set_thread_worktree(t, Some(("/work/wt/shop", "/work/shop")))
            .unwrap();
        t
    };
    live.hub.set_run_mode("own", Mode::Auto);
    live.hub.set_run_peer("friend", Mode::Ask);
    live.hub.set_run_mode("reader", Mode::Auto);
    live.hub.set_run_pilot("reader", true, &[]);
    for run in ["own", "friend", "reader"] {
        live.runs.lock().unwrap().insert(run.into(), thread);
    }
    let h = AppHarness(live.clone());
    let at = |run: &str| Caller {
        run_id: run.into(),
        depth: 0,
    };
    let list = json!({"action": "list"});
    // No bridge: nothing lists them and a call is refused.
    assert!(!h.caps(&at("own")).await.actions);
    assert!(h.project_actions(&at("own"), &list).await.is_err());
    let asked: Arc<Mutex<Vec<(PathBuf, String, Value)>>> = Arc::default();
    let heard = asked.clone();
    assert!(live
        .actions
        .set(Arc::new(move |folder, project, ask| {
            heard
                .lock()
                .unwrap()
                .push((folder.to_path_buf(), project.to_owned(), ask.clone()));
            Ok(json!({"actions": []}))
        }))
        .is_ok());
    assert!(h.caps(&at("own")).await.actions);
    assert_eq!(
        h.project_actions(&at("own"), &list).await.unwrap(),
        json!({"actions": []})
    );
    assert_eq!(
        *asked.lock().unwrap(),
        [(
            PathBuf::from("/work/wt/shop"),
            "/work/shop".to_owned(),
            list.clone()
        )]
    );
    for run in ["friend", "reader"] {
        assert!(!h.caps(&at(run)).await.actions, "{run}");
        assert!(h.project_actions(&at(run), &list).await.is_err(), "{run}");
    }
    assert_eq!(asked.lock().unwrap().len(), 1);
    // A thread filed under no project, working in a worktree: its approvals go by the repository the worktree came
    // from, as the worktree's setup does, never by an empty project every such thread would share.
    let loose = {
        let s = live.store.lock().unwrap();
        let t = s
            .create_thread_as("Loose", "claude", None, "chat", None)
            .unwrap();
        s.set_thread_worktree(t, Some(("/work/wt/loose", "/work/loose")))
            .unwrap();
        t
    };
    live.hub.set_run_mode("loose", Mode::Auto);
    live.runs.lock().unwrap().insert("loose".into(), loose);
    h.project_actions(&at("loose"), &list).await.unwrap();
    assert_eq!(
        asked.lock().unwrap()[1],
        (
            PathBuf::from("/work/wt/loose"),
            "/work/loose".to_owned(),
            list.clone()
        )
    );
    let _ = std::fs::remove_dir_all(dir);
}
