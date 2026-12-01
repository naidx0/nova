//! Owner decision Oct 23 2026 (wave 18): an agent in a group is the pair (provider, the person whose machine runs it).
//! The chat shows the owner beside an agent only when it is needed to tell agents apart: the owner is not the chat's
//! owner, or another agent of the chat runs the same provider. The roster lists agents grouped by owner. Every copy of
//! the roster computes the same answers (the owner comes from `billing_owner`, never from the wire).
use crate::common::World;
use seq_peer::roster::MemberOp;
use seq_peer::Policy;
use sequence_core::group::{AgentOrigin, ChatMember};

fn own(id: &str, provider: &str, owner: &str) -> MemberOp {
    MemberOp::AddAgent {
        member: ChatMember::agent(
            id,
            id,
            provider,
            AgentOrigin::LocalOf {
                owner: owner.into(),
            },
        ),
        attribution: None,
    }
}

#[test]
fn the_owner_shows_only_when_it_tells_two_agents_apart_on_every_copy() {
    let mut w = World::new(Policy::default());
    // Alex hosts with his Claude Code and his Gemini; Ana brings her own Claude Code and her Codex.
    w.host_agent("claude");
    w.host
        .local_op(own("gemini", "gemini", "alex"), w.now)
        .unwrap();
    let ana = w.add(2, "ana", "Ana");
    for op in [
        own("claude-ana", "claude", "ana"),
        own("codex", "codex", "ana"),
    ] {
        w.peers[ana].s.send_op(op, w.now).unwrap();
    }
    w.settle();
    let copies = [
        w.host.roster().clone(),
        w.peers[ana].s.roster().unwrap().clone(),
    ];
    for r in &copies {
        let shown: Vec<(&str, bool, Option<&str>)> = ["claude", "gemini", "claude-ana", "codex"]
            .iter()
            .map(|a| {
                (
                    *a,
                    r.shows_owner(a),
                    r.agent_owner(a).map(|p| p.id.as_str()),
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                // Alex's Claude: his chat, but Ana's Claude runs the same provider, so both say whose they are.
                ("claude", true, Some("alex")),
                // Alex's Gemini: the host's own and the only Gemini: the logo says it all (negative control).
                ("gemini", false, Some("alex")),
                ("claude-ana", true, Some("ana")),
                // Ana's Codex: the only Codex, but not the host's.
                ("codex", true, Some("ana")),
            ]
        );
        // Grouped by owner: the host's agents first, then Ana's, each in the order added.
        let order: Vec<&str> = r.agents_by_owner().iter().map(|a| a.id.as_str()).collect();
        assert_eq!(order, ["claude", "gemini", "claude-ana", "codex"]);
        assert!(!r.shows_owner("ana"), "a person is not an agent");
        assert!(!r.shows_owner("nobody"));
    }
    // Ana's Claude leaves: Alex's Claude is the only one again and goes back to its logo alone.
    w.peers[ana]
        .s
        .send_op(
            MemberOp::Remove {
                member_id: "claude-ana".into(),
            },
            w.now,
        )
        .unwrap();
    w.settle();
    assert!(!w.host.roster().shows_owner("claude"));
    assert!(w.host.roster().shows_owner("codex"));
}

#[test]
fn grouping_follows_the_owners_join_order_not_the_order_agents_came_in() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    // Bo's agent comes in first, then Ana's, then the host's.
    w.peers[bo]
        .s
        .send_op(own("bo-codex", "codex", "bo"), w.now)
        .unwrap();
    w.settle();
    w.peers[ana]
        .s
        .send_op(own("ana-claude", "claude", "ana"), w.now)
        .unwrap();
    w.settle();
    w.host_agent("claude");
    let order: Vec<&str> = w
        .host
        .roster()
        .agents_by_owner()
        .iter()
        .map(|a| a.id.as_str())
        .collect();
    assert_eq!(order, ["claude", "ana-claude", "bo-codex"]);
    // The roster's own order (join order) is untouched: grouping is a view.
    let raw: Vec<&str> = w
        .host
        .roster()
        .agents
        .iter()
        .map(|a| a.id.as_str())
        .collect();
    assert_eq!(raw, ["bo-codex", "ana-claude", "claude"]);
}
