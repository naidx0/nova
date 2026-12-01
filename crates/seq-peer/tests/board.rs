//! The chat's task board: every change is an entry in the host's log, so the host's order decides who holds an item
//! and every machine folds the same board. Two claims sent at once leave one holder everywhere; a claim that is not
//! renewed frees the item; the board is there again after every machine restarts.
use crate::common::{key, World, CHAT, T0};
use seq_peer::board::{Board, BoardOp, BOARD_ITEMS_MAX, CLAIM_MS};
use seq_peer::consent::Consent;
use seq_peer::id::Identity;
use seq_peer::member::{MemberEvent, MemberSession};
use seq_peer::transport::{Received, Route};
use seq_peer::wire::{Frame, Payload, SignedEnvelope, MAX_AUTHORED_BYTES};
use seq_peer::{Policy, Transport};

fn add(id: &str) -> BoardOp {
    BoardOp::Add {
        id: id.into(),
        title: format!("do {id}"),
        blocked_by: vec![],
    }
}

fn claim(id: &str) -> BoardOp {
    BoardOp::Claim {
        id: id.into(),
        agent: None,
    }
}

/// The one board every machine has, after checking they are the same.
fn board(w: &World) -> Board {
    let b = w.host.board().clone();
    for p in &w.peers {
        assert_eq!(p.s.board(), &b, "a member's copy differs from the host's");
    }
    b
}

fn holder(w: &World, id: &str) -> Option<String> {
    let b = board(w);
    b.item(id).unwrap().claim.as_ref().map(|c| c.person.clone())
}

#[test]
fn two_claims_sent_at_once_leave_one_holder_on_every_machine() {
    let mut w = World::new(Policy::default());
    let (ana, bo) = (w.add(2, "ana", "Ana"), w.add(3, "bo", "Bo"));
    w.host.board_op(add("t1"), w.now).unwrap();
    w.host.board_op(add("t2"), w.now).unwrap();
    w.settle();
    assert_eq!(board(&w).items.len(), 2);
    for i in [ana, bo] {
        w.peers[i].s.take_events();
    }
    // Neither has heard of the other's claim when it sends its own.
    w.peers[bo].s.board_op(claim("t1"), w.now).unwrap();
    w.peers[ana].s.board_op(claim("t1"), w.now).unwrap();
    w.peers[ana].s.board_op(claim("t2"), w.now).unwrap();
    w.settle();
    let won = holder(&w, "t1").expect("one of them holds it");
    assert!(won == "ana" || won == "bo", "{won}");
    assert_eq!(holder(&w, "t2").as_deref(), Some("ana"), "control: no race");
    // Each machine saw one claim of t1 come out of the log, the winner's: the other never became an entry.
    for i in [ana, bo] {
        let claims: Vec<String> = (w.peers[i].s.take_events().into_iter())
            .filter_map(|e| match e {
                MemberEvent::Board { by, op, .. } if op == claim("t1") => Some(by),
                _ => None,
            })
            .collect();
        assert_eq!(claims, std::slice::from_ref(&won));
    }
    // The loser may not finish it; the holder may, and then nobody claims it.
    let (winner, loser) = if won == "ana" { (ana, bo) } else { (bo, ana) };
    let done = BoardOp::Done { id: "t1".into() };
    w.peers[loser].s.board_op(done.clone(), w.now).unwrap();
    w.settle();
    assert!(!board(&w).item("t1").unwrap().done);
    w.peers[winner].s.board_op(done, w.now).unwrap();
    w.settle();
    assert!(board(&w).item("t1").unwrap().done);
    assert!(w.host.board_op(claim("t1"), w.now).is_err());
}

#[test]
fn a_claim_that_is_not_renewed_frees_the_item() {
    let mut w = World::new(Policy::default());
    let (ana, bo) = (w.add(2, "ana", "Ana"), w.add(3, "bo", "Bo"));
    w.host.board_op(add("t1"), w.now).unwrap();
    w.peers[ana].s.board_op(claim("t1"), w.now).unwrap();
    w.settle();
    // Renewed halfway, it still holds when the first claim would have run out.
    w.run_for(CLAIM_MS / 2, 30_000);
    w.peers[ana].s.board_op(claim("t1"), w.now).unwrap();
    w.settle();
    w.run_for(CLAIM_MS / 2 + 60_000, 30_000);
    w.peers[bo].s.board_op(claim("t1"), w.now).unwrap();
    w.settle();
    assert_eq!(holder(&w, "t1").as_deref(), Some("ana"), "renewed");
    // Not renewed again, the next claim after it runs out takes it, on every machine.
    w.run_for(CLAIM_MS, 30_000);
    w.peers[bo].s.board_op(claim("t1"), w.now).unwrap();
    w.settle();
    assert_eq!(holder(&w, "t1").as_deref(), Some("bo"));
    // A machine that was away folds each entry at the host's time for it, not at its own clock: it comes back long
    // after both claims and has the same holder as everyone.
    let k = key(w.peers[ana].seed);
    w.hub.disconnect(k);
    w.settle();
    w.run_for(CLAIM_MS, 30_000);
    w.host.board_op(claim("t1"), w.now).unwrap();
    w.run_for(CLAIM_MS, 30_000);
    w.peers[bo].s.board_op(claim("t1"), w.now).unwrap();
    w.settle();
    w.run_for(3 * CLAIM_MS, 30_000);
    w.peers[ana].t = w.hub.connect(k);
    w.run_for(6_000, 1_000);
    assert_eq!(holder(&w, "t1").as_deref(), Some("bo"));
}

#[test]
fn the_board_is_there_after_every_machine_restarts() {
    let mut w = World::new(Policy::default());
    let (ana, bo) = (w.add(2, "ana", "Ana"), w.add(3, "bo", "Bo"));
    w.host.board_op(add("t1"), w.now).unwrap();
    w.host.board_op(add("t2"), w.now).unwrap();
    w.peers[ana].s.board_op(claim("t1"), w.now).unwrap();
    w.settle();
    let before = board(&w);
    assert_eq!(before.items.len(), 2);
    for (i, seed) in [(ana, 2), (bo, 3)] {
        let json = serde_json::to_string(&w.peers[i].s.saved()).unwrap();
        let id = Identity::from_seed(&[seed; 32]);
        let mut back =
            MemberSession::restore(id.clone(), serde_json::from_str(&json).unwrap()).unwrap();
        back.set_consent(Consent::acknowledge(&id, T0)).unwrap();
        w.peers[i].s = back;
        w.reconnect(i);
    }
    w.restart_host(|_| {});
    assert_eq!(
        board(&w),
        before,
        "the same board, the claim's time included"
    );
    // It still works: the holder finishes, and the other item is taken.
    w.peers[ana]
        .s
        .board_op(BoardOp::Done { id: "t1".into() }, w.now)
        .unwrap();
    w.peers[bo].s.board_op(claim("t2"), w.now).unwrap();
    w.settle();
    let after = board(&w);
    assert!(after.item("t1").unwrap().done);
    assert_eq!(holder(&w, "t2").as_deref(), Some("bo"));
    // A save from before the board loads with an empty one.
    let mut old = World::new(Policy::default());
    old.host.board_op(add("t1"), old.now).unwrap();
    old.restart_host(|v| {
        assert!(v.as_object_mut().unwrap().remove("board").is_some());
    });
    assert!(old.host.board().items.is_empty());
}

/// A person let in after the board has tasks did not get the entries that made them: the host's welcome carries the
/// board as it stands, and their copy folds every later change like everyone's.
#[test]
fn a_person_who_joins_later_has_the_board_as_it_stands() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    w.host.board_op(add("t1"), w.now).unwrap();
    w.host.board_op(add("t2"), w.now).unwrap();
    w.peers[ana].s.board_op(claim("t1"), w.now).unwrap();
    w.settle();
    let bo = w.add(3, "bo", "Bo");
    w.settle();
    assert_eq!(board(&w).items.len(), 2);
    assert_eq!(holder(&w, "t1").as_deref(), Some("ana"));
    w.peers[bo].s.board_op(claim("t2"), w.now).unwrap();
    w.peers[ana]
        .s
        .board_op(BoardOp::Done { id: "t1".into() }, w.now)
        .unwrap();
    w.settle();
    assert_eq!(holder(&w, "t2").as_deref(), Some("bo"));
    assert!(board(&w).item("t1").unwrap().done);
}

/// Away while the host dropped more entries than it keeps, board changes among them: back, the welcome's board
/// replaces the stale copy, and the entries the host still has are not folded into it a second time.
#[test]
fn a_member_back_past_dropped_entries_has_the_board_as_it_stands() {
    let mut w = World::new(Policy::default());
    let (ana, bo) = (w.add(2, "ana", "Ana"), w.add(3, "bo", "Bo"));
    w.host.board_op(add("t1"), w.now).unwrap();
    w.peers[bo].s.board_op(claim("t1"), w.now).unwrap();
    w.settle();
    let k = key(w.peers[bo].seed);
    w.hub.disconnect(k);
    w.settle();
    // Dropped while Bo is away: his claim is let go, Ana takes the task, and a second task is added.
    w.host.board_op(add("t2"), w.now).unwrap();
    w.run_for(CLAIM_MS, 30_000);
    w.peers[ana].s.board_op(claim("t1"), w.now).unwrap();
    w.settle();
    for n in 0..=seq_peer::host::LOG_KEEP {
        w.host.board_op(claim("t2"), w.now).unwrap();
        if n % 32 == 0 {
            w.settle();
        }
    }
    w.settle();
    // Still in the log when Bo is back, and already in the welcome's board: a release he must not fold again.
    w.peers[ana]
        .s
        .board_op(BoardOp::Release { id: "t1".into() }, w.now)
        .unwrap();
    w.settle();
    w.peers[bo].s.take_events();
    w.peers[bo].t = w.hub.connect(k);
    let (mut resets, mut folded) = (0, 0);
    let mut count = |w: &mut World| {
        for e in w.peers[bo].s.take_events() {
            match e {
                MemberEvent::BoardReset => resets += 1,
                MemberEvent::Board { .. } => folded += 1,
                MemberEvent::Dropped { why } => panic!("{why}"),
                _ => {}
            }
        }
        resets
    };
    // His machine restarts right after the Welcome, with most kept entries still to come: the save says which of
    // them the board already has.
    for _ in 0..50 {
        w.host.pump(&mut w.ht, &mut w.hsink, w.now);
        let p = &mut w.peers[bo];
        p.s.pump(&mut p.t, &mut p.sink, w.now);
        if count(&mut w) > 0 {
            break;
        }
    }
    let json = serde_json::to_string(&w.peers[bo].s.saved()).unwrap();
    assert!(
        w.peers[bo].s.saved().upto < w.host.head(),
        "control: still catching up"
    );
    let id = Identity::from_seed(&[3; 32]);
    let mut back =
        MemberSession::restore(id.clone(), serde_json::from_str(&json).unwrap()).unwrap();
    back.set_consent(Consent::acknowledge(&id, T0)).unwrap();
    w.peers[bo].s = back;
    w.reconnect(bo);
    w.run_for(6_000, 1_000);
    count(&mut w);
    assert_eq!(
        (resets, folded),
        (1, 0),
        "the board came whole, once, and no kept entry was folded into it"
    );
    assert_eq!(board(&w).items.len(), 2);
    assert_eq!(holder(&w, "t1"), None);
    assert_eq!(holder(&w, "t2").as_deref(), Some("alex"));
    w.peers[bo].s.board_op(claim("t1"), w.now).unwrap();
    w.settle();
    assert_eq!(holder(&w, "t1").as_deref(), Some("bo"));
}

/// The Welcome the host answers member `i` with when its machine says it has no entry yet, as it travels. Nothing
/// else is waiting for that machine when this is called, and the Welcome is taken off its link before it reads it.
fn welcome_from_the_start(w: &mut World, i: usize, name: &str) -> Vec<u8> {
    let hello = Payload {
        chat: CHAT.into(),
        seq: 0,
        sent_at: w.now,
        frame: Frame::Hello {
            name: name.into(),
            resume_after: 0,
            next_seq: w.peers[i].s.saved().seq + 1,
            invite: None,
            person_id: Some(name.to_lowercase()),
        },
    };
    let id = Identity::from_seed(&[w.peers[i].seed; 32]);
    let bytes = SignedEnvelope::seal(&id, &hello).unwrap().to_bytes();
    w.peers[i]
        .t
        .send(&Route::Peer(w.host.key()), bytes)
        .unwrap();
    for _ in 0..4 {
        w.host.pump(&mut w.ht, &mut w.hsink, w.now);
    }
    let mut welcome = None;
    while let Some(r) = w.peers[i].t.try_recv() {
        let Received::Frame { bytes, .. } = r else {
            continue;
        };
        if let Frame::Welcome { board, .. } = SignedEnvelope::open(&bytes).unwrap().payload.frame {
            assert!(board.is_some(), "a machine with no entry gets the board");
            welcome = Some(bytes);
        }
    }
    welcome.expect("the host welcomes the machine")
}

/// A Welcome that arrives late, after this machine folded newer entries, does not put an older board back.
#[test]
fn an_older_welcomes_board_does_not_undo_newer_entries() {
    let mut w = World::new(Policy::default());
    let bo = w.add(3, "bo", "Bo");
    w.host.board_op(add("t1"), w.now).unwrap();
    w.settle();
    let old = welcome_from_the_start(&mut w, bo, "Bo");
    w.host.board_op(claim("t1"), w.now).unwrap();
    w.settle();
    assert_eq!(holder(&w, "t1").as_deref(), Some("alex"));
    w.ht.send(&Route::Peer(key(3)), old).unwrap();
    w.settle();
    assert_eq!(
        holder(&w, "t1").as_deref(),
        Some("alex"),
        "the late Welcome's board had no claim"
    );
}

/// The fullest board there can be, every task as long as a task may be, still reaches a person who joins: the
/// Welcome that carries it fits in one frame.
#[test]
fn the_fullest_board_still_fits_the_welcome_of_a_person_who_joins() {
    let mut w = World::new(Policy::default());
    let id = |n: usize| format!("{n:03}{}", "i".repeat(seq_peer::board::BOARD_ID_MAX - 3));
    for n in 0..BOARD_ITEMS_MAX {
        let task = BoardOp::Add {
            id: id(n),
            title: "t".repeat(seq_peer::board::BOARD_TITLE_MAX),
            blocked_by: (n.saturating_sub(seq_peer::board::BOARD_BLOCKERS_MAX)..n)
                .map(id)
                .collect(),
        };
        w.host.board_op(task, w.now).unwrap();
    }
    let bo = w.add(3, "bo", "Bo");
    w.settle();
    assert_eq!(board(&w).items.len(), BOARD_ITEMS_MAX);
    let welcome = welcome_from_the_start(&mut w, bo, "Bo").len();
    assert!(welcome <= MAX_AUTHORED_BYTES, "a Welcome of {welcome} B");
    assert!(
        welcome > 200_000,
        "control: the board is in it ({welcome} B)"
    );
}
