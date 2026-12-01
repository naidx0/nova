//! A handoff between the agents of one chat on two machines is a chat message that mentions the agent, so the chat's
//! log carries it: ordered once by the host, applied once by each machine. A link that drops while it is on its way,
//! in either direction, still delivers it exactly once.
use crate::common::{key, World};
use seq_peer::member::MemberEvent;
use seq_peer::roster::MemberOp;
use seq_peer::wire::ReceiptState;
use seq_peer::Policy;
use sequence_core::group::{AgentOrigin, ChatMember};

fn m(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

/// Alex hosts with his agent `claude`; Ana is a member with her agent `codex`.
fn two_agents() -> (World, usize) {
    let mut w = World::new(Policy::allow_prompts());
    w.host_agent("claude");
    let ana = w.add(2, "ana", "Ana");
    let owner = AgentOrigin::LocalOf {
        owner: "ana".into(),
    };
    let add = MemberOp::AddAgent {
        member: ChatMember::agent("codex", "Codex", "codex", owner),
        attribution: None,
    };
    w.peers[ana].s.send_op(add, w.now).unwrap();
    w.settle();
    w.peers[ana].s.take_events();
    (w, ana)
}

fn receipts(w: &mut World, i: usize, seq: u64) -> Vec<ReceiptState> {
    (w.peers[i].s.take_events().into_iter())
        .filter_map(|e| match e {
            MemberEvent::Receipt { of, state } if of == seq => Some(state),
            _ => None,
        })
        .collect()
}

#[test]
fn a_handoff_the_host_ordered_before_the_link_dropped_is_not_ordered_again() {
    let (mut w, ana) = two_agents();
    let seq = (w.peers[ana].s)
        .send_agent_text(
            "codex",
            "@claude review the plan",
            &m(&["claude"]),
            0,
            &m(&["ana"]),
            "",
            w.now,
        )
        .unwrap();
    // It reaches the host, which orders it and starts the run; the link drops before the answer comes back.
    let p = &mut w.peers[ana];
    p.s.pump(&mut p.t, &mut p.sink, w.now);
    w.host.pump(&mut w.ht, &mut w.hsink, w.now);
    assert_eq!(w.hsink.0.len(), 1, "control: the host has it");
    let head = w.host.head();
    w.hub.disconnect(key(2));
    w.settle();
    assert!(
        receipts(&mut w, ana, seq).is_empty(),
        "control: Ana's machine never heard back"
    );
    // Back, her machine sends the same frame again: the host answers it and orders nothing new.
    w.peers[ana].t = w.hub.connect(key(2));
    w.run_for(20_000, 500);
    assert_eq!(w.hsink.0.len(), 1, "run once");
    assert_eq!(w.host.head(), head, "ordered once");
    let (p, heard) = (w.hsink.0[0].clone(), receipts(&mut w, ana, seq));
    assert_eq!(
        (p.agent.as_str(), p.from.as_str(), p.hops, p.chain),
        ("claude", "codex", 1, m(&["ana"]))
    );
    assert!(
        matches!(
            heard.as_slice(),
            [ReceiptState::Stored | ReceiptState::Delivered]
        ),
        "{heard:?}"
    );
}

#[test]
fn a_handoff_sent_while_the_other_machine_is_away_runs_once_when_it_is_back() {
    let (mut w, ana) = two_agents();
    // Written while her link is down: it waits on her machine and is ordered once she is back.
    w.hub.disconnect(key(2));
    w.settle();
    (w.peers[ana].s)
        .send_agent_text(
            "codex",
            "@claude review the plan",
            &m(&["claude"]),
            0,
            &m(&["ana"]),
            "",
            w.now,
        )
        .unwrap();
    w.run_for(5_000, 500);
    assert!(w.hsink.0.is_empty(), "control: the host has not seen it");
    w.peers[ana].t = w.hub.connect(key(2));
    w.run_for(20_000, 500);
    assert_eq!(w.hsink.0.len(), 1);
    // The other way: the host's agent hands work to hers while she is away, twice over a dropped link.
    w.hub.disconnect(key(2));
    w.settle();
    (w.host)
        .agent_text(
            "claude",
            "@codex your turn",
            &m(&["codex"]),
            0,
            &m(&["alex"]),
            "",
            &mut w.hsink,
            w.now,
        )
        .unwrap();
    w.run_for(5_000, 500);
    assert!(
        w.peers[ana].sink.0.is_empty(),
        "control: her machine has not seen it"
    );
    for _ in 0..2 {
        w.peers[ana].t = w.hub.connect(key(2));
        w.run_for(20_000, 500);
        w.hub.disconnect(key(2));
        w.settle();
    }
    w.peers[ana].t = w.hub.connect(key(2));
    w.run_for(20_000, 500);
    let got = &w.peers[ana].sink.0;
    assert_eq!(got.len(), 1, "run once on her machine");
    assert_eq!(
        (got[0].agent.as_str(), got[0].from.as_str(), got[0].hops),
        ("codex", "claude", 1)
    );
    assert_eq!(w.hsink.0.len(), 1, "and nothing ran again on the host");
}
