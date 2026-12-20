//! A watched run's events and the uids they travel under.
use super::*;

/// A watched run's events carry the uid their message travels under in the op log: each piece of a streamed reply
/// the reply's one uid from its first piece on, a step its own. A computer that watched the run then knows each
/// message when the log brings it.
#[tokio::test]
async fn a_watched_runs_events_carry_the_uids_their_messages_travel_under() {
    let dir = scratch("tap-uids");
    let TestApp { live, .. } = live_app(&dir, vec![]);
    let thread = live
        .store
        .lock()
        .unwrap()
        .create_thread("t", "claude", None)
        .unwrap();
    let seen: Arc<Mutex<Vec<Stamped>>> = Default::default();
    let into = seen.clone();
    let tap = live.taps.watch(
        thread,
        Arc::new(move |s: &Stamped| into.lock().unwrap().push(s.clone())),
    );
    let text = |d: &str| AgentEvent::Text {
        delta: d.into(),
        phase: None,
    };
    let step: AgentEvent = serde_json::from_value(json!({"type": "step", "kind": "read",
        "label": "Read", "target": "src/form.tsx", "status": "done", "id": "toolu_1"}))
    .unwrap();
    let (tx, rx) = mpsc::channel(16);
    // Two pieces queued together are stored as one batch; the piece after the step on its own.
    for ev in [
        text("Reading "),
        text("it."),
        step,
        text("Done."),
        AgentEvent::Done {
            summary: String::new(),
        },
    ] {
        tx.send(ev).await.unwrap();
    }
    drop(tx);
    live.pump(thread, "claude".into(), rx, |_| true, |_| {})
        .await
        .unwrap()
        .unwrap();
    drop(tap);
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 5, "{seen:?}");
    let s = live.store.lock().unwrap();
    let device = s.mem_device().unwrap();
    let travelled: Vec<String> = s
        .mem_ops_since(&device, 0)
        .unwrap()
        .into_iter()
        .filter(|o| o.kind == "msg")
        .map(|o| o.uid)
        .collect();
    let mut stamped: Vec<String> = seen.iter().filter_map(|e| e.uid.clone()).collect();
    stamped.dedup();
    assert_eq!(stamped, travelled, "{seen:?}");
    assert_eq!(
        travelled.len(),
        4,
        "the first reply, the step, the second reply, the end"
    );
    assert_eq!(seen[0].uid, seen[1].uid, "one reply, one uid");
    assert_eq!(
        serde_json::to_value(&seen[0]).unwrap(),
        json!({"type": "text", "delta": "Reading ", "uid": travelled[0]}),
        "the uid sits beside the event's own fields"
    );
    drop(s);
    drop(live);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A watcher dropped without unwatching stops watching: its tap leaves the thread, and the thread's entry goes with
/// its last tap, so nothing piles up.
#[test]
fn a_dropped_watch_stops_watching() {
    let taps = Arc::new(Taps::default());
    let gone = taps.watch(7, Arc::new(|_: &Stamped| {}));
    let kept = taps.watch(7, Arc::new(|_: &Stamped| {}));
    assert_eq!(taps.of(7).len(), 2);
    drop(gone);
    assert_eq!(taps.of(7).len(), 1, "the dropped watcher is gone");
    drop(kept);
    assert!(
        taps.by_thread.lock().unwrap().is_empty(),
        "and the thread with its last watcher"
    );
}

/// A watcher of every thread hears each thread's runs, with the thread and run each event is of, until it drops.
#[test]
fn a_watcher_of_every_thread_hears_each_threads_runs() {
    let taps = Arc::new(Taps::default());
    let heard = Arc::new(Mutex::new(vec![]));
    let h = heard.clone();
    let all = taps.watch_all(Arc::new(move |s: &Stamped| {
        h.lock()
            .unwrap()
            .push((s.thread, s.run.clone(), s.uid.clone()));
    }));
    let one = taps.watch(7, Arc::new(|_: &Stamped| {}));
    let done = AgentEvent::Done {
        summary: String::new(),
    };
    taps.tell(7, &done, Some("u7".into()), Some("run-a"));
    taps.tell(9, &done, None, None);
    assert_eq!(
        *heard.lock().unwrap(),
        [
            (7, Some("run-a".into()), Some("u7".into())),
            (9, None, None)
        ]
    );
    assert_eq!(
        taps.of(7).len(),
        2,
        "the thread's own watcher and the one of every thread"
    );
    drop(all);
    taps.tell(9, &done, None, None);
    assert_eq!(heard.lock().unwrap().len(), 2, "dropped, it hears no more");
    drop(one);
    assert!(taps.by_thread.lock().unwrap().is_empty());
}

/// Two runs can stream into one thread at once: nothing holds a thread to one run (a turn sent while a Pilot
/// answers in it, two senders that both found it idle), so their pieces interleave in the thread. Every piece a
/// watcher gets carries the uid of the message it travels in, and the log carries the words under those uids.
#[tokio::test]
async fn two_runs_streaming_into_one_thread_stamp_the_messages_the_log_carries() {
    let dir = scratch("tap-two-runs");
    let TestApp { live, .. } = live_app(&dir, vec![]);
    let thread = live
        .store
        .lock()
        .unwrap()
        .create_thread("t", "claude", None)
        .unwrap();
    let seen: Arc<Mutex<Vec<Stamped>>> = Default::default();
    let into = seen.clone();
    let tap = live.taps.watch(
        thread,
        Arc::new(move |s: &Stamped| into.lock().unwrap().push(s.clone())),
    );
    let start = |run: &str| {
        let (tx, rx) = mpsc::channel(16);
        let run = PumpRun {
            run_id: run.into(),
            thread_id: thread,
            agent: "claude".into(),
            class: seq_usage::RunClass::ChatTurn,
        };
        (tx, live.pump_with_resume(run, rx, |_| true, |_| {}, None))
    };
    let (a, run_a) = start("run-a");
    let (b, run_b) = start("run-b");
    let text = |d: &str| AgentEvent::Text {
        delta: d.into(),
        phase: None,
    };
    let done = || AgentEvent::Done {
        summary: String::new(),
    };
    // One event at a time, each stored before the next is sent, so the runs' pieces interleave in the thread.
    for (tx, ev) in [
        (&a, text("Alpha ")),
        (&b, text("Beta ")),
        (&a, text("one.")),
        (&b, text("two.")),
        (&a, done()),
        (&b, done()),
    ] {
        let had = seen.lock().unwrap().len();
        tx.send(ev).await.unwrap();
        let mut waited = 0;
        while seen.lock().unwrap().len() == had {
            assert!(waited < 1000, "the event never reached the watcher");
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            waited += 1;
        }
    }
    drop((a, b));
    run_a.await.unwrap().unwrap();
    run_b.await.unwrap().unwrap();
    drop(tap);
    let seen = seen.lock().unwrap().clone();
    let s = live.store.lock().unwrap();
    let device = s.mem_device().unwrap();
    // The log's text messages, by uid: what each says.
    let logged: Vec<(String, String)> = s
        .mem_ops_since(&device, 0)
        .unwrap()
        .into_iter()
        .filter(|o| o.kind == "msg")
        .filter_map(|o| {
            let m: Value = serde_json::from_str(&o.body).unwrap();
            match serde_json::from_str(m["body"].as_str()?).ok()? {
                AgentEvent::Text { delta, .. } => Some((o.uid, delta)),
                _ => None,
            }
        })
        .collect();
    // What the watcher was told, by uid: the words of the pieces stamped with it.
    let mut told: Vec<(String, String)> = vec![];
    for e in &seen {
        let AgentEvent::Text { delta, .. } = &e.ev else {
            continue;
        };
        let uid = e.uid.clone().expect("every piece carries a uid");
        match told.iter_mut().find(|(u, _)| *u == uid) {
            Some((_, words)) => words.push_str(delta),
            None => told.push((uid, delta.clone())),
        }
    }
    let sorted = |mut v: Vec<(String, String)>| {
        v.sort();
        v
    };
    assert_eq!(sorted(told), sorted(logged), "{seen:?}");
    drop(s);
    drop(live);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A person's message written while a reply streams (a steer) ends the reply there. The pieces before it travel as
/// one message under the uid their live events carried and the pieces after it as another, so a watcher matches
/// every message the log brings.
#[tokio::test]
async fn a_message_written_mid_reply_leaves_every_stamp_matching_the_log() {
    let dir = scratch("tap-steer");
    let TestApp { live, .. } = live_app(&dir, vec![]);
    let thread = live
        .store
        .lock()
        .unwrap()
        .create_thread("t", "claude", None)
        .unwrap();
    let seen: Arc<Mutex<Vec<Stamped>>> = Default::default();
    let into = seen.clone();
    let tap = live.taps.watch(
        thread,
        Arc::new(move |s: &Stamped| into.lock().unwrap().push(s.clone())),
    );
    let text = |d: &str| AgentEvent::Text {
        delta: d.into(),
        phase: None,
    };
    let (tx, rx) = mpsc::channel(16);
    let run = live.pump(thread, "claude".into(), rx, |_| true, |_| {});
    for ev in [text("Reading "), text("it.")] {
        tx.send(ev).await.unwrap();
    }
    let mut waited = 0;
    while seen.lock().unwrap().len() < 2 {
        assert!(waited < 1000, "the pieces never reached the watcher");
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        waited += 1;
    }
    live.store
        .lock()
        .unwrap()
        .add_message(thread, "user", "text", "use the v2 API instead")
        .unwrap();
    for ev in [
        text("Using "),
        text("v2."),
        AgentEvent::Done {
            summary: String::new(),
        },
    ] {
        tx.send(ev).await.unwrap();
    }
    drop(tx);
    run.await.unwrap().unwrap();
    drop(tap);
    let seen = seen.lock().unwrap().clone();
    let s = live.store.lock().unwrap();
    let device = s.mem_device().unwrap();
    let travelled: Vec<String> = s
        .mem_ops_since(&device, 0)
        .unwrap()
        .into_iter()
        .filter(|o| o.kind == "msg" && !o.body.contains("\"role\":\"user\""))
        .map(|o| o.uid)
        .collect();
    let mut stamped: Vec<String> = seen.iter().filter_map(|e| e.uid.clone()).collect();
    stamped.dedup();
    assert_eq!(stamped, travelled, "{seen:?}");
    assert_eq!(
        travelled.len(),
        3,
        "the reply before the message, the reply after it, the end"
    );
    drop(s);
    drop(live);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The uid a batch of pieces carries is decided with its write, not read again per piece: a person's message that
/// lands while the first piece is handed out (here, by the watcher itself) logs the reply, and the next piece still
/// carries the uid the reply travels under.
#[tokio::test]
async fn a_batch_carries_the_uid_decided_with_its_write() {
    let dir = scratch("tap-batch");
    let TestApp { live, .. } = live_app(&dir, vec![]);
    let thread = live
        .store
        .lock()
        .unwrap()
        .create_thread("t", "claude", None)
        .unwrap();
    let seen: Arc<Mutex<Vec<Stamped>>> = Default::default();
    let into = seen.clone();
    let store = live.store.clone();
    let tap = live.taps.watch(
        thread,
        Arc::new(move |s: &Stamped| {
            let first = {
                let mut seen = into.lock().unwrap();
                seen.push(s.clone());
                seen.len() == 1
            };
            if first {
                store
                    .lock()
                    .unwrap()
                    .add_message(thread, "user", "text", "use the v2 API instead")
                    .unwrap();
            }
        }),
    );
    let text = |d: &str| AgentEvent::Text {
        delta: d.into(),
        phase: None,
    };
    let (tx, rx) = mpsc::channel(16);
    // Queued before the run reads them, so they are stored as one batch.
    for ev in [
        text("Reading "),
        text("it."),
        AgentEvent::Done {
            summary: String::new(),
        },
    ] {
        tx.send(ev).await.unwrap();
    }
    drop(tx);
    live.pump(thread, "claude".into(), rx, |_| true, |_| {})
        .await
        .unwrap()
        .unwrap();
    drop(tap);
    let seen = seen.lock().unwrap().clone();
    let s = live.store.lock().unwrap();
    let device = s.mem_device().unwrap();
    let reply: Vec<String> = s
        .mem_ops_since(&device, 0)
        .unwrap()
        .into_iter()
        .filter(|o| o.kind == "msg" && o.body.contains("\"role\":\"agent\",\"kind\":\"text\""))
        .map(|o| o.uid)
        .collect();
    assert_eq!(reply.len(), 1, "{reply:?}");
    assert_eq!(seen[0].uid.as_ref(), Some(&reply[0]), "{seen:?}");
    assert_eq!(seen[1].uid.as_ref(), Some(&reply[0]), "{seen:?}");
    drop(s);
    drop(live);
    let _ = std::fs::remove_dir_all(&dir);
}
