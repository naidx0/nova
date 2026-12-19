use super::*;
use serde_json::Value;

fn t(uid: &str, status: &str) -> ShellThread {
    ShellThread {
        uid: uid.into(),
        title: format!("Thread {uid}"),
        status: status.into(),
        updated_at: 1,
        ..Default::default()
    }
}

fn shell(threads: &[ShellThread]) -> EnvShell {
    EnvShell {
        threads: threads.to_vec(),
        approvals: vec![],
    }
}

/// Over the wire and back, as `env` carries an item.
fn wire<T: Serialize + serde::de::DeserializeOwned>(item: &T) -> T {
    let v: Value = serde_json::to_value(item).unwrap();
    serde_json::from_value(v).unwrap()
}

/// The shell starts whole; a change after it carries only what changed, once its window has passed; the watcher's fold
/// equals the shell. An item lost on the way leaves a gap: the watcher asks again and gets the whole shell, which
/// mends it. A watcher that says nothing gets the whole shell again after the resend time.
#[test]
fn a_shell_starts_whole_then_sends_what_changed_and_mends_a_gap_with_the_whole() {
    let mut now = shell(&[t("a", "idle"), t("b", "idle")]);
    let (mut feed, first) = ShellFeed::start(&now, DIRECT_MS, 0);
    let mut view = ShellView::default();
    assert_eq!(view.accept(wire(&first)), Folded::Changed);
    feed.on_cursor(&view.cursor());
    assert_eq!(feed.due(&now, 10), None, "nothing changed");
    now.threads[0].status = "running".into();
    assert_eq!(feed.due(&now, 10), None, "inside the window");
    assert_eq!(feed.next_deadline(true), Some(DIRECT_MS));
    let one = feed.due(&now, DIRECT_MS).expect("the change goes");
    assert_eq!(
        (one.seq, one.full, one.threads.clone()),
        (2, false, vec![t("a", "running")])
    );
    assert_eq!(view.accept(wire(&one)), Folded::Changed);
    assert_eq!(view.thread("a").unwrap().status, "running");
    feed.on_cursor(&view.cursor());
    // b goes, c comes: one item carries both; it is lost.
    now = shell(&[t("a", "running"), t("c", "waiting")]);
    let lost = feed.due(&now, 2 * DIRECT_MS).unwrap();
    assert_eq!(
        (lost.gone.clone(), lost.threads.len()),
        (vec!["b".to_string()], 1)
    );
    now.threads[1].status = "running".into();
    let after = feed.due(&now, 3 * DIRECT_MS).unwrap();
    assert_eq!(view.accept(wire(&after)), Folded::Gap);
    let ask = view.cursor();
    assert!(ask.resend && ask.upto == 2, "{ask:?}");
    feed.on_cursor(&ask);
    let mend = feed.due(&now, 4 * DIRECT_MS).unwrap();
    assert!(mend.full);
    assert_eq!(view.accept(wire(&mend)), Folded::Changed);
    assert_eq!(
        view.threads().cloned().collect::<Vec<_>>(),
        now.threads,
        "the fold is the shell"
    );
    // The watcher goes quiet: after the resend time it gets the whole shell again, unasked.
    now.threads[0].status = "done".into();
    let quiet = feed.due(&now, 5 * DIRECT_MS).unwrap();
    assert!(!quiet.full);
    assert_eq!(feed.due(&now, 5 * DIRECT_MS + RESEND_MS - 1), None);
    assert!(feed.due(&now, 5 * DIRECT_MS + RESEND_MS).unwrap().full);
}

fn text(s: &str) -> AgentEvent {
    AgentEvent::Text {
        delta: s.into(),
        phase: None,
    }
}

fn stamped(ev: AgentEvent, uid: &str) -> Stamped {
    Stamped {
        ev,
        uid: Some(uid.into()),
        run: Some("run-1".into()),
        thread: 7,
    }
}

fn step(label: &str) -> AgentEvent {
    serde_json::from_value(serde_json::json!({
        "type": "step", "kind": "tool", "label": label, "target": "src", "status": "done"
    }))
    .unwrap()
}

/// What the watcher shows of the run: each new event appended, a reset replacing it.
fn show(view: &mut ThreadView, shown: &mut Vec<AgentEvent>, items: Vec<ThreadItem>) {
    for item in items {
        match view.accept(wire(&item)).1 {
            Shown::Events(e) => {
                for e in e {
                    seq_peer::stream::coalesce(shown, e);
                }
            }
            Shown::Reset(e) => *shown = e,
            Shown::Nothing => {}
        }
    }
}

/// The owner's runs, fed by its taps; the agent of a run first heard is the thread's.
fn tell(runs: &mut Runs, st: &Stamped, at: i64) {
    runs.take(st, || "claude".into(), at);
    runs.tick(at);
}

/// A thread's run streams to two watchers: one there from the start, one that opens it mid-turn (it gets what the run
/// did so far as one snapshot, then the live batches). Both end with the same events, and both know every message uid
/// of the run.
#[test]
fn a_run_watched_from_the_start_and_from_mid_turn_ends_the_same_on_both() {
    let mut runs = Runs::default();
    let mut early = ThreadFeed::new(7, &runs, DIRECT_MS, 0);
    let (mut ve, mut se) = (ThreadView::default(), vec![]);
    let first = [
        stamped(text("Looking "), "m1"),
        stamped(text("at it."), "m1"),
        stamped(step("Read"), "m2"),
    ];
    let mut at = 0;
    for st in &first {
        tell(&mut runs, st, at);
        at += 60;
        runs.tick(at);
        show(&mut ve, &mut se, early.due(&runs, at));
        early.on_cursor(&ve.cursor("run-1").unwrap(), at);
    }
    // The second window opens now, mid-turn.
    let mut late = ThreadFeed::new(7, &runs, DIRECT_MS, at);
    let (mut vl, mut sl) = (ThreadView::default(), vec![]);
    let opened = late.due(&runs, at);
    assert!(
        opened.len() == 1 && opened[0].snapshot.is_some(),
        "mid-turn, the run so far comes first: {opened:?}"
    );
    assert_eq!(opened[0].uids, ["m1", "m2"], "with the uids it names");
    show(&mut vl, &mut sl, opened);
    let rest = [
        stamped(text("Fixed "), "m3"),
        stamped(text("the lockfile."), "m3"),
        stamped(
            AgentEvent::Done {
                summary: String::new(),
            },
            "m4",
        ),
    ];
    for st in &rest {
        tell(&mut runs, st, at);
        at += 60;
        runs.tick(at);
        for (feed, view, shown) in [
            (&mut early, &mut ve, &mut se),
            (&mut late, &mut vl, &mut sl),
        ] {
            show(view, shown, feed.due(&runs, at));
            feed.on_cursor(&view.cursor("run-1").unwrap(), at);
        }
    }
    assert_eq!(se, sl, "both windows end with the same run");
    assert_eq!(
        se,
        vec![
            text("Looking at it."),
            step("Read"),
            text("Fixed the lockfile."),
            AgentEvent::Done {
                summary: String::new()
            }
        ]
    );
    let all: BTreeSet<String> = ["m1", "m2", "m3", "m4"].map(String::from).into();
    assert_eq!((ve.uids(), vl.uids()), (all.clone(), all));
    assert!(
        ve.going().is_empty() && vl.going().is_empty(),
        "the run ended"
    );
    at += 60;
    assert_eq!(early.due(&runs, at), vec![], "each watcher holds it whole");
    assert_eq!(
        (early.next_deadline(&runs), late.next_deadline(&runs)),
        (None, None)
    );
    // A run that starts and ends between two looks still reaches a watcher, once.
    let quick = Stamped {
        run: Some("run-2".into()),
        ..stamped(text("Done."), "m5")
    };
    tell(&mut runs, &quick, at);
    let end = Stamped {
        run: Some("run-2".into()),
        ..stamped(
            AgentEvent::Done {
                summary: String::new(),
            },
            "m6",
        )
    };
    tell(&mut runs, &end, at + 1);
    at += 100;
    let got = early.due(&runs, at);
    assert_eq!(got.len(), 1, "{got:?}");
    show(&mut ve, &mut se, got);
    early.on_cursor(&ve.cursor("run-2").unwrap(), at);
    at += 100;
    assert_eq!(early.due(&runs, at), vec![], "and not again");
    // Ended runs leave the owner a while later.
    runs.tick(at + ENDED_KEEP_MS);
    assert_eq!(runs.next_deadline(), None);
}

/// On a relayed link the batches of a quarter second go as one push.
#[test]
fn a_relayed_watcher_gets_a_windows_batches_in_one_push() {
    let mut runs = Runs::default();
    let mut feed = ThreadFeed::new(7, &runs, RELAYED_MS, 0);
    let mut pushes = 0;
    let mut at = 0;
    for w in ["One ", "two ", "three ", "four ", "five."] {
        tell(&mut runs, &stamped(text(w), "m1"), at);
        at += 60;
        runs.tick(at);
        pushes += feed.due(&runs, at).len();
    }
    at += RELAYED_MS;
    runs.tick(at);
    let last = feed.due(&runs, at);
    pushes += last.len();
    assert!(last[0].batches.len() > 1, "{last:?}");
    assert_eq!(pushes, 2, "five batches in two pushes");
}

/// The link drops in the middle of a word: what was sent then is lost. When it comes back the watcher's cursor names
/// the last batch it holds, and only the batches after it are sent again, not the run from its start.
#[test]
fn a_link_dropped_mid_token_replays_only_the_gap() {
    let mut runs = Runs::default();
    let mut feed = ThreadFeed::new(7, &runs, DIRECT_MS, 0);
    let (mut view, mut shown) = (ThreadView::default(), vec![]);
    let words = ["The ", "lock", "file ", "was ", "stale."];
    let mut at = 0;
    let mut sent = vec![];
    for (i, w) in words.iter().enumerate() {
        tell(&mut runs, &stamped(text(w), "m1"), at);
        at += 60;
        runs.tick(at);
        let items = feed.due(&runs, at);
        sent.extend(items.iter().flat_map(|i| i.batches.iter().map(|b| b.seq)));
        if i < 2 {
            show(&mut view, &mut shown, items);
            feed.on_cursor(&view.cursor("run-1").unwrap(), at);
        }
        // From the third word on, the link is down: the items never arrive.
    }
    assert_eq!(sent, [1, 2, 3, 4, 5]);
    feed.rewind();
    at += 60;
    let again = feed.due(&runs, at);
    let seqs: Vec<u64> = again
        .iter()
        .flat_map(|i| i.batches.iter().map(|b| b.seq))
        .collect();
    assert_eq!(seqs, [3, 4, 5], "only the gap is sent again");
    show(&mut view, &mut shown, again);
    assert_eq!(shown, vec![text("The lockfile was stale.")]);
}

/// A watcher that stops acking while its link stays up gets the whole shell again less and less often: each resend
/// waits twice as long as the one before, up to a cap. Controls: the first resend comes after the resend time; once the
/// watcher acks again, a silence is answered after the resend time again.
#[test]
fn a_silent_shell_watcher_gets_the_whole_shell_less_and_less_often() {
    let now = shell(&[t("a", "running")]);
    let (mut feed, _) = ShellFeed::start(&now, DIRECT_MS, 0);
    let mut wholes = vec![];
    for at in (0..=60_000).step_by(50) {
        if let Some(item) = feed.due(&now, at) {
            assert!(item.full, "only the whole shell is sent again");
            wholes.push(at);
        }
    }
    assert_eq!(
        wholes.first(),
        Some(&RESEND_MS),
        "control: the first resend"
    );
    assert!(
        wholes.len() <= 8,
        "{} whole shells to a silent watcher in a minute: {wholes:?}",
        wholes.len()
    );

    let last = *wholes.last().unwrap();
    let seq = 1 + wholes.len() as u64;
    feed.on_cursor(&StreamCursor {
        run: SHELL.into(),
        upto: seq,
        resend: false,
    });
    let changed = shell(&[t("a", "done")]);
    let at = last + 30_000;
    assert!(feed.due(&changed, at).is_some_and(|i| !i.full));
    assert_eq!(
        feed.next_deadline(false),
        Some(at + RESEND_MS),
        "control: back to the resend time"
    );
}

/// Runs kept at once are capped: when every kept run is still going, a new run is not kept (its watchers get it from
/// the device sync) and no run going is dropped. Control: once one of them ended, the new run is kept in its place.
#[test]
fn a_run_past_the_cap_is_not_kept_while_every_kept_run_is_going() {
    let mut runs = Runs::default();
    let of = |thread: i64, ev: AgentEvent| Stamped {
        ev,
        uid: Some(format!("m{thread}")),
        run: Some(format!("run-{thread}")),
        thread,
    };
    for thread in 0..KEPT_MAX as i64 {
        runs.take(&of(thread, text("going")), || "claude".into(), 0);
    }
    let late = of(1_000, text("late"));
    runs.take(&late, || "claude".into(), 1);
    assert!(runs.knows(&of(0, text(""))), "the oldest run going is kept");
    assert!(!runs.knows(&late), "the run past the cap is not kept");

    runs.take(&of(5, end_of_run()), || "claude".into(), 2);
    runs.take(&late, || "claude".into(), 3);
    assert!(runs.knows(&late), "control: kept once a run ended");
    assert!(
        !runs.knows(&of(5, text(""))),
        "control: the ended run made room"
    );
    assert!(runs.knows(&of(0, text(""))));
}

fn end_of_run() -> AgentEvent {
    AgentEvent::Done {
        summary: String::new(),
    }
}

/// A run whose so far is over a frame (600 batches, more than the stream keeps, so it can only go as a snapshot), and a
/// watcher that opens its thread mid-turn: what it is sent always fits a frame (the channel drops one that does not,
/// as `seq_peer::env` does), and it shows the run's latest words. The rows before the cut are named to it no more: its
/// window shows them from the store. Control: the run so far is over a frame.
#[test]
fn a_run_over_a_frame_reaches_a_watcher_that_joins_mid_turn_in_items_that_fit() {
    let mut runs = Runs::default();
    let piece = "word ".repeat(200);
    let mut at = 0;
    for i in 0..600 {
        tell(
            &mut runs,
            &stamped(text(&piece), &format!("m{}", i / 10)),
            at,
        );
        at += 60;
        runs.tick(at);
    }
    tell(&mut runs, &stamped(text("The end of it."), "last"), at);
    at += 60;
    runs.tick(at);
    let whole = runs.of(7).next().unwrap().s.snapshot();
    assert!(
        serde_json::to_vec(&whole).unwrap().len() > seq_peer::env::FRAME_MAX,
        "control: the run so far is over a frame"
    );
    let mut feed = ThreadFeed::new(7, &runs, DIRECT_MS, at);
    let (mut view, mut shown) = (ThreadView::default(), vec![]);
    let mut dropped = 0;
    for _ in 0..40 {
        let items = feed.due(&runs, at);
        let (fit, over): (Vec<ThreadItem>, Vec<ThreadItem>) = (items.into_iter())
            .partition(|i| serde_json::to_vec(i).unwrap().len() <= seq_peer::env::FRAME_MAX);
        dropped += over.len();
        show(&mut view, &mut shown, fit);
        if let Some(c) = view.cursor("run-1") {
            feed.on_cursor(&c, at);
        }
        at += RESEND_MS;
    }
    assert_eq!(dropped, 0, "every item fits a frame");
    let said: String = (shown.iter())
        .filter_map(|e| match e {
            AgentEvent::Text { delta, .. } => Some(delta.as_str()),
            _ => None,
        })
        .collect();
    assert!(said.ends_with("The end of it."), "the latest words show");
    let named = view.uids_of("run-1");
    assert!(named.contains("last") && !named.contains("m0"), "{named:?}");
}

/// A push that does not go (the link refused it) is not counted as sent: after the resend time the same item goes
/// again, so a watcher that joined mid-turn still gets the run so far as one snapshot (counted, it would get the run's
/// batches from the first, as if it had the snapshot). Control: one that goes moves the place on. The shell's the same:
/// the same numbered item goes again.
#[test]
fn a_push_that_does_not_go_is_sent_again() {
    let mut runs = Runs::default();
    tell(&mut runs, &stamped(text("Reading "), "m1"), 0);
    runs.tick(60);
    let mut feed = ThreadFeed::new(7, &runs, DIRECT_MS, 60);
    let mut tried = vec![];
    feed.due_with(&runs, 60, |i| {
        tried.push(i);
        false
    });
    assert!(
        tried.len() == 1 && tried[0].snapshot.is_some(),
        "the run so far: {tried:?}"
    );
    assert!(
        feed.due(&runs, 60 + DIRECT_MS).is_empty(),
        "it waits before trying again"
    );
    assert_eq!(
        feed.due(&runs, 60 + RESEND_MS),
        tried,
        "the same item goes again"
    );
    tell(&mut runs, &stamped(text("the form."), "m1"), 60 + RESEND_MS);
    runs.tick(120 + RESEND_MS);
    let next = feed.due(&runs, 120 + RESEND_MS);
    let seqs: Vec<u64> = (next.iter())
        .flat_map(|i| i.batches.iter().map(|b| b.seq))
        .collect();
    assert_eq!(seqs, [2], "control: one that went moved the place on");

    let mut now = shell(&[t("a", "idle")]);
    let (mut sf, first) = ShellFeed::start(&now, DIRECT_MS, 0);
    let mut view = ShellView::default();
    view.accept(wire(&first));
    sf.on_cursor(&view.cursor());
    now.threads[0].status = "running".into();
    let mut tried = None;
    sf.due_with(&now, DIRECT_MS, |i| {
        tried = Some(i.clone());
        false
    });
    assert_eq!(tried.as_ref().map(|i| i.seq), Some(2));
    assert_eq!(
        sf.due(&now, 2 * DIRECT_MS),
        None,
        "it waits before trying again"
    );
    assert_eq!(
        sf.due(&now, DIRECT_MS + RESEND_MS),
        tried,
        "the same item goes again"
    );
}

/// A resend that does not go is tried again after the resend time, and the feed's next deadline says so: no earlier
/// than the retry, so the channel does not wake every millisecond until then. Control: the resend was due and tried.
#[test]
fn a_resend_that_does_not_go_is_not_looked_at_again_before_its_retry() {
    let mut runs = Runs::default();
    let mut feed = ThreadFeed::new(7, &runs, DIRECT_MS, 0);
    tell(&mut runs, &stamped(text("Reading "), "m1"), 0);
    runs.tick(DIRECT_MS);
    assert!(!feed.due(&runs, DIRECT_MS).is_empty(), "the batch goes");
    let resend = feed
        .next_deadline(&runs)
        .expect("an unacked batch goes again");
    let mut tried = 0;
    feed.due_with(&runs, resend, |_| {
        tried += 1;
        false
    });
    assert_eq!(tried, 1, "control: the resend was tried");
    let next = feed.next_deadline(&runs).unwrap();
    assert!(
        next >= resend + RESEND_MS,
        "looked at again at {next}, before the retry at {}",
        resend + RESEND_MS
    );
}

/// A watcher holds at most four runs of a thread: a fifth that comes lets go of one that ended, never of one still
/// going, wherever it sits. Control: the run that ended is the one let go.
#[test]
fn a_run_past_what_a_watcher_holds_lets_go_of_one_that_ended() {
    let mut runs = Runs::default();
    let mut feed = ThreadFeed::new(7, &runs, DIRECT_MS, 0);
    let (mut view, mut shown) = (ThreadView::default(), vec![]);
    let of = |run: &str, ev: AgentEvent| Stamped {
        ev,
        uid: Some(format!("{run}-m")),
        run: Some(run.into()),
        thread: 7,
    };
    let mut at = 0;
    for (run, ends) in [
        ("a", false),
        ("b", true),
        ("c", false),
        ("d", false),
        ("e", false),
    ] {
        at += DIRECT_MS;
        tell(&mut runs, &of(run, text(run)), at);
        if ends {
            tell(&mut runs, &of(run, end_of_run()), at);
        }
        at += DIRECT_MS;
        runs.tick(at);
        show(&mut view, &mut shown, feed.due(&runs, at));
    }
    let going: Vec<String> = view.going().into_iter().map(|(r, _)| r).collect();
    assert_eq!(going, ["a", "c", "d", "e"], "every run going is held");
    assert!(
        view.cursor("b").is_none(),
        "control: the run that ended is let go"
    );
}

#[test]
fn a_reconnected_thread_feed_resumes_at_once_and_drains_a_full_backlog_without_window_sleep() {
    // Part A: rewind clears the pre-drop window hold so missed batches resume at once.
    let mut runs = Runs::default();
    let mut feed = ThreadFeed::new(7, &runs, DIRECT_MS, 0);
    tell(&mut runs, &stamped(text("one "), "m1"), 100);
    let first = feed.due(&runs, 100);
    assert_eq!(first.len(), 1);
    feed.on_cursor(
        &StreamCursor {
            run: "run-1".into(),
            upto: 1,
            resend: false,
        },
        100,
    );
    feed.away();
    tell(&mut runs, &stamped(text("two "), "m1"), 110);
    tell(&mut runs, &stamped(step("Read"), "m2"), 115);
    feed.rewind();
    assert!(
        feed.next_deadline(&runs).is_some_and(|d| d <= 120),
        "rewind must not wait out the pre-drop window: {:?}",
        feed.next_deadline(&runs)
    );
    let resumed = feed.due(&runs, 120);
    assert_eq!(
        resumed.len(),
        1,
        "missed batches go immediately on reconnect"
    );

    // Part B: when catching up on a full in-flight backlog (too big to auto-snapshot), each ACK
    // drains the next full window at once; once fewer than in_flight batches remain, the window holds.
    let mut big = Runs::default();
    let mut at = 0i64;
    for _ in 0..8 {
        tell(&mut big, &stamped(text(&"a".repeat(30_000)), "m0"), at);
        at += 60;
        big.tick(at);
    }
    let mut bf = ThreadFeed::new(7, &big, DIRECT_MS, at);
    let snap = bf.due(&big, at);
    assert_eq!(snap.len(), 1);
    let start_upto = snap[0].snapshot.as_ref().unwrap().upto;
    bf.on_cursor(
        &StreamCursor {
            run: "run-1".into(),
            upto: start_upto,
            resend: false,
        },
        at,
    );
    bf.away();
    for i in 0..20 {
        tell(&mut big, &stamped(step(&format!("s{i}")), "m1"), at);
        at += 1;
    }
    bf.rewind();
    let t0 = at + 100;
    let w1 = bf.due(&big, t0);
    assert_eq!(w1.len(), 1);
    assert_eq!(w1[0].batches.len(), 8);
    let u1 = w1[0].batches.last().unwrap().seq;
    bf.on_cursor(
        &StreamCursor {
            run: "run-1".into(),
            upto: u1,
            resend: false,
        },
        t0 + 5,
    );
    assert!(
        bf.next_deadline(&big).is_some_and(|d| d <= t0 + 5),
        "full backlog window must not sleep for DIRECT_MS: {:?}",
        bf.next_deadline(&big)
    );
    let w2 = bf.due(&big, t0 + 5);
    assert_eq!(w2.len(), 1, "second full window drains at once");
    assert_eq!(w2[0].batches.len(), 8);
    let u2 = w2[0].batches.last().unwrap().seq;
    bf.on_cursor(
        &StreamCursor {
            run: "run-1".into(),
            upto: u2,
            resend: false,
        },
        t0 + 10,
    );
    // Only 4 batches remain (< in_flight = 8): normal window coalescing still applies.
    assert!(
        bf.due(&big, t0 + 10).is_empty(),
        "tail smaller than in_flight still coalesces in the window"
    );
    let w3 = bf.due(&big, t0 + 5 + DIRECT_MS);
    assert_eq!(w3.len(), 1);
    assert_eq!(w3[0].batches.len(), 4);
}

/// A relayed link keeps its window even while a full backlog waits: a relay's message budget is the scarce thing, and
/// waiting lets acks come so a fuller item goes. Only a direct link drains a full backlog at once.
#[test]
fn a_relayed_watcher_catching_up_on_a_full_backlog_still_waits_out_its_window() {
    let mut big = Runs::default();
    let mut at = 0i64;
    for _ in 0..8 {
        tell(&mut big, &stamped(text(&"a".repeat(30_000)), "m0"), at);
        at += 60;
        big.tick(at);
    }
    let mut feed = ThreadFeed::new(7, &big, RELAYED_MS, at);
    let snap = feed.due(&big, at);
    let upto = snap[0].snapshot.as_ref().unwrap().upto;
    let cursor = |upto| StreamCursor {
        run: "run-1".into(),
        upto,
        resend: false,
    };
    feed.on_cursor(&cursor(upto), at);
    feed.away();
    for i in 0..20 {
        tell(&mut big, &stamped(step(&format!("s{i}")), "m1"), at);
        at += 1;
    }
    feed.rewind();
    let t0 = at + 100;
    let first = feed.due(&big, t0);
    assert_eq!(
        first[0].batches.len(),
        8,
        "control: the reconnect goes at once"
    );
    feed.on_cursor(&cursor(first[0].batches.last().unwrap().seq), t0 + 5);
    assert!(
        feed.due(&big, t0 + 5).is_empty(),
        "a relayed link does not skip its window for a full backlog"
    );
    assert_eq!(feed.next_deadline(&big), Some(t0 + RELAYED_MS));
    let next = feed.due(&big, t0 + RELAYED_MS);
    assert_eq!(
        next.len(),
        1,
        "the next full window goes once the window has passed"
    );
}

/// xorshift64: the same seed, the same run.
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

/// One watcher of one run over a link that drops, repeats, reorders and goes down: whether it ends with the run's
/// fold, and the most items sent within one window.
fn simulate(seed: u64, window: i64) -> Result<(u64, usize, u64), String> {
    let mut rng = Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1);
    let mut runs = Runs::default();
    let mut feed = ThreadFeed::new(7, &runs, window, 0);
    let mut view = ThreadView::default();
    let mut shown: Vec<AgentEvent> = vec![];
    let mut down: Vec<(i64, ThreadItem)> = vec![];
    let mut up: Vec<(i64, StreamCursor)> = vec![];
    let (drop_p, dup_p) = (rng.below(25), rng.below(15));
    let n = 1500usize;
    let mut idx = 0usize;
    let mut now = 0i64;
    let mut linked = true;
    let mut relink_at = 0;
    let mut calm_at = i64::MAX;
    let mut snaps = 0u64;
    let mut items_at: Vec<i64> = vec![];
    for _ in 0..200_000 {
        now += 5;
        let calm = now >= calm_at;
        if idx < n {
            let big = rng.pct(8);
            let burst = if big { rng.below(80) } else { rng.below(3) };
            for _ in 0..burst {
                if idx < n {
                    let ev = if idx == n - 1 {
                        AgentEvent::Done {
                            summary: "end".into(),
                        }
                    } else if rng.pct(15) {
                        step(&format!("s{idx}"))
                    } else {
                        text(&format!("w{idx} "))
                    };
                    tell(&mut runs, &stamped(ev, &format!("m{}", idx / 50)), now);
                    idx += 1;
                }
            }
            if idx == n {
                calm_at = now + 3_000;
            }
        }
        runs.tick(now);
        if !calm && linked && rng.pct(1) {
            linked = false;
            feed.away();
            down.clear();
            up.clear();
            relink_at = now + 5 + rng.below(900) as i64;
        }
        if !linked && now >= relink_at {
            linked = true;
            feed.rewind();
            for mut c in view.cursors() {
                c.resend = true;
                up.push((now + rng.below(30) as i64, c));
            }
        }
        if linked {
            let out = feed.due(&runs, now);
            for it in out {
                items_at.push(now);
                if it.snapshot.is_some() {
                    snaps += 1;
                }
                if !calm && rng.pct(drop_p) {
                    continue;
                }
                let d = rng.below(if calm { 5 } else { 80 }) as i64;
                down.push((now + 1 + d, it.clone()));
                if !calm && rng.pct(dup_p) {
                    let d = rng.below(200) as i64;
                    down.push((now + 1 + d, it));
                }
            }
        }
        let mut got = false;
        let mut i = 0;
        while i < down.len() {
            if down[i].0 <= now {
                let (_, it) = down.swap_remove(i);
                match view.accept(wire(&it)).1 {
                    Shown::Events(e) => {
                        for e in e {
                            seq_peer::stream::coalesce(&mut shown, e);
                        }
                    }
                    Shown::Reset(e) => shown = e,
                    Shown::Nothing => {}
                }
                got = true;
            } else {
                i += 1;
            }
        }
        let lose = rng.pct(drop_p);
        if got && linked && (calm || !lose) {
            if let Some(c) = view.cursor("run-1") {
                let d = rng.below(if calm { 5 } else { 80 }) as i64;
                up.push((now + 1 + d, c));
            }
        }
        let mut i = 0;
        while i < up.len() {
            if up[i].0 <= now {
                let (_, c) = up.swap_remove(i);
                feed.on_cursor(&c, now);
            } else {
                i += 1;
            }
        }
        let Some(r) = runs.runs.first() else { continue };
        if r.s.finished() && view.so_far("run-1").is_some_and(|e| e == r.s.folded()) && !view.busy()
        {
            break;
        }
    }
    let r = &runs.runs[0];
    let got = view.so_far("run-1").unwrap_or_default();
    if got != r.s.folded() || shown != r.s.folded() || view.busy() {
        return Err(format!(
            "seed {seed}: mismatch or stall: head {} rx {:?} finished {}",
            r.s.head(),
            view.cursor("run-1"),
            r.s.finished()
        ));
    }
    // Most items sent within any one window.
    let mut most = 0;
    for (i, a) in items_at.iter().enumerate() {
        let c = items_at[i..]
            .iter()
            .take_while(|b| **b < a + window)
            .count();
        most = most.max(c);
    }
    Ok((snaps, most, items_at.len() as u64))
}

/// Over a faulty link a watcher always ends with the run's fold; a relayed link keeps its pacing whatever waits.
#[test]
fn a_watcher_over_a_faulty_link_ends_with_the_runs_fold_and_a_relayed_link_keeps_its_pace() {
    for window in [DIRECT_MS, RELAYED_MS] {
        let (mut snaps, mut most, mut items, mut fails) = (0, 0, 0, vec![]);
        for seed in 1..=80 {
            match simulate(seed, window) {
                Ok((s, m, n)) => {
                    snaps += s;
                    most = most.max(m);
                    items += n;
                }
                Err(e) => fails.push(e),
            }
        }
        println!("window {window}: snapshots {snaps}, items {items}, most items in one window {most}, fails {}", fails.len());
        assert!(
            fails.is_empty(),
            "{}",
            fails[..fails.len().min(5)].join("\n")
        );
        if window == RELAYED_MS {
            // One item a window, and one more that goes at once when the link comes back.
            assert!(most <= 2, "a relayed link sent {most} items in one window");
        }
    }
}
