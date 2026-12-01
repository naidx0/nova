//! Guest links (Max, Nov 24 2026): on the machine that runs an agent, a prompt from someone its person trusts (a friend
//! or a teammate) runs at once; a link guest's (anyone else in the chat) waits for the owner. Trust is local policy:
//! nothing on the wire says who is trusted.
use crate::common::{key, World};
use seq_peer::wire::HoldWhy;
use seq_peer::{Inbound, Policy};
use sequence_core::group::ChatMember;
use serde_json::{json, Value};
use std::collections::BTreeSet;

fn de<T: serde::de::DeserializeOwned>(v: Value) -> T {
    serde_json::from_value(v).unwrap()
}

/// Alex hosts with his Claude; Ana brings her Codex (it runs on her machine); Bo is in the chat.
fn world() -> (World, usize, usize) {
    let mut w = World::new(Policy::default());
    w.host_agent("claude");
    let (ana, bo) = (w.add(2, "ana", "Ana"), w.add(3, "bo", "Bo"));
    let codex = ChatMember::agent(
        "codex",
        "Codex",
        "codex",
        de(json!({"how": "local_of", "owner": "ana"})),
    );
    let op = de(json!({"op": "add_agent", "member": codex, "attribution": null}));
    w.peers[ana].s.send_op(op, w.now).unwrap();
    w.settle();
    (w, ana, bo)
}

/// Bo prompts `agent`; how many prompts ran on Ana's machine and how many wait there.
fn bo_prompts_codex(w: &mut World, ana: usize, bo: usize, text: &str) -> (usize, usize) {
    w.peers[bo]
        .s
        .send_prompt(text, &["codex".into()], w.now)
        .unwrap();
    w.settle();
    (w.peers[ana].sink.0.len(), w.peers[ana].s.held().len())
}

fn keys(seeds: &[u8]) -> BTreeSet<seq_peer::KeyId> {
    seeds.iter().map(|s| key(*s)).collect()
}

#[test]
fn a_friends_prompt_runs_at_once_and_a_link_guests_waits_for_the_owner() {
    let (mut w, ana, bo) = world();
    // Bo is Ana's friend: his prompt to her Codex runs on her machine at once.
    w.peers[ana].s.set_trusted(keys(&[1, 3]));
    assert_eq!(
        bo_prompts_codex(&mut w, ana, bo, "@codex check the build"),
        (1, 0)
    );
    // Bo is not (he came in on a link): the same prompt waits for Ana, and nothing more runs.
    w.peers[ana].s.set_trusted(keys(&[1]));
    assert_eq!(
        bo_prompts_codex(&mut w, ana, bo, "@codex and the tests"),
        (1, 1)
    );
    let (id, p) = w.peers[ana].s.held()[0].clone();
    assert_eq!((p.from.as_str(), p.agent.as_str()), ("bo", "codex"));
    assert_eq!(w.peers[ana].s.held_why(id), HoldWhy::AwaitingOwner);
    // The owner runs it: only then does it reach the runner.
    let a = &mut w.peers[ana];
    a.s.release(id, &mut a.sink).unwrap();
    assert_eq!(
        (w.peers[ana].sink.0.len(), w.peers[ana].s.held().len()),
        (2, 0)
    );
}

#[test]
fn the_hosts_own_agent_holds_a_guest_too() {
    let (mut w, _ana, bo) = world();
    w.host.set_trusted(keys(&[2]));
    w.peers[bo]
        .s
        .send_prompt("@claude summarize", &["claude".into()], w.now)
        .unwrap();
    w.settle();
    assert_eq!(
        (w.hsink.0.len(), w.host.held().len()),
        (0, 1),
        "Bo is a guest on Alex's machine"
    );
    w.host.set_trusted(keys(&[2, 3]));
    w.peers[bo]
        .s
        .send_prompt("@claude again", &["claude".into()], w.now)
        .unwrap();
    w.settle();
    assert_eq!(
        (w.hsink.0.len(), w.host.held().len()),
        (1, 1),
        "a friend's prompt runs"
    );
}

/// Controls: the owner's override wins over the tier both ways, a guest tier of refuse refuses, and a machine whose app
/// never said whom it trusts keeps today's rule (everyone in the roster runs).
#[test]
fn an_override_wins_and_an_unset_trust_keeps_the_old_rule() {
    let (mut w, ana, bo) = world();
    assert_eq!(
        bo_prompts_codex(&mut w, ana, bo, "@codex one"),
        (1, 0),
        "no trust set: as before"
    );
    w.peers[ana].s.set_trusted(keys(&[1]));
    let mut p = Policy::default();
    p.per_member.insert("bo".into(), Inbound::Allow);
    w.peers[ana].s.set_policy(p);
    assert_eq!(
        bo_prompts_codex(&mut w, ana, bo, "@codex two"),
        (2, 0),
        "Ana let this guest in"
    );
    let p = Policy {
        guests: Inbound::Refuse,
        ..Policy::default()
    };
    w.peers[ana].s.set_policy(p);
    assert_eq!(
        bo_prompts_codex(&mut w, ana, bo, "@codex three"),
        (2, 0),
        "guests refused: nothing runs or waits"
    );
    w.peers[ana].s.set_trusted(keys(&[1, 3]));
    let mut p = Policy::default();
    p.per_member.insert("bo".into(), Inbound::Hold);
    w.peers[ana].s.set_policy(p);
    assert_eq!(
        bo_prompts_codex(&mut w, ana, bo, "@codex four"),
        (2, 1),
        "Ana holds this friend"
    );
}
