//! Catching a receiver up: a sender with one or many receivers, over a link that drops, repeats, reorders and goes
//! down, ends with the receiver holding exactly the sender's folded run, whether it caught up by batches or by a
//! snapshot; and what a snapshot carries is cleaned as a batch is.
use seq_peer::stream::{
    coalesce, Accepted, Flow, Out, StreamBatch, StreamConfig, StreamCursor, StreamReceiver,
    StreamSnapshot, Streamer,
};
use sequence_core::approval::Decision;
use sequence_core::{AgentEvent, StepKind, StepStatus};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    fn pct(&mut self, p: u64) -> bool {
        self.below(100) < p
    }
}

fn step(id: &str, status: StepStatus, detail: &str) -> AgentEvent {
    AgentEvent::Step {
        place: None,
        kind: StepKind::Term,
        label: "Ran".into(),
        target: "x".into(),
        status,
        id: Some(id.into()),
        detail: Some(detail.into()),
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

fn events(rng: &mut Rng, n: usize) -> Vec<AgentEvent> {
    let mut out = vec![];
    let mut open_step: Option<String> = None;
    let mut open_appr: Option<String> = None;
    for i in 0..n {
        let k = rng.below(100);
        let e = if k < 55 {
            let cap = if rng.pct(5) { 3000 } else { 40 };
            let len = 1 + rng.below(cap) as usize;
            AgentEvent::Text {
                delta: (0..len)
                    .map(|j| (b'a' + ((i + j) % 26) as u8) as char)
                    .collect(),
                phase: None,
            }
        } else if k < 65 {
            AgentEvent::Thinking {
                text: format!("th{i} "),
            }
        } else if k < 75 {
            match open_step.take() {
                Some(id) if rng.pct(50) => step(&id, StepStatus::Done, &format!("done{i}")),
                Some(id) => {
                    open_step = Some(id.clone());
                    step(&id, StepStatus::Running, &format!("r{i}"))
                }
                None => {
                    let id = format!("s{i}");
                    open_step = Some(id.clone());
                    step(&id, StepStatus::Running, "start")
                }
            }
        } else if k < 80 {
            AgentEvent::Plan { items: vec![] }
        } else if k < 86 {
            match open_appr.take() {
                Some(id) => AgentEvent::ApprovalResolved {
                    id,
                    decision: Decision::Allow,
                },
                None => {
                    let id = format!("a{i}");
                    open_appr = Some(id.clone());
                    AgentEvent::Approval {
                        id,
                        label: "ok?".into(),
                        tool: "Bash".into(),
                        input: serde_json::Value::Null,
                    }
                }
            }
        } else {
            AgentEvent::Raw {
                line: format!("raw{i}"),
            }
        };
        out.push(e);
    }
    out.push(AgentEvent::Done {
        summary: "end".into(),
    });
    out
}

#[derive(Clone)]
enum Msg {
    B(StreamBatch),
    S(StreamSnapshot),
}

struct Stats {
    snapshots: u64,
    batches: u64,
    resets: u64,
}

/// One sender, one receiver, faulty link (drop, duplicate, reorder, disconnect + rewind). Returns Err on a mismatch or
/// a stall.
fn simulate(seed: u64, single: bool, cfg: StreamConfig, n: usize) -> Result<Stats, String> {
    let mut rng = Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1);
    let evs = events(&mut rng, n);
    let mut s = if single {
        Streamer::single("r", "a", cfg)
    } else {
        Streamer::new("r", "a", cfg)
    };
    let mut flow = Flow::default();
    let mut rx = StreamReceiver::new("r", "a");
    let mut shown: Vec<AgentEvent> = vec![];
    let mut down: Vec<(i64, Msg)> = vec![];
    let mut up: Vec<(i64, StreamCursor)> = vec![];
    let (drop_p, dup_p) = (rng.below(30), rng.below(20));
    let mut now = 0i64;
    let mut idx = 0usize;
    let mut linked = true;
    let mut relink_at = 0i64;
    let mut calm_at = i64::MAX;
    let mut st = Stats {
        snapshots: 0,
        batches: 0,
        resets: 0,
    };
    for _ in 0..400_000u64 {
        now += 5;
        let calm = now >= calm_at;
        // Producer: bursts (a slow receiver falls far behind).
        if idx < evs.len() {
            let big = rng.pct(10);
            let burst = if big { rng.below(60) } else { rng.below(3) };
            for _ in 0..burst {
                if idx < evs.len() {
                    if matches!(evs[idx], AgentEvent::Done { .. }) {
                        s.push(evs[idx].clone(), now);
                        s.finish();
                    } else {
                        s.push(evs[idx].clone(), now);
                    }
                    idx += 1;
                }
            }
            if idx == evs.len() {
                calm_at = now + 3_000;
            }
        }
        s.tick(now);
        // Link drops: what is in flight is gone; on return the sender rewinds and the receiver says its cursor.
        if !calm && linked && rng.pct(1) {
            linked = false;
            down.clear();
            up.clear();
            relink_at = now + 5 + rng.below(800) as i64;
        }
        if !linked && now >= relink_at {
            linked = true;
            flow.rewind();
            let mut c = rx.cursor();
            c.resend = true;
            up.push((now + rng.below(30) as i64, c));
        }
        if linked {
            while let Some(out) = flow.want(&s, now) {
                flow.sent(&out, now);
                let m = match &out {
                    Out::Batch(b) => {
                        st.batches += 1;
                        Msg::B(b.clone())
                    }
                    Out::Snapshot(x) => {
                        st.snapshots += 1;
                        Msg::S(x.clone())
                    }
                };
                if !calm && rng.pct(drop_p) {
                    continue;
                }
                let d = rng.below(if calm { 5 } else { 80 }) as i64;
                down.push((now + 1 + d, m.clone()));
                if !calm && rng.pct(dup_p) {
                    down.push((now + 1 + rng.below(200) as i64, m));
                }
            }
        }
        // Deliver down.
        let mut got = false;
        let mut i = 0;
        while i < down.len() {
            if down[i].0 <= now {
                let (_, m) = down.swap_remove(i);
                let a = match m {
                    Msg::B(b) => rx.accept(b),
                    Msg::S(x) => rx.accept_snapshot(x),
                };
                match a {
                    Accepted::Applied(e) => {
                        for e in e {
                            coalesce(&mut shown, e);
                        }
                    }
                    Accepted::Reset(all) => {
                        st.resets += 1;
                        shown = all;
                    }
                    _ => {}
                }
                got = true;
            } else {
                i += 1;
            }
        }
        let lose = rng.pct(drop_p);
        if got && linked && (calm || !lose) {
            let d = rng.below(if calm { 5 } else { 80 }) as i64;
            up.push((now + 1 + d, rx.cursor()));
        }
        let mut i = 0;
        while i < up.len() {
            if up[i].0 <= now {
                let (_, c) = up.swap_remove(i);
                flow.on_cursor(&c, now);
                if single {
                    s.ack(c.upto);
                }
            } else {
                i += 1;
            }
        }
        if s.finished() && flow.done(&s) && rx.finished() {
            break;
        }
    }
    if !(s.finished() && rx.finished() && rx.upto() == s.head()) {
        return Err(format!(
            "seed {seed}: stalled: head {} rx.upto {} acked {} sent {} finished {} rx.finished {}",
            s.head(),
            rx.upto(),
            flow.acked,
            flow.sent,
            s.finished(),
            rx.finished()
        ));
    }
    if rx.events() != s.folded() {
        return Err(format!(
            "seed {seed}: receiver fold differs from sender fold"
        ));
    }
    if shown != s.folded() {
        return Err(format!(
            "seed {seed}: shown (UI mirror) differs from sender fold"
        ));
    }
    Ok(st)
}

fn sweep(single: bool, cfg: StreamConfig, seeds: u64, n: usize) {
    let (mut snaps, mut batches, mut resets, mut fails) = (0, 0, 0, vec![]);
    for seed in 1..=seeds {
        match simulate(seed, single, cfg, n) {
            Ok(st) => {
                snaps += st.snapshots;
                batches += st.batches;
                resets += st.resets;
            }
            Err(e) => fails.push(e),
        }
    }
    println!(
        "single={single} keep={} in_flight={}: seeds {seeds}, snapshots {snaps}, batches {batches}, resets {resets}, fails {}",
        cfg.keep,
        cfg.in_flight,
        fails.len()
    );
    assert!(
        snaps > 0 || single,
        "positive control: the snapshot path ran"
    );
    assert!(
        fails.is_empty(),
        "{}",
        fails[..fails.len().min(5)].join("\n")
    );
}

#[test]
fn many_receivers_over_a_faulty_link_end_with_the_senders_fold() {
    sweep(false, StreamConfig::default(), 100, 1500);
}

#[test]
fn many_receivers_with_a_small_log_end_with_the_senders_fold() {
    sweep(
        false,
        StreamConfig {
            keep: 24,
            in_flight: 4,
            ..StreamConfig::default()
        },
        100,
        1200,
    );
}

#[test]
fn one_receiver_over_a_faulty_link_ends_with_the_senders_fold() {
    sweep(true, StreamConfig::default(), 100, 1200);
}

/// Negative control for the sweeps: a receiver that missed a batch does not hold the sender's fold.
#[test]
fn a_missed_batch_shows_as_a_fold_that_differs() {
    let mut s = Streamer::new("r", "a", StreamConfig::default());
    s.push(
        AgentEvent::Text {
            delta: "a".into(),
            phase: None,
        },
        0,
    );
    s.tick(100);
    s.push(AgentEvent::Raw { line: "b".into() }, 200);
    s.finish();
    let mut rx = StreamReceiver::new("r", "a");
    rx.accept(s.batch(2).unwrap().clone());
    assert_ne!(
        rx.events(),
        s.folded(),
        "a missed batch shows as a fold mismatch"
    );
}

/// A receiver 39 batches behind catches up by one snapshot; its text is cleaned of Unicode tag characters as a
/// batch's is.
#[test]
fn a_catch_up_snapshot_is_cleaned_of_hidden_tag_characters() {
    let mut s = Streamer::new("r", "a", StreamConfig::default());
    let mut now = 0;
    for i in 0..40 {
        s.push(
            AgentEvent::Text {
                delta: format!("w{i}\u{E0001} "),
                phase: None,
            },
            now,
        );
        now += 60;
        s.tick(now);
    }
    let mut rx = StreamReceiver::new("r", "a");
    rx.accept(s.batch(1).unwrap().clone());
    let mut flow = Flow::default();
    flow.on_cursor(&rx.cursor(), now);
    let mut kinds = vec![];
    for _ in 0..200 {
        while let Some(out) = flow.want(&s, now) {
            flow.sent(&out, now);
            match out {
                Out::Batch(b) => {
                    kinds.push("b");
                    rx.accept(b);
                }
                Out::Snapshot(x) => {
                    kinds.push("s");
                    rx.accept_snapshot(x);
                }
            }
        }
        flow.on_cursor(&rx.cursor(), now);
        now += 10;
    }
    assert!(
        kinds.contains(&"s"),
        "control: the catch-up went as a snapshot: {}",
        kinds.join("")
    );
    assert_eq!(rx.upto(), s.head());
    assert!(
        !rx.text().contains('\u{E0001}'),
        "a Unicode tag reached the receiver's fold via {}",
        kinds.join("")
    );
}

/// A rewind with nothing owed (the flush after it finds nothing to send) arms no debounce: a minute later a real loss
/// is resent as soon as the receiver reports it, not after the silence timer.
#[test]
fn a_rewind_with_nothing_owed_does_not_hold_back_a_later_resend() {
    let mut s = Streamer::new("r", "a", StreamConfig::default());
    for i in 0..3 {
        s.push(
            AgentEvent::Raw {
                line: format!("x{i}"),
            },
            i * 100,
        );
        s.tick(i * 100 + 60);
    }
    let mut flow = Flow::default();
    while let Some(o) = flow.want(&s, 500) {
        flow.sent(&o, 500);
    }
    flow.on_cursor(
        &StreamCursor {
            run: "r".into(),
            upto: 3,
            resend: false,
        },
        510,
    );
    flow.rewind(); // link blip with nothing in flight
    assert_eq!(
        flow.want(&s, 520),
        None,
        "the flush after the rewind finds nothing owed"
    );
    // A minute later the run continues.
    s.push(
        AgentEvent::Raw {
            line: "late1".into(),
        },
        60_000,
    );
    s.tick(60_100);
    s.push(
        AgentEvent::Raw {
            line: "late2".into(),
        },
        60_200,
    );
    s.tick(60_300);
    assert_eq!(s.head(), 5);
    let b4 = flow.want(&s, 60_300).unwrap();
    flow.sent(&b4, 60_300);
    let b5 = flow.want(&s, 60_300).unwrap();
    flow.sent(&b5, 60_300);
    // b4 lost, b5 arrived: the receiver asks for a resend 20 ms later.
    flow.on_cursor(
        &StreamCursor {
            run: "r".into(),
            upto: 3,
            resend: true,
        },
        60_320,
    );
    let got = flow.want(&s, 60_320);
    assert!(
        matches!(&got, Some(Out::Batch(b)) if b.seq == 4),
        "real loss resend debounced by a stale rewind: {got:?}"
    );
}

/// A snapshot goes on its own only when its JSON fits 192 KiB. Text of control characters escapes six bytes for one,
/// so a fold of 56 KiB serializes to over 330 KiB: the receiver catches up by batches instead. The same fold in plain
/// text goes as a snapshot.
#[test]
fn an_automatic_snapshot_never_serializes_past_its_cap() {
    let behind = |piece: &str| {
        let mut s = Streamer::new("r", "a", StreamConfig::default());
        let mut now = 0;
        for _ in 0..40 {
            s.push(
                AgentEvent::Text {
                    delta: piece.repeat(1400),
                    phase: None,
                },
                now,
            );
            now += 60;
            s.tick(now);
        }
        let mut flow = Flow::default();
        flow.on_cursor(
            &StreamCursor {
                run: "r".into(),
                upto: 1,
                resend: false,
            },
            now,
        );
        flow.want(&s, now).unwrap()
    };
    match behind("\u{1}") {
        Out::Snapshot(x) => {
            let len = serde_json::to_vec(&x).unwrap().len();
            panic!("an automatic snapshot of {len} B went past 192 KiB");
        }
        Out::Batch(b) => assert_eq!(b.seq, 2, "catches up by batches from where it is"),
    }
    match behind("a") {
        Out::Snapshot(x) => assert!(serde_json::to_vec(&x).unwrap().len() <= 192 * 1024),
        Out::Batch(_) => panic!("control: the same fold in plain text goes as a snapshot"),
    }
}
