//! Streaming over links that drop, repeat and reorder frames, through a slow inbox, and across a reconnect.
//! The check is always the same: the receiver ends with exactly the sender's folded run (no event lost, none
//! applied twice), however the frames travelled.
use crate::common::{key, World};
use seq_peer::id::Identity;
use seq_peer::member::MemberEvent;
use seq_peer::stream::{Accepted, Flow, Out, StreamConfig, StreamReceiver, Streamer};
use seq_peer::transport::{Faults, MemHub, Received, Route, Transport};
use seq_peer::wire::{Frame, Payload, SignedEnvelope};
use seq_peer::{HostEvent, Policy};
use sequence_core::group::{AgentOrigin, ChatMember};
use sequence_core::{AgentEvent, StepKind, StepStatus};

fn text(s: &str) -> AgentEvent {
    AgentEvent::Text {
        delta: s.into(),
        phase: None,
    }
}

fn step(id: &str, status: StepStatus) -> AgentEvent {
    AgentEvent::Step {
        place: None,
        kind: StepKind::Term,
        label: "Ran".into(),
        target: "cargo test".into(),
        status,
        id: Some(id.into()),
        detail: None,
        added: None,
        removed: None,
        patch: None,
        exit_code: None,
        output_hash: None,
        duration_ms: None,
        output: None,
        output_bytes: None,
        tool: None,
        result: None,
    }
}

/// A run of `n` events: words, with a tool call every 40 and its result after.
fn script(n: usize) -> Vec<AgentEvent> {
    let mut v = vec![];
    for i in 0..n {
        if i % 40 == 7 {
            v.push(step(&format!("t{i}"), StepStatus::Running));
        } else if i % 40 == 9 {
            v.push(step(&format!("t{}", i - 2), StepStatus::Done));
        } else {
            v.push(text(&format!("w{i} ")));
        }
    }
    v
}

fn seal(id: &Identity, frame: Frame, now: i64) -> Vec<u8> {
    let p = Payload {
        chat: "c1".into(),
        seq: 0,
        sent_at: now,
        frame,
    };
    SignedEnvelope::seal(id, &p).unwrap().to_bytes()
}

/// One sender, one receiver, the stream layer alone over a faulty hub. Returns (receiver, streamer, ticks).
fn run(
    faults: Faults,
    cap: usize,
    cfg: StreamConfig,
    events: Vec<AgentEvent>,
    stall: Option<(usize, usize)>,
) -> (StreamReceiver, Streamer, usize) {
    let hub = MemHub::new(cap);
    let (hid, mid) = (Identity::from_seed(&[1; 32]), Identity::from_seed(&[2; 32]));
    let mut ht = hub.connect(hid.key());
    let mut mt = hub.connect(mid.key());
    hub.set_faults(faults);
    let mut s = Streamer::new("r1", "claude", cfg);
    let mut flow = Flow::default();
    let mut rx = StreamReceiver::new("r1", "claude");
    let mut now = 0i64;
    let mut next = 0;
    for tick in 0..200_000 {
        now += 5;
        if next < events.len() {
            s.push(events[next].clone(), now);
            next += 1;
            if next == events.len() {
                s.finish();
            }
        }
        s.tick(now);
        while let Some(out) = flow.want(&s, now) {
            let f = match &out {
                Out::Batch(b) => Frame::AgentBatch { batch: b.clone() },
                Out::Snapshot(x) => Frame::StreamSnapshot { snap: x.clone() },
            };
            if ht
                .send(&Route::Peer(mid.key()), seal(&hid, f, now))
                .is_err()
            {
                break;
            }
            flow.sent(&out, now);
        }
        let stalled = stall.is_some_and(|(a, b)| tick >= a && tick < b);
        if !stalled {
            let mut got_any = false;
            while let Some(r) = mt.try_recv() {
                let Received::Frame { bytes, .. } = r else {
                    continue;
                };
                let o = SignedEnvelope::open(&bytes).expect("signed by the host");
                match o.payload.frame {
                    Frame::AgentBatch { batch } => {
                        rx.accept(batch);
                    }
                    Frame::StreamSnapshot { snap } => {
                        rx.accept_snapshot(snap);
                    }
                    _ => {}
                }
                got_any = true;
            }
            if got_any {
                let _ = mt.send(
                    &Route::Peer(hid.key()),
                    seal(
                        &mid,
                        Frame::StreamCursor {
                            cursor: rx.cursor(),
                        },
                        now,
                    ),
                );
            }
        }
        while let Some(r) = ht.try_recv() {
            let Received::Frame { bytes, .. } = r else {
                continue;
            };
            if let Frame::StreamCursor { cursor } =
                SignedEnvelope::open(&bytes).unwrap().payload.frame
            {
                flow.on_cursor(&cursor, now);
            }
        }
        if next == events.len() && rx.finished() && rx.upto() == s.head() && flow.done(&s) {
            return (rx, s, tick);
        }
    }
    panic!(
        "the stream did not converge: receiver at {} of {}",
        rx.upto(),
        s.head()
    );
}

#[test]
fn a_clean_link_delivers_every_batch_once_in_order() {
    let ev = script(600);
    let (rx, s, _) = run(Faults::default(), 4096, StreamConfig::default(), ev, None);
    assert_eq!(rx.events(), s.folded());
    assert_eq!(
        rx.applied(),
        s.head(),
        "every batch applied exactly once, no snapshot needed"
    );
    assert!(
        s.head() < 600,
        "events were batched: {} batches for 600 events",
        s.head()
    );
}

#[test]
fn drops_repeats_and_reordering_still_converge_exactly() {
    for (seed, drop, dup, reorder) in [
        (1, 10, 0, 0),
        (2, 0, 20, 0),
        (3, 0, 0, 25),
        (4, 15, 10, 15),
        (5, 30, 10, 10),
        (6, 5, 5, 5),
    ] {
        let faults = Faults {
            drop_pct: drop,
            dup_pct: dup,
            reorder_pct: reorder,
            seed,
        };
        let ev = script(500);
        let want: String = ev
            .iter()
            .filter_map(|e| match e {
                AgentEvent::Text { delta, .. } => Some(delta.clone()),
                _ => None,
            })
            .collect();
        let (rx, s, _) = run(faults, 4096, StreamConfig::default(), ev, None);
        assert_eq!(rx.events(), s.folded(), "seed {seed}");
        assert_eq!(rx.text(), want, "seed {seed}");
        let done = rx
            .events()
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    AgentEvent::Step {
                        status: StepStatus::Done,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(
            done, 13,
            "seed {seed}: every tool call shows once, finished"
        );
    }
}

#[test]
fn a_stalled_receiver_never_stalls_the_run_and_catches_up_by_snapshot() {
    let cfg = StreamConfig {
        keep: 32,
        ..StreamConfig::default()
    };
    let ev = script(3000);
    // The receiver reads nothing for ticks 100..2500 while the run keeps producing into a 4-frame inbox.
    let (rx, s, ticks) = run(Faults::default(), 4, cfg, ev, Some((100, 2500)));
    assert_eq!(rx.events(), s.folded());
    assert!(
        s.kept() <= 32,
        "the sender's log stayed bounded: {}",
        s.kept()
    );
    assert!(
        rx.applied() < s.head(),
        "the gap was crossed by a snapshot, not by replaying every batch"
    );
    assert!(
        ticks < 4000,
        "the run was not held up by the stall: {ticks} ticks"
    );
}

#[test]
fn one_huge_delta_is_split_into_batches_that_fit_the_wire() {
    let big = "lorem ipsum ".repeat(40_000);
    let ev = vec![text("start "), text(&big), text(" end")];
    let (rx, s, _) = run(
        Faults {
            drop_pct: 10,
            seed: 9,
            ..Faults::default()
        },
        4096,
        StreamConfig::default(),
        ev,
        None,
    );
    assert_eq!(rx.text(), format!("start {big} end"));
    assert!(s.head() >= 15, "split into many batches: {}", s.head());
}

#[test]
fn the_owners_agent_streams_to_every_member_and_a_reconnect_resumes_it() {
    let mut w = World::new(Policy::default());
    w.host_agent("claude");
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    let ev = script(400);
    let mut want = String::new();
    for (i, e) in ev.iter().enumerate() {
        if let AgentEvent::Text { delta, .. } = e {
            want.push_str(delta);
        }
        w.host
            .agent_event("r1", "claude", e.clone(), w.now)
            .unwrap();
        if i == 150 {
            w.hub.disconnect(key(2));
        }
        if i == 250 {
            w.peers[ana].t = w.hub.connect(key(2));
        }
        w.now += 7;
        w.settle();
    }
    w.host.agent_done("r1");
    w.run_for(3_000, 50);
    for i in [ana, bo] {
        let rx = w.peers[i]
            .s
            .stream("r1")
            .expect("the run reached every member");
        assert_eq!(rx.text(), want, "member {i}");
        assert!(rx.finished());
    }
    assert_eq!(
        w.host.streaming(),
        0,
        "a finished run everyone has is dropped"
    );
    assert!(
        w.host.agent_event("r2", "codex", text("x"), w.now).is_err(),
        "only this machine's agents stream from here"
    );
    // Bo saw the stream as events in order: joining them gives the same text.
    let mut seen = String::new();
    for e in w.peers[bo].s.take_events() {
        if let MemberEvent::Stream { events, .. } = e {
            for x in events {
                if let AgentEvent::Text { delta, .. } = x {
                    seen.push_str(&delta);
                }
            }
        }
    }
    assert_eq!(seen, want);
}

#[test]
fn a_members_agent_streams_through_the_host_to_the_others_on_her_own_plan() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    w.peers[ana]
        .s
        .send_op(
            seq_peer::MemberOp::AddAgent {
                member: ChatMember::agent(
                    "codex",
                    "Codex",
                    "codex",
                    AgentOrigin::LocalOf {
                        owner: "ana".into(),
                    },
                ),
                attribution: None,
            },
            w.now,
        )
        .unwrap();
    w.settle();
    assert!(
        w.peers[bo]
            .s
            .agent_event("r9", "codex", text("x"), w.now)
            .is_err(),
        "Bo cannot stream Ana's agent"
    );
    let ev = script(200);
    for e in &ev {
        w.peers[ana]
            .s
            .agent_event("r9", "codex", e.clone(), w.now)
            .unwrap();
        w.now += 5;
        w.settle();
    }
    w.peers[ana].s.agent_done("r9");
    w.run_for(3_000, 50);
    let rid = format!("{}/r9", key(2).short());
    let rx = w.peers[bo].s.stream(&rid).expect("re-streamed to Bo");
    let want: String = ev
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Text { delta, .. } => Some(delta.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(rx.text(), want);
    assert!(rx.finished());
    assert!(
        w.peers[ana].s.stream(&rid).is_none(),
        "not streamed back to its origin"
    );
    assert_eq!(w.peers[ana].s.own_streaming(), 0, "done and acknowledged");
    assert!(w.host.take_events().iter().any(
        |e| matches!(e, HostEvent::Stream { run, agent, .. } if *run == rid && agent == "codex")
    ));
}

#[test]
fn the_whole_session_survives_a_lossy_link() {
    let mut w = World::new(Policy::default());
    w.host_agent("claude");
    let ana = w.add(2, "ana", "Ana");
    w.peers[ana].s.take_events();
    w.hub.set_faults(Faults {
        drop_pct: 12,
        dup_pct: 8,
        reorder_pct: 8,
        seed: 42,
    });
    let mut sent = vec![];
    for i in 0..30 {
        sent.push(
            w.peers[ana]
                .s
                .send_text(&format!("msg {i}"), &[], w.now)
                .unwrap(),
        );
        w.host
            .local_text(&format!("reply {i}"), &[], &mut w.hsink, w.now)
            .unwrap();
        w.host
            .agent_event("r1", "claude", text(&format!("d{i} ")), w.now)
            .unwrap();
        w.run_for(100, 50);
    }
    w.host.agent_done("r1");
    w.run_for(20_000, 50);
    let ev = w.peers[ana].s.take_events();
    let msgs: Vec<String> = ev
        .iter()
        .filter_map(|e| match e {
            MemberEvent::Message { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(msgs.len(), 60, "every message once: {msgs:?}");
    for i in 0..30 {
        assert!(msgs.contains(&format!("msg {i}")) && msgs.contains(&format!("reply {i}")));
    }
    let mine: Vec<&String> = msgs.iter().filter(|m| m.starts_with("msg")).collect();
    let order: Vec<String> = (0..30).map(|i| format!("msg {i}")).collect();
    assert_eq!(
        mine,
        order.iter().collect::<Vec<_>>(),
        "her own messages kept their order"
    );
    assert_eq!(w.peers[ana].s.outbox_len(), 0);
    assert!(sent
        .iter()
        .all(|s| w.peers[ana].s.receipt(*s) == Some(&seq_peer::ReceiptState::Stored)));
    let want: String = (0..30).map(|i| format!("d{i} ")).collect();
    assert_eq!(w.peers[ana].s.stream("r1").unwrap().text(), want);
    assert!(w.hub.dropped() > 0, "the faults really dropped frames");
}

#[test]
fn accepted_reports_new_events_once() {
    let mut s = Streamer::new("r", "a", StreamConfig::default());
    s.push(text("a"), 0);
    s.push(step("x", StepStatus::Done), 0);
    let b = s.batch(1).unwrap().clone();
    let mut rx = StreamReceiver::new("r", "a");
    assert_eq!(rx.accept(b.clone()), Accepted::Applied(b.events.clone()));
    assert_eq!(rx.accept(b), Accepted::Duplicate);
}

#[test]
fn a_run_that_ends_while_its_only_member_is_away_waits_for_them_for_a_bounded_time() {
    // Before: with nobody online the host dropped a finished run at once, so a member back a second later kept the
    // part it had (iroh_e2e saw 346 of 1390 bytes). A member that never comes back must not pin the run forever.
    for back in [true, false] {
        let mut w = World::new(Policy::default());
        w.host_agent("claude");
        let ana = w.add(2, "ana", "Ana");
        let ev = script(300);
        let mut want = String::new();
        for (i, e) in ev.iter().enumerate() {
            if let AgentEvent::Text { delta, .. } = e {
                want.push_str(delta);
            }
            w.host
                .agent_event("r1", "claude", e.clone(), w.now)
                .unwrap();
            if i == 100 {
                w.hub.disconnect(key(2));
            }
            w.now += 7;
            w.settle();
        }
        w.host.agent_done("r1");
        w.run_for(5_000, 500);
        assert_eq!(
            w.host.streaming(),
            1,
            "the finished run waits for the member it was streaming to"
        );
        if back {
            w.peers[ana].t = w.hub.connect(key(2));
            w.run_for(3_000, 50);
            let rx = w.peers[ana]
                .s
                .stream("r1")
                .expect("the run reached the member");
            assert_eq!(rx.text(), want);
            assert!(rx.finished());
            assert_eq!(
                w.host.streaming(),
                0,
                "dropped once the member has all of it"
            );
        } else {
            w.run_for(seq_peer::host::RUN_KEEP_MS, 5_000);
            assert_eq!(
                w.host.streaming(),
                0,
                "a member that never returns does not pin the run"
            );
        }
    }
}
