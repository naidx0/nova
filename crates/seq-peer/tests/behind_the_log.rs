//! A machine that stays online but falls further behind than the entries the host keeps: the entry it waits for is
//! gone, so the host welcomes it past the gap and it carries on, where it once waited until it reconnected.
use crate::common::World;
use seq_peer::board::BoardOp;
use seq_peer::host::LOG_KEEP;
use seq_peer::member::MemberEvent;
use seq_peer::Policy;

#[test]
fn an_online_machine_behind_the_kept_log_is_taken_past_the_gap() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let task = |n: usize| BoardOp::Add {
        id: format!("t{n}"),
        title: "a task".into(),
        blocked_by: vec![],
    };
    w.host.board_op(task(0), w.now).unwrap();
    w.settle();
    assert_eq!(
        w.peers[ana].s.upto(),
        w.host.head(),
        "control: in step before the burst"
    );
    w.peers[ana].s.take_events();
    // More entries than the host keeps, before Ana's machine is sent any of them.
    let claim = BoardOp::Claim {
        id: "t0".into(),
        agent: None,
    };
    for _ in 0..=LOG_KEEP + 1 {
        w.host.board_op(claim.clone(), w.now).unwrap();
    }
    w.host.board_op(task(1), w.now).unwrap();
    w.run_for(20_000, 500);
    assert_eq!(w.peers[ana].s.upto(), w.host.head());
    assert_eq!(w.peers[ana].s.board(), w.host.board());
    let missed: Vec<(u64, u64)> = (w.peers[ana].s.take_events().into_iter())
        .filter_map(|e| match e {
            MemberEvent::Missed { from, to } => Some((from, to)),
            _ => None,
        })
        .collect();
    assert_eq!(missed.len(), 1, "told once what it missed: {missed:?}");
}
