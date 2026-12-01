//! A run's receipt (what it did, summed by the machine that ran it) is sealed by that machine, ordered into the host
//! log and delivered to every machine with the same fingerprint, the asker's included. Fails closed: a receipt for an
//! agent someone else pays for, one that names another person, or one with a changed byte does nothing.
use crate::common::{World, CHAT};
use seq_peer::host::HostEvent;
use seq_peer::id::Identity;
use seq_peer::member::MemberEvent;
use seq_peer::roster::MemberOp;
use seq_peer::stream::PeerOutcomeKind;
use seq_peer::wire::{Frame, Payload, RunReceipt, SignedEnvelope, RUN_RECEIPT_MAX};
use seq_peer::Policy;
use sequence_core::group::{AgentOrigin, ChatMember};
use sequence_core::receipt::Receipt;

fn receipt(agent: &str, by: &str) -> RunReceipt {
    RunReceipt {
        run: "run-1".into(),
        agent: agent.into(),
        by: by.into(),
        outcome: PeerOutcomeKind::Finished,
        receipt: Receipt {
            tool_calls: [("Wrote".to_string(), 2)].into(),
            asks: 1,
            allowed: 1,
            files_written: vec!["src/a.rs".into()],
            asked_by: Some("alex".into()),
            ..Default::default()
        },
    }
}

fn member_receipts(w: &mut World, i: usize) -> Vec<RunReceipt> {
    (w.peers[i].s.take_events().into_iter())
        .filter_map(|e| match e {
            MemberEvent::RunReceipt { receipt, .. } => Some(receipt),
            _ => None,
        })
        .collect()
}

fn host_receipts(w: &mut World) -> Vec<RunReceipt> {
    (w.host.take_events().into_iter())
        .filter_map(|e| match e {
            HostEvent::RunReceipt { receipt, .. } => Some(receipt),
            _ => None,
        })
        .collect()
}

/// Ana, Bo and Cy in the owner Alex's chat, with the owner's agent `claude` and Ana's own `codex-ana`.
fn world() -> (World, usize, usize, usize) {
    let mut w = World::new(Policy::default());
    let (ana, bo, cy) = (
        w.add(2, "ana", "Ana"),
        w.add(3, "bo", "Bo"),
        w.add(4, "cy", "Cy"),
    );
    w.host_agent("claude");
    let origin = AgentOrigin::AddedBy { by: "ana".into() };
    let op = MemberOp::AddAgent {
        member: ChatMember::agent("codex-ana", "Codex", "codex", origin),
        attribution: None,
    };
    w.peers[ana].s.send_op(op, w.now).unwrap();
    w.settle();
    host_receipts(&mut w);
    for i in [ana, bo, cy] {
        member_receipts(&mut w, i);
    }
    (w, ana, bo, cy)
}

/// Seal `r` with the key of `seed` as that member's next frame and hand it to the host.
fn forge(w: &mut World, i: usize, seed: u8, r: RunReceipt, edit: impl FnOnce(&mut SignedEnvelope)) {
    let p = Payload {
        chat: CHAT.into(),
        seq: w.peers[i].s.saved().seq + 1,
        sent_at: w.now,
        frame: Frame::RunReceipt { receipt: r },
    };
    let mut e = SignedEnvelope::seal(&Identity::from_seed(&[seed; 32]), &p).unwrap();
    edit(&mut e);
    w.peers[i].s.raw_control(e.to_bytes());
    w.settle();
}

#[test]
fn a_runs_receipt_reaches_every_machine_under_its_runners_name() {
    let (mut w, ana, bo, _) = world();
    // Ana's machine ran her agent for Alex; the owner's machine ran its own.
    let mine = receipt("codex-ana", "someone else");
    w.peers[ana].s.post_run_receipt(mine, w.now).unwrap();
    w.host
        .post_run_receipt(receipt("claude", ""), w.now)
        .unwrap();
    w.settle();
    let want = [receipt("codex-ana", "ana"), receipt("claude", "alex")];
    let digests: Vec<String> = want.iter().map(RunReceipt::digest).collect();
    assert_ne!(digests[0], digests[1]);
    let mut at_host = host_receipts(&mut w);
    at_host.sort_by(|a, b| b.agent.cmp(&a.agent));
    assert_eq!(at_host, want, "the poster is named by its own machine");
    for i in [ana, bo] {
        let mut got = member_receipts(&mut w, i);
        got.sort_by(|a, b| b.agent.cmp(&a.agent));
        assert_eq!(got, want, "every member, the runner too");
        let seen: Vec<String> = got.iter().map(RunReceipt::digest).collect();
        assert_eq!(seen, digests, "the same fingerprint on every machine");
    }
}

#[test]
fn a_receipt_that_does_not_check_out_goes_nowhere() {
    let (mut w, ana, bo, cy) = world();
    let quiet = |w: &mut World| {
        host_receipts(w).is_empty()
            && [ana, bo, cy]
                .iter()
                .all(|i| member_receipts(w, *i).is_empty())
    };
    // An agent Bo does not pay for; one nobody has; one too large; the owner posting for Ana's.
    let mut big = receipt("codex-ana", "");
    big.receipt.files_written = vec!["a".repeat(RUN_RECEIPT_MAX)];
    let _ = w.peers[bo]
        .s
        .post_run_receipt(receipt("codex-ana", ""), w.now);
    let _ = w.peers[ana].s.post_run_receipt(big, w.now);
    let _ = w.peers[ana]
        .s
        .post_run_receipt(receipt("nobody", ""), w.now);
    assert!(w
        .host
        .post_run_receipt(receipt("codex-ana", ""), w.now)
        .is_err());
    w.settle();
    assert!(quiet(&mut w));
    // A byte changed after Ana's machine signed it. Control: the same frame unchanged lands on every machine.
    let honest = receipt("codex-ana", "ana");
    forge(&mut w, ana, 2, honest.clone(), |e| {
        e.body = e.body.replace("src/a.rs", "src/b.rs");
    });
    assert!(quiet(&mut w), "a body that no longer matches its signature");
    forge(&mut w, ana, 2, honest.clone(), |_| {});
    assert_eq!(host_receipts(&mut w), std::slice::from_ref(&honest));
    for i in [ana, bo, cy] {
        assert_eq!(member_receipts(&mut w, i), std::slice::from_ref(&honest));
    }
    // Bo's key naming Ana; Cy's key for the owner's agent.
    forge(&mut w, bo, 3, honest, |_| {});
    assert!(quiet(&mut w), "signed by another person's machine");
    forge(&mut w, cy, 4, receipt("claude", "cy"), |_| {});
    assert!(quiet(&mut w), "an agent the signer does not pay for");
}
