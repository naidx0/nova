//! Pending questions: typing declines, forms and the trust rule.
use super::*;

/// #1243 (decline by typing): a send while one question waits declines it, and the fake CLI is told the text as the
/// reason; the tool is denied (never run). The question is the CLI's own `can_use_tool` ask, answered through the
/// run's driver, so this is the path a real Claude turn takes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rev1243_typing_declines_the_pending_question_with_the_text_as_reason() {
    let dir = scratch("rev1243-decline");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let folder = project.to_string_lossy().into_owned();
    let claude = fake_with_env(&dir, "fake-claude", &[]);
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
    let thread = api
        .store
        .lock()
        .unwrap()
        .create_thread_as("decline", "claude", None, "chat", Some(&folder))
        .unwrap();
    // Nothing waits yet: a send is a normal message.
    assert_eq!(
        api.decline_pending(thread, "ap1", "use the staging db"),
        None
    );
    let (tx, rx) = oneshot::channel();
    let t = crate::Turn {
        thread_id: thread,
        prompt: "migrate\nASK Bash psql prod -c 'drop table users'\n".into(),
        agent: "claude".into(),
        mode: Mode::Ask,
        model: None,
        effort: None,
        project: Some(folder.clone()),
        unattended: false,
        role: None,
        peer: true,
        device: false,
        teammate: None,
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
    let q = tokio::time::timeout(std::time::Duration::from_secs(30), questions.recv())
        .await
        .expect("the CLI asked")
        .unwrap();
    // Blank text declines nothing; the question still waits.
    assert_eq!(api.decline_pending(thread, &q.id, "  \n\t "), None);
    assert!(live.hub.pending_ids().contains(&q.id));
    assert_eq!(
        api.decline_pending(thread, &q.id, "  use the staging db\n"),
        Some(q.id.clone())
    );
    assert!(!live.hub.pending_ids().contains(&q.id));
    tokio::time::timeout(std::time::Duration::from_secs(60), rx)
        .await
        .expect("the turn ended")
        .unwrap();
    let said: String = api
        .store
        .lock()
        .unwrap()
        .messages(thread, 0, 200)
        .unwrap()
        .into_iter()
        .map(|m| m.body)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(said.contains("ask 0 Bash: deny"), "{said}");
    assert!(said.contains("told 0: use the staging db"), "{said}");
    // PR 1261 finding 4: the text stays in the thread as the person's own message (stored, so a reload shows it).
    let mine: Vec<String> = api
        .store
        .lock()
        .unwrap()
        .messages(thread, 0, 200)
        .unwrap()
        .into_iter()
        .filter(|m| m.role == "user")
        .map(|m| m.body)
        .collect();
    assert!(mine.iter().any(|b| b == "use the staging db"), "{mine:?}");
    let _ = std::fs::remove_dir_all(dir);
}

/// #1243: with two questions waiting in a thread and one in another, the text declines only the card the view shows,
/// and only in its own thread; the others are answered by their own cards.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rev1243_typing_declines_only_the_shown_card_of_this_thread() {
    let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
    let api = crate::Api {
        store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
        trace_db_path: None,
        hub: hub.clone(),
        socket: PathBuf::new(),
        runs: Arc::default(),
        events: Arc::new(crate::NoEvents),
        live: Default::default(),
    };
    let ask = |run: &'static str| {
        let hub = hub.clone();
        tokio::spawn(async move {
            hub.ask_person(run, "Bash", json!({"command": "rm -rf build"}))
                .await
        })
    };
    let mut ids = vec![];
    let mut calls = vec![];
    for run in ["t8-claude-1", "t7-claude-1", "t7-claude-2"] {
        calls.push(ask(run));
        let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
            .await
            .unwrap()
            .unwrap();
        ids.push(q.id);
    }
    assert_eq!(
        api.decline_pending(9, &ids[1], "no"),
        None,
        "another thread's card"
    );
    assert_eq!(
        api.decline_pending(7, &ids[0], "no"),
        None,
        "thread 8's card"
    );
    assert_eq!(api.decline_pending(7, &ids[1], ""), None);
    assert_eq!(
        api.decline_pending(7, &ids[1], "not that one"),
        Some(ids[1].clone())
    );
    assert_eq!(calls.remove(1).await.unwrap(), Decision::Deny);
    let open = hub.pending_ids();
    assert!(open.contains(&ids[0]) && open.contains(&ids[2]), "{open:?}");
    // The other thread's question and the newer one are answered by their own cards.
    assert!(hub.respond(&ids[2], Decision::Allow));
    assert!(hub.respond(&ids[0], Decision::Deny));
    assert_eq!(calls.remove(1).await.unwrap(), Decision::Allow);
    assert_eq!(calls.remove(0).await.unwrap(), Decision::Deny);
}

#[tokio::test]
async fn a_pilot_form_returns_answers_to_the_pending_request_only() {
    let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
    let api = crate::Api {
        store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
        trace_db_path: None,
        hub: hub.clone(),
        socket: PathBuf::new(),
        runs: Arc::default(),
        events: Arc::new(crate::NoEvents),
        live: Default::default(),
    };
    let run = "t7-codex-1";
    hub.set_run_peer(run, Mode::Ask);
    let input = json!({"questions": [{"question": "Branch?"}]});
    let task = tokio::spawn(async move { hub.request_why(run, "request_user_input", input).await });
    let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
        .await
        .unwrap()
        .unwrap();
    let answers = json!({"q0": "main"});
    assert!(!api.answer_pending(8, &q.id, &answers));
    assert!(!api.answer_pending(7, &q.id, &json!({"q0": "  "})));
    assert!(api.answer_pending(7, &q.id, &answers));
    assert!(!api.answer_pending(7, &q.id, &answers));
    let (decision, reply) = task.await.unwrap();
    assert_eq!(decision, Decision::Allow);
    let updated: Value = serde_json::from_str(&reply.unwrap()).unwrap();
    assert_eq!(updated["answers"], json!({"Branch?": "main"}));
}

/// docs/genui-plan.md slice 5b: a vendor CLI's own question answered from its card goes back as an Allow whose
/// input is the questions and the answers by question text (one pick, several picks joined, typed words), and
/// nothing is said in the thread as the person. A wrong thread, a missing answer or another tool answers nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_vendor_asks_answers_ride_its_allow_and_say_nothing_in_the_thread() {
    let dir = scratch("vendor-answer");
    let TestApp {
        live,
        _asks: mut asks,
        ..
    } = live_app(&dir, vec![]);
    let api = crate::Api {
        store: live.store.clone(),
        trace_db_path: None,
        hub: live.hub.clone(),
        socket: PathBuf::new(),
        runs: Arc::default(),
        events: Arc::new(crate::NoEvents),
        live: Default::default(),
    };
    let thread = api
        .store
        .lock()
        .unwrap()
        .create_thread_as("vendor", "claude", None, "chat", None)
        .unwrap();
    let run = format!("t{thread}-claude-1");
    live.hub.set_run_peer(&run, Mode::Ask);
    let host = Arc::new(LiveHost {
        live: live.clone(),
        thread_id: thread,
        run_id: run.clone(),
    });
    let input = json!({"questions": [
        {"question": "Which plan?", "options": [{"label": "Pro"}, {"label": "Team"}]},
        {"question": "Which pages?", "multiSelect": true, "options": [{"label": "Home"}, {"label": "Docs"}, {"label": "Blog"}]},
        {"question": "What is it called?"},
    ]});
    let answers = json!({"q0": "Team", "q1": ["Home", "Docs"], "q2": "Harbor"});
    let (h, i) = (host.clone(), input.clone());
    let asked = tokio::spawn(async move { fo::Host::approve_why(&*h, "AskUserQuestion", i).await });
    let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(
        !api.answer_pending(thread + 1, &q.id, &answers),
        "another thread's question"
    );
    assert!(
        !api.answer_pending(thread, &q.id, &json!({"q0": "Team"})),
        "a question left open"
    );
    assert!(live.hub.pending_ids().contains(&q.id));
    assert!(api.answer_pending(thread, &q.id, &answers));
    let (d, back) = asked.await.unwrap();
    let mut want = input.clone();
    want["answers"] = json!({"Which plan?": "Team", "Which pages?": "Home, Docs", "What is it called?": "Harbor"});
    assert_eq!(d, Decision::Allow);
    assert_eq!(
        serde_json::from_str::<Value>(&back.expect("the input goes back")).unwrap(),
        want
    );
    assert!(
        api.store
            .lock()
            .unwrap()
            .messages(thread, 0, 100)
            .unwrap()
            .is_empty(),
        "nothing is said as the person"
    );
    // Another tool's question takes no answers.
    let h = host.clone();
    let bash = tokio::spawn(async move {
        fo::Host::approve_why(&*h, "Bash", json!({"command": "rm -rf build"})).await
    });
    let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(!api.answer_pending(thread, &q.id, &answers));
    assert!(live.hub.respond(&q.id, Decision::Allow));
    assert_eq!(bash.await.unwrap().0, Decision::Allow);
}

/// docs/genui-plan.md slice 6b: the shell's one list holds a card and a run's question, and its one answer clears
/// them by the trust rule; a linked computer's question is the owner's only, and with no peers it is gone.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_shell_lists_what_waits_and_answers_it_by_the_trust_rule() {
    use sequence_core::asks::Who;
    let dir = scratch("asks-list");
    let TestApp {
        live,
        _asks: mut asks,
        ..
    } = live_app(&dir, vec![]);
    let api = crate::Api {
        store: live.store.clone(),
        trace_db_path: None,
        hub: live.hub.clone(),
        socket: PathBuf::new(),
        runs: Arc::default(),
        events: Arc::new(crate::NoEvents),
        live: Default::default(),
    };
    let thread = api
        .store
        .lock()
        .unwrap()
        .create_thread("Launch", "claude", None)
        .unwrap();
    let ask = api
        .store
        .lock()
        .unwrap()
        .tool_approval_ask(
            &sequence_core::threadtools::Scope {
                thread_id: thread,
                pilot: "mate:ada".into(),
                read_only: false,
                on_its_own: false,
            },
            "Ship it?",
            &["Ship".into(), "Hold".into()],
        )
        .unwrap()["ask_id"]
        .as_i64()
        .unwrap();
    let run = format!("t{thread}-claude-1");
    live.hub.set_run_peer(&run, Mode::Ask);
    let hub = live.hub.clone();
    let call = tokio::spawn(async move {
        hub.request(&run, "Bash", json!({"command": "rm -rf build"}))
            .await
    });
    let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
        .await
        .unwrap()
        .unwrap();
    let card = format!("card:{thread}:{ask}");
    let ids: Vec<String> = api.asks().into_iter().map(|w| w.id).collect();
    assert_eq!(ids, [card.clone(), q.id.clone()]);
    assert!(
        api.ask_answer(
            "device:c1:r1:ap1",
            &json!({"decision": "allow"}),
            Who::Trusted
        )
        .is_err(),
        "the owner's only"
    );
    assert!(
        api.ask_answer(
            "device:c1:r1:ap1",
            &json!({"decision": "allow"}),
            Who::Owner
        )
        .is_err(),
        "no peers: gone"
    );
    api.ask_answer(&card, &json!({"pick": "Hold"}), Who::Trusted)
        .unwrap();
    api.ask_answer(&q.id, &json!({"decision": "allow"}), Who::Owner)
        .unwrap();
    assert_eq!(call.await.unwrap(), Decision::Allow);
    assert!(api.asks().is_empty());
}

/// PR 1261 review, finding 1 (adopted from rev1261_non_driver_question_leaves_no_stranded_reason): a question that is
/// not the run driver's (the browser tool) declined by typing hands its text to nobody, and the run's next question,
/// denied on its card, is told nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rev1261_non_driver_question_leaves_no_stranded_reason() {
    let dir = scratch("rev1261-stranded");
    let TestApp {
        live,
        _asks: mut asks,
        ..
    } = live_app(&dir, vec![]);
    let api = crate::Api {
        store: live.store.clone(),
        trace_db_path: None,
        hub: live.hub.clone(),
        socket: PathBuf::new(),
        runs: Arc::default(),
        events: Arc::new(crate::NoEvents),
        live: Default::default(),
    };
    let run = "t3-claude-1";
    live.hub.set_run_peer(run, Mode::Ask);
    let hub = live.hub.clone();
    let browser = tokio::spawn(async move {
        hub.request_why(
            run,
            "browser",
            json!({"action": "submit", "url": "https://example.com/form"}),
        )
        .await
    });
    let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        api.decline_pending(3, &q.id, "no, use curl instead"),
        Some(q.id.clone())
    );
    let (decision, refusal) = browser.await.unwrap();
    assert_eq!(decision, Decision::Deny);
    assert!(!refusal.unwrap().contains("use curl"));
    // The driver's next question on the run, denied on its card.
    let hub = live.hub.clone();
    let card = tokio::spawn(async move {
        let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(hub.respond(&q.id, Decision::Deny));
    });
    let host = LiveHost {
        live: live.clone(),
        thread_id: 3,
        run_id: run.into(),
    };
    // W3: a Deny now always carries its kind's message; the stranded typed text never rides it.
    let (d, why) = fo::Host::approve_why(&host, "Bash", json!({"command": "rm -rf build"})).await;
    assert_eq!(d, Decision::Deny);
    let why = why.expect("a denied call names why");
    assert!(
        why.contains("rm -rf build") && !why.contains("use curl"),
        "{why}"
    );
    card.await.unwrap();
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn mcp_card_wake_over_the_harness_socket() {
    use rmcp::{model::CallToolRequestParams, ClientHandler, ServiceExt};
    use sequence_core::{asks::Who, threadtools::Scope};
    use std::time::{Duration, Instant};

    struct Client;
    impl ClientHandler for Client {}

    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let db = dir.join("cards.db");
    let store = Arc::new(Mutex::new(Store::open(&db).unwrap()));
    let TestApp { live, heard, .. } = live_app_on(dir, store.clone(), vec![]);
    let thread_id = store.guard().create_thread("Ship", "claude", None).unwrap();
    let run = "card-run";
    assert!(live.activate_run(run, thread_id));
    live.secrets.guard().insert(run.into(), String::new());
    let path = dir.join("c.sock");
    let listener = sequence_core::ipc::bind(&path).unwrap();
    let host = tokio::spawn(seq_mcp::serve_listener(
        listener,
        Arc::new(AppHarness(live.clone())),
    ));
    let api = crate::Api {
        store,
        trace_db_path: None,
        hub: live.hub.clone(),
        socket: path.clone(),
        runs: Arc::default(),
        events: Arc::new(crate::NoEvents),
        live: live.clone().into(),
    };
    let (tx, mut posted) = mpsc::unbounded_channel();
    heard.listen_any("thread://tools", move |_| {
        tx.send(()).unwrap();
    });
    let scope = Scope {
        thread_id,
        pilot: "claude".into(),
        read_only: false,
        on_its_own: false,
    };
    let server =
        seq_mcp::thread::ThreadServer::new(Arc::new(Mutex::new(Store::open(db).unwrap())), scope)
            .with_app(
                Arc::new(seq_mcp::SocketHarness { path }),
                Caller {
                    run_id: run.into(),
                    depth: 0,
                },
            );
    let (a, b) = tokio::io::duplex(1 << 16);
    tokio::spawn(async move { server.serve(a).await.unwrap().waiting().await.unwrap() });
    let client = Client.serve(b).await.unwrap();
    let ask = || {
        let peer = client.peer().clone();
        tokio::spawn(async move {
            peer.call_tool(
                CallToolRequestParams::new("approval_ask").with_arguments(
                    json!({"question":"Ship?", "timeout": 10})
                        .as_object()
                        .unwrap()
                        .clone(),
                ),
            )
            .await
            .unwrap()
        })
    };
    let next = || async {
        // wait: let the separate IPC request park after the post acknowledgement.
        tokio::time::sleep(Duration::from_millis(10)).await;
        api.asks().last().unwrap().id.clone()
    };
    let mut samples = Vec::new();
    let first = ask();
    tokio::time::timeout(Duration::from_secs(2), posted.recv())
        .await
        .unwrap()
        .unwrap();
    let pending = next().await;
    for _ in 0..20 {
        let reply = ask();
        tokio::time::timeout(Duration::from_secs(2), posted.recv())
            .await
            .unwrap()
            .unwrap();
        let id = next().await;
        assert_ne!(pending, id);
        let start = Instant::now();
        api.ask_answer(&id, &json!({"pick":"Deny"}), Who::Owner)
            .unwrap();
        let answer = reply.await.unwrap();
        samples.push(start.elapsed());
        assert!(answer.content[0].as_text().unwrap().text.contains("Deny"));
    }
    samples.sort();
    eprintln!(
        "answer through MCP reply p95 (20 samples): {:?}",
        samples[18]
    );
    assert!(!first.is_finished());
    let other = ask();
    tokio::time::timeout(Duration::from_secs(2), posted.recv())
        .await
        .unwrap()
        .unwrap();
    let second = next().await;
    api.ask_answer(&second, &json!({"pick":"Deny"}), Who::Owner)
        .unwrap();
    api.ask_answer(&pending, &json!({"pick":"Approve"}), Who::Owner)
        .unwrap();
    for (reply, pick) in [(first, "Approve"), (other, "Deny")] {
        let answer = tokio::time::timeout(Duration::from_secs(1), reply)
            .await
            .unwrap()
            .unwrap();
        assert!(answer.content[0].as_text().unwrap().text.contains(pick));
    }

    // Cancelling just this request must release its socket and prevent a late approval
    // from changing settings, while the same run can still ask another question.
    use rmcp::{
        model::{ClientRequest, Request},
        service::PeerRequestOptions,
    };
    for (tool, args) in [
        (
            "settings_change",
            json!({"settings":{"daily_spend_limit":5}}),
        ),
        ("approval_ask", json!({"question":"Ship?"})),
    ] {
        let params =
            CallToolRequestParams::new(tool).with_arguments(args.as_object().unwrap().clone());
        let request = client
            .send_cancellable_request(
                ClientRequest::CallToolRequest(Request::new(params)),
                PeerRequestOptions::no_options(),
            )
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            while live.card_waiters.guard().is_empty() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        let id = api.asks().last().unwrap().id.clone();
        request.cancel(None).await.unwrap();
        tokio::time::timeout(Duration::from_secs(1), async {
            while live.card_waiters.guard().contains_key(&id) {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("cancelled MCP request kept its card waiter");
        api.ask_answer(&id, &json!({"pick":"Approve"}), Who::Owner)
            .unwrap();
    }
    assert_eq!(
        api.store.guard().app_settings(None).unwrap().values["daily_spend_limit"],
        Value::Null
    );

    let to_cancel = ask();
    tokio::time::timeout(Duration::from_secs(2), async {
        while live.card_waiters.guard().is_empty() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    live.revoke_run(run);
    let cancelled = tokio::time::timeout(Duration::from_secs(1), to_cancel)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(cancelled.is_error, Some(true));
    assert!(cancelled.content[0]
        .as_text()
        .unwrap()
        .text
        .contains("run ended"));
    assert!(live.card_waiters.guard().is_empty());
    assert!(samples[18] < Duration::from_millis(50));

    // The next run loses the listener while its protected settings change is pending.
    assert!(live.activate_run(run, thread_id));
    live.secrets.guard().insert(run.into(), String::new());
    let change = client.call_tool(
        CallToolRequestParams::new("settings_change").with_arguments(
            json!({"settings":{"permission":"ask_first"}})
                .as_object()
                .unwrap()
                .clone(),
        ),
    );
    tokio::pin!(change);
    tokio::time::timeout(Duration::from_secs(2), async {
        tokio::select! {
            result = &mut change => panic!("changed without approval: {result:?}"),
            _ = async {
                while live.card_waiters.guard().is_empty() {
                    tokio::task::yield_now().await;
                }
            } => host.abort(),
        }
        let reply = change.await.unwrap();
        assert_eq!(reply.is_error, Some(true));
    })
    .await
    .unwrap();
    assert!(live.card_waiters.guard().is_empty());
    assert_eq!(
        api.store.guard().app_settings(None).unwrap().values["permission"],
        "full_autonomy"
    );
}

#[tokio::test]
async fn mcp_card_waiters_share_a_pick_even_if_registration_loses_the_race() {
    use futures_util::FutureExt;

    let dir = tempfile::tempdir().unwrap();
    let TestApp { live, .. } = live_app(dir.path(), vec![]);
    let thread = live
        .store
        .guard()
        .create_thread("Ship", "claude", None)
        .unwrap();
    let scope = sequence_core::threadtools::Scope {
        thread_id: thread,
        pilot: "claude".into(),
        read_only: false,
        on_its_own: false,
    };
    let ask = live
        .store
        .guard()
        .tool_approval_ask(&scope, "Ship?", &[])
        .unwrap()["ask_id"]
        .as_i64()
        .unwrap();
    let caller = Caller {
        run_id: "card-run".into(),
        depth: 0,
    };
    assert!(live.activate_run(&caller.run_id, thread));
    let host = AppHarness(live.clone());
    let wait = || host.wait_card(&caller, thread, ask);
    let (mut first, mut second, in_flight) = (wait(), wait(), wait());
    assert!(first.as_mut().now_or_never().is_none());
    assert!(second.as_mut().now_or_never().is_none());
    let id = format!("card:{thread}:{ask}");
    assert_eq!(live.card_waiters.guard()[&id].len(), 2);

    live.store
        .guard()
        .card_answer(thread, ask, "Deny", "me")
        .unwrap();
    live.card_answered(&id);
    // The third IPC request reaches the host after notification, with no second signal.
    for waiter in [first, second, in_flight] {
        assert!(waiter.now_or_never().expect("missed pick").unwrap());
    }
    assert!(live.card_waiters.guard().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn explicit_provider_asks_wait_for_one_answer_per_call() {
    let dir = scratch("provider-asks");
    for (agent, mode, prompt, denied) in [
        (
            "claude",
            "default",
            "ASK Bash echo qa-probe",
            "ask 0 Bash: deny",
        ),
        ("codex", "auto", "approve", "decision=decline"),
        ("gemini", "ask", "approve", "outcome=reject"),
    ] {
        let program = match agent {
            "gemini" => fake_with_env(&dir, "fake-acp", &[("FAKE_ACP_MODES", "code".into())]),
            _ => fake_with_env(&dir, &format!("fake-{agent}"), &[]),
        };
        let mut app = live_app(&dir, vec![(agent, program.clone())]);
        let live = &app.live;
        let thread = thread_of(live, agent);
        live.store
            .guard()
            .set_thread_permission_mode(thread, agent, mode)
            .unwrap();
        let turn = chat_turn(live, thread, agent, &program, prompt, vec![]);
        tokio::pin!(turn);
        let q = tokio::select! {
            q = app._asks.recv() => q.unwrap(),
            done = &mut turn => panic!("{agent} finished without asking: {}", done.text),
        };
        assert_eq!(live.hub.pending_ids(), std::slice::from_ref(&q.id));
        assert!(live.hub.respond(&q.id, Decision::Deny));
        assert!(!live.hub.respond(&q.id, Decision::Allow));
        let done = turn.await;
        assert!(done.text.contains(denied), "{agent}: {}", done.text);
        assert!(live.hub.pending_ids().is_empty());
        assert!(app._asks.try_recv().is_err());
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn explicit_provider_asks_fail_closed_when_the_listener_leaves() {
    let dir = scratch("provider-disconnect");
    let program = fake_bin("fake-claude");
    let TestApp {
        live,
        _asks: mut asks,
        ..
    } = live_app(&dir, vec![("claude", program.clone())]);
    let thread = thread_of(&live, "claude");
    live.store
        .guard()
        .set_thread_permission_mode(thread, "claude", "default")
        .unwrap();
    let run = "ask-disconnect";
    live.hub.set_run_mode(run, Mode::Skip);
    let mut opened = live
        .open_chat("claude", program, thread, run, vec![], None)
        .await
        .unwrap();
    let input = json!({"command": "echo qa-probe"});
    let request = || live.hub.request_driver(run, "Bash", input.clone());
    let pending = request();
    tokio::pin!(pending);
    let q = tokio::select! {
        q = asks.recv() => q.unwrap(),
        done = &mut pending => panic!("resolved before disconnect: {done:?}"),
    };
    drop(asks);
    let soon = std::time::Duration::from_secs(2);
    assert_eq!(
        tokio::time::timeout(soon, pending).await.unwrap().0,
        Decision::Deny
    );
    assert!(!live.hub.respond(&q.id, Decision::Allow));
    assert_eq!(
        tokio::time::timeout(soon, request()).await.unwrap().0,
        Decision::Deny
    );
    assert!(live.hub.pending_ids().is_empty());
    assert_eq!(
        live.hub.request(run, "Bash", input.clone()).await,
        Decision::Allow
    );
    opened.session.close().await;
    live.run_guard(run).finish().await;
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn full_auto_provider_calls_still_run_without_a_card() {
    let dir = scratch("provider-full-auto");
    let program = fake_bin("fake-claude");
    let mut app = live_app(&dir, vec![("claude", program.clone())]);
    for mode in [None, Some("bypassPermissions")] {
        let thread = thread_of(&app.live, "claude");
        if let Some(mode) = mode {
            app.live
                .store
                .guard()
                .set_thread_permission_mode(thread, "claude", mode)
                .unwrap();
        }
        let done = chat_turn(
            &app.live,
            thread,
            "claude",
            &program,
            "ASK Bash echo qa-probe",
            vec![],
        )
        .await;
        assert!(done.text.contains("ask 0 Bash: allow"), "{}", done.text);
        assert!(app._asks.try_recv().is_err());
    }
    let _ = std::fs::remove_dir_all(dir);
}
