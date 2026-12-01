//! The owner's decisions of Oct 22 2026, each through the real sessions on simulated machines, with a case that
//! trips every rule and one that passes it.
use crate::common::{key, World, CHAT, T0};
use seq_peer::history::Past;
use seq_peer::id::Identity;
use seq_peer::member::{MemberEvent, MemberSession};
use seq_peer::prompt::VecSink;
use seq_peer::roster::{Access, Denied, MemberOp, Role};
use seq_peer::team::{TeamDefaults, TeamLog, TeamOp, TeamRole};
use seq_peer::transport::Faults;
use seq_peer::wire::{Frame, MessageKind, Payload, ReceiptState, Refusal, SignedEnvelope};
use seq_peer::{
    ChatSpec, Consent, ConsentError, HostEvent, HostSession, OpenError, Policy, RunSettings,
};
use sequence_core::approval::Mode;
use sequence_core::group::{AgentOrigin, ChatMember, Envelope, EnvelopeBody};
use serde_json::{json, Value};

fn m(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|s| s.to_string()).collect()
}

fn agent(id: &str, origin: AgentOrigin) -> MemberOp {
    MemberOp::AddAgent {
        member: ChatMember::agent(id, id, "codex", origin),
        attribution: None,
    }
}

fn local_of(owner: &str) -> AgentOrigin {
    AgentOrigin::LocalOf {
        owner: owner.into(),
    }
}

/// A chat frame by `seed` as JSON, so a test can add fields this version does not send.
fn chat_json(seq: u64, from: &str, text: &str, mentions: &[&str], msg: MessageKind) -> Value {
    let p = Payload {
        chat: CHAT.into(),
        seq,
        sent_at: T0,
        frame: Frame::Chat {
            env: Envelope {
                v: 1,
                id: format!("raw{seq}"),
                chat_id: CHAT.into(),
                from: from.into(),
                sent_at: T0,
                reply_to: None,
                body: EnvelopeBody::Text {
                    text: text.into(),
                    mentions: m(mentions),
                },
            },
            hops: 0,
            msg,
            run: None,
            chain: vec![],
            attribution: vec![],
        },
    };
    serde_json::to_value(p).unwrap()
}

fn signed(seed: u8, v: &Value) -> Vec<u8> {
    let id = Identity::from_seed(&[seed; 32]);
    SignedEnvelope::sign_body(&id, serde_json::to_string(v).unwrap())
        .unwrap()
        .to_bytes()
}

fn receipts(evs: &[MemberEvent]) -> Vec<(u64, ReceiptState)> {
    evs.iter()
        .filter_map(|e| match e {
            MemberEvent::Receipt { of, state } => Some((*of, state.clone())),
            _ => None,
        })
        .collect()
}

fn owner_settings() -> RunSettings {
    RunSettings {
        mode: Mode::Auto,
        model: Some("claude-opus-4-7".into()),
        effort: Some("high".into()),
    }
}

fn ana_codex() -> MemberOp {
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
    }
}

// Decision 1: prompts on the owner's plan are allowed for invited members, behind an explicit risk notice.

#[test]
fn a_machine_hosts_a_chat_only_after_its_person_acknowledged_the_risk_notice() {
    let alex = Identity::from_seed(&[1; 32]);
    let spec = || ChatSpec::new(CHAT, "Editor", "alex", "Alex");
    // Another machine's acknowledgement does not count for this one.
    let ana_said_yes = Consent::acknowledge(&Identity::from_seed(&[2; 32]), T0);
    assert_eq!(
        HostSession::open(alex.clone(), &ana_said_yes, spec(), Policy::default(), T0).err(),
        Some(OpenError::Consent(ConsentError::OtherMachine))
    );
    let mut forged = Consent::acknowledge(&alex, T0);
    forged.at += 1;
    assert_eq!(
        HostSession::open(alex.clone(), &forged, spec(), Policy::default(), T0).err(),
        Some(OpenError::Consent(ConsentError::BadSignature))
    );
    // Positive control: his own acknowledgement opens the chat.
    let mine = Consent::acknowledge(&alex, T0);
    assert!(HostSession::open(alex, &mine, spec(), Policy::default(), T0).is_ok());
}

#[test]
fn an_invited_members_prompt_runs_at_once_on_the_owners_plan_by_default() {
    let mut w = World::new(Policy::default());
    w.host_agent("claude");
    let ana = w.add(2, "ana", "Ana");
    let seq = w.peers[ana]
        .s
        .send_text("@claude run the tests", &m(&["claude"]), w.now)
        .unwrap();
    w.settle();
    assert_eq!(w.peers[ana].s.receipt(seq), Some(&ReceiptState::Delivered));
    assert_eq!(w.hsink.0.len(), 1);
    let p = &w.hsink.0[0];
    assert_eq!(
        (p.agent.as_str(), p.from.as_str(), p.billed_to.as_str()),
        ("claude", "ana", "alex")
    );
    assert!(!p.own && p.text.starts_with("<peer-message "));
    assert!(w.host.held().is_empty());
    // Negative control: an owner who chose hold still starts each run.
    let mut w = World::new(Policy::hold_prompts());
    w.host_agent("claude");
    let ana = w.add(2, "ana", "Ana");
    w.peers[ana]
        .s
        .send_text("@claude run the tests", &m(&["claude"]), w.now)
        .unwrap();
    w.settle();
    assert!(w.hsink.0.is_empty());
    assert_eq!(w.host.held().len(), 1);
}

#[test]
fn connecting_an_agent_needs_the_acknowledgement_on_that_machine() {
    let mut w = World::new(Policy::default());
    w.invite("for-ana");
    let ana = w.join(2, "ana", "Ana", Some("for-ana"), Policy::default());
    w.peers[ana].s.clear_consent();
    assert!(!w.peers[ana].s.consented());
    assert_eq!(
        w.peers[ana].s.send_op(ana_codex(), w.now),
        Err(Refusal::NoConsent)
    );
    assert_eq!(w.peers[ana].s.outbox_len(), 0, "nothing left this machine");
    // Someone else's acknowledgement is refused; her own lets the agent in.
    let bo_said_yes = Consent::acknowledge(&Identity::from_seed(&[3; 32]), w.now);
    assert_eq!(
        w.peers[ana].s.set_consent(bo_said_yes),
        Err(ConsentError::OtherMachine)
    );
    let hers = Consent::acknowledge(&Identity::from_seed(&[2; 32]), w.now);
    w.peers[ana].s.set_consent(hers).unwrap();
    let seq = w.peers[ana].s.send_op(ana_codex(), w.now).unwrap();
    w.settle();
    assert_eq!(w.peers[ana].s.receipt(seq), Some(&ReceiptState::Stored));
    assert!(w.host.roster().agent("codex").is_some());
}

#[test]
fn without_the_acknowledgement_others_prompts_for_my_agent_wait_for_me() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    w.peers[ana].s.send_op(ana_codex(), w.now).unwrap();
    w.settle();
    // With it (and the default allow), Alex's prompt runs on Ana's machine at once, on her plan.
    w.host
        .local_text("@codex review", &m(&["codex"]), &mut w.hsink, w.now)
        .unwrap();
    w.settle();
    assert_eq!(w.peers[ana].sink.0.len(), 1);
    assert_eq!(w.peers[ana].sink.0[0].billed_to, "ana");
    // She withdraws it: the next prompt waits for her.
    w.peers[ana].s.clear_consent();
    w.host
        .local_text("@codex again", &m(&["codex"]), &mut w.hsink, w.now)
        .unwrap();
    w.settle();
    assert_eq!(w.peers[ana].sink.0.len(), 1, "nothing new ran");
    assert_eq!(w.peers[ana].s.held().len(), 1);
    // Her own message to her own agent still runs: it is her plan and her request.
    w.peers[ana]
        .s
        .send_text("@codex mine", &m(&["codex"]), w.now)
        .unwrap();
    w.settle();
    assert_eq!(w.peers[ana].sink.0.len(), 2);
    assert!(w.peers[ana].sink.0[1].own);
    assert!(w.hsink.0.is_empty(), "nothing ever ran on Alex's machine");
}

#[test]
fn a_member_session_refuses_an_acknowledgement_that_does_not_verify() {
    let id = Identity::from_seed(&[2; 32]);
    let mut s = MemberSession::new(
        id.clone(),
        "ana",
        "Ana",
        CHAT,
        key(1),
        None,
        Policy::default(),
    );
    let mut c = Consent::acknowledge(&id, T0);
    c.sig = "00".repeat(64);
    assert_eq!(s.set_consent(c), Err(ConsentError::BadSignature));
    assert!(!s.consented());
    s.set_consent(Consent::acknowledge(&id, T0)).unwrap();
    assert!(s.consented());
}

// Decision 2: permission mode, model and effort are the host's for its agents; members cannot override them.

#[test]
fn a_members_prompt_runs_with_the_owners_mode_model_and_effort_and_cannot_choose_its_own() {
    let mut w = World::new(Policy::default());
    w.host_agent("claude");
    w.host
        .set_agent_settings("claude", owner_settings())
        .unwrap();
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    w.peers[ana].s.take_events();
    // The settings field itself: refused, nothing is logged and nothing runs.
    let head = w.host.head();
    let mut v = chat_json(1, "ana", "@claude deploy", &["claude"], MessageKind::Prompt);
    v["frame"]["run"] = json!({ "mode": "skip", "model": "cheap-model", "effort": "max" });
    w.peers[ana].s.raw_control(signed(2, &v));
    w.settle();
    assert_eq!(
        receipts(&w.peers[ana].s.take_events()),
        vec![(
            1,
            ReceiptState::Refused {
                refusal: Refusal::HostSettings
            }
        )]
    );
    assert_eq!(w.host.head(), head);
    assert!(w.hsink.0.is_empty());
    // Owner decision Oct 23 2026 (wave 18) changed where the mode comes from: a person's prompt runs with the mode the
    // owner set for that person (`Access::mode`, `ask` when none), the model and effort still the owner's for the agent.
    // This test said the mode was the agent's; the owner now sets Ana's to the agent's mode, so the run is the same and
    // what it proves (the member chooses none of the three) is unchanged. `peer_modes.rs` tests the per-person modes.
    w.host
        .local_op(
            MemberOp::SetAccess {
                member_id: "ana".into(),
                access: Access {
                    history: true,
                    mode: Some(owner_settings().mode),
                },
            },
            w.now,
        )
        .unwrap();
    w.settle();
    // The same wish spelled as stray fields anywhere in the frame: ignored, the run uses the owner's settings.
    let mut v = chat_json(2, "ana", "@claude deploy", &["claude"], MessageKind::Prompt);
    for (k, val) in [
        ("mode", "skip"),
        ("permission_mode", "bypassPermissions"),
        ("model", "cheap-model"),
        ("effort", "max"),
    ] {
        v["frame"][k] = json!(val);
        v["frame"]["env"][k] = json!(val);
        v[k] = json!(val);
    }
    w.peers[ana].s.raw_control(signed(2, &v));
    w.settle();
    assert_eq!(w.hsink.0.len(), 1);
    assert_eq!(w.hsink.0[0].settings, owner_settings());
    assert_eq!(w.hsink.0[0].from, "ana");
    // The owner changes them: the next run uses the new ones.
    let stricter = RunSettings {
        mode: Mode::Ask,
        model: Some("claude-opus-4-7".into()),
        effort: Some("low".into()),
    };
    w.host
        .set_agent_settings("claude", stricter.clone())
        .unwrap();
    w.peers[bo]
        .s
        .send_text("@claude again", &m(&["claude"]), w.now)
        .unwrap();
    w.settle();
    assert_eq!(w.hsink.0[1].settings, stricter);
    // Before the owner sets anything: the strictest mode, and the app's own model and effort.
    w.host_agent("helper");
    w.peers[bo]
        .s
        .send_text("@helper hi", &m(&["helper"]), w.now)
        .unwrap();
    w.settle();
    assert_eq!(w.hsink.0[2].settings, RunSettings::default());
    assert_eq!(RunSettings::default().mode, Mode::Ask);
    // Settings exist only for agents that run on this machine.
    assert_eq!(
        w.host.set_agent_settings("zed", owner_settings()),
        Err(Refusal::BadSender)
    );
}

// Decision 3: plain talk, agent prompts and side threads.

#[test]
fn a_channel_message_never_reaches_an_agent_on_any_machine() {
    let mut w = World::new(Policy::default());
    w.host_agent("claude");
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    w.peers[bo]
        .s
        .send_op(agent("gemini", local_of("bo")), w.now)
        .unwrap();
    w.settle();
    for p in w.peers.iter_mut() {
        p.s.take_events();
    }
    w.host.take_events();
    let s1 = w.peers[ana]
        .s
        .send_channel(
            "@claude and @gemini are both slow today",
            &m(&["claude", "gemini"]),
            w.now,
        )
        .unwrap();
    w.host
        .local_channel(
            "agreed, @claude is slow",
            &m(&["claude"]),
            &mut w.hsink,
            w.now,
        )
        .unwrap();
    w.settle();
    assert!(w.hsink.0.is_empty(), "no run on the host");
    assert!(
        w.peers.iter().all(|p| p.sink.0.is_empty()),
        "no run anywhere"
    );
    assert!(w.host.held().is_empty() && w.peers.iter().all(|p| p.s.held().is_empty()));
    assert_eq!(w.peers[ana].s.receipt(s1), Some(&ReceiptState::Stored));
    let channel: Vec<(String, MessageKind)> = w.peers[bo]
        .s
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            MemberEvent::Message { from, kind, .. } => Some((from, kind)),
            _ => None,
        })
        .collect();
    // In host order: Alex's line is logged at once, Ana's when her frame arrives.
    assert_eq!(
        channel,
        vec![
            ("alex".to_string(), MessageKind::Channel),
            ("ana".to_string(), MessageKind::Channel)
        ]
    );
    assert!(w.host.take_events().iter().any(|e| matches!(
        e,
        HostEvent::Message { from, kind: MessageKind::Channel, .. } if from == "ana"
    )));
    // Positive control: the same words as an agent prompt run both agents, each on its own payer's machine.
    w.peers[ana]
        .s
        .send_prompt("@claude and @gemini look", &m(&["claude", "gemini"]), w.now)
        .unwrap();
    w.settle();
    assert_eq!(w.hsink.0.len(), 1);
    assert_eq!(w.peers[bo].sink.0.len(), 1);
}

#[test]
fn an_agent_prompt_must_name_an_agent_of_the_chat() {
    let mut w = World::new(Policy::default());
    w.host_agent("claude");
    let ana = w.add(2, "ana", "Ana");
    w.add(3, "bo", "Bo");
    assert_eq!(
        w.peers[ana].s.send_prompt("hello", &m(&["bo"]), w.now),
        Err(Refusal::NoAgent),
        "refused before it leaves the machine"
    );
    w.peers[ana].s.take_events();
    let head = w.host.head();
    let v = chat_json(1, "ana", "@bo hello", &["bo"], MessageKind::Prompt);
    w.peers[ana].s.raw_control(signed(2, &v));
    w.settle();
    assert_eq!(
        receipts(&w.peers[ana].s.take_events()),
        vec![(
            1,
            ReceiptState::Refused {
                refusal: Refusal::NoAgent
            }
        )]
    );
    assert_eq!(w.host.head(), head);
    let v = chat_json(2, "ana", "@claude hello", &["claude"], MessageKind::Prompt);
    w.peers[ana].s.raw_control(signed(2, &v));
    w.settle();
    assert_eq!(
        receipts(&w.peers[ana].s.take_events()),
        vec![(2, ReceiptState::Delivered)]
    );
}

#[test]
fn a_side_thread_reaches_only_its_people_inside_the_chat_and_no_agent() {
    let mut w = World::new(Policy::default());
    w.host_agent("claude");
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    let cy = w.add(4, "cy", "Cy");
    for p in w.peers.iter_mut() {
        p.s.take_events();
    }
    w.host.take_events();
    let s = w.peers[ana]
        .s
        .send_thread("@claude psst, lunch at noon?", &m(&["bo"]), w.now)
        .unwrap();
    w.settle();
    assert_eq!(w.peers[ana].s.receipt(s), Some(&ReceiptState::Stored));
    assert!(w.hsink.0.is_empty(), "a thread never prompts an agent");
    let thread = |evs: &[MemberEvent]| -> Vec<(String, Vec<String>, String)> {
        evs.iter()
            .filter_map(|e| match e {
                MemberEvent::Thread {
                    from, with, text, ..
                } => Some((from.clone(), with.clone(), text.clone())),
                _ => None,
            })
            .collect()
    };
    let lunch = (
        "ana".to_string(),
        m(&["bo"]),
        "@claude psst, lunch at noon?".to_string(),
    );
    assert_eq!(thread(&w.peers[bo].s.take_events()), vec![lunch.clone()]);
    assert_eq!(thread(&w.peers[ana].s.take_events()), vec![lunch]);
    let cy_saw = w.peers[cy].s.take_events();
    assert!(thread(&cy_saw).is_empty());
    assert!(
        !cy_saw
            .iter()
            .any(|e| matches!(e, MemberEvent::Dropped { .. })),
        "her machine got a skip, not the entry: {cy_saw:?}"
    );
    assert!(
        !format!("{cy_saw:?}").contains("lunch"),
        "Cy sees nothing of it: {cy_saw:?}"
    );
    assert_eq!(
        w.peers[cy].s.upto(),
        w.host.head(),
        "Cy's log stays whole: the entry is a skip for her"
    );
    assert!(!w
        .host
        .take_events()
        .iter()
        .any(|e| matches!(e, HostEvent::Thread { .. })));
    // The chat goes on in order for Cy, across a reconnect too.
    w.host
        .local_text("standup in 5", &[], &mut w.hsink, w.now)
        .unwrap();
    w.reconnect(cy);
    let after: Vec<String> = w.peers[cy]
        .s
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            MemberEvent::Message { text, .. } => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(after, ["standup in 5"]);
    // The owner opens a thread with Ana: only she gets it.
    w.host
        .local_thread("can you review?", &m(&["ana"]), &mut w.hsink, w.now)
        .unwrap();
    w.settle();
    assert_eq!(thread(&w.peers[ana].s.take_events()).len(), 1);
    assert!(thread(&w.peers[bo].s.take_events()).is_empty());
    // Threads with nobody, oneself, too many people, an agent or a stranger are refused.
    assert_eq!(
        w.peers[ana].s.send_thread("x", &[], w.now),
        Err(Refusal::BadThread)
    );
    assert_eq!(
        w.peers[ana].s.send_thread("x", &m(&["ana"]), w.now),
        Err(Refusal::BadThread)
    );
    let crowd: Vec<String> = (0..8).map(|i| format!("p{i}")).collect();
    assert_eq!(
        w.peers[ana].s.send_thread("x", &crowd, w.now),
        Err(Refusal::BadThread)
    );
    let to_agent = w.peers[ana]
        .s
        .send_thread("x", &m(&["claude"]), w.now)
        .unwrap();
    let to_nobody = w.peers[ana]
        .s
        .send_thread("x", &m(&["zed"]), w.now)
        .unwrap();
    w.settle();
    for seq in [to_agent, to_nobody] {
        assert_eq!(
            w.peers[ana].s.receipt(seq),
            Some(&ReceiptState::Refused {
                refusal: Refusal::BadThread
            })
        );
    }
    assert_eq!(
        w.host
            .local_thread("x", &m(&["claude"]), &mut w.hsink, w.now),
        Err(Refusal::BadThread)
    );
}

#[test]
fn a_members_machine_refuses_a_side_thread_for_others_even_from_its_host() {
    let mut w = World::new(Policy::default());
    w.add(2, "ana", "Ana");
    w.add(3, "bo", "Bo");
    let cy = w.add(4, "cy", "Cy");
    w.peers[cy].s.take_events();
    // A host that forwards Ana's thread with Bo to Cy (a bug or a bad host): Cy's machine shows nothing of it.
    let v = chat_json(
        1,
        "ana",
        "secret plan",
        &[],
        MessageKind::Thread { with: m(&["bo"]) },
    );
    let ana_entry: SignedEnvelope = serde_json::from_slice(&signed(2, &v)).unwrap();
    let log = Payload {
        chat: CHAT.into(),
        seq: 0,
        sent_at: T0,
        frame: Frame::Log {
            host_seq: w.peers[cy].s.upto() + 1,
            entry: Box::new(ana_entry),
        },
    };
    let bytes = SignedEnvelope::seal(&Identity::from_seed(&[1; 32]), &log)
        .unwrap()
        .to_bytes();
    let mut sink = VecSink::default();
    w.peers[cy].s.handle(key(1), &bytes, &mut sink, w.now);
    let ev = w.peers[cy].s.take_events();
    assert!(!format!("{ev:?}").contains("secret plan"), "{ev:?}");
    assert!(ev.iter().any(
        |e| matches!(e, MemberEvent::Dropped { why } if why.contains("side thread for others"))
    ));
    assert!(sink.0.is_empty());
}

// Decision 4: a member's own agent bills that member; everything else they prompt bills the host.

#[test]
fn who_pays_is_the_machine_that_runs_the_agent_on_every_copy_of_the_roster() {
    let mut w = World::new(Policy::default());
    w.host_agent("claude");
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    w.peers[bo]
        .s
        .send_op(agent("gemini", local_of("bo")), w.now)
        .unwrap();
    w.peers[ana]
        .s
        .send_op(
            agent("ana-helper", AgentOrigin::AddedBy { by: "ana".into() }),
            w.now,
        )
        .unwrap();
    w.settle();
    // An agent that Ana's agent adds still bills Ana (it is signed by her machine).
    w.peers[ana]
        .s
        .send_op(
            agent(
                "sub",
                AgentOrigin::AddedBy {
                    by: "ana-helper".into(),
                },
            ),
            w.now,
        )
        .unwrap();
    w.settle();
    let bos = RunSettings {
        mode: Mode::Skip,
        model: Some("gemini-3-pro".into()),
        effort: None,
    };
    w.peers[bo]
        .s
        .set_agent_settings("gemini", bos.clone())
        .unwrap();
    assert_eq!(
        w.peers[ana].s.set_agent_settings("gemini", bos.clone()),
        Err(Refusal::BadSender),
        "nobody sets settings for an agent on another machine"
    );
    for (a, payer) in [
        ("claude", "alex"),
        ("gemini", "bo"),
        ("ana-helper", "ana"),
        ("sub", "ana"),
    ] {
        let copies = [
            w.host.roster().billing(a),
            w.peers[ana].s.roster().unwrap().billing(a),
            w.peers[bo].s.roster().unwrap().billing(a),
        ];
        for c in copies {
            assert_eq!(c.person(), Some(payer), "{a}");
        }
    }
    // Owner decision Oct 23 2026 (wave 18): Ana's prompt on Bo's machine runs with the stricter of the mode the chat
    // owner set for her and Bo's own mode for his agent. This test asserted Bo's settings alone; Alex now gives Ana Skip,
    // so the stricter of the two is Bo's own Skip and the run is what it was (`peer_modes.rs` tests the capping).
    w.host
        .local_op(
            MemberOp::SetAccess {
                member_id: "ana".into(),
                access: Access {
                    history: true,
                    mode: Some(Mode::Skip),
                },
            },
            w.now,
        )
        .unwrap();
    w.settle();
    // Ana prompts Alex's agent and Bo's agent: each runs only on its payer's machine, with its payer's settings.
    w.peers[ana]
        .s
        .send_prompt("@claude @gemini go", &m(&["claude", "gemini"]), w.now)
        .unwrap();
    w.settle();
    assert_eq!(w.hsink.0.len(), 1);
    assert_eq!(
        (w.hsink.0[0].agent.as_str(), w.hsink.0[0].billed_to.as_str()),
        ("claude", "alex")
    );
    assert_eq!(w.peers[bo].sink.0.len(), 1);
    let g = &w.peers[bo].sink.0[0];
    assert_eq!(
        (g.agent.as_str(), g.billed_to.as_str(), g.from.as_str()),
        ("gemini", "bo", "ana")
    );
    assert_eq!(g.settings, bos);
    assert!(w.peers[ana].sink.0.is_empty(), "nothing runs on Ana's plan");
    // Bo prompts Ana's agents: they run on Ana's machine, on her plan.
    w.peers[bo]
        .s
        .send_prompt("@ana-helper @sub help", &m(&["ana-helper", "sub"]), w.now)
        .unwrap();
    w.settle();
    let mine: Vec<(&str, &str)> = w.peers[ana]
        .sink
        .0
        .iter()
        .map(|p| (p.agent.as_str(), p.billed_to.as_str()))
        .collect();
    assert_eq!(mine, [("ana-helper", "ana"), ("sub", "ana")]);
    assert_eq!(w.hsink.0.len(), 1, "nothing new on Alex's plan");
    // Nobody can move cost: an agent "local of" Ana, added by Bo, is refused across the wire.
    let bad = w.peers[bo]
        .s
        .send_op(agent("x", local_of("ana")), w.now)
        .unwrap();
    w.settle();
    assert_eq!(
        w.peers[bo].s.receipt(bad),
        Some(&ReceiptState::Refused {
            refusal: Refusal::Denied {
                denied: Denied::WrongPayer
            }
        })
    );
}

#[test]
fn joining_the_network_never_lets_anyone_use_someone_elses_plan() {
    let mut w = World::new(Policy::default());
    w.host_agent("claude");
    let ana = w.add(2, "ana", "Ana");
    // A stranger who knows the room and the host's key: held as a join request; its prompt is dropped.
    let eve = w.join(7, "eve", "Eve", None, Policy::default());
    let v = chat_json(1, "eve", "@claude spend", &["claude"], MessageKind::Prompt);
    w.peers[eve].s.raw_control(signed(7, &v));
    // A stranger claiming to be Ana.
    let v = chat_json(2, "ana", "@claude spend", &["claude"], MessageKind::Prompt);
    w.peers[eve].s.raw_control(signed(7, &v));
    w.settle();
    assert!(w.hsink.0.is_empty());
    assert!(w.host.roster().person("eve").is_none());
    // A removed member is shut out.
    let bo = w.add(3, "bo", "Bo");
    w.host
        .local_op(
            MemberOp::Remove {
                member_id: "bo".into(),
            },
            w.now,
        )
        .unwrap();
    w.settle();
    let v = chat_json(9, "bo", "@claude spend", &["claude"], MessageKind::Prompt);
    w.peers[bo].s.raw_control(signed(3, &v));
    w.settle();
    assert!(w.hsink.0.is_empty());
    // Membership of one chat does not carry to another chat on the same host machine.
    let alex = Identity::from_seed(&[1; 32]);
    let mut other = HostSession::open(
        alex.clone(),
        &Consent::acknowledge(&alex, T0),
        ChatSpec::new("c2", "Other", "alex", "Alex"),
        Policy::default(),
        T0,
    )
    .unwrap();
    other
        .local_op(
            agent("claude", AgentOrigin::AddedBy { by: "alex".into() }),
            T0,
        )
        .unwrap();
    let mut sink = VecSink::default();
    let mut for_c2 = chat_json(1, "ana", "@claude spend", &["claude"], MessageKind::Prompt);
    for_c2["chat"] = json!("c2");
    for_c2["frame"]["env"]["chat_id"] = json!("c2");
    other.handle(key(2), &signed(2, &for_c2), &mut sink, T0);
    let for_c1 = chat_json(1, "ana", "@claude spend", &["claude"], MessageKind::Prompt);
    other.handle(key(2), &signed(2, &for_c1), &mut sink, T0);
    assert!(sink.0.is_empty());
    let why: Vec<String> = other
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            HostEvent::Dropped { why, .. } => Some(why),
            _ => None,
        })
        .collect();
    assert_eq!(why, ["not a member", "another chat"]);
    // Positive control: Ana, a member of this chat, prompts Alex's agent here.
    w.peers[ana]
        .s
        .send_prompt("@claude ok", &m(&["claude"]), w.now)
        .unwrap();
    w.settle();
    assert_eq!(w.hsink.0.len(), 1);
}

// Decision 6: new members see the history from before they joined, by default; the owner or an admin changes it.

/// Everything a machine was shown as history, in host order, as (host_seq, text or file name).
fn past(evs: &[MemberEvent]) -> Vec<(u64, String)> {
    let mut v: Vec<(u64, String)> = evs
        .iter()
        .filter_map(|e| match e {
            MemberEvent::History { items } => Some(items.clone()),
            _ => None,
        })
        .flatten()
        .map(|p| match p {
            Past::Message { host_seq, text, .. } | Past::Thread { host_seq, text, .. } => {
                (host_seq, text)
            }
            Past::Artifact { host_seq, name, .. } => (host_seq, name),
            Past::Reaction {
                host_seq, emoji, ..
            } => (host_seq, emoji),
            Past::Places { host_seq, repo, .. } => (host_seq, repo),
        })
        .collect();
    v.sort();
    v
}

fn denied(evs: &[MemberEvent]) -> bool {
    evs.iter().any(|e| matches!(e, MemberEvent::HistoryDenied))
}

fn live(evs: &[MemberEvent]) -> Vec<String> {
    evs.iter()
        .filter_map(|e| match e {
            MemberEvent::Message { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_new_member_sees_the_history_from_before_they_joined_by_default_and_nothing_in_it_runs() {
    let mut w = World::new(Policy::default());
    w.host_agent("claude");
    let bo = w.add(3, "bo", "Bo");
    w.host
        .local_text("before anyone", &[], &mut w.hsink, w.now)
        .unwrap();
    w.peers[bo].s.send_text("bo was here", &[], w.now).unwrap();
    w.settle();
    w.host
        .local_thread("just for bo", &m(&["bo"]), &mut w.hsink, w.now)
        .unwrap();
    w.peers[bo]
        .s
        .share("notes.txt", "text/plain", b"the plan", None, w.now)
        .unwrap();
    w.run_for(3_000, 50);
    w.host
        .local_text("@claude old prompt", &m(&["claude"]), &mut w.hsink, w.now)
        .unwrap();
    w.settle();
    assert_eq!(w.hsink.0.len(), 1, "the old prompt ran once, then");
    let ana = w.add(2, "ana", "Ana");
    w.host
        .local_text("after ana", &[], &mut w.hsink, w.now)
        .unwrap();
    w.settle();
    let ev = w.peers[ana].s.take_events();
    let shown: Vec<String> = past(&ev).into_iter().map(|(_, t)| t).collect();
    assert_eq!(
        shown,
        [
            "before anyone",
            "bo was here",
            "notes.txt",
            "@claude old prompt"
        ],
        "what was said and shared, not the side thread for Bo: {ev:?}"
    );
    assert_eq!(live(&ev), ["after ana"], "the live log starts at her join");
    assert!(w.peers[ana].sink.0.is_empty() && w.peers[ana].s.held().is_empty());
    assert_eq!(w.hsink.0.len(), 1, "history never runs anything again");
    // A file from history can be fetched like any other.
    let hash = seq_peer::blob::file_hash(b"the plan");
    w.peers[ana].s.fetch(&hash, w.now).unwrap();
    w.run_for(3_000, 50);
    assert_eq!(w.peers[ana].s.file(&hash), Some(&b"the plan"[..]));
}

#[test]
fn a_side_thread_never_leaves_the_host_in_someone_elses_history() {
    let mut w = World::new(Policy::default());
    w.add(3, "bo", "Bo");
    w.host
        .local_thread("just for bo", &m(&["bo"]), &mut w.hsink, w.now)
        .unwrap();
    w.host
        .local_text("for everyone", &[], &mut w.hsink, w.now)
        .unwrap();
    w.settle();
    let ana = w.add(2, "ana", "Ana");
    // Ask for the history page by hand and read the bytes that arrive at Ana's machine before her session does.
    let id = Identity::from_seed(&[2; 32]);
    let p = Payload {
        chat: CHAT.into(),
        seq: 0,
        sent_at: w.now,
        frame: Frame::HistoryWant {
            before: w.peers[ana].s.upto(),
        },
    };
    w.peers[ana]
        .s
        .raw_control(SignedEnvelope::seal(&id, &p).unwrap().to_bytes());
    let peer = &mut w.peers[ana];
    peer.s.flush(&mut peer.t, w.now);
    w.host.pump(&mut w.ht, &mut w.hsink, w.now);
    let mut raw = String::new();
    while let Some(r) = seq_peer::Transport::try_recv(&mut w.peers[ana].t) {
        if let seq_peer::transport::Received::Frame { bytes, .. } = r {
            raw.push_str(&String::from_utf8_lossy(&bytes));
        }
    }
    assert!(
        raw.contains("for everyone"),
        "positive control: the page arrived"
    );
    assert!(!raw.contains("just for bo"), "{raw}");
}

#[test]
fn the_owner_or_an_admin_turns_history_off_per_person_and_by_default_and_on_again() {
    let mut w = World::new(Policy::default());
    w.host
        .local_text("secret roadmap", &[], &mut w.hsink, w.now)
        .unwrap();
    // The chat's default off: a new person gets no history.
    w.host
        .local_op(
            MemberOp::SetDefaults {
                access: Access {
                    history: false,
                    mode: None,
                },
            },
            w.now,
        )
        .unwrap();
    let ana = w.add(2, "ana", "Ana");
    let ev = w.peers[ana].s.take_events();
    assert!(past(&ev).is_empty(), "{ev:?}");
    // Change permissions for Ana: on. Her machine asks again and gets it.
    w.host
        .local_op(
            MemberOp::SetAccess {
                member_id: "ana".into(),
                access: Access {
                    history: true,
                    mode: None,
                },
            },
            w.now,
        )
        .unwrap();
    w.settle();
    let shown: Vec<String> = past(&w.peers[ana].s.take_events())
        .into_iter()
        .map(|(_, t)| t)
        .collect();
    assert_eq!(shown, ["secret roadmap"]);
    // The default back on, but Bo is let in with history off.
    w.host
        .local_op(
            MemberOp::SetDefaults {
                access: Access {
                    history: true,
                    mode: None,
                },
            },
            w.now,
        )
        .unwrap();
    let bo = w.join(3, "bo", "Bo", None, Policy::default());
    w.host
        .local_op(
            MemberOp::Admit {
                id: "bo".into(),
                name: "Bo".into(),
                key: key(3),
                access: Some(Access {
                    history: false,
                    mode: None,
                }),
            },
            w.now,
        )
        .unwrap();
    w.settle();
    let ev = w.peers[bo].s.take_events();
    assert!(past(&ev).is_empty(), "{ev:?}");
    assert!(!denied(&ev), "his machine does not even ask: {ev:?}");
    assert!(w
        .host
        .roster()
        .person("bo")
        .is_some_and(|p| !p.access.history));
    // A member cannot change anyone's access; an admin can.
    let cy = w.add(4, "cy", "Cy");
    let no = w.peers[cy]
        .s
        .send_op(
            MemberOp::SetAccess {
                member_id: "bo".into(),
                access: Access {
                    history: true,
                    mode: None,
                },
            },
            w.now,
        )
        .unwrap();
    w.settle();
    assert_eq!(
        w.peers[cy].s.receipt(no),
        Some(&ReceiptState::Refused {
            refusal: Refusal::Denied {
                denied: Denied::Forbidden
            }
        })
    );
    w.host
        .local_op(
            MemberOp::SetRole {
                member_id: "ana".into(),
                role: Role::Admin,
            },
            w.now,
        )
        .unwrap();
    let yes = w.peers[ana]
        .s
        .send_op(
            MemberOp::SetAccess {
                member_id: "bo".into(),
                access: Access {
                    history: true,
                    mode: None,
                },
            },
            w.now,
        )
        .unwrap();
    w.settle();
    assert_eq!(w.peers[ana].s.receipt(yes), Some(&ReceiptState::Stored));
    let shown: Vec<String> = past(&w.peers[bo].s.take_events())
        .into_iter()
        .map(|(_, t)| t)
        .collect();
    assert_eq!(shown, ["secret roadmap"], "Bo sees it once he may");
}

#[test]
fn a_person_without_history_access_is_refused_it_even_when_asking_directly() {
    let mut w = World::new(Policy::default());
    w.host
        .local_text("before", &[], &mut w.hsink, w.now)
        .unwrap();
    w.host
        .local_op(
            MemberOp::SetDefaults {
                access: Access {
                    history: false,
                    mode: None,
                },
            },
            w.now,
        )
        .unwrap();
    let ana = w.add(2, "ana", "Ana");
    w.peers[ana].s.take_events();
    // Ana's machine asks anyway, with a hand-made request for what came before her join.
    let id = Identity::from_seed(&[2; 32]);
    let p = Payload {
        chat: CHAT.into(),
        seq: 0,
        sent_at: w.now,
        frame: Frame::HistoryWant {
            before: w.peers[ana].s.upto(),
        },
    };
    w.peers[ana]
        .s
        .raw_control(SignedEnvelope::seal(&id, &p).unwrap().to_bytes());
    // The host's answer, read where it is sent: since ticket 731 her own machine takes no page it did not ask for,
    // so its HistoryDenied event no longer shows this refusal.
    let peer = &mut w.peers[ana];
    peer.s.flush(&mut peer.t, w.now);
    w.host.pump(&mut w.ht, &mut w.hsink, w.now);
    let (mut pages, mut refusals) = (0, 0);
    while let Some(r) = seq_peer::Transport::try_recv(&mut w.peers[ana].t) {
        if let seq_peer::transport::Received::Frame { bytes, .. } = r {
            let raw = String::from_utf8_lossy(&bytes);
            if raw.contains(r#"\"kind\":\"history\""#) {
                pages += 1;
                refusals += usize::from(
                    raw.contains(r#"\"allowed\":false"#) && raw.contains(r#"\"items\":[]"#),
                );
            }
        }
    }
    assert_eq!((pages, refusals), (1, 1));
    w.settle();
    let ev = w.peers[ana].s.take_events();
    assert!(past(&ev).is_empty(), "{ev:?}");
    // The host answered with a refusal page; nothing of "before" reached her machine.
    assert!(!format!("{ev:?}").contains("before"), "{ev:?}");
}

fn history_off() -> MemberOp {
    MemberOp::SetDefaults {
        access: Access {
            history: false,
            mode: None,
        },
    }
}

/// Peer `i`'s machine connects again without its session saying Hello: the test speaks for it by hand.
fn reconnect_by_hand(w: &mut World, i: usize) {
    let k = key(w.peers[i].seed);
    w.hub.disconnect(k);
    w.settle();
    w.peers[i].t = w.hub.connect(k);
}

/// Peer `i`'s machine sends `frames` by hand, the host pumping after each. What reached the machine: the raw bytes (to
/// look for words in) and the base (`roster_at`) of each Welcome among them.
fn by_hand(w: &mut World, i: usize, frames: Vec<Frame>) -> (String, Vec<u64>) {
    let id = Identity::from_seed(&[w.peers[i].seed; 32]);
    let (mut raw, mut welcomes) = (String::new(), vec![]);
    for frame in frames {
        let p = Payload {
            chat: CHAT.into(),
            seq: 0,
            sent_at: w.now,
            frame,
        };
        let bytes = SignedEnvelope::seal(&id, &p).unwrap().to_bytes();
        let host = seq_peer::transport::Route::Peer(w.host.key());
        seq_peer::Transport::send(&mut w.peers[i].t, &host, bytes).unwrap();
        for _ in 0..5 {
            w.host.pump(&mut w.ht, &mut w.hsink, w.now);
        }
        while let Some(r) = seq_peer::Transport::try_recv(&mut w.peers[i].t) {
            if let seq_peer::transport::Received::Frame { bytes, .. } = r {
                if let Ok(Frame::Welcome { roster_at, .. }) =
                    SignedEnvelope::open(&bytes).map(|o| o.payload.frame)
                {
                    welcomes.push(roster_at);
                }
                raw.push_str(&String::from_utf8_lossy(&bytes));
            }
        }
    }
    (raw, welcomes)
}

fn hello(w: &World, i: usize, person: &str, resume_after: u64) -> Frame {
    Frame::Hello {
        name: person.into(),
        resume_after,
        next_seq: w.peers[i].s.saved().seq + 1,
        invite: None,
        person_id: Some(person.into()),
    }
}

/// Peer `i`'s machine (person `person`) connects again and says Hello by hand as if it had the log up to
/// `resume_after` only (0: none of it), then asks for everything again (`log_ack` with `resend`). Which of `words` the
/// host's answers carry, and the base of each Welcome.
fn hello_resuming(
    w: &mut World,
    i: usize,
    person: &str,
    resume_after: u64,
    words: &[&str],
) -> (Vec<String>, Vec<u64>) {
    reconnect_by_hand(w, i);
    let resend = Frame::LogAck {
        upto: 0,
        resend: true,
    };
    let (raw, welcomes) = by_hand(w, i, vec![hello(w, i, person, resume_after), resend]);
    let got = words
        .iter()
        .filter(|t| raw.contains(*t))
        .map(|t| t.to_string())
        .collect();
    (got, welcomes)
}

#[test]
fn a_person_without_history_is_sent_nothing_from_before_their_join_whatever_their_hello_says() {
    // Ticket 812 (the Fable review of 780, probe x1): the host resumed a machine from the `resume_after` its Hello
    // claimed, so a person without history access said 0 and was sent the log from before their join.
    let mut w = World::new(Policy::default());
    w.host.local_op(history_off(), w.now).unwrap();
    let mut before = vec![];
    for i in 0..3 {
        let text = format!("before {i}");
        w.host.local_text(&text, &[], &mut w.hsink, w.now).unwrap();
        before.push(w.host.head());
    }
    let ana = w.add(2, "ana", "Ana");
    let joined = w.host.head();
    w.host
        .local_text("after ana", &[], &mut w.hsink, w.now)
        .unwrap();
    w.settle();
    let words = ["before 0", "before 1", "before 2", "after ana"];
    // She says she has nothing, then (the review of PR 842) that she has the log up to "before 0": a claim between
    // nothing and her join.
    assert!(0 < before[0] && before[0] < joined - 1);
    for claim in [0, before[0]] {
        let (got, welcomes) = hello_resuming(&mut w, ana, "ana", claim, &words);
        assert_eq!(
            got,
            ["after ana"],
            "claim {claim}: from her join on, and nothing before it"
        );
        assert_eq!(
            welcomes,
            [joined - 1],
            "claim {claim}: welcomed at her join, with no roster from before it"
        );
    }
    // Control: once she may see the history, the same Hello is sent the earlier log too.
    let on = MemberOp::SetAccess {
        member_id: "ana".into(),
        access: Access {
            history: true,
            mode: None,
        },
    };
    w.host.local_op(on, w.now).unwrap();
    let (got, _) = hello_resuming(&mut w, ana, "ana", 0, &words);
    assert_eq!(got, words);
}

#[test]
fn nor_after_the_host_restarts_from_a_save_that_knows_her_join_or_not() {
    // Ticket 812: the restart door. A save from before `joined_at` (and one without her at all) knows no join.
    for save in ["as saved", "without joined_at", "without her"] {
        let mut w = World::new(Policy::default());
        w.host.local_op(history_off(), w.now).unwrap();
        for i in 0..3 {
            let text = format!("before {i}");
            w.host.local_text(&text, &[], &mut w.hsink, w.now).unwrap();
        }
        let ana = w.add(2, "ana", "Ana");
        w.host
            .local_text("after ana", &[], &mut w.hsink, w.now)
            .unwrap();
        w.settle();
        let her = serde_json::to_value(key(2)).unwrap();
        w.restart_host(|s| {
            let peers = s["peers"].as_array_mut().unwrap();
            assert!(peers.iter().any(|p| p["key"] == her), "{peers:?}");
            match save {
                "without joined_at" => {
                    for p in peers.iter_mut() {
                        p.as_object_mut().unwrap().remove("joined_at");
                    }
                }
                "without her" => peers.retain(|p| p["key"] != her),
                _ => {}
            }
        });
        let words = ["before 0", "before 1", "before 2", "after ana"];
        let (got, welcomes) = hello_resuming(&mut w, ana, "ana", 0, &words);
        assert!(!welcomes.is_empty(), "{save}: the Hello was answered");
        assert_eq!(got, ["after ana"], "{save}");
    }
}

#[test]
fn a_person_let_in_without_history_is_sent_nothing_from_before_and_one_with_it_is() {
    // Ticket 812: the door of a held join let in with history off (the chat's default on), beside a person with it.
    let mut w = World::new(Policy::default());
    for i in 0..3 {
        let text = format!("before {i}");
        w.host.local_text(&text, &[], &mut w.hsink, w.now).unwrap();
    }
    let bo = w.join(3, "bo", "Bo", None, Policy::default());
    let off = Access {
        history: false,
        mode: None,
    };
    w.host.admit_with(&key(3), Some(off), w.now).unwrap();
    w.settle();
    let cy = w.add(4, "cy", "Cy");
    w.host
        .local_text("after both", &[], &mut w.hsink, w.now)
        .unwrap();
    w.settle();
    let words = ["before 0", "before 1", "before 2", "after both"];
    let (got, welcomes) = hello_resuming(&mut w, bo, "bo", 0, &words);
    assert!(!welcomes.is_empty());
    assert_eq!(got, ["after both"]);
    // Control: Cy may see the history (the chat's default), and the same Hello brings it.
    let (got, _) = hello_resuming(&mut w, cy, "cy", 0, &words);
    assert_eq!(got, words);
}

#[test]
fn nor_once_her_history_is_turned_off_while_she_is_still_catching_up() {
    // Ticket 812, the review of PR 842 (its probe, adopted): the floor lived only in `hello`, so history turned off
    // mid-session left every ack, resend and timer sending her the rest of the log from before her join.
    let mut w = World::new(Policy::default());
    let old = |i: usize| format!("old-{i:03}-x");
    for i in 0..200 {
        w.host
            .local_text(&old(i), &[], &mut w.hsink, w.now)
            .unwrap();
    }
    let ana = w.add(2, "ana", "Ana");
    let joined = w.host.head();
    w.host
        .local_text("after ana", &[], &mut w.hsink, w.now)
        .unwrap();
    w.settle();
    // History on (the chat's default): she resumes from nothing, and the host sends the first window of the old log.
    reconnect_by_hand(&mut w, ana);
    let from_nothing = hello(&w, ana, "ana", 0);
    let (first, _) = by_hand(&mut w, ana, vec![from_nothing]);
    assert!(first.contains(&old(0)), "history on: the old log comes");
    assert!(!first.contains(&old(150)), "only a window at a time");
    // The owner turns her history off. She acks what she got and asks for more, then for everything again.
    let off = MemberOp::SetAccess {
        member_id: "ana".into(),
        access: Access {
            history: false,
            mode: None,
        },
    };
    w.host.local_op(off, w.now).unwrap();
    let upto = w.host.acked(&key(2)).unwrap() + 64;
    let more = Frame::LogAck {
        upto,
        resend: false,
    };
    let resend = Frame::LogAck {
        upto: 0,
        resend: true,
    };
    let (after, welcomes) = by_hand(&mut w, ana, vec![more, resend]);
    let leaked: Vec<String> = (0..200).map(old).filter(|t| after.contains(t)).collect();
    assert!(
        leaked.is_empty(),
        "after history was turned off the host sent {} entries from before her join (first {:?})",
        leaked.len(),
        leaked.first()
    );
    // Nor is her machine left counting from before her join, waiting for entries that never come: it is welcomed
    // again at her join and sent what follows.
    assert_eq!(welcomes, [joined - 1], "welcomed again at her join");
    assert!(after.contains("after ana"), "what follows her join comes");
}

// The review of PR 842, round 2: its probes K15, K8b and K3, adopted. Each fails on a mutant of `hold_to_join`
// (host.rs) that the tests above let live: V3 (`acked = floor`, which can move the ack back) and V2 (the fresh
// Welcome keyed on `sent` instead of `acked`).

fn old_entry(i: usize) -> String {
    format!("old-{i:03}-x")
}

fn set_history(member: &str, history: bool) -> MemberOp {
    MemberOp::SetAccess {
        member_id: member.into(),
        access: Access {
            history,
            mode: None,
        },
    }
}

/// Peer `i`'s machine lost its state (a reinstall): a fresh session for the same key, upto 0, not joined yet.
fn fresh_session(w: &mut World, i: usize, person: &str) {
    let seed = w.peers[i].seed;
    let k = key(seed);
    w.hub.disconnect(k);
    w.settle();
    w.peers[i].t = w.hub.connect(k);
    let id = Identity::from_seed(&[seed; 32]);
    let consent = Consent::acknowledge(&id, w.now);
    let mut s = MemberSession::new(
        id,
        person,
        person,
        CHAT,
        w.host.key(),
        None,
        Policy::default(),
    );
    s.set_consent(consent).unwrap();
    w.peers[i].s = s;
    w.peers[i].sink = VecSink::default();
}

fn host_pump(w: &mut World) {
    w.host.pump(&mut w.ht, &mut w.hsink, w.now);
}

fn member_pump(w: &mut World, i: usize) {
    let (now, p) = (w.now, &mut w.peers[i]);
    p.s.pump(&mut p.t, &mut p.sink, now);
}

/// `n_old` entries, Ana let in (history on, the chat's default), then `n_after` entries after her join: the world,
/// Ana's index, the head at her join and the texts after it.
fn history_world(n_old: usize, n_after: usize) -> (World, usize, u64, Vec<String>) {
    let mut w = World::new(Policy::default());
    for i in 0..n_old {
        w.host
            .local_text(&old_entry(i), &[], &mut w.hsink, w.now)
            .unwrap();
    }
    let ana = w.add(2, "ana", "Ana");
    let joined = w.host.head();
    let mut after = vec![];
    for i in 0..n_after {
        let t = format!("after-{i:03}");
        w.host.local_text(&t, &[], &mut w.hsink, w.now).unwrap();
        after.push(t);
    }
    w.settle();
    (w, ana, joined, after)
}

#[test]
fn a_person_without_history_gets_every_entry_of_a_long_run_after_their_join() {
    // Probe K15 (kills V3): the floor never holds back entries past the join, however far the ack has moved on.
    let mut w = World::new(Policy::default());
    w.host.local_op(history_off(), w.now).unwrap();
    for i in 0..5 {
        w.host
            .local_text(&old_entry(i), &[], &mut w.hsink, w.now)
            .unwrap();
    }
    let ana = w.add(2, "ana", "Ana");
    w.peers[ana].s.take_events();
    for i in 0..300 {
        let t = format!("tail-{i:03}");
        w.host.local_text(&t, &[], &mut w.hsink, w.now).unwrap();
    }
    w.settle();
    w.run_for(20_000, 1_000);
    let got = live(&w.peers[ana].s.take_events());
    assert_eq!(
        got.len(),
        300,
        "every entry after her join, once: {}",
        got.len()
    );
    assert_eq!(w.peers[ana].s.upto(), w.host.head(), "caught up");
}

#[test]
fn nor_does_a_machine_missing_an_entry_from_before_its_join_stall_when_history_is_turned_off() {
    // Probe K8b (kills V2): a reinstalled machine catching up the old log lost entry 10, below her join; the host had
    // already sent past her join when history is turned off and it flushes before reading her resend ack. She must
    // still be welcomed at her join and get everything after it.
    let (mut w, ana, joined, after) = history_world(20, 30);
    fresh_session(&mut w, ana, "ana");
    member_pump(&mut w, ana);
    host_pump(&mut w);
    let k = key(w.peers[ana].seed);
    let mut frames = vec![];
    while let Some(r) = seq_peer::Transport::try_recv(&mut w.peers[ana].t) {
        if let seq_peer::transport::Received::Frame { bytes, .. } = r {
            frames.push(bytes);
        }
    }
    let mut dropped = 0;
    for b in frames {
        if matches!(
            SignedEnvelope::open(&b).map(|o| o.payload.frame),
            Ok(Frame::Log { host_seq: 10, .. })
        ) {
            dropped += 1;
            continue;
        }
        let to = seq_peer::transport::Route::Peer(k);
        seq_peer::Transport::send(&mut w.ht, &to, b).unwrap();
    }
    assert_eq!(dropped, 1);
    member_pump(&mut w, ana);
    assert_eq!(w.peers[ana].s.upto(), 9, "held at the gap");
    assert!(joined > 10, "the gap is below her join");
    let mut evs = w.peers[ana].s.take_events();
    w.host.local_op(set_history("ana", false), w.now).unwrap();
    w.host.flush(&mut w.ht, w.now);
    w.settle();
    w.run_for(10_000, 1_000);
    evs.extend(w.peers[ana].s.take_events());
    let got = live(&evs);
    for t in &after {
        assert!(got.contains(t), "lost {t}: {got:?}");
    }
    assert!(
        w.peers[ana].s.ended().is_none(),
        "{:?}",
        w.peers[ana].s.ended()
    );
    assert_eq!(w.peers[ana].s.upto(), w.host.head(), "stalled");
}

#[test]
fn a_hello_claiming_past_the_head_without_history_is_welcomed_at_the_head_and_sent_nothing_old() {
    // Probe K3 (kills V3): a claim past the head is clamped, not pulled back to the join: no panic, nothing old, and
    // the Welcome's base is the head.
    let (mut w, ana, _joined, _after) = history_world(20, 3);
    w.host.local_op(set_history("ana", false), w.now).unwrap();
    w.settle();
    reconnect_by_hand(&mut w, ana);
    let h = hello(&w, ana, "ana", u64::MAX);
    let (raw, welcomes) = by_hand(&mut w, ana, vec![h]);
    let leaked: Vec<String> = (0..20).map(old_entry).filter(|t| raw.contains(t)).collect();
    assert!(leaked.is_empty(), "old entries sent: {leaked:?}");
    assert_eq!(welcomes, [w.host.head()], "welcomed at the head");
}

#[test]
fn history_comes_in_pages_in_order_exactly_once_even_over_a_lossy_link() {
    let mut w = World::new(Policy::default());
    let words: Vec<String> = (0..150).map(|i| format!("old {i}")).collect();
    for t in &words {
        w.host.local_text(t, &[], &mut w.hsink, w.now).unwrap();
    }
    w.hub.set_faults(Faults {
        drop_pct: 25,
        dup_pct: 10,
        reorder_pct: 10,
        seed: 7,
    });
    w.invite("for-ana");
    let ana = w.join(2, "ana", "Ana", Some("for-ana"), Policy::default());
    let mut all = vec![];
    for _ in 0..40 {
        w.run_for(1_000, 100);
        all.extend(w.peers[ana].s.take_events());
    }
    w.hub.set_faults(Faults::default());
    w.run_for(5_000, 100);
    all.extend(w.peers[ana].s.take_events());
    let got = past(&all);
    let mut seqs: Vec<u64> = got.iter().map(|(s, _)| *s).collect();
    seqs.dedup();
    assert_eq!(seqs.len(), got.len(), "no entry shown twice");
    let texts: Vec<String> = got.into_iter().map(|(_, t)| t).collect();
    assert_eq!(texts, words, "every old message once, in order");
    let pages = all
        .iter()
        .filter(|e| matches!(e, MemberEvent::History { .. }))
        .count();
    assert!(pages >= 3, "64 a page: {pages} pages");
}

#[test]
fn a_team_sets_the_history_default_for_its_new_chats() {
    for history in [false, true] {
        let alex = Identity::from_seed(&[1; 32]);
        let ana = Identity::from_seed(&[2; 32]);
        let mut log = TeamLog::create(
            &alex,
            &Consent::acknowledge(&alex, T0),
            "acme",
            "Acme",
            "alex",
            "Alex",
            T0,
        )
        .unwrap();
        for op in [
            TeamOp::SetDefaults {
                defaults: TeamDefaults { history },
            },
            TeamOp::Invite {
                code_hash: seq_peer::roster::invite_hash("c"),
                expires_at: T0 + 10_000,
                role: TeamRole::Member,
            },
        ] {
            let r = TeamLog::request(&alex, "acme", op, T0);
            log.append(&alex, &r, T0).unwrap();
        }
        let e = TeamLog::enroll_request(
            &ana,
            &Consent::acknowledge(&ana, T0),
            "acme",
            "ana",
            "Ana",
            "c",
            T0,
        )
        .unwrap();
        log.append(&alex, &e, T0).unwrap();
        let host = HostSession::open(
            alex.clone(),
            &Consent::acknowledge(&alex, T0),
            ChatSpec::new("t1", "Team chat", "alex", "Alex").in_team(log.team()),
            Policy::default(),
            T0,
        )
        .unwrap();
        assert_eq!(host.roster().defaults.history, history);
        let mut w = World::with_host(host, 4096);
        w.host
            .local_text("earlier", &[], &mut w.hsink, w.now)
            .unwrap();
        w.host
            .local_op(
                MemberOp::Add {
                    member_id: "ana".into(),
                    access: None,
                },
                w.now,
            )
            .unwrap();
        let a = w.connect(2, "ana", "Ana", Policy::default());
        let shown = past(&w.peers[a].s.take_events());
        assert_eq!(shown.len(), usize::from(history), "team default {history}");
    }
}

#[test]
fn history_pages_are_rate_limited_per_member() {
    let mut w = World::new(Policy::default());
    w.host.local_text("old", &[], &mut w.hsink, w.now).unwrap();
    let ana = w.add(2, "ana", "Ana");
    let id = Identity::from_seed(&[2; 32]);
    for i in 0..20 {
        let p = Payload {
            chat: CHAT.into(),
            seq: 0,
            sent_at: w.now + i,
            frame: Frame::HistoryWant {
                before: w.peers[ana].s.upto(),
            },
        };
        w.peers[ana]
            .s
            .raw_control(SignedEnvelope::seal(&id, &p).unwrap().to_bytes());
    }
    let peer = &mut w.peers[ana];
    peer.s.flush(&mut peer.t, w.now);
    w.host.pump(&mut w.ht, &mut w.hsink, w.now);
    let mut pages = 0;
    while let Some(r) = seq_peer::Transport::try_recv(&mut w.peers[ana].t) {
        if let seq_peer::transport::Received::Frame { bytes, .. } = r {
            if String::from_utf8_lossy(&bytes).contains(r#"\"kind\":\"history\""#) {
                pages += 1;
            }
        }
    }
    // The join already took one page: at most the rest of the burst of 10 answers now.
    assert!((1..=9).contains(&pages), "{pages} pages for 20 requests");
}
