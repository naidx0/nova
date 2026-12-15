//! Memory reads and writes an agent makes.
use super::*;

/// Security review of ticket 134 (item 2) and the ticket 80 decision ("unattended runs are blocked"): a memory read
/// follows the chat-read run classes. The person's own seat and a bot's run read (logged); a routine, a walk-away
/// brief, a peer's run and a run with no permission policy are refused, by every read path, and get nothing.
/// Before: they read the chat's, project's and global notes, only logged.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn memory_reads_are_refused_to_routines_briefs_peers_and_runs_with_no_policy() {
    let dir = scratch("memread-run-class");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let t = live
        .store
        .lock()
        .unwrap()
        .create_thread("Chat", "claude", None)
        .unwrap();
    for run in [
        "mr-mine",
        "mr-bot",
        "mr-night",
        "mr-brief",
        "mr-peer",
        "mr-nobody",
    ] {
        live.runs.lock().unwrap().insert(run.into(), t);
    }
    live.hub.set_run_mode("mr-mine", Mode::Ask);
    live.hub.set_run_declining("mr-bot", Mode::Auto);
    live.hub.set_run_unattended("mr-night");
    live.hub
        .set_run_held_with_mode("mr-brief", 1_000, Mode::Auto);
    live.hub.set_run_peer("mr-peer", Mode::Auto);
    let h = AppHarness(live.clone());
    let at = |run: &str| Caller {
        run_id: run.into(),
        depth: 0,
    };
    h.memory_write(&at("mr-mine"), mem_entry("deploy", None))
        .await
        .unwrap();
    for run in ["mr-mine", "mr-bot"] {
        let found = h.memory_read(&at(run), "deploy", 10).await.unwrap();
        assert_eq!(found.len(), 1, "{run}: {found:?}");
    }
    for run in ["mr-night", "mr-brief", "mr-peer", "mr-nobody"] {
        let plain = h.memory_read(&at(run), "deploy", 10).await;
        assert!(plain.is_err(), "{run}: {plain:?}");
        for scope in [None, Some("workspace")] {
            let r = h.memory_read_scoped(&at(run), "deploy", scope, 10).await;
            let err = r.expect_err(run).to_string();
            assert!(
                err.contains(seq_mcp::MEMORY_REFUSED),
                "{run} {scope:?}: {err}"
            );
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// Friend memory: the person's own Pilot answering a friend may search the person's brain when
/// it calls the tool, and finds what the person wrote; the same friend's run with no Pilot, with a Pilot this person
/// never saved, as a bot, from the person's paired computer, or the Pilot's own routine (no friend asked) finds nothing. Nothing reaches the friend's turn
/// unasked: `reads_memory` stays closed to every peer run, the Pilot's included.
#[tokio::test]
async fn a_pilot_answering_a_friend_may_search_the_persons_brain_and_nothing_else_may() {
    let dir = scratch("memread-pilot-friend");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let t = {
        let s = live.store.lock().unwrap();
        let rex =
            serde_json::from_value(json!({"id": "rex", "name": "Rex", "agent": "claude"})).unwrap();
        s.put_teammate(&rex).unwrap();
        s.create_thread("Chat with Ben", "claude", None).unwrap()
    };
    let runs = [
        "pf-mine",
        "pf-rex",
        "pf-bare",
        "pf-ghost",
        "pf-bot",
        "pf-device",
        "pf-night",
    ];
    for run in runs {
        live.runs.lock().unwrap().insert(run.into(), t);
    }
    live.hub.set_run_mode("pf-mine", Mode::Ask);
    for run in ["pf-rex", "pf-bare", "pf-ghost", "pf-bot"] {
        live.hub.set_run_peer(run, Mode::Auto);
    }
    live.hub
        .set_run_device("pf-device", Mode::Auto, 1_000, None);
    live.hub.set_run_unattended("pf-night");
    let bind = |run: &str, mate: &str| {
        let m = crate::teammates::MateRun {
            teammate: mate.into(),
            project: None,
            chat: Some(t),
        };
        crate::teammates::bind_run(run, m);
    };
    bind("pf-rex", "rex");
    bind("pf-ghost", "ghost");
    bind("pf-bot", "bot:helper");
    bind("pf-device", "rex");
    bind("pf-night", "rex");
    let h = AppHarness(live.clone());
    let at = |run: &str| Caller {
        run_id: run.into(),
        depth: 0,
    };
    h.memory_write(&at("pf-mine"), mem_entry("deploy", None))
        .await
        .unwrap();
    let found = h.memory_read(&at("pf-rex"), "deploy", 10).await.unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        !reads_memory(&live.hub, "pf-rex"),
        "nothing is put in a friend's turn unasked"
    );
    for run in ["pf-bare", "pf-ghost", "pf-bot", "pf-device", "pf-night"] {
        let r = h.memory_read(&at(run), "deploy", 10).await;
        let err = r.expect_err(run).to_string();
        assert!(err.contains(seq_mcp::MEMORY_REFUSED), "{run}: {err}");
    }
    for run in runs {
        crate::teammates::unbind_run(run);
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// Repeated memory searches are asked once. A Pilot that searches memory again with
/// the same words in the same run gets the same answer with no second search or request row; a write in between
/// makes the next search read the store again.
#[tokio::test]
async fn a_repeated_memory_search_in_one_run_is_asked_once() {
    let dir = scratch("memread-repeat");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let t = live
        .store
        .lock()
        .unwrap()
        .create_thread("Chat", "claude", None)
        .unwrap();
    live.runs.lock().unwrap().insert("rp-mine".into(), t);
    live.hub.set_run_mode("rp-mine", Mode::Ask);
    let h = AppHarness(live.clone());
    let at = Caller {
        run_id: "rp-mine".into(),
        depth: 0,
    };
    h.memory_write(&at, mem_entry("deploy", None))
        .await
        .unwrap();
    let searches = || {
        let s = live.store.lock().unwrap();
        let all = s.mem_requests(50).unwrap();
        all.iter().filter(|r| r.via == "search").count()
    };
    let a = h.memory_read(&at, "deploy", 10).await.unwrap();
    let b = h.memory_read(&at, "Deploy ", 10).await.unwrap();
    assert_eq!(a, b);
    assert_eq!(searches(), 1, "the repeat was not asked again");
    h.memory_write(&at, mem_entry("deploy rollback", None))
        .await
        .unwrap();
    let c = h.memory_read(&at, "deploy", 10).await.unwrap();
    assert_eq!(searches(), 2, "after a write the store is read again");
    assert_eq!(c.len(), 2, "{c:?}");
    let _ = std::fs::remove_dir_all(dir);
}

/// A harness memory entry for the memory tests below.
fn mem_entry(key: &str, project: Option<&str>) -> MemoryEntry {
    MemoryEntry {
        // A flat scope keeps these tests on the project-note path; "workspace" is the shared
        // brain now (`mem_entries`), refused with no linked workspace.
        scope: "agent".into(),
        key: key.into(),
        body: format!("{key} notes"),
        project: project.map(str::to_string),
        aliases: None,
    }
}

/// Factory ticket 6 (plan slice 6.3): an agent's `memory_write` files its note in the calling thread's own project
/// and chat. Naming another project used to win, so a run in Alpha could write into Beta's memory (and a run in a
/// chat with no folder into any project's); now it is refused and nothing is written. Its own project, in any
/// spelling, or none files the note under the thread's project, chat and thread.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn an_agent_s_memory_write_stays_in_its_own_thread_s_project() {
    use sequence_core::memlayers::Layer;
    let dir = scratch("memwrite-own-project");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let (alpha, beta) = ("/w/alpha", "/w/beta");
    let (ta, tc) = {
        let s = live.store.lock().unwrap();
        (
            s.create_thread_as("Alpha", "claude", None, "chat", Some(alpha))
                .unwrap(),
            s.create_thread("No folder", "claude", None).unwrap(),
        )
    };
    live.runs.lock().unwrap().insert("mw-alpha".into(), ta);
    live.runs.lock().unwrap().insert("mw-chat".into(), tc);
    let h = AppHarness(live.clone());
    let at = |run: &str| Caller {
        run_id: run.into(),
        depth: 0,
    };
    for (run, key) in [("mw-alpha", "deploy"), ("mw-chat", "venue")] {
        let e = h
            .memory_write(&at(run), mem_entry(key, Some(beta)))
            .await
            .expect_err("another project's memory is not this thread's to write")
            .to_string();
        assert!(e.contains("own project"), "{e}");
    }
    // An agent's note is an entry of the layered store now (`mem_remember_scoped`), not a chat note.
    let entries = || live.store.lock().unwrap().mem_export().unwrap().entries;
    assert!(entries().is_empty(), "nothing written anywhere");
    h.memory_write(&at("mw-alpha"), mem_entry("deploy", Some("/w/alpha/")))
        .await
        .unwrap();
    h.memory_write(&at("mw-alpha"), mem_entry("build", None))
        .await
        .unwrap();
    h.memory_write(&at("mw-chat"), mem_entry("venue", None))
        .await
        .unwrap();
    let notes = entries();
    // Where a note was filed: its layer and that layer's key, and the thread it came from.
    let place = |topic: &str| {
        let m = notes.iter().find(|m| m.topic == topic).unwrap();
        (m.layer, m.key.clone(), m.origin.reference.clone())
    };
    let (layer, alpha_key, from) = place("deploy");
    assert_eq!(
        (layer, from.as_str()),
        (Layer::Project, ta.to_string().as_str()),
        "its own project, its own spelling"
    );
    assert_eq!(
        place("build"),
        (Layer::Project, alpha_key.clone(), ta.to_string()),
        "no project named: the thread's own"
    );
    let (layer, chat_key, from) = place("venue");
    assert_eq!((layer, from), (Layer::Chat, tc.to_string()));
    assert_ne!(
        chat_key, alpha_key,
        "a chat with no folder files in its chat, not in Alpha"
    );
    assert_eq!(notes.len(), 3);
    let _ = std::fs::remove_dir_all(dir);
}

/// Nightly ticket 25: the app harness's `memory_write` redacts the body before it is stored (obviously fake values).
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn an_agent_s_memory_write_is_stored_redacted() {
    let dir = scratch("memwrite-redacted");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let t = live
        .store
        .lock()
        .unwrap()
        .create_thread("Chat", "claude", None)
        .unwrap();
    live.runs.lock().unwrap().insert("mw-redact".into(), t);
    let h = AppHarness(live.clone());
    let mut e = mem_entry("deploy", None);
    e.body = "deploy uses sk-FAKEFAKEFAKEFAKEFAKEFAKEFAKEFAKEFAKE0123 and DB_PASSWORD=hunter2fake"
        .into();
    let caller = Caller {
        run_id: "mw-redact".into(),
        depth: 0,
    };
    h.memory_write(&caller, e).await.unwrap();
    let notes = live.store.lock().unwrap().mem_export().unwrap().entries;
    assert_eq!(notes.len(), 1, "{notes:?}");
    let body = &notes[0].text;
    assert!(
        !body.contains("sk-FAKE") && !body.contains("hunter2fake"),
        "{body}"
    );
    assert!(body.starts_with("deploy uses [redacted]"), "{body}");
    let _ = std::fs::remove_dir_all(dir);
}

/// Ticket 60: the app harness's `memory_write` stores the aliases an agent gave (redacted, never returned by a read),
/// and a search by one of them finds the note.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn an_agent_s_memory_write_stores_its_aliases_redacted_and_a_search_finds_by_them() {
    let dir = scratch("memwrite-aliases");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let t = live
        .store
        .lock()
        .unwrap()
        .create_thread("Chat", "claude", None)
        .unwrap();
    live.runs.lock().unwrap().insert("mw-alias".into(), t);
    live.hub.set_run_mode("mw-alias", Mode::Ask);
    let h = AppHarness(live.clone());
    let mut e = mem_entry("deploy", None);
    e.body = "Production goes out through Vercel.".into();
    e.aliases = Some("ship publish DB_PASSWORD=hunter2fake".into());
    let caller = Caller {
        run_id: "mw-alias".into(),
        depth: 0,
    };
    h.memory_write(&caller, e).await.unwrap();
    let found = h.memory_read(&caller, "publish", 10).await.unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].aliases, None);
    let notes = live.store.lock().unwrap().mem_export().unwrap().entries;
    let stored = &notes.iter().find(|m| m.topic == "deploy").unwrap().aliases;
    assert!(!stored.contains("hunter2fake"), "{stored}");
    assert!(stored.starts_with("ship publish"), "{stored}");
    let _ = std::fs::remove_dir_all(dir);
}

/// Lane-e ticket 202: `memory_read_scoped` pushes the scope into the store query, so the answer is bm25-ranked
/// within the scope and the limit applies after filtering. The old read fetched the top `limit x 10` of every
/// scope and then filtered: when another scope's notes outranked the asked scope's past that cutoff, the scoped
/// read came back empty although the scope had matches. Built on every platform (no `live_app`: its fakes are
/// Windows/Linux-only, and this test needs none).
#[tokio::test]
async fn a_scoped_memory_read_is_ranked_within_its_scope() {
    let dir = scratch("memread-scoped");
    let (hub, _asks) = ApprovalHub::new(Mode::Auto);
    let live = Live::new_in(
        Arc::new(Mutex::new(Store::memory_db().unwrap())),
        hub,
        Arc::new(sequence_core::runs::RunRegistry::default()),
        dir.join("approvals.sock"),
        dir.join("seqd-not-built"),
        Arc::new(crate::NoEvents),
        dir.join("data"),
        dir.join("home"),
        Box::new(Vec::new),
    );
    let t = live
        .store
        .lock()
        .unwrap()
        .create_thread("Chat", "claude", None)
        .unwrap();
    live.runs.lock().unwrap().insert("ms-read".into(), t);
    live.hub.set_run_mode("ms-read", Mode::Ask);
    let h = AppHarness(live.clone());
    let caller = Caller {
        run_id: "ms-read".into(),
        depth: 0,
    };
    // 105 agent notes match both query words; 5 personal notes match only "deploy", so every agent note
    // outranks every personal note. limit 3 asks for more than the post-filter cutoff of the unscoped top-100.
    // Changed contract (ticket 1556): the engine dedupes identical texts into one entry, so the notes' bodies
    // differ.
    for i in 0..105 {
        let mut e = mem_entry(&format!("w{i}"), None);
        e.body = format!("deploy alpha rollout notes {i}");
        h.memory_write(&caller, e).await.unwrap();
    }
    for i in 0..5 {
        let mut e = mem_entry(&format!("t{i}"), None);
        e.scope = "personal".into();
        e.body = format!("deploy notes {i}");
        h.memory_write(&caller, e).await.unwrap();
    }
    let found = h
        .memory_read_scoped(&caller, "deploy alpha", Some("personal"), 3)
        .await
        .unwrap();
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found.iter().all(|m| m.scope == "personal"), "{found:?}");
    // The same scope with room for all five returns all five, best first.
    let all = h
        .memory_read_scoped(&caller, "deploy alpha", Some("personal"), 10)
        .await
        .unwrap();
    assert_eq!(all.len(), 5, "{all:?}");
    let _ = std::fs::remove_dir_all(dir);
}

/// Factory ticket 6 (plan slice 6.4): an agent's `memory_read` reads as its thread's project and chat, by the rule
/// a turn's automatic recall uses. It named only the project, so a note of the agent's own chat was given to its
/// turns but not found by its own search. Chat 7 and its side thread find chat 7's note; chat 8 never does.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn an_agent_s_memory_read_finds_its_own_chat_s_notes_and_never_another_chat_s() {
    let dir = scratch("memread-own-chat");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let (c7, side, c8) = {
        let s = live.store.lock().unwrap();
        let c7 = s.create_thread("Chat 7", "claude", None).unwrap();
        let side = s.create_thread("Side of 7", "codex", Some(c7)).unwrap();
        (c7, side, s.create_thread("Chat 8", "claude", None).unwrap())
    };
    for (run, t) in [("mr-7", c7), ("mr-side", side), ("mr-8", c8)] {
        live.runs.lock().unwrap().insert(run.into(), t);
        live.hub.set_run_mode(run, Mode::Ask);
    }
    let h = AppHarness(live.clone());
    let at = |run: &str| Caller {
        run_id: run.into(),
        depth: 0,
    };
    h.memory_write(&at("mr-7"), mem_entry("launch", None))
        .await
        .unwrap();
    h.memory_write(&at("mr-8"), mem_entry("venue", None))
        .await
        .unwrap();
    let read = |run: &'static str, q: &'static str| {
        let (h, at) = (&h, &at);
        async move {
            let mut keys: Vec<String> = h
                .memory_read(&at(run), q, 20)
                .await
                .unwrap()
                .into_iter()
                .map(|e| e.key)
                .collect();
            keys.sort();
            keys
        }
    };
    assert_eq!(read("mr-7", "").await, ["launch"]);
    assert_eq!(read("mr-7", "launch").await, ["launch"]);
    assert_eq!(
        read("mr-side", "launch").await,
        ["launch"],
        "a side thread reads as its chat"
    );
    assert_eq!(read("mr-8", "").await, ["venue"]);
    assert!(
        read("mr-8", "launch").await.is_empty(),
        "never another chat's note"
    );
    let _ = std::fs::remove_dir_all(dir);
}
