//! Ticket 367: a call's billing record travels signed inside the frame that makes it (a prompt)
//! or joins the agent (`AddAgent`), every machine recomputes the same `billed_to` from the signed
//! roster, and a forged or missing field is refused. Old peers carry none and behave as before.
use crate::common::*;
use seq_peer::id::Identity;
use seq_peer::member::MemberSession;
use seq_peer::roster::MemberOp;
use seq_peer::wire::{
    run_id, CallAttribution, Frame, MessageKind, Payload, ReceiptState, Refusal, SignedEnvelope,
};
use seq_peer::Policy;
use sequence_core::group::{AgentOrigin, ChatMember, Envelope, EnvelopeBody};

fn m(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|s| s.to_string()).collect()
}

fn receipts(s: &mut MemberSession) -> Vec<ReceiptState> {
    s.take_events()
        .iter()
        .filter_map(|e| match e {
            seq_peer::member::MemberEvent::Receipt { state, .. } => Some(state.clone()),
            _ => None,
        })
        .collect()
}

fn record(agent: &str, owner: &str, caller: &str, env_id: &str, account: &str) -> CallAttribution {
    CallAttribution {
        caller: caller.into(),
        agent: agent.into(),
        owner: owner.into(),
        account: account.into(),
        chat: CHAT.into(),
        root_run: run_id(env_id, agent),
    }
}

/// A prompt frame signed by `seed` with `calls` as its attribution.
fn call_bytes(
    seed: u8,
    seq: u64,
    from: &str,
    mentions: &[&str],
    calls: Vec<CallAttribution>,
) -> Vec<u8> {
    let id = Identity::from_seed(&[seed; 32]);
    let p = Payload {
        chat: CHAT.into(),
        seq,
        sent_at: T0,
        frame: Frame::Chat {
            env: Envelope {
                v: 1,
                id: format!("x{seq}"),
                chat_id: CHAT.into(),
                from: from.into(),
                sent_at: T0,
                reply_to: None,
                body: EnvelopeBody::Text {
                    text: "hi".into(),
                    mentions: m(mentions),
                },
            },
            hops: 0,
            msg: MessageKind::Prompt,
            run: None,
            chain: vec![],
            attribution: calls,
            pilot_envelope: None,
        },
    };
    SignedEnvelope::seal(&id, &p).unwrap().to_bytes()
}

fn refused(state: &ReceiptState) -> Option<Refusal> {
    match state {
        ReceiptState::Refused { refusal } => Some(refusal.clone()),
        _ => None,
    }
}

#[test]
fn a_members_call_travels_signed_and_every_machine_recomputes_the_same_billing() {
    let mut w = World::new(Policy::default());
    w.host_agent("claude");
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    w.peers[ana]
        .s
        .send_prompt("@claude hi", &m(&["claude"]), w.now)
        .unwrap();
    w.settle();
    // The run started on the owner's machine, billed to the owner.
    assert_eq!(w.hsink.0.len(), 1);
    let p = &w.hsink.0[0];
    assert_eq!((p.agent.as_str(), p.billed_to.as_str()), ("claude", "alex"));
    // Every copy of the signed roster recomputes the same billed_to.
    for (session, want) in [
        (w.host.roster(), "alex"),
        (w.peers[ana].s.roster().unwrap(), "alex"),
        (w.peers[bo].s.roster().unwrap(), "alex"),
    ] {
        assert_eq!(session.billing("claude").person(), Some(want));
        assert_eq!(
            session
                .call_attribution("claude", "ana", CHAT)
                .unwrap()
                .owner,
            "alex"
        );
    }
    // The sender's frame carries the same record it computed: the run is named after the message.
    let records = w.peers[ana].s.roster().unwrap().call_records(
        &Envelope {
            v: 1,
            id: "aa-1".into(),
            chat_id: CHAT.into(),
            from: "ana".into(),
            sent_at: T0,
            reply_to: None,
            body: EnvelopeBody::Text {
                text: "hi".into(),
                mentions: m(&["claude"]),
            },
        },
        "",
    );
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].root_run, run_id("aa-1", "claude"));
}

#[test]
fn a_forged_field_is_refused_and_nothing_runs() {
    let mut w = World::new(Policy::default());
    w.host_agent("claude");
    let ana = w.add(2, "ana", "Ana");
    // Each forged field in turn: the caller is signed, every other field is recomputed.
    for (seq, bad) in [
        (1u64, record("claude", "bo", "ana", "x1", "")),
        (2, record("claude", "alex", "bo", "x2", "")),
        (3, record("claude", "alex", "ana", "x3", "pilot:x")),
        (4, {
            let mut a = record("claude", "alex", "ana", "x4", "");
            a.chat = "other".into();
            a
        }),
        (5, {
            let mut a = record("claude", "alex", "ana", "x5", "");
            a.root_run = "not-the-run".into();
            a
        }),
        (6, record("helper", "alex", "ana", "x6", "")), // no such agent
    ] {
        w.peers[ana]
            .s
            .raw_control(call_bytes(2, seq, "ana", &["claude"], vec![bad]));
    }
    w.settle();
    let states = receipts(&mut w.peers[ana].s);
    assert_eq!(states.len(), 6, "{states:?}");
    for s in &states {
        assert_eq!(refused(s), Some(Refusal::BadAttribution), "{s:?}");
    }
    assert!(w.hsink.0.is_empty());
}

#[test]
fn a_missing_field_or_record_is_refused() {
    let mut w = World::new(Policy::default());
    w.host_agent("claude");
    w.host_agent("codex");
    let ana = w.add(2, "ana", "Ana");
    // A prompt to two agents that records only one.
    w.peers[ana].s.raw_control(call_bytes(
        2,
        1,
        "ana",
        &["claude", "codex"],
        vec![record("claude", "alex", "ana", "x1", "")],
    ));
    // An entry for an agent the prompt does not name.
    w.peers[ana].s.raw_control(call_bytes(
        2,
        2,
        "ana",
        &["claude"],
        vec![record("codex", "alex", "ana", "x2", "")],
    ));
    // The same agent twice.
    w.peers[ana].s.raw_control(call_bytes(
        2,
        3,
        "ana",
        &["claude"],
        vec![
            record("claude", "alex", "ana", "x3", ""),
            record("claude", "alex", "ana", "x3", ""),
        ],
    ));
    w.settle();
    let states = receipts(&mut w.peers[ana].s);
    assert_eq!(states.len(), 3, "{states:?}");
    for s in &states {
        assert_eq!(refused(s), Some(Refusal::BadAttribution), "{s:?}");
    }
    // A record missing a field never parses: the body is malformed before it is a refusal.
    let id = Identity::from_seed(&[2; 32]);
    let body = serde_json::json!({
        "chat": CHAT, "seq": 4, "sent_at": T0,
        "frame": { "kind": "chat", "env": {
            "v": 1, "id": "x4", "chat_id": CHAT, "from": "ana", "sent_at": T0,
            "body": {"kind":"text","text":"hi","mentions":["claude"]}},
            "hops": 0, "msg": {"type":"prompt"}, "chain": [],
            "attribution": [{"caller":"ana","agent":"claude","account":"","chat":CHAT,"root_run":""}] },
    });
    w.peers[ana].s.raw_control(
        SignedEnvelope::sign_body(&id, body.to_string())
            .unwrap()
            .to_bytes(),
    );
    w.settle();
    assert_eq!(receipts(&mut w.peers[ana].s).len(), 0);
    assert!(w.hsink.0.is_empty());
}

#[test]
fn records_on_plain_talk_and_an_old_peers_prompt() {
    let mut w = World::new(Policy::default());
    w.host_agent("claude");
    let ana = w.add(2, "ana", "Ana");
    // Records on a channel message are refused even when they are honest.
    let mut p = call_bytes(
        2,
        1,
        "ana",
        &["claude"],
        vec![record("claude", "alex", "ana", "x1", "")],
    );
    let mut env: SignedEnvelope = serde_json::from_slice(&p).unwrap();
    env.body = env
        .body
        .replace(r#""msg":{"type":"prompt"}"#, r#""msg":{"type":"channel"}"#);
    let id = Identity::from_seed(&[2; 32]);
    p = SignedEnvelope::sign_body(&id, env.body).unwrap().to_bytes();
    w.peers[ana].s.raw_control(p);
    // An old peer's prompt carries nothing and runs unchanged.
    w.peers[ana]
        .s
        .raw_control(call_bytes(2, 2, "ana", &["claude"], vec![]));
    w.settle();
    let states = receipts(&mut w.peers[ana].s);
    assert_eq!(states.len(), 2, "{states:?}");
    assert_eq!(refused(&states[0]), Some(Refusal::BadAttribution));
    assert!(matches!(states[1], ReceiptState::Delivered));
    assert_eq!(w.hsink.0.len(), 1);
}

#[test]
fn a_join_signs_its_billing_record_and_a_lie_is_refused() {
    let mut w = World::new(Policy::default());
    let bo = w.add(3, "bo", "Bo");
    // Bo joins his codex: send_op signs the record itself.
    w.peers[bo]
        .s
        .send_op(
            MemberOp::AddAgent {
                member: ChatMember::agent(
                    "codex",
                    "Codex",
                    "codex",
                    AgentOrigin::AddedBy { by: "bo".into() },
                ),
                attribution: None,
            },
            w.now,
        )
        .unwrap();
    w.settle();
    let got = receipts(&mut w.peers[bo].s);
    assert!(got.iter().all(|s| matches!(s, ReceiptState::Stored)));
    assert_eq!(w.host.roster().billing("codex").person(), Some("bo"));
    assert_eq!(
        w.peers[bo].s.roster().unwrap().billing("codex").person(),
        Some("bo"),
        "the member recomputes the same billed_to"
    );
    // A join claiming another payer is refused, signed or not.
    let forged = CallAttribution {
        caller: "bo".into(),
        agent: "gemini".into(),
        owner: "alex".into(),
        account: "".into(),
        chat: CHAT.into(),
        root_run: "".into(),
    };
    w.peers[bo]
        .s
        .send_op(
            MemberOp::AddAgent {
                member: ChatMember::agent(
                    "gemini",
                    "Gemini",
                    "gemini",
                    AgentOrigin::AddedBy { by: "bo".into() },
                ),
                attribution: Some(Box::new(forged)),
            },
            w.now,
        )
        .unwrap();
    w.settle();
    let states = receipts(&mut w.peers[bo].s);
    assert_eq!(states.len(), 1);
    assert_eq!(
        refused(&states[0]),
        Some(Refusal::Denied {
            denied: seq_peer::roster::Denied::BadAttribution
        })
    );
    assert!(w.host.roster().agent("gemini").is_none());
    // A join with no record at all still passes, like an old peer's.
    w.host
        .local_op(
            MemberOp::AddAgent {
                member: ChatMember::agent(
                    "old",
                    "Old",
                    "old",
                    AgentOrigin::AddedBy { by: "alex".into() },
                ),
                attribution: None,
            },
            w.now,
        )
        .unwrap();
    assert_eq!(w.host.roster().billing("old").person(), Some("alex"));
}

/// Ana's codex joins, Bo asks it, and returns the prompt it got (ticket 443).
fn a_prompt_for_anas_codex(w: &mut World) -> (usize, seq_peer::PeerPrompt) {
    w.host_agent("claude");
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    w.peers[ana]
        .s
        .send_op(
            MemberOp::AddAgent {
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
    w.peers[bo]
        .s
        .send_prompt("@codex ask claude", &m(&["codex"]), w.now)
        .unwrap();
    w.settle();
    let asked = w.peers[ana]
        .sink
        .0
        .last()
        .cloned()
        .expect("codex was asked");
    (ana, asked)
}

fn log_head(w: &World) -> u64 {
    w.host.log_after(0).last().map_or(0, |e| e.seq)
}

/// The records of every chat frame the host logged after `after`, by writer.
fn logged_records(w: &World, after: u64) -> Vec<(String, Vec<CallAttribution>)> {
    w.host
        .log_after(after)
        .iter()
        .filter_map(|e| {
            // Each log entry is the host's `Frame::Log` around the writer's signed frame.
            let Frame::Log { entry, .. } =
                SignedEnvelope::open(e.entry.as_bytes()).ok()?.payload.frame
            else {
                return None;
            };
            match SignedEnvelope::open(&entry.to_bytes()).ok()?.payload.frame {
                Frame::Chat {
                    env, attribution, ..
                } => Some((env.from, attribution)),
                _ => None,
            }
        })
        .collect()
}

#[test]
fn a_persons_call_gives_its_prompt_its_own_run_as_the_root() {
    let mut w = World::new(Policy::default());
    let (_, asked) = a_prompt_for_anas_codex(&mut w);
    assert_eq!(asked.root_run, run_id(&asked.message_id, "codex"));
}

#[test]
fn a_members_agent_relay_signs_the_root_and_the_next_prompt_keeps_it() {
    let mut w = World::new(Policy::default());
    let (ana, asked) = a_prompt_for_anas_codex(&mut w);
    let head = log_head(&w);
    w.peers[ana]
        .s
        .send_agent_text(
            "codex",
            "@claude run it",
            &m(&["claude"]),
            asked.hops,
            &asked.chain,
            &asked.root_run,
            w.now,
        )
        .unwrap();
    w.settle();
    let got = w.hsink.0.last().cloned().expect("the relay reached claude");
    assert_eq!(got.from, "codex");
    assert_eq!(got.root_run, asked.root_run, "the relay names the root");
    let records = logged_records(&w, head);
    let (_, calls) = records
        .iter()
        .find(|(from, _)| from == "codex")
        .expect("the relay is in the log");
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].root_run, asked.root_run);
    assert_eq!(
        (calls[0].caller.as_str(), calls[0].owner.as_str()),
        ("codex", "alex")
    );
}

#[test]
fn the_hosts_agent_relay_signs_the_root_it_carries() {
    let mut w = World::new(Policy::default());
    w.host_agent("claude");
    w.host_agent("codex");
    let head = log_head(&w);
    let mut sink = seq_peer::prompt::VecSink::default();
    w.host
        .agent_text(
            "claude",
            "@codex build",
            &m(&["codex"]),
            0,
            &m(&["alex"]),
            "root-1",
            &mut sink,
            w.now,
        )
        .unwrap();
    assert_eq!(sink.0.last().unwrap().root_run, "root-1");
    let records = logged_records(&w, head);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].1[0].root_run, "root-1");
}

/// With no root to carry a relay signs nothing rather than claim to be the root, and still runs.
#[test]
fn a_relay_with_no_root_carries_no_record_and_its_prompt_names_none() {
    let mut w = World::new(Policy::default());
    let (ana, asked) = a_prompt_for_anas_codex(&mut w);
    let head = log_head(&w);
    w.peers[ana]
        .s
        .send_agent_text(
            "codex",
            "@claude run it",
            &m(&["claude"]),
            asked.hops,
            &asked.chain,
            "",
            w.now,
        )
        .unwrap();
    w.settle();
    assert_eq!(w.hsink.0.last().expect("it still ran").root_run, "");
    let records = logged_records(&w, head);
    assert!(records.iter().all(|(_, calls)| calls.is_empty()));
}

/// A prompt held before this field existed still loads.
#[test]
fn a_prompt_saved_without_a_root_loads() {
    let mut w = World::new(Policy::default());
    let (_, asked) = a_prompt_for_anas_codex(&mut w);
    let mut old = serde_json::to_value(&asked).unwrap();
    old.as_object_mut().unwrap().remove("root_run");
    let back: seq_peer::PeerPrompt = serde_json::from_value(old).unwrap();
    assert_eq!(back.root_run, "");
}

/// An agent's call is never the root: a record with no root is refused, one with a root runs carrying it (443).
#[test]
fn an_agents_record_that_claims_to_be_the_root_is_refused() {
    let mut w = World::new(Policy::default());
    let (ana, _) = a_prompt_for_anas_codex(&mut w);
    let before = w.hsink.0.len();
    receipts(&mut w.peers[ana].s);
    let mut rootless = record("claude", "alex", "codex", "x2", "");
    rootless.root_run = String::new();
    let mut carried = record("claude", "alex", "codex", "x3", "");
    carried.root_run = "root-1".into();
    for (seq, bad) in [(2u64, rootless), (3, carried)] {
        w.peers[ana]
            .s
            .raw_control(call_bytes(2, seq, "codex", &["claude"], vec![bad]));
    }
    w.settle();
    let states = receipts(&mut w.peers[ana].s);
    assert_eq!(states.len(), 2, "{states:?}");
    assert_eq!(refused(&states[0]), Some(Refusal::BadAttribution));
    assert!(matches!(states[1], ReceiptState::Delivered), "{states:?}");
    assert_eq!(w.hsink.0.len(), before + 1);
    assert_eq!(w.hsink.0.last().unwrap().root_run, "root-1");
}
