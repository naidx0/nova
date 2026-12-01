//! Ticket 368: who may @ a bot is an access grant, a separate axis from ownership — owner only
//! (personal), members of the chat, or members of a team. Only the person the bot bills grants or
//! removes it; calls from outside the grant are refused where the call resolves.
use crate::common::*;
use seq_peer::member::MemberEvent;
use seq_peer::roster::MemberOp;
use seq_peer::team::{Team, TeamRole};
use seq_peer::wire::ReceiptState;
use seq_peer::Policy;
use sequence_core::group::{AgentOrigin, BotGrant, ChatMember};

fn m(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|s| s.to_string()).collect()
}

fn refused(w: &mut World, i: usize, agent: &str) -> bool {
    w.peers[i]
        .s
        .take_events()
        .iter()
        .any(|e| matches!(e, MemberEvent::PromptRefused { agent: a, .. } if a == agent))
}

fn member_agent(w: &mut World, i: usize, person: &str, id: &str, grant: Option<BotGrant>) {
    w.peers[i]
        .s
        .send_op(
            MemberOp::AddAgent {
                member: ChatMember {
                    grant,
                    ..ChatMember::agent(
                        id,
                        id,
                        "claude",
                        AgentOrigin::AddedBy { by: person.into() },
                    )
                },
                attribution: None,
            },
            w.now,
        )
        .unwrap();
}

#[test]
fn the_owner_sets_the_grant_calls_from_outside_it_are_refused_and_revoking_restores_them() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    // Bo's bot in the chat, personal from the start.
    member_agent(&mut w, bo, "bo", "bot", Some(BotGrant::Owner));
    w.settle();
    // Ana calls it: refused on Bo's machine (and the host's).
    w.peers[ana]
        .s
        .send_prompt("@bot hi", &m(&["bot"]), w.now)
        .unwrap();
    w.settle();
    assert!(refused(&mut w, bo, "bot"), "a non-owner call is refused");
    assert!(w.peers[bo].sink.0.is_empty());
    // Bo calls his own bot: runs.
    w.peers[bo]
        .s
        .send_prompt("@bot hi", &m(&["bot"]), w.now)
        .unwrap();
    w.settle();
    assert_eq!(w.peers[bo].sink.0.len(), 1, "the owner's own call runs");
    // Bo opens it to the chat.
    w.peers[bo]
        .s
        .send_op(
            MemberOp::SetGrant {
                member_id: "bot".into(),
                grant: Some(BotGrant::Chat),
            },
            w.now,
        )
        .unwrap();
    w.settle();
    w.peers[ana]
        .s
        .send_prompt("@bot hi", &m(&["bot"]), w.now)
        .unwrap();
    w.settle();
    assert_eq!(
        w.peers[bo].sink.0.len(),
        2,
        "a chat grant lets members call"
    );
    // Revoking puts the default back to personal when set to Owner again — and removing the
    // grant reads as the chat default.
    w.peers[bo]
        .s
        .send_op(
            MemberOp::SetGrant {
                member_id: "bot".into(),
                grant: Some(BotGrant::Owner),
            },
            w.now,
        )
        .unwrap();
    w.settle();
    w.peers[ana]
        .s
        .send_prompt("@bot again", &m(&["bot"]), w.now)
        .unwrap();
    w.settle();
    assert!(refused(&mut w, bo, "bot"), "back to owner only");
    w.peers[bo]
        .s
        .send_op(
            MemberOp::SetGrant {
                member_id: "bot".into(),
                grant: None,
            },
            w.now,
        )
        .unwrap();
    w.settle();
    w.peers[ana]
        .s
        .send_prompt("@bot once more", &m(&["bot"]), w.now)
        .unwrap();
    w.settle();
    assert_eq!(
        w.peers[bo].sink.0.len(),
        3,
        "no grant is the chat default again"
    );
}

#[test]
fn only_the_billed_person_grants_it() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    member_agent(&mut w, bo, "bo", "bot", None);
    w.settle();
    // Ana (not the payer, and not the owner of the chat either) cannot grant Bo's bot; nor can the
    // chat owner grant a bot that is not theirs.
    let states = |w: &mut World, i: usize, grant: Option<BotGrant>| -> Vec<ReceiptState> {
        w.peers[i]
            .s
            .send_op(
                MemberOp::SetGrant {
                    member_id: "bot".into(),
                    grant,
                },
                w.now,
            )
            .unwrap();
        w.settle();
        w.peers[i]
            .s
            .take_events()
            .iter()
            .filter_map(|e| match e {
                MemberEvent::Receipt { state, .. } => Some(state.clone()),
                _ => None,
            })
            .collect()
    };
    let got = states(&mut w, ana, Some(BotGrant::Owner));
    assert!(
        got.iter()
            .any(|s| matches!(s, ReceiptState::Refused { .. })),
        "{got:?}"
    );
    assert_eq!(
        w.peers[bo].s.roster().unwrap().agent("bot").unwrap().grant,
        None,
        "a stranger's grant never lands"
    );
    // A grant on a person or an unknown id is refused too.
    let got = states(&mut w, bo, Some(BotGrant::Owner));
    assert!(got.iter().all(|s| matches!(s, ReceiptState::Stored)));
    w.peers[bo]
        .s
        .send_op(
            MemberOp::SetGrant {
                member_id: "ana".into(),
                grant: Some(BotGrant::Owner),
            },
            w.now,
        )
        .unwrap();
    w.peers[bo]
        .s
        .send_op(
            MemberOp::SetGrant {
                member_id: "ghost".into(),
                grant: Some(BotGrant::Owner),
            },
            w.now,
        )
        .unwrap();
    w.settle();
    let got = w.peers[bo]
        .s
        .take_events()
        .iter()
        .filter_map(|e| match e {
            MemberEvent::Receipt { state, .. } => Some(state.clone()),
            _ => None,
        })
        .count();
    assert_eq!(got, 2, "both refused, as receipts not crashes");
    let _ = ana;
}

#[test]
fn a_team_grant_lets_team_members_call_in_someone_elses_chat() {
    // Alex (host) owns team T with Bo in it; Ana's bot is granted to T, so Bo may call it in Alex's
    // chat even though the chat is Alex's, not the team's.
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    let eve = w.add(4, "eve", "Eve");
    // Team T: Alex the owner enrolls Ana and Bo (Eve is not in it).
    let mut team = Team::new("t1", "Team T", "alex", "Alex", key(1), T0);
    for (seed, id, name) in [(2u8, "ana", "Ana"), (3, "bo", "Bo")] {
        team.people.push(seq_peer::team::TeamPerson {
            id: id.into(),
            name: name.into(),
            key: key(seed),
            role: TeamRole::Member,
            enrolled_at: T0,
        });
    }
    // Both machines the team-grant check runs on hold the chain: Ana's (runs her bot) and the
    // host's (its own routing view).
    assert!(w.peers[ana].s.add_team(team.clone()));
    assert!(w.peers[bo].s.add_team(team.clone()));
    assert!(w.host.add_team(team));
    // Ana's bot, granted to the team.
    member_agent(
        &mut w,
        ana,
        "ana",
        "bot",
        Some(BotGrant::Team { team: "t1".into() }),
    );
    w.settle();
    // Bo (in T) calls: runs on Ana's machine.
    w.peers[bo]
        .s
        .send_prompt("@bot hi", &m(&["bot"]), w.now)
        .unwrap();
    w.settle();
    assert_eq!(
        w.peers[ana].sink.0.len(),
        1,
        "a team member's call runs on the owner's machine"
    );
    // Eve (in the chat but not in T) calls: refused.
    w.peers[eve]
        .s
        .send_prompt("@bot hi", &m(&["bot"]), w.now)
        .unwrap();
    w.settle();
    assert!(refused(&mut w, ana, "bot"), "outside the team is refused");
    assert_eq!(w.peers[ana].sink.0.len(), 1);
    // A machine that does not hold the team chain fails closed too.
    let mut w2 = World::new(Policy::default());
    let a2 = w2.add(2, "ana", "Ana");
    let b2 = w2.add(3, "bo", "Bo");
    member_agent(
        &mut w2,
        a2,
        "ana",
        "bot",
        Some(BotGrant::Team { team: "t1".into() }),
    );
    w2.settle();
    w2.peers[b2]
        .s
        .send_prompt("@bot hi", &m(&["bot"]), w2.now)
        .unwrap();
    w2.settle();
    assert!(
        refused(&mut w2, a2, "bot"),
        "no chain on the owner's machine: the grant cannot be proved"
    );
}
