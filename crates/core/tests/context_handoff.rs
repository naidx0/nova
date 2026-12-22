//! Context handoff: a send on another seat (agent and account) hands the turns that seat has not seen to it, rendered
//! by plain code from the store; the same seat with another model is a model change; the record is append-only rows.
use sequence_core::context_handoff::{
    self as handoff, Command, FileChange, Next, Seat, Side, State, Turn,
};
use sequence_core::event::{AgentEvent, PlanItem, PlanStatus, StepKind, StepStatus};
use sequence_core::proofdb::StepRecord;
use sequence_core::Store;

fn seat(agent: &str, account: &str) -> Seat {
    Seat {
        agent: agent.into(),
        account: account.into(),
    }
}

fn side(agent: &str, model: &str) -> Side {
    Side {
        agent: agent.into(),
        model: model.into(),
        effort: None,
    }
}

fn ev(s: &Store, t: i64, e: AgentEvent) -> i64 {
    s.record_event_id(t, "claude", "d1", &e).unwrap().unwrap()
}

fn step(kind: StepKind, target: &str, status: StepStatus, id: &str) -> AgentEvent {
    AgentEvent::Step {
        kind,
        label: "Ran".into(),
        target: target.into(),
        status,
        id: Some(id.into()),
        detail: None,
        added: None,
        removed: None,
        patch: None,
        exit_code: None,
        output_hash: None,
        duration_ms: None,
        place: None,
        output: None,
        output_bytes: None,
        tool: None,
        result: None,
    }
}

/// A command step that ended with `exit`, its output kept as the proof store keeps it.
fn command(s: &Store, t: i64, id: &str, cmd: &str, exit: i32, output: &str) {
    ev(s, t, step(StepKind::Term, cmd, StepStatus::Running, id));
    let mut done = step(StepKind::Term, cmd, StepStatus::Done, id);
    if let AgentEvent::Step { exit_code, .. } = &mut done {
        *exit_code = Some(exit);
    }
    let msg = ev(s, t, done);
    s.add_step_proof(&StepRecord {
        thread_id: t,
        msg_id: msg,
        doc: String::new(),
        tool_id: Some(id.into()),
        agent: "claude".into(),
        model: "opus".into(),
        exit_code: Some(exit),
        output_sha256: None,
        duration_ms: None,
        output: Some(output.into()),
        output_bytes: Some(output.len() as u64),
        cut: false,
    })
    .unwrap();
}

fn edit(s: &Store, t: i64, id: &str, path: &str, added: u32, removed: u32) {
    let mut e = step(StepKind::Edit, path, StepStatus::Done, id);
    if let AgentEvent::Step {
        added: a,
        removed: r,
        ..
    } = &mut e
    {
        *a = Some(added);
        *r = Some(removed);
    }
    ev(s, t, e);
}

fn reply(s: &Store, t: i64, text: &str) {
    ev(
        s,
        t,
        AgentEvent::Text {
            delta: text.into(),
            phase: None,
        },
    );
    ev(
        s,
        t,
        AgentEvent::Done {
            summary: String::new(),
        },
    );
}

/// One simple turn: the person's ask and the agent's answer.
fn turn(s: &Store, t: i64, ask: &str, answer: &str) -> i64 {
    let id = s.add_message(t, "user", "text", ask).unwrap();
    reply(s, t, answer);
    id
}

fn thread(s: &Store) -> i64 {
    s.create_thread("handoff", "claude", None).unwrap()
}

/// The handed text for every turn before the newest user row.
fn handed(s: &Store, t: i64, budget: usize) -> handoff::Built {
    let next = s.add_message(t, "user", "text", "the new message").unwrap();
    let turns = s.handoff_turns(t, 0, next).unwrap();
    handoff::build(&turns, &[side("claude", "opus")], false, budget).expect("the frame fits")
}

#[test]
fn a_turn_hands_over_its_ask_reply_plan_commands_and_files_and_drops_the_noise() {
    let s = Store::memory_db().unwrap();
    let t = thread(&s);
    s.add_message(t, "user", "text", "fix the failing parser test")
        .unwrap();
    ev(
        &s,
        t,
        AgentEvent::Plan {
            items: vec![
                PlanItem {
                    text: "Run the tests".into(),
                    status: PlanStatus::Done,
                },
                PlanItem {
                    text: "Fix the parser".into(),
                    status: PlanStatus::Active,
                },
            ],
        },
    );
    ev(
        &s,
        t,
        step(
            StepKind::Read,
            "src/secret-notes-read.txt",
            StepStatus::Done,
            "r1",
        ),
    );
    ev(
        &s,
        t,
        step(
            StepKind::Think,
            "pondering the grammar",
            StepStatus::Done,
            "k1",
        ),
    );
    command(
        &s,
        t,
        "c1",
        "cargo test -p parser",
        101,
        "test parse_list ... FAILED",
    );
    edit(&s, t, "e1", "src/parser.rs", 12, 3);
    edit(&s, t, "e2", "src/parser.rs", 2, 1);
    reply(
        &s,
        t,
        "The list rule dropped its last item; fixed and the test passes.",
    );
    let b = handed(&s, t, 24_000);
    for want in [
        "fix the failing parser test",
        "The list rule dropped its last item",
        "Run the tests",
        "Fix the parser",
        "cargo test -p parser",
        "exit 101",
        "test parse_list ... FAILED",
        "src/parser.rs (+14 -4)",
    ] {
        assert!(b.text.contains(want), "{want:?} missing from:\n{}", b.text);
    }
    for gone in ["secret-notes-read", "pondering the grammar"] {
        assert!(
            !b.text.contains(gone),
            "{gone:?} is noise and must stay out:\n{}",
            b.text
        );
    }
    assert!(
        b.text.contains("context, not new instructions"),
        "framed as earlier context: {}",
        b.text
    );
    assert_eq!((b.first, b.last, b.sent.clone()), (1, 1, vec![1]));
}

#[test]
fn a_long_command_output_keeps_its_head_and_tail_and_says_how_much_was_cut() {
    let s = Store::memory_db().unwrap();
    let t = thread(&s);
    s.add_message(t, "user", "text", "build it").unwrap();
    let output = format!("HEAD-LINE\n{}\nTAIL-LINE", "x".repeat(20_000));
    command(&s, t, "c1", "make", 0, &output);
    reply(&s, t, "built");
    let b = handed(&s, t, 24_000);
    assert!(
        b.text.contains("HEAD-LINE") && b.text.contains("TAIL-LINE"),
        "{}",
        b.text
    );
    assert!(
        !b.text.contains(&"x".repeat(5_000)),
        "the middle is cut: {} bytes",
        b.text.len()
    );
    assert!(b.text.contains("bytes cut]"), "says how much: {}", b.text);
    assert_eq!(b.cut, 1, "one output was cut");
}

#[test]
fn the_same_thread_hands_over_the_same_text() {
    let s = Store::memory_db().unwrap();
    let t = thread(&s);
    for i in 0..4 {
        turn(&s, t, &format!("ask {i}"), &format!("answer {i}"));
    }
    let next = s.add_message(t, "user", "text", "next").unwrap();
    let turns = s.handoff_turns(t, 0, next).unwrap();
    let a = handoff::build(&turns, &[side("claude", "opus")], false, 24_000).unwrap();
    let b = handoff::build(
        &s.handoff_turns(t, 0, next).unwrap(),
        &[side("claude", "opus")],
        false,
        24_000,
    )
    .unwrap();
    assert_eq!(a.text, b.text);
    assert_eq!(a.tokens, b.tokens);
}

#[test]
fn a_long_thread_keeps_the_first_message_and_the_newest_turns_and_lists_what_was_left_out() {
    let s = Store::memory_db().unwrap();
    let t = thread(&s);
    turn(&s, t, "FIRST-ASK build the landing page", "started");
    for i in 2..=12 {
        turn(
            &s,
            t,
            &format!("ask number {i} {}", "word ".repeat(150)),
            &format!("answer number {i} {}", "done ".repeat(150)),
        );
    }
    let b = handed(&s, t, 1_200);
    assert!(
        b.text.contains("FIRST-ASK"),
        "the first message stays:\n{}",
        b.text
    );
    assert!(
        b.text.contains("ask number 12"),
        "the latest exchange stays"
    );
    assert!(
        b.text.contains("answer number 12"),
        "the latest answer stays"
    );
    assert!(!b.text.contains("ask number 3 "), "an old middle turn goes");
    assert!(b.sent.contains(&1) && b.sent.contains(&12), "{:?}", b.sent);
    assert!(
        !b.left_out.is_empty() && b.left_out.contains(&3),
        "{:?}",
        b.left_out
    );
    let newest_left = *b.left_out.iter().max().unwrap();
    assert!(
        (newest_left + 1..=12).all(|n| b.sent.contains(&n)),
        "newest to oldest, whole turns, no holes: sent {:?} left {:?}",
        b.sent,
        b.left_out
    );
    assert!(
        b.text.contains("Left out for room"),
        "says what was left out:\n{}",
        b.text
    );
    assert!(b.tokens <= 1_200, "{} tokens", b.tokens);
}

#[test]
fn a_window_too_small_for_the_frame_builds_nothing() {
    let s = Store::memory_db().unwrap();
    let t = thread(&s);
    turn(&s, t, "hello", "hi");
    let next = s.add_message(t, "user", "text", "next").unwrap();
    let turns = s.handoff_turns(t, 0, next).unwrap();
    let message = "m".repeat(16_000);
    let budget = handoff::budget(5_000, sequence_core::context::estimate_tokens(&message));
    assert_eq!(
        budget, 0,
        "a 5k window cannot hold a 4k-token message and the work"
    );
    assert!(handoff::build(&turns, &[side("claude", "opus")], false, budget).is_none());
    assert_eq!(handoff::budget(1_000_000, 10), handoff::MAX_TOKENS);
}

#[test]
fn a_planted_key_in_command_output_never_reaches_the_handed_text() {
    let s = Store::memory_db().unwrap();
    let t = thread(&s);
    s.add_message(t, "user", "text", "print the env").unwrap();
    let key = format!("sk-ant-api03-{}", "Q7".repeat(30));
    command(
        &s,
        t,
        "c1",
        "env",
        0,
        &format!("PATH=/bin\nANTHROPIC_API_KEY={key}\nHOME=/home/ana"),
    );
    reply(&s, t, "printed");
    let b = handed(&s, t, 24_000);
    assert!(!b.text.contains(&key), "the key leaked:\n{}", b.text);
    assert!(b.text.contains("[redacted]"), "{}", b.text);
}

#[test]
fn another_seat_is_a_handoff_and_the_same_seat_with_another_model_is_a_model_change() {
    let s = Store::memory_db().unwrap();
    let t = thread(&s);
    let claude = seat("claude", "acc-1");
    let none = |_: &str| String::new();
    assert_eq!(
        s.handoff_next(t, &claude, &side("claude", "opus"), none)
            .unwrap(),
        Next::Same,
        "an empty thread hands nothing over"
    );
    let first = turn(&s, t, "hello", "hi");
    s.handoff_begin(t, &claude, &side("claude", "opus"), first)
        .unwrap();
    assert_eq!(
        s.handoff_next(t, &claude, &side("claude", "opus"), none)
            .unwrap(),
        Next::Same
    );
    assert_eq!(
        s.handoff_next(t, &claude, &side("claude", "sonnet"), none)
            .unwrap(),
        Next::ModelChanged {
            from: side("claude", "opus"),
            to: side("claude", "sonnet"),
        }
    );
    let gemini = seat("gemini", "acc-g");
    match s
        .handoff_next(t, &gemini, &side("gemini", "pro"), none)
        .unwrap()
    {
        Next::Handoff(plan) => {
            assert_eq!(plan.from, vec![side("claude", "opus")]);
            assert_eq!(plan.to, side("gemini", "pro"));
            assert_eq!(plan.since, 0, "gemini never saw this thread");
        }
        other => panic!("a handoff, got {other:?}"),
    }
    assert!(
        matches!(
            s.handoff_next(t, &seat("claude", "acc-2"), &side("claude", "opus"), none)
                .unwrap(),
            Next::Handoff(_)
        ),
        "another account home is another seat"
    );
    // Gemini takes turn 2; back on Claude, its mark is turn 1, so only what came after goes over.
    let second = turn(&s, t, "and now?", "done");
    s.handoff_begin(t, &gemini, &side("gemini", "pro"), second)
        .unwrap();
    match s
        .handoff_next(t, &claude, &side("claude", "opus"), none)
        .unwrap()
    {
        Next::Handoff(plan) => {
            assert_eq!(plan.since, first);
            assert_eq!(plan.from, vec![side("gemini", "pro")]);
        }
        other => panic!("a handoff back, got {other:?}"),
    }
}

#[test]
fn a_thread_from_before_the_ledger_takes_its_holder_from_the_last_turn() {
    let s = Store::memory_db().unwrap();
    let t = thread(&s);
    turn(&s, t, "hello", "hi");
    s.remember_turn_identity(t, "claude", "opus");
    let account = |agent: &str| format!("{agent}-home");
    assert_eq!(
        s.handoff_next(
            t,
            &seat("claude", "claude-home"),
            &side("claude", "opus"),
            account
        )
        .unwrap(),
        Next::Same
    );
    assert!(matches!(
        s.handoff_next(
            t,
            &seat("codex", "codex-home"),
            &side("codex", "gpt"),
            account
        )
        .unwrap(),
        Next::Handoff(_)
    ));
}

#[test]
fn the_record_is_rows_that_fold_into_their_state() {
    let s = Store::memory_db().unwrap();
    let t = thread(&s);
    turn(&s, t, "hello", "hi");
    let plan = handoff::Plan {
        from: vec![side("claude", "opus")],
        to: side("gemini", "pro"),
        since: 0,
    };
    let row = s.record_context_handoff(t, &plan, "r1", None).unwrap();
    let user = s.add_message(t, "user", "text", "go on").unwrap();
    assert!(row < user, "the divider sits before the person's message");
    let rec = s.context_handoffs(t).unwrap();
    assert_eq!(rec.len(), 1);
    assert_eq!(rec[0].state, State::Pending);
    assert_eq!(rec[0].run, "r1");
    let turns = s.handoff_turns(t, 0, user).unwrap();
    let built = handoff::build(&turns, &plan.from, false, 24_000).unwrap();
    s.settle_context_handoff(t, "r1", &handoff::Settled::Delivered(built.clone()))
        .unwrap();
    let rec = s.context_handoffs(t).unwrap();
    assert_eq!(rec[0].state, State::Delivered);
    assert_eq!(rec[0].delivered.as_ref().unwrap().text, built.text);
    assert_eq!(
        s.messages(t, 0, 100)
            .unwrap()
            .iter()
            .find(|m| m.id == user)
            .unwrap()
            .body,
        "go on"
    );
    // Neither row is conversation: a fresh session's history and the failover snapshot never carry them.
    assert!(s
        .text_messages(t, 100)
        .unwrap()
        .iter()
        .all(|m| !m.body.contains("context, not new instructions")));
    assert!(!s
        .compact_history(t, "later", 24_000)
        .unwrap()
        .contains("context, not new instructions"));
}

#[test]
fn a_handoff_left_pending_by_a_restart_is_settled_failed_once_and_never_sent() {
    let dir = std::env::temp_dir().join(format!("seq-handoff-restart-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("s.db");
    let t = {
        let s = Store::open(&db).unwrap();
        let t = thread(&s);
        turn(&s, t, "hello", "hi");
        s.record_context_handoff(
            t,
            &handoff::Plan {
                from: vec![side("claude", "opus")],
                to: side("gemini", "pro"),
                since: 0,
            },
            "r-closed",
            None,
        )
        .unwrap();
        s.add_message(t, "user", "text", "go on").unwrap();
        t
    };
    let s = Store::open(&db).unwrap();
    assert_eq!(
        s.context_handoffs(t).unwrap()[0].state,
        State::Pending,
        "it survives the restart"
    );
    assert_eq!(s.settle_orphan_context_handoffs(t).unwrap(), 1);
    assert_eq!(
        s.settle_orphan_context_handoffs(t).unwrap(),
        0,
        "settled once"
    );
    let rec = s.context_handoffs(t).unwrap();
    assert_eq!(rec[0].state, State::Failed);
    assert!(rec[0].delivered.is_none(), "nothing was handed");
    assert!(
        rec[0]
            .reason
            .as_deref()
            .is_some_and(|r| r.contains("closed")),
        "{:?}",
        rec[0].reason
    );
}

#[test]
fn a_model_change_is_one_row_with_both_names() {
    let s = Store::memory_db().unwrap();
    let t = thread(&s);
    turn(&s, t, "hello", "hi");
    s.record_model_change(t, &side("claude", "opus"), &side("claude", "sonnet"))
        .unwrap();
    let rows: Vec<_> = s
        .messages(t, 0, 100)
        .unwrap()
        .into_iter()
        .filter(|m| m.kind == "model_change")
        .collect();
    assert_eq!(rows.len(), 1);
    let v: serde_json::Value = serde_json::from_str(&rows[0].body).unwrap();
    assert_eq!(v["from"]["model"], "opus");
    assert_eq!(v["to"]["model"], "sonnet");
}

/// A provider key whose every 10-byte window is its own: no fragment of it can hide in the filler around it.
fn varied_key() -> String {
    const ALPHA: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZabcdefghjkmnpqrstuvwxyz23456789";
    let body: String = (0..60)
        .map(|i| ALPHA[(i * 7 + 3) % ALPHA.len()] as char)
        .collect();
    format!("sk-ant-api03-{body}")
}

/// The first 10-byte piece of `key` found in `text`.
fn fragment<'a>(text: &str, key: &'a str) -> Option<&'a str> {
    (0..=key.len() - 10)
        .map(|i| &key[i..i + 10])
        .find(|w| text.contains(w))
}

/// `key` placed so a cut that keeps the first `keep` bytes ends 12 bytes into it.
fn across_head(keep: usize, key: &str) -> String {
    format!("{} {key} {}", "x".repeat(keep - 12 - 1), "y".repeat(8_000))
}

/// `key` placed so a cut that keeps the last `keep` bytes starts 12 bytes before its end.
fn across_tail(keep: usize, key: &str) -> String {
    let pre = format!("{} ", "y".repeat(8_000));
    let key_end = pre.len() + key.len();
    let len = key_end - 12 + keep;
    format!("{pre}{key} {}", "x".repeat(len - key_end - 1))
}

#[test]
fn a_key_across_any_cut_never_reaches_the_handed_text_not_even_a_piece_of_it() {
    let key = varied_key();
    // The ask and the reply keep 1997 bytes and the last 3996 of 6000; an output its first and last 1200; an error 397.
    let output = |out: String| Command {
        command: "env".into(),
        exit: Some(0),
        output: Some(out),
    };
    let cases: Vec<(&str, Turn)> = vec![
        (
            "the ask's head",
            Turn {
                ask: across_head(1997, &key),
                ..Turn::default()
            },
        ),
        (
            "the ask's tail",
            Turn {
                ask: across_tail(3996, &key),
                ..Turn::default()
            },
        ),
        (
            "the reply's head",
            Turn {
                reply: across_head(1997, &key),
                ..Turn::default()
            },
        ),
        (
            "the reply's tail",
            Turn {
                reply: across_tail(3996, &key),
                ..Turn::default()
            },
        ),
        (
            "the output's head",
            Turn {
                commands: vec![output(across_head(1200, &key))],
                ..Turn::default()
            },
        ),
        (
            "the output's tail",
            Turn {
                commands: vec![output(across_tail(1200, &key))],
                ..Turn::default()
            },
        ),
        (
            "an error",
            Turn {
                errors: vec![across_head(397, &key)],
                ..Turn::default()
            },
        ),
    ];
    for (place, mut t) in cases {
        t.n = 1;
        if t.ask.is_empty() {
            t.ask = "go on".into();
        }
        let b = handoff::build(&[t], &[side("claude", "opus")], false, 24_000).expect("it fits");
        assert_eq!(
            fragment(&b.text, &key),
            None,
            "a piece of the key across {place} leaked"
        );
        assert!(b.text.contains("[redacted]"), "{place}: {}", b.text);
    }
}

#[test]
fn a_private_key_across_a_cut_is_redacted_and_the_rest_of_the_turn_stays() {
    let dashes = "-".repeat(5);
    let line = "b3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAAAAAABAAAAMwAAAAtz";
    let block = format!(
        "{dashes}BEGIN OPENSSH PRIVATE KEY{dashes}\n{}{dashes}END OPENSSH PRIVATE KEY{dashes}\n",
        format!("{line}\n").repeat(50)
    );
    // The block starts inside the reply's kept head and ends in the part a cut drops.
    let reply = format!(
        "Here is the deploy key.\n{block}{}\nREPLY-TAIL stays",
        "z ".repeat(3_000)
    );
    let t = Turn {
        n: 1,
        ask: "show me the deploy key".into(),
        reply,
        commands: vec![Command {
            command: "cargo test".into(),
            exit: Some(0),
            output: Some("ok".into()),
        }],
        files: vec![FileChange {
            path: "src/key.rs".into(),
            added: 3,
            removed: 1,
        }],
        ..Turn::default()
    };
    let b = handoff::build(&[t], &[side("claude", "opus")], false, 24_000).expect("it fits");
    assert!(
        !b.text.contains(&line[..20]),
        "the key body leaked:\n{}",
        b.text
    );
    assert!(b.text.contains("[redacted]"), "{}", b.text);
    assert!(
        b.text.contains("REPLY-TAIL stays"),
        "the reply after it: {}",
        b.text
    );
    assert!(
        b.text.contains("Command: cargo test"),
        "the commands after it: {}",
        b.text
    );
    assert!(
        b.text.contains("src/key.rs (+3 -1)"),
        "the files after it: {}",
        b.text
    );
}

#[test]
fn a_single_turn_too_big_for_the_room_goes_as_the_persons_message_alone() {
    let big = Turn {
        n: 1,
        ask: "ONLY-ASK refactor the parser".into(),
        reply: "r ".repeat(3_000),
        commands: (0..6)
            .map(|i| Command {
                command: format!("step {i}"),
                exit: Some(0),
                output: Some("o".repeat(3_000)),
            })
            .collect(),
        ..Turn::default()
    };
    let b = handoff::build(
        std::slice::from_ref(&big),
        &[side("claude", "opus")],
        false,
        400,
    )
    .expect("the message alone fits");
    assert_eq!(b.sent, vec![1], "{b:?}");
    assert!(
        b.text.contains("ONLY-ASK refactor the parser"),
        "{}",
        b.text
    );
    assert!(b.text.contains("the person's message only"), "{}", b.text);
    assert!(!b.text.contains("step 0"), "{}", b.text);
    // Newest of several: the latest turn falls back to its message too, before the first.
    let first = Turn {
        n: 1,
        ask: "FIRST-ASK".into(),
        reply: "fine".into(),
        ..Turn::default()
    };
    let newest = Turn {
        n: 2,
        ..big.clone()
    };
    let b = handoff::build(&[first, newest], &[side("claude", "opus")], false, 400).expect("fits");
    assert!(
        b.sent.contains(&2),
        "the newest turn is never dropped whole: {b:?}"
    );
    assert!(b.text.contains("ONLY-ASK"), "{}", b.text);
    // When not even the message fits, nothing is built: an empty frame is never sent.
    let huge = Turn {
        ask: "a ".repeat(4_000),
        ..big
    };
    assert_eq!(
        handoff::build(&[huge], &[side("claude", "opus")], false, 400),
        None
    );
}

#[test]
fn the_clis_own_compaction_is_never_handed_as_a_persons_message() {
    let s = Store::memory_db().unwrap();
    let t = thread(&s);
    turn(&s, t, "hello", "hi");
    turn(&s, t, "/compact", "Compacted the conversation.");
    turn(&s, t, "and now the docs", "done");
    let b = handed(&s, t, 24_000);
    assert!(!b.text.contains("/compact"), "{}", b.text);
    assert!(
        !b.text.contains("Compacted the conversation."),
        "{}",
        b.text
    );
    assert!(
        b.text.contains("hello") && b.text.contains("and now the docs"),
        "{}",
        b.text
    );
    assert_eq!(b.sent, vec![1, 3], "{b:?}");
}

#[test]
fn a_pending_handoff_of_a_turn_still_running_is_not_settled_as_orphaned() {
    let s = Store::memory_db().unwrap();
    let t = thread(&s);
    turn(&s, t, "hello", "hi");
    let plan = handoff::Plan {
        from: vec![side("claude", "opus")],
        to: side("gemini", "pro"),
        since: 0,
    };
    s.record_context_handoff(t, &plan, "r1", None).unwrap();
    s.add_message(t, "user", "text", "go on").unwrap();
    s.set_status(t, "running").unwrap();
    assert_eq!(
        s.settle_orphan_context_handoffs(t).unwrap(),
        0,
        "its turn is still opening the new agent"
    );
    assert_eq!(s.context_handoffs(t).unwrap()[0].state, State::Pending);
    s.set_status(t, "failed").unwrap();
    assert_eq!(s.settle_orphan_context_handoffs(t).unwrap(), 1);
}

/// Two sends of one thread, each with its handoff: a state row settles the handoff of its own run, never just the newest.
#[test]
fn each_state_row_settles_the_handoff_of_its_own_run() {
    let s = Store::memory_db().unwrap();
    let t = thread(&s);
    turn(&s, t, "hello", "hi");
    let plan = handoff::Plan {
        from: vec![side("claude", "opus")],
        to: side("gemini", "pro"),
        since: 0,
    };
    s.record_context_handoff(t, &plan, "r1", None).unwrap();
    let first = s.add_message(t, "user", "text", "one").unwrap();
    s.record_context_handoff(t, &plan, "r2", None).unwrap();
    s.add_message(t, "user", "text", "two").unwrap();
    let turns = s.handoff_turns(t, 0, first).unwrap();
    let built = handoff::build(&turns, &plan.from, false, 24_000).unwrap();
    s.settle_context_handoff(t, "r1", &handoff::Settled::Delivered(built))
        .unwrap();
    let rec = s.context_handoffs(t).unwrap();
    assert_eq!(
        (rec[0].state, rec[1].state),
        (State::Delivered, State::Pending),
        "{rec:?}"
    );
    s.settle_context_handoff(t, "r2", &handoff::Settled::Failed("no".into()))
        .unwrap();
    let rec = s.context_handoffs(t).unwrap();
    assert_eq!(
        (rec[0].state, rec[1].state),
        (State::Delivered, State::Failed)
    );
    assert!(rec[0].delivered.is_some() && rec[1].delivered.is_none());
}

/// Gemini took a handed turn, then a limit moved it to Codex, which finished it: Codex holds the thread, and Gemini's
/// session, which never saw how that turn ended, gets it again on the way back.
#[test]
fn a_turn_failover_moved_belongs_to_the_agent_that_finished_it() {
    let s = Store::memory_db().unwrap();
    let t = thread(&s);
    let none = |_: &str| String::new();
    let (claude, gemini, codex) = (
        seat("claude", "acc-c"),
        seat("gemini", "acc-g"),
        seat("codex", "acc-x"),
    );
    let first = turn(&s, t, "hello", "hi");
    s.handoff_begin(t, &claude, &side("claude", "opus"), first)
        .unwrap();
    let second = turn(&s, t, "and now?", "finished by codex");
    s.handoff_begin(t, &gemini, &side("gemini", "pro"), second)
        .unwrap();
    s.handoff_moved(t, &gemini, &codex, &side("codex", "gpt"), second)
        .unwrap();
    assert_eq!(
        s.handoff_next(t, &codex, &side("codex", "gpt"), none)
            .unwrap(),
        Next::Same
    );
    match s
        .handoff_next(t, &claude, &side("claude", "opus"), none)
        .unwrap()
    {
        Next::Handoff(plan) => {
            assert_eq!(plan.from, vec![side("codex", "gpt")]);
            assert_eq!(plan.since, first);
        }
        other => panic!("{other:?}"),
    }
    match s
        .handoff_next(t, &gemini, &side("gemini", "pro"), none)
        .unwrap()
    {
        Next::Handoff(plan) => {
            let turns = s.handoff_turns(t, plan.since, i64::MAX).unwrap();
            assert_eq!(
                turns.iter().map(|t| t.n).collect::<Vec<_>>(),
                vec![2],
                "the turn it started and never saw end"
            );
        }
        other => panic!("{other:?}"),
    }
}

/// Failover that ends on the seat the turn started on (Claude, Codex, back to Claude): that seat finished the turn and
/// holds it whole.
#[test]
fn a_turn_failover_brought_back_to_its_own_seat_stays_seen_by_it() {
    let s = Store::memory_db().unwrap();
    let t = thread(&s);
    let claude = seat("claude", "acc-c");
    let first = turn(&s, t, "hello", "hi");
    s.handoff_begin(t, &claude, &side("claude", "opus"), first)
        .unwrap();
    let second = turn(&s, t, "and now?", "finished by claude again");
    s.handoff_begin(t, &claude, &side("claude", "opus"), second)
        .unwrap();
    s.handoff_moved(t, &claude, &claude, &side("claude", "opus"), second)
        .unwrap();
    let third = turn(&s, t, "on gemini", "ok");
    s.handoff_begin(t, &seat("gemini", "acc-g"), &side("gemini", "pro"), third)
        .unwrap();
    match s
        .handoff_next(t, &claude, &side("claude", "opus"), |_| String::new())
        .unwrap()
    {
        Next::Handoff(plan) => assert_eq!(plan.since, second, "its own turn is not handed back"),
        other => panic!("{other:?}"),
    }
}

/// Failover moves the thread to its agent's default model, which nothing names: the next send on that seat with a model
/// picked starts no "Model changed" row from a blank name.
#[test]
fn a_seat_failover_moved_to_on_an_unnamed_model_takes_a_named_one_without_a_model_change() {
    let s = Store::memory_db().unwrap();
    let t = thread(&s);
    let (claude, codex) = (seat("claude", "acc-c"), seat("codex", "acc-x"));
    let first = turn(&s, t, "hello", "finished by codex");
    s.handoff_begin(t, &claude, &side("claude", "opus"), first)
        .unwrap();
    s.handoff_moved(
        t,
        &claude,
        &codex,
        &Side {
            agent: "codex".into(),
            ..Side::default()
        },
        first,
    )
    .unwrap();
    assert_eq!(
        s.handoff_next(t, &codex, &side("codex", "gpt"), |_| String::new())
            .unwrap(),
        Next::Same
    );
    s.handoff_begin(t, &codex, &side("codex", "gpt"), turn(&s, t, "go on", "ok"))
        .unwrap();
    assert_eq!(
        s.handoff_next(t, &codex, &side("codex", "mini"), |_| String::new())
            .unwrap(),
        Next::ModelChanged {
            from: side("codex", "gpt"),
            to: side("codex", "mini"),
        },
        "once it ran a named model, a change from it is named"
    );
}

#[test]
fn brain_v2_interruption_preserves_check_verdict_and_incomplete_evidence() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("a", "claude", None).unwrap();
    s.add_message(t, "user", "text", "fix build").unwrap();
    edit(&s, t, "e", "build.rs", 1, 0);
    command(&s, t, "check", "cargo test", 1, "failure");
    ev(
        &s,
        t,
        step(StepKind::Term, "cargo check", StepStatus::Running, "open"),
    );
    let turns = s.handoff_turns(t, 0, i64::MAX).unwrap();
    let packet = handoff::build(&turns, &[side("claude", "opus")], false, 4096)
        .unwrap()
        .text;
    for needle in [
        "fix build",
        "build.rs",
        "cargo test (exit 1)",
        "check failed",
        "needs_recheck",
    ] {
        assert!(packet.contains(needle), "{packet}");
    }
}

#[test]
fn brain_v2_idle_cache_obeys_watermark_status_budget_and_message_changes() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("a", "claude", None).unwrap();
    s.add_message(t, "user", "text", "fix it").unwrap();
    command(&s, t, "c", "cargo test", 0, "ok");
    let key = format!("thread.context.{t}");
    s.set_kv(&key, "74/100").unwrap();
    assert!(!s.compact_idle(t, 24000, 75).unwrap());
    s.set_kv(&key, "75/100").unwrap();
    s.set_status(t, "running").unwrap();
    assert!(!s.compact_idle(t, 24000, 75).unwrap());
    s.set_status(t, "done").unwrap();
    assert!(s.compact_idle(t, 24000, 75).unwrap());
    let brief = s.cached_history(t, 24000).unwrap().unwrap();
    assert!(
        brief.contains("cargo test (exit 0)") && brief.contains("check passed"),
        "{brief}"
    );
    assert_eq!(s.compact_history(t, "next", 24000).unwrap(), brief);
    assert!(s.cached_history(t, 100).unwrap().is_none());
    s.add_message(t, "user", "text", "correction").unwrap();
    assert!(s.cached_history(t, 24000).unwrap().is_none());
    assert!(!s.compact_idle(t, 24000, 75).unwrap());
    assert!(!s
        .compact_history(t, "correction", 24000)
        .unwrap()
        .contains("correction"));
}

#[test]
fn brain_v2_large_outputs_cannot_displace_the_working_state() {
    let s = Store::memory_db().unwrap();
    let t = thread(&s);
    s.add_message(t, "user", "text", "Repair the parser")
        .unwrap();
    edit(&s, t, "edit", "src/parser.rs", 2, 0);
    let output = "noise ".repeat(500);
    for i in 0..30 {
        command(
            &s,
            t,
            &format!("check{i}"),
            &format!("cargo test case{i}"),
            1,
            &output,
        );
    }
    let packet = s
        .failover_packet(t, &[], "Repair the parser", "Claude", "partial reply", None)
        .unwrap();
    for field in [
        "src/parser.rs",
        "cargo test case29 (exit 1)",
        "check failed",
        "needs_recheck",
        "partial reply",
    ] {
        assert!(packet.contains(field), "{field} missing from {packet}");
    }
    assert!(sequence_core::context::estimate_tokens(&packet) <= handoff::MAX_TOKENS);
}
