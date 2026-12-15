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
        hub.request(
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
    assert_eq!(browser.await.unwrap(), Decision::Deny);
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
