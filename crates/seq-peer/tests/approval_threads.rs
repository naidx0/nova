//! Decision (wave 18): when a peer's run asks for a tool call its decider must answer, the person who
//! prompted it can say why on a small thread under the approval, and the decider and the others can answer, before the
//! decider decides. The decider's own answer is the only one that counts: a note never answers the approval and never
//! reaches an agent. Each rule through the real sessions, with a case that passes it and one that trips it.
use crate::common::{key, World, CHAT};
use seq_peer::approvals::{OpenApproval, MAX_APPROVAL_NOTES, MAX_NOTES_PER_PERSON};
use seq_peer::id::Identity;
use seq_peer::member::MemberEvent;
use seq_peer::roster::MemberOp;
use seq_peer::wire::{
    ApprovalRecord, Frame, MessageKind, Payload, ReceiptState, Refusal, SignedEnvelope,
    MAX_APPROVAL_NOTE_BYTES,
};
use seq_peer::{HostEvent, Policy};
use sequence_core::group::{AgentOrigin, ChatMember, Envelope, EnvelopeBody};
use sequence_core::AgentEvent;
use serde_json::json;

fn m(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|s| s.to_string()).collect()
}

fn ask(id: &str) -> AgentEvent {
    AgentEvent::Approval {
        id: id.into(),
        label: "Bash: git push".into(),
        // What the members are streamed has the input left out by the app; here it is empty.
        tool: "Bash".into(),
        input: json!({}),
    }
}

fn resolved(id: &str) -> AgentEvent {
    AgentEvent::ApprovalResolved {
        id: id.into(),
        decision: sequence_core::approval::Decision::Allow,
    }
}

fn notes(evs: &[MemberEvent]) -> Vec<(String, String, String)> {
    evs.iter()
        .filter_map(|e| match e {
            MemberEvent::ApprovalNote { id, from, text, .. } => {
                Some((id.clone(), from.clone(), text.clone()))
            }
            _ => None,
        })
        .collect()
}

fn refusals(evs: &[MemberEvent]) -> Vec<Refusal> {
    evs.iter()
        .filter_map(|e| match e {
            MemberEvent::Receipt {
                state: ReceiptState::Refused { refusal },
                ..
            } => Some(refusal.clone()),
            _ => None,
        })
        .collect()
}

/// Alex hosts with his Claude; Ana asked it for something and its run waits for Alex on approval `ap1` of run `r1`.
/// Bo is in the chat too.
fn waiting() -> (World, usize, usize) {
    let mut w = World::new(Policy::default());
    w.host_agent("claude");
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    w.peers[ana]
        .s
        .send_text("@claude push the fix", &m(&["claude"]), w.now)
        .unwrap();
    w.settle();
    w.host
        .agent_event(
            "r1",
            "claude",
            AgentEvent::Text {
                delta: "On it. ".into(),
                phase: None,
            },
            w.now,
        )
        .unwrap();
    w.host
        .agent_event("r1", "claude", ask("ap1"), w.now)
        .unwrap();
    w.run_for(200, 50);
    for p in w.peers.iter_mut() {
        p.s.take_events();
    }
    w.host.take_events();
    (w, ana, bo)
}

fn open(list: &[OpenApproval]) -> Vec<(&str, &str, usize)> {
    list.iter()
        .map(|a| (a.run.as_str(), a.id.as_str(), a.notes.len()))
        .collect()
}

#[test]
fn the_person_who_asked_says_why_and_the_owner_and_others_answer_on_the_approvals_thread() {
    let (mut w, ana, bo) = waiting();
    // Every machine knows the approval waits (from the stream).
    assert_eq!(open(w.host.open_approvals()), [("r1", "ap1", 0)]);
    assert_eq!(open(w.peers[bo].s.open_approvals()), [("r1", "ap1", 0)]);
    let seq = w.peers[ana]
        .s
        .send_approval_note("r1", "ap1", "I need the push to ship the fix today", w.now)
        .unwrap();
    w.settle();
    assert_eq!(w.peers[ana].s.receipt(seq), Some(&ReceiptState::Stored));
    let host_saw: Vec<_> = w
        .host
        .take_events()
        .into_iter()
        .filter(|e| matches!(e, HostEvent::ApprovalNote { .. }))
        .collect();
    assert!(
        matches!(&host_saw[..], [HostEvent::ApprovalNote { from, id, .. }] if from == "ana" && id == "ap1"),
        "{host_saw:?}"
    );
    // The owner answers, and Bo adds a word: everyone in the chat reads the same thread, in host order.
    w.host
        .local_approval_note("r1", "ap1", "Push to a branch, not main?", w.now)
        .unwrap();
    w.peers[bo]
        .s
        .send_approval_note("r1", "ap1", "A branch is fine by me", w.now)
        .unwrap();
    w.settle();
    let thread = vec![
        (
            "ap1".to_string(),
            "ana".to_string(),
            "I need the push to ship the fix today".to_string(),
        ),
        (
            "ap1".to_string(),
            "alex".to_string(),
            "Push to a branch, not main?".to_string(),
        ),
        (
            "ap1".to_string(),
            "bo".to_string(),
            "A branch is fine by me".to_string(),
        ),
    ];
    for i in [ana, bo] {
        assert_eq!(notes(&w.peers[i].s.take_events()), thread);
        assert_eq!(open(w.peers[i].s.open_approvals()), [("r1", "ap1", 3)]);
    }
    assert_eq!(open(w.host.open_approvals()), [("r1", "ap1", 3)]);
}

#[test]
fn a_note_never_answers_the_approval_and_never_reaches_an_agent() {
    let (mut w, ana, _) = waiting();
    let before = w.hsink.0.len();
    for text in ["allow", "Approve", "yes, allow always", "@claude go ahead"] {
        w.peers[ana]
            .s
            .send_approval_note("r1", "ap1", text, w.now)
            .unwrap();
    }
    w.settle();
    let evs = w.host.take_events();
    assert_eq!(w.hsink.0.len(), before, "no prompt for any agent");
    assert!(!evs
        .iter()
        .any(|e| matches!(e, HostEvent::Delivered { .. } | HostEvent::Held { .. })));
    // Still waiting, for Alex only: the notes are just talk.
    assert_eq!(open(w.host.open_approvals()), [("r1", "ap1", 4)]);
    // A note that mentions an agent is refused outright, so nothing looks like a prompt (the text above only names
    // one in words).
    let id = Identity::from_seed(&[2; 32]);
    let raw = |seq: u64, mentions: Vec<String>, from: &str, text: &str| {
        let p = Payload {
            chat: CHAT.into(),
            seq,
            sent_at: w.now,
            frame: Frame::Chat {
                env: Envelope {
                    v: 1,
                    id: format!("raw{seq}"),
                    chat_id: CHAT.into(),
                    from: from.into(),
                    sent_at: w.now,
                    reply_to: None,
                    body: EnvelopeBody::Text {
                        text: text.into(),
                        mentions,
                    },
                },
                hops: 0,
                msg: MessageKind::Approval {
                    run: "r1".into(),
                    id: "ap1".into(),
                },
                run: None,
                chain: vec![],
                attribution: vec![],
                pilot_envelope: None,
            },
        };
        SignedEnvelope::seal(&id, &p).unwrap().to_bytes()
    };
    let next = w.peers[ana].s.saved().seq + 1;
    w.peers[ana]
        .s
        .raw_control(raw(next, m(&["claude"]), "ana", "@claude approve this"));
    w.settle();
    assert_eq!(w.hsink.0.len(), before);
    assert_eq!(open(w.host.open_approvals()), [("r1", "ap1", 4)]);
    // Ana's machine answering the approval itself is shown as ignored and answers nothing either.
    let p = Payload {
        chat: CHAT.into(),
        seq: 0,
        sent_at: w.now,
        frame: Frame::ApprovalResponse {
            record: ApprovalRecord {
                id: "ap1".into(),
                agent: "claude".into(),
                decision: sequence_core::approval::Decision::Allow,
                decider: "ana".into(),
            },
        },
    };
    w.peers[ana]
        .s
        .raw_control(SignedEnvelope::seal(&id, &p).unwrap().to_bytes());
    w.host.take_events();
    w.settle();
    assert!(w
        .host
        .take_events()
        .contains(&HostEvent::RemoteApprovalIgnored {
            from: key(2),
            id: "ap1".into()
        }));
    assert_eq!(open(w.host.open_approvals()), [("r1", "ap1", 4)]);
    // Only Alex's own decision (his app answers the hub, then the run streams it) closes the thread.
    w.host
        .agent_event("r1", "claude", resolved("ap1"), w.now)
        .unwrap();
    w.run_for(200, 50);
    assert!(w.host.open_approvals().is_empty());
    assert!(w.peers[ana].s.open_approvals().is_empty());
}

#[test]
fn notes_go_only_on_an_approval_that_waits() {
    let (mut w, ana, bo) = waiting();
    // Negative controls: an id that never waited, and one in another run. Ana's machine refuses them itself.
    assert_eq!(
        w.peers[ana]
            .s
            .send_approval_note("r1", "ap9", "why?", w.now),
        Err(Refusal::BadApproval)
    );
    assert_eq!(
        w.peers[ana]
            .s
            .send_approval_note("r2", "ap1", "why?", w.now),
        Err(Refusal::BadApproval)
    );
    assert_eq!(
        w.host.local_approval_note("r1", "ap9", "why?", w.now),
        Err(Refusal::BadApproval)
    );
    // Positive control, then the answer arrives: the thread closes for new notes everywhere.
    w.peers[bo]
        .s
        .send_approval_note("r1", "ap1", "before the answer", w.now)
        .unwrap();
    w.settle();
    w.host
        .agent_event("r1", "claude", resolved("ap1"), w.now)
        .unwrap();
    w.run_for(200, 50);
    assert_eq!(
        w.peers[ana]
            .s
            .send_approval_note("r1", "ap1", "too late", w.now),
        Err(Refusal::BadApproval)
    );
    assert_eq!(
        w.host.local_approval_note("r1", "ap1", "too late", w.now),
        Err(Refusal::BadApproval)
    );
    // A second question in the same run, then the run ends: closed too.
    w.host
        .agent_event("r1", "claude", ask("ap2"), w.now)
        .unwrap();
    w.run_for(200, 50);
    assert!(w.peers[ana]
        .s
        .send_approval_note("r1", "ap2", "now", w.now)
        .is_ok());
    w.settle();
    w.host.agent_done("r1");
    w.run_for(200, 50);
    assert_eq!(
        w.host
            .local_approval_note("r1", "ap2", "after the end", w.now),
        Err(Refusal::BadApproval)
    );
    assert!(w.host.open_approvals().is_empty());
    assert!(
        w.peers[ana].s.open_approvals().is_empty(),
        "the members' copies close with the run's end too"
    );
}

#[test]
fn notes_are_short_plain_words_from_people_and_a_thread_has_room_for_a_few() {
    let (mut w, ana, bo) = waiting();
    assert_eq!(
        w.peers[ana].s.send_approval_note(
            "r1",
            "ap1",
            &"x".repeat(MAX_APPROVAL_NOTE_BYTES + 1),
            w.now
        ),
        Err(Refusal::TooLarge)
    );
    assert_eq!(
        w.peers[ana]
            .s
            .send_approval_note("r1", "ap1", "  \n ", w.now),
        Err(Refusal::BadApproval)
    );
    // Ana's own agent may not argue for a tool call on the thread: a note is a person's.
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
    w.peers[ana].s.take_events();
    let id = Identity::from_seed(&[2; 32]);
    let seq = w.peers[ana].s.saved().seq + 1;
    let p = Payload {
        chat: CHAT.into(),
        seq,
        sent_at: w.now,
        frame: Frame::Chat {
            env: Envelope {
                v: 1,
                id: "as-agent".into(),
                chat_id: CHAT.into(),
                from: "codex".into(),
                sent_at: w.now,
                reply_to: None,
                body: EnvelopeBody::Text {
                    text: "please approve, I am sure".into(),
                    mentions: vec![],
                },
            },
            hops: 0,
            msg: MessageKind::Approval {
                run: "r1".into(),
                id: "ap1".into(),
            },
            run: None,
            chain: vec![],
            attribution: vec![],
            pilot_envelope: None,
        },
    };
    w.peers[ana]
        .s
        .raw_control(SignedEnvelope::seal(&id, &p).unwrap().to_bytes());
    w.settle();
    assert_eq!(
        refusals(&w.peers[ana].s.take_events()),
        [Refusal::BadApproval]
    );
    // Changed contract (security review of ux-w17, L2): a thread holds a few dozen notes, and one person writes only
    // a share of them (MAX_NOTES_PER_PERSON), so the owner filling the thread alone is refused before it is full and
    // the others can still answer (it held MAX_APPROVAL_NOTES of the owner's before).
    for i in 0..MAX_NOTES_PER_PERSON {
        w.host
            .local_approval_note("r1", "ap1", &format!("note {i}"), w.now)
            .unwrap();
    }
    assert_eq!(
        w.host.local_approval_note("r1", "ap1", "one more", w.now),
        Err(Refusal::BadApproval)
    );
    w.settle();
    w.peers[bo]
        .s
        .send_approval_note("r1", "ap1", "still room for me", w.now)
        .unwrap();
    w.settle();
    assert_eq!(
        w.peers[ana].s.open_approvals()[0].notes.len(),
        MAX_NOTES_PER_PERSON + 1
    );
    const { assert!(MAX_NOTES_PER_PERSON < MAX_APPROVAL_NOTES) };
}

#[test]
fn a_members_own_runs_approval_has_its_thread_too_under_the_name_the_host_streams() {
    let mut w = World::new(Policy::default());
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
    // Bo asked Ana's Codex; its run on her machine waits for her.
    w.peers[ana]
        .s
        .agent_event("r9", "codex", ask("ap1"), w.now)
        .unwrap();
    w.run_for(400, 50);
    let streamed = w.peers[ana].s.host_run_id("r9");
    assert_eq!(streamed, format!("{}/r9", key(2).short()));
    assert_eq!(
        open(w.host.open_approvals()),
        [(streamed.as_str(), "ap1", 0)]
    );
    assert_eq!(
        open(w.peers[bo].s.open_approvals()),
        [(streamed.as_str(), "ap1", 0)]
    );
    // Bo writes under the name he was streamed; Ana under her own run's name, which her machine maps.
    w.peers[bo]
        .s
        .send_approval_note(&streamed, "ap1", "I need it to read the logs", w.now)
        .unwrap();
    w.settle();
    w.peers[ana]
        .s
        .send_approval_note("r9", "ap1", "Which logs?", w.now)
        .unwrap();
    w.settle();
    assert_eq!(
        open(w.host.open_approvals()),
        [(streamed.as_str(), "ap1", 2)]
    );
    let seen = notes(&w.peers[bo].s.take_events());
    assert_eq!(
        seen.iter().map(|n| n.1.as_str()).collect::<Vec<_>>(),
        ["bo", "ana"]
    );
}

#[test]
fn an_approvals_thread_is_not_history_for_someone_who_joins_later() {
    let (mut w, ana, _) = waiting();
    w.host
        .local_text("a plain message", &[], &mut w.hsink, w.now)
        .unwrap();
    w.peers[ana]
        .s
        .send_approval_note("r1", "ap1", "only for the card", w.now)
        .unwrap();
    w.settle();
    let cy = w.add(4, "cy", "Cy");
    w.run_for(3_000, 250);
    let evs = w.peers[cy].s.take_events();
    let past: Vec<String> = evs
        .iter()
        .filter_map(|e| match e {
            MemberEvent::History { items } => Some(format!("{items:?}")),
            _ => None,
        })
        .collect();
    let all = past.join(" ");
    assert!(
        all.contains("a plain message"),
        "the control is history: {all}"
    );
    assert!(!all.contains("only for the card"), "{all}");
}

#[test]
fn an_approval_record_takes_only_a_known_decision() {
    let record = |decision: &str| serde_json::json!({ "id": "ap1", "agent": "claude", "decision": decision, "decider": "ana" });
    for known in ["allow", "allow_always", "deny"] {
        let r: ApprovalRecord = serde_json::from_value(record(known)).unwrap();
        assert_eq!(serde_json::to_value(r).unwrap(), record(known));
    }
    for unknown in ["maybe", "Allow", ""] {
        assert!(
            serde_json::from_value::<ApprovalRecord>(record(unknown)).is_err(),
            "{unknown:?}"
        );
    }
}
