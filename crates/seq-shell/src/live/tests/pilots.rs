//! A pilot's limits, its side threads and the messages sent to them.
use super::*;

// #1042: a Pilot's run is stamped with its Pilot, so its spend counts toward its limit.
fn review1200_run(
    store: &Arc<Mutex<Store>>,
    thread: i64,
    run_id: Option<&str>,
    session: &str,
) -> seq_usage::Spend {
    let db = Arc::new(Mutex::new(
        seq_usage::Usage::memory(jiff::tz::TimeZone::UTC).unwrap(),
    ));
    let usage = Some(db.clone());
    let mut agent = "claude".to_string();
    let mut account = String::new();
    let mut session_id = String::new();
    let mut model = String::new();
    let mut viewer = true;
    for ev in [
        AgentEvent::Session {
            session_id: session.into(),
            model: "claude-sonnet-4-5".into(),
        },
        AgentEvent::Usage {
            input_tokens: 1000,
            output_tokens: 1000,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
            reasoning_tokens: 0,
            context_tokens: 0,
            context_window: 0,
            calls: Default::default(),
            cost_micro_usd: None,
        },
    ] {
        process_live_event(
            ev,
            run_id,
            seq_usage::RunClass::ChatTurn,
            store,
            &usage,
            thread,
            &mut agent,
            &mut account,
            &|_| String::new(),
            "d0",
            &mut session_id,
            &mut model,
            &crate::peers::sanitize::Hide::default(),
            None,
            &mut viewer,
            &|_| true,
        )
        .unwrap();
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
        + 1000;
    let s = db.lock().unwrap().spend(now).unwrap();
    assert!(s.month_usd > 0.0, "the run's usage was written: {s:?}");
    s
}

fn review1200_atlas(store: &Arc<Mutex<Store>>) -> sequence_core::teammates::Teammate {
    let t: sequence_core::teammates::Teammate = serde_json::from_value(json!({
        "id": "atlas", "name": "Atlas", "agent": "claude", "spend_cap_month_usd": 50.0
    }))
    .unwrap();
    store.lock().unwrap().put_teammate(&t).unwrap();
    t
}

/// Positive control: a delegated side thread carries the `teammate` marker, so its session is stamped.
#[test]
fn review1200_a_pilots_side_thread_counts_toward_its_limit() {
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let t = review1200_atlas(&store);
    let tid = {
        let s = store.lock().unwrap();
        let lead = s.create_thread("lead", "claude", None).unwrap();
        let tid = s.create_thread("side", "claude", Some(lead)).unwrap();
        s.add_message(tid, "agent", "teammate", &crate::teammates::marker(&t))
            .unwrap();
        tid
    };
    let s = review1200_run(&store, tid, None, "sess-side");
    assert!(s.pilots.get("atlas").is_some_and(|v| *v > 0.0), "{s:?}");
}

/// The main Pilot path: a turn in the Pilot's DM (dm::open, then the direct turn's `who` marker, exactly as
/// turn.rs records it) must count toward the Pilot's own month.
#[test]
fn review1200_a_pilots_dm_turn_counts_toward_its_limit() {
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let t = review1200_atlas(&store);
    let tid = {
        let s = store.lock().unwrap();
        let tid = crate::dm::open(&s, &t, None).unwrap();
        crate::teammates::record_direct_turn_for_run(&s, tid, &t, "hi", "run-dm").unwrap();
        tid
    };
    let s = review1200_run(&store, tid, None, "sess-dm");
    assert!(
        s.pilots.get("atlas").is_some_and(|v| *v > 0.0),
        "a DM turn's spend is not Atlas's: {s:?}"
    );
}

/// An automation run as a Pilot (`automation_turn` with a mate): its own `automation` thread, the direct turn's
/// `who` marker, no `teammate` marker.
#[test]
fn review1200_a_pilots_automation_run_counts_toward_its_limit() {
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let t = review1200_atlas(&store);
    let tid = {
        let s = store.lock().unwrap();
        let tid = s
            .create_thread_as("nightly", "claude", None, "automation", None)
            .unwrap();
        crate::teammates::record_direct_turn_for_run(&s, tid, &t, "go", "run-auto").unwrap();
        tid
    };
    // turn.rs binds a Pilot's run (`Turn.teammate`) by its run id before the run streams.
    crate::teammates::bind_run(
        "run-auto",
        crate::teammates::MateRun {
            teammate: t.id.clone(),
            project: None,
            chat: Some(tid),
        },
    );
    let s = review1200_run(&store, tid, Some("run-auto"), "sess-auto");
    crate::teammates::unbind_run("run-auto");
    assert!(
        s.pilots.get("atlas").is_some_and(|v| *v > 0.0),
        "an automation run as Atlas is not Atlas's: {s:?}"
    );
}

/// Negative control: a lead's turn in a chat where a Pilot was once @-mentioned is the lead's, not the Pilot's.
#[test]
fn review1200_a_leads_turn_after_a_mention_is_no_pilots() {
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let t = review1200_atlas(&store);
    let tid = {
        let s = store.lock().unwrap();
        let tid = s.create_thread("lead", "claude", None).unwrap();
        crate::teammates::record_direct_turn_for_run(&s, tid, &t, "@atlas hi", "run-at").unwrap();
        tid
    };
    let s = review1200_run(&store, tid, Some("run-lead"), "sess-lead");
    assert!(s.pilots.is_empty(), "{s:?}");
}

/// A lead stops its own side thread while it works (the child's stop fires, as the person's Stop does); a thread
/// outside the chat keeps running until the owner selects it.
#[tokio::test]
async fn thread_stop_ends_a_side_thread_or_one_the_owner_selected() {
    let dir = scratch("thread-stop");
    let app = live_app(&dir, vec![("claude", dir.join("no-such-claude"))]);
    let live = &app.live;
    let (lead, side, other) = {
        let s = live.store.lock().unwrap();
        let lead = s.create_thread("lead", "claude", None).unwrap();
        let side = s
            .create_thread_as("side", "claude", Some(lead), "chat", None)
            .unwrap();
        let other = s.create_thread("someone else", "claude", None).unwrap();
        let _ = s.set_status(side, "running");
        (lead, side, other)
    };
    live.runs.lock().unwrap().insert("stop-lead".into(), lead);
    let (tx, mut rx) = tokio::sync::oneshot::channel();
    assert!(live.children.register(side, lead, tx));
    let (tx2, mut rx2) = tokio::sync::oneshot::channel();
    assert!(live.children.register(other, 0, tx2));
    let (tx, mut turn) = tokio::sync::oneshot::channel();
    live.run_ids.register("target", other, tx);
    let caller = Caller {
        run_id: "stop-lead".into(),
        depth: 0,
    };
    let h = AppHarness(live.clone());
    let t = h
        .thread_stop(&caller, side)
        .await
        .expect("its own side thread stops");
    assert_eq!(t.thread_id, side);
    assert!(
        rx.try_recv().is_ok(),
        "the side thread's run was not told to stop"
    );
    assert!(
        live.children.stopped_by_lead(side),
        "its lead stopped it, and its result says so"
    );
    match h.thread_stop(&caller, other).await {
        Err(HarnessError::NoTeam(_)) => {}
        got => panic!("a thread that is not the lead's must be refused: {got:?}"),
    }
    assert!(rx2.try_recv().is_err(), "another thread was stopped");
    assert!(turn.try_recv().is_err());
    {
        let s = live.store.lock().unwrap();
        let chip = sequence_core::store::ThreadMention {
            thread_uid: s.room_by_thread_id(other).unwrap().unwrap().room_uid,
        };
        s.add_run_message_from(
            "stop-lead",
            lead,
            "user",
            "text",
            "stop this",
            sequence_core::store::PromptOrigin::Composer(&[chip]),
        )
        .unwrap();
    }
    assert_eq!(
        h.thread_stop(&caller, other).await.unwrap().thread_id,
        other
    );
    assert!(rx2.try_recv().is_ok());
    assert!(turn.try_recv().is_ok());
    let _ = std::fs::remove_dir_all(&dir);
}

/// #1042: the lead messaging an earlier side thread of a Pilot at or over its spend limit gets
/// the limit line on its tool call; the thread takes no prompt and no turn starts. Control: on the same host, a
/// Pilot with the same limit and nothing spent takes the prompt and starts a turn.
#[tokio::test]
async fn thread_message_to_an_over_cap_pilots_side_thread_is_refused() {
    let dir = scratch("cap-thread-message");
    let app = live_app(&dir, vec![("claude", dir.join("no-such-claude"))]);
    let live = &app.live;
    std::fs::create_dir_all(&live.data).unwrap();
    let u =
        seq_usage::Usage::open(live.data.join("usage.db"), jiff::tz::TimeZone::system()).unwrap();
    assert!(u
        .insert_run(seq_usage::RunUsage {
            provider: "claude".into(),
            account_id: "acc".into(),
            session_id: "s-atlas".into(),
            project: "p".into(),
            model: "claude-sonnet-4-5".into(),
            ts: jiff::Timestamp::now().as_millisecond(),
            input: 1_000_000,
            output: 0,
            cache_write: 0,
            cache_read: 0,
            reasoning: 0,
            request_id: None,
            task_class: seq_usage::RunClass::ChatTurn,
        })
        .unwrap());
    u.set_session_pilot("s-atlas", "atlas").unwrap();
    drop(u);
    let t: sequence_core::teammates::Teammate = serde_json::from_value(
        json!({ "id": "atlas", "name": "Atlas", "agent": "claude", "spend_cap_month_usd": 1.0 }),
    )
    .unwrap();
    let under: sequence_core::teammates::Teammate = serde_json::from_value(
        json!({ "id": "birch", "name": "Birch", "agent": "claude", "spend_cap_month_usd": 1.0 }),
    )
    .unwrap();
    let (lead, side, birch) = {
        let s = live.store.lock().unwrap();
        s.put_teammate(&t).unwrap();
        s.put_teammate(&under).unwrap();
        let lead = s.create_thread("lead", "claude", None).unwrap();
        let side = s
            .create_thread_as("side", "claude", Some(lead), "chat", None)
            .unwrap();
        s.add_message(side, "agent", "teammate", &crate::teammates::marker(&t))
            .unwrap();
        let _ = s.set_status(side, "done");
        let birch = s
            .create_thread_as("under", "claude", Some(lead), "chat", None)
            .unwrap();
        s.add_message(
            birch,
            "agent",
            "teammate",
            &crate::teammates::marker(&under),
        )
        .unwrap();
        let _ = s.set_status(birch, "done");
        (lead, side, birch)
    };
    live.runs.lock().unwrap().insert("cap-lead".into(), lead);
    live.hub.set_run_mode("cap-lead", Mode::Ask);
    let count = |thread: i64| {
        live.store
            .lock()
            .unwrap()
            .messages(thread, 0, 1000)
            .unwrap()
            .len()
    };
    let started = |thread: i64| {
        live.tasks
            .lock()
            .unwrap()
            .contains_key(&sequence_core::team::task_id(thread))
    };
    let caller = Caller {
        run_id: "cap-lead".into(),
        depth: 0,
    };
    // Hold this lead's slots until we count the prompt. Otherwise the missing CLI can
    // append its error and exit on the child runtime before the assertion reads the rows.
    let slots: Vec<_> = (0..live.slots.limit())
        .map(|_| live.slots.try_acquire(lead).unwrap())
        .collect();
    let before = count(birch);
    let got = AppHarness(live.clone())
        .thread_message(&caller, birch, "check it")
        .await;
    assert_eq!(
        (got.ok(), count(birch), started(birch)),
        (Some(sequence_core::team::task_id(birch)), before + 1, true),
        "control: a Pilot under its limit takes the prompt and starts a turn"
    );
    drop(slots);
    let done = AppHarness(live.clone())
        .await_task(&caller, &sequence_core::team::task_id(birch), 30_000)
        .await
        .unwrap();
    assert_eq!(done.status, TaskStatus::Failed);
    let rows = live.store.lock().unwrap().messages(birch, 0, 1000).unwrap();
    assert_eq!(
        rows.iter().map(|m| m.kind.as_str()).collect::<Vec<_>>(),
        ["teammate", "text", "error", "exit"]
    );
    let before = count(side);
    let got = AppHarness(live.clone())
        .thread_message(&caller, side, "check it again")
        .await;
    match got {
        Err(HarnessError::Failed(why)) => {
            assert!(why.starts_with("Atlas reached its"), "{why}")
        }
        other => panic!("an over-cap Pilot's side thread must be refused: {other:?}"),
    }
    assert_eq!(count(side), before, "nothing written");
    assert!(
        !started(side) && !live.child_runs.lock().unwrap().contains_key(&side),
        "no turn started"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A Pilot that sends another Pilot's side thread a new turn leaves a `messaged` row in its own chat, by it and
/// naming that Pilot, so the chat shows who it messaged; a plain agent's side thread leaves none.
#[tokio::test]
async fn thread_message_to_a_pilots_side_thread_is_noted_in_the_lead() {
    let dir = scratch("noted-thread-message");
    let app = live_app(&dir, vec![("claude", dir.join("no-such-claude"))]);
    let live = &app.live;
    let t: sequence_core::teammates::Teammate =
        serde_json::from_value(json!({ "id": "atlas", "name": "Atlas", "agent": "claude" }))
            .unwrap();
    let (lead, side, plain) = {
        let s = live.store.lock().unwrap();
        s.put_teammate(&t).unwrap();
        let lead = s.create_thread("Planner", "claude", None).unwrap();
        s.set_kv(&sequence_core::teammates::dm_thread_key(lead), "planner")
            .unwrap();
        let side = s
            .create_thread_as("side", "claude", Some(lead), "chat", None)
            .unwrap();
        s.add_message(side, "agent", "teammate", &crate::teammates::marker(&t))
            .unwrap();
        let plain = s
            .create_thread_as("plain", "claude", Some(lead), "chat", None)
            .unwrap();
        let _ = s.set_status(side, "done");
        let _ = s.set_status(plain, "done");
        (lead, side, plain)
    };
    live.runs.lock().unwrap().insert("noted-lead".into(), lead);
    live.hub.set_run_mode("noted-lead", Mode::Ask);
    let caller = Caller {
        run_id: "noted-lead".into(),
        depth: 0,
    };
    let noted = |live: &Live| -> Vec<(Value, Option<String>)> {
        let s = live.store.lock().unwrap();
        let by: HashMap<i64, String> = s.message_authors(lead).unwrap().into_iter().collect();
        s.messages(lead, 0, 1000)
            .unwrap()
            .into_iter()
            .filter(|m| m.kind == "messaged")
            .map(|m| {
                (
                    serde_json::from_str(&m.body).unwrap(),
                    by.get(&m.id).cloned(),
                )
            })
            .collect()
    };
    AppHarness(live.clone())
        .thread_message(&caller, plain, "check it")
        .await
        .unwrap();
    assert!(
        noted(live).is_empty(),
        "control: a plain agent's side thread"
    );
    AppHarness(live.clone())
        .thread_message(&caller, side, "check it again")
        .await
        .unwrap();
    let rows = noted(live);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(
        (
            rows[0].0["pilot"].as_str(),
            rows[0].0["thread"].as_i64(),
            rows[0].1.as_deref()
        ),
        (Some("mate:atlas"), Some(side), Some("mate:planner"))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The approval card a run has put up, if one has: its id and what it shows.
fn take_card(cards: &mut mpsc::Receiver<AgentEvent>) -> Option<(String, Value)> {
    std::iter::from_fn(|| cards.try_recv().ok()).find_map(|e| match e {
        AgentEvent::Approval { id, input, .. } => Some((id, input)),
        _ => None,
    })
}

/// [`take_card`], waited for: bounded, so a tool that never asks fails in seconds rather than hanging.
async fn next_card(cards: &mut mpsc::Receiver<AgentEvent>) -> (String, Value) {
    for _ in 0..150 {
        if let Some(c) = take_card(cards) {
            return c;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("no approval card came up for the routine");
}

/// A Pilot sets its own routine from its chat (`routine_set`): it is saved on that Pilot, on an interval and only
/// looking, and only after the person says yes, in Skip too. Nothing is saved, and nobody is asked, for an interval
/// under the floor, for a Pilot that already has a routine, or for a chat that is no Pilot's.
#[tokio::test]
async fn routine_set_saves_the_calling_pilots_own_routine_after_a_yes() {
    use seq_mcp::RoutineSetArgs;
    use sequence_core::approval::Decision;
    let dir = scratch("routine-set");
    let app = live_app(&dir, vec![("claude", dir.join("no-such-claude"))]);
    let live = &app.live;
    let (dm, plain) = {
        let s = live.store.lock().unwrap();
        let mate: sequence_core::teammates::Teammate = serde_json::from_value(json!({
            "id": "atlas", "name": "Atlas", "agent": "claude"
        }))
        .unwrap();
        s.put_teammate(&mate).unwrap();
        let dm = crate::dm::open(&s, &mate, None).unwrap();
        (dm, s.create_thread("plain chat", "claude", None).unwrap())
    };
    for (run, thread) in [("dm-run", dm), ("plain-run", plain)] {
        live.runs.lock().unwrap().insert(run.into(), thread);
        live.hub.set_run_mode(run, Mode::Skip);
    }
    live.hub.set_run_pilot_id("dm-run", "atlas", "Atlas");
    let (tx, mut cards) = mpsc::channel(16);
    live.hub.attach("dm-run", tx);
    let (tx, mut plain_cards) = mpsc::channel(16);
    live.hub.attach("plain-run", tx);
    let ask = |run: &str, every_minutes: u32| {
        let h = AppHarness(live.clone());
        let caller = Caller {
            run_id: run.into(),
            depth: 0,
        };
        let args = RoutineSetArgs {
            prompt: "sweep the GenUI notes".into(),
            every_minutes,
            name: None,
        };
        tokio::spawn(async move { h.routine_set(&caller, &args).await })
    };
    let routine = || {
        live.store
            .lock()
            .unwrap()
            .teammate("atlas")
            .unwrap()
            .unwrap()
            .routine
    };
    let answered = |call: tokio::task::JoinHandle<Result<Value, HarnessError>>| async move {
        tokio::time::timeout(std::time::Duration::from_secs(5), call)
            .await
            .expect("the call ended")
            .unwrap()
    };
    // A no: Skip still asks, and a refused routine is not saved.
    let call = ask("dm-run", 7);
    let (id, input) = next_card(&mut cards).await;
    assert_eq!(
        input["every_minutes"], 7,
        "the card says how often: {input}"
    );
    assert_eq!(
        input["prompt"], "sweep the GenUI notes",
        "and what it does: {input}"
    );
    assert!(live.hub.respond(&id, Decision::Deny));
    assert!(answered(call).await.is_err(), "a no saves nothing");
    assert!(routine().is_none());
    // A yes: saved on this Pilot, an interval, on, and it only looks.
    let call = ask("dm-run", 7);
    let (id, _) = next_card(&mut cards).await;
    assert!(live.hub.respond(&id, Decision::Allow));
    answered(call).await.expect("a yes saves it");
    let saved = routine().expect("the Pilot has a routine");
    assert_eq!(saved.every_minutes, Some(7));
    assert!(saved.enabled);
    assert_eq!(saved.prompt, "sweep the GenUI notes");
    assert_ne!(
        saved.access,
        Some(sequence_core::teammates::Access::Work),
        "a routine a Pilot makes only looks"
    );
    // Controls: an existing routine is never replaced; under the floor; and a chat that is no Pilot's. None asks.
    assert!(
        answered(ask("dm-run", 7)).await.is_err(),
        "one routine per Pilot"
    );
    let mut cleared = live
        .store
        .lock()
        .unwrap()
        .teammate("atlas")
        .unwrap()
        .unwrap();
    cleared.routine = None;
    live.store.lock().unwrap().put_teammate(&cleared).unwrap();
    assert!(answered(ask("dm-run", 4)).await.is_err(), "under 5 minutes");
    assert!(
        answered(ask("plain-run", 7)).await.is_err(),
        "no Pilot's chat"
    );
    assert!(routine().is_none(), "none of the refused calls saved");
    assert!(
        take_card(&mut cards).is_none(),
        "nobody was asked about a routine that could not be saved"
    );
    assert!(take_card(&mut plain_cards).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The merged server a DM actually gets has a read-only thread scope even when the
/// Pilot is free to propose a routine. The person still decides each call.
#[tokio::test]
async fn routine_set_over_mcp_requires_the_local_dm_lead_and_a_person() {
    use rmcp::{model::CallToolRequestParams, ClientHandler, ServiceExt};
    use sequence_core::{approval::Decision, threadtools::Scope};

    struct Client;
    impl ClientHandler for Client {}

    let dir = tempfile::tempdir().unwrap();
    let app = live_app(dir.path(), vec![]);
    let live = &app.live;
    let (dm, plain, remote) = {
        let s = live.store.guard();
        let mut mate: sequence_core::teammates::Teammate = serde_json::from_value(json!({
            "id":"atlas", "name":"Atlas", "agent":"claude"
        }))
        .unwrap();
        s.put_teammate(&mate).unwrap();
        let dm = crate::dm::open(&s, &mate, None).unwrap();
        mate.id = "away".into();
        mate.device = Some(sequence_core::teammates::Device {
            key: "ab".repeat(32),
            name: "Other".into(),
        });
        s.put_teammate(&mate).unwrap();
        (
            dm,
            s.create_thread("plain", "claude", None).unwrap(),
            crate::dm::open(&s, &mate, None).unwrap(),
        )
    };
    let path = dir.path().join("r.sock");
    let host = tokio::spawn(seq_mcp::serve_listener(
        sequence_core::ipc::bind(&path).unwrap(),
        Arc::new(AppHarness(live.clone())),
    ));
    let socket = Arc::new(seq_mcp::SocketHarness { path });
    let routine = |id| live.store.guard().teammate(id).unwrap().unwrap().routine;
    for (run, thread_id, depth) in [
        ("local", dm, 0),
        ("plain", plain, 0),
        ("child", dm, 1),
        ("shared", dm, 0),
        ("remote", remote, 0),
        ("plan", dm, 0),
        ("reader", dm, 0),
        ("alone", dm, 0),
        ("unbound", dm, 0),
        ("other", dm, 0),
        ("device", dm, 0),
    ] {
        assert!(live.activate_run(run, thread_id));
        live.secrets.guard().insert(run.into(), String::new());
        live.hub.set_run_mode(run, Mode::Skip);
        if thread_id != plain {
            assert!(sequence_core::groupchat::routes_code(
                &live.store.guard(),
                thread_id,
                true
            ));
            live.hub.set_run_codes_elsewhere(run);
            if run != "unbound" {
                let id = if matches!(run, "remote" | "other") {
                    "away"
                } else {
                    "atlas"
                };
                live.hub.set_run_pilot_id(run, id, "Atlas");
            }
        }
        match run {
            "device" => live.hub.set_run_device(run, Mode::Ask, 1000, None),
            "shared" => live.hub.set_run_peer(run, Mode::Ask),
            "plan" => live.hub.set_run_plan(run),
            "reader" => live.hub.set_run_pilot(run, true, &[]),
            "alone" => live.hub.set_run_unattended(run),
            _ => {}
        }
        let caller = Caller {
            run_id: run.into(),
            depth,
        };
        let caps = socket.caps(&caller).await;
        assert_eq!(caps.dm, thread_id != plain, "{run}");
        assert_eq!(caps.read_only, thread_id != plain, "{run}");
        let (tx, mut cards) = mpsc::channel(16);
        live.hub.attach(run, tx);
        let scope = Scope {
            thread_id,
            pilot: "claude".into(),
            read_only: caps.read_only,
            on_its_own: false,
        };
        let thread = seq_mcp::thread::ThreadServer::new(live.store.clone(), scope)
            .with_app(socket.clone(), caller.clone());
        let server =
            seq_mcp::HarnessServer::new(socket.clone(), caller.clone(), seq_mcp::DEFAULT_MAX_DEPTH)
                .with_thread(thread);
        let (a, b) = tokio::io::duplex(1 << 16);
        tokio::spawn(async move { server.serve(a).await.unwrap().waiting().await.unwrap() });
        let client = Client.serve(b).await.unwrap();
        let tools = client.list_all_tools().await.unwrap();
        let names: Vec<_> = tools.iter().map(|t| t.name.as_ref()).collect();
        let listed = |name| names.contains(&name);
        assert_eq!(listed("routine_set"), run == "local", "{run}: {names:?}");
        let proposal = || {
            CallToolRequestParams::new("routine_set").with_arguments(
                json!({"prompt":"Check notes","every_minutes":7})
                    .as_object()
                    .unwrap()
                    .clone(),
            )
        };
        let propose = || {
            let peer = client.peer().clone();
            tokio::spawn(
                async move { peer.call_tool(proposal()).await.unwrap().is_error == Some(true) },
            )
        };
        if run == "local" {
            for name in ["thread_post", "bot_create", "find_tools", "use_tool"] {
                assert!(!listed(name));
            }
            use rmcp::{
                model::{ClientRequest, Request},
                service::PeerRequestOptions,
            };
            let sibling = propose();
            let (pending, _) = next_card(&mut cards).await;
            let request = client
                .send_cancellable_request(
                    ClientRequest::CallToolRequest(Request::new(proposal())),
                    PeerRequestOptions::no_options(),
                )
                .await
                .unwrap();
            let (cancelled, _) = next_card(&mut cards).await;
            request.cancel(None).await.unwrap();
            let retired =
                tokio::time::timeout(std::time::Duration::from_secs(2), cards.recv()).await;
            assert!(
                !live.hub.respond(&cancelled, Decision::Allow),
                "late Allow accepted"
            );
            assert!(matches!(
                retired,
                Ok(Some(AgentEvent::ApprovalResolved { id, decision: Decision::Deny })) if id == cancelled
            ));
            assert_eq!(live.hub.pending_ids(), std::slice::from_ref(&pending));
            assert!(live.hub.respond(&pending, Decision::Deny));
            assert!(sibling.await.unwrap());
            assert!(routine("atlas").is_none());

            for decision in [Decision::Deny, Decision::Allow] {
                let call = propose();
                let (id, input) = next_card(&mut cards).await;
                assert_eq!(
                    input,
                    json!({"pilot":"Atlas","prompt":"Check notes","every_minutes":7,"access":"read"})
                );
                assert!(routine("atlas").is_none());
                assert!(live.hub.respond(&id, decision));
                assert_eq!(call.await.unwrap(), decision == Decision::Deny);
            }
            let saved = routine("atlas").unwrap();
            assert_eq!(saved.prompt, "Check notes");
            // check_routine_at normalizes the draft's unset access to an explicit read.
            assert_eq!(saved.access, Some(sequence_core::teammates::Access::Read));
            let mut atlas = live.store.guard().teammate("atlas").unwrap().unwrap();
            atlas.routine = None;
            live.store.guard().put_teammate(&atlas).unwrap();
        } else {
            assert!(
                tokio::time::timeout(std::time::Duration::from_secs(3), propose())
                    .await
                    .unwrap()
                    .unwrap(),
                "{run}"
            );
            let args = seq_mcp::RoutineSetArgs {
                prompt: "Check notes".into(),
                every_minutes: 7,
                name: None,
            };
            assert!(
                tokio::time::timeout(
                    std::time::Duration::from_secs(3),
                    socket.routine_set(&caller, &args)
                )
                .await
                .unwrap()
                .is_err(),
                "{run}"
            );
            assert!(take_card(&mut cards).is_none(), "{run}");
            assert!(routine("atlas").is_none() && routine("away").is_none());
        }
    }
    host.abort();
}
