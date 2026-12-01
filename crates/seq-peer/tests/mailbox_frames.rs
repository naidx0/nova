//! A frame that waited in a mailbox (`seq_peer::mailbox`) while its machine was off: the receiving session takes it
//! once, as if it had come over the link, and the sender's own resend after both are back changes nothing.
use crate::common::{key, World, T0};
use seq_peer::id::Identity;
use seq_peer::member::{MemberEvent, MemberSaved, MemberSession};
use seq_peer::prompt::VecSink;
use seq_peer::wire::ReceiptState;
use seq_peer::{Consent, HostEvent};

fn host_texts(evs: &[HostEvent], text: &str) -> usize {
    evs.iter()
        .filter(|e| matches!(e, HostEvent::Message { text: t, .. } if t == text))
        .count()
}

fn member_texts(evs: &[MemberEvent]) -> Vec<String> {
    evs.iter()
        .filter_map(|e| match e {
            MemberEvent::Message { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// A member's machine closes: its save through JSON, as the app stores it.
fn close(w: &World, i: usize) -> MemberSaved {
    serde_json::from_str(&serde_json::to_string(&w.peers[i].s.saved()).unwrap()).unwrap()
}

fn reopen(seed: u8, saved: MemberSaved) -> MemberSession {
    let id = Identity::from_seed(&[seed; 32]);
    let mut s = MemberSession::restore(id.clone(), saved).unwrap();
    s.set_consent(Consent::acknowledge(&id, T0)).unwrap();
    s
}

#[test]
fn a_frame_written_while_the_host_was_off_reaches_it_from_the_mailbox_once() {
    let mut w = World::new(seq_peer::Policy::default());
    let ana = w.add(2, "ana", "Ana");
    // Alex's computer is off. Ana writes; her frame waits in her outbox (and goes to Alex's mailbox).
    w.hub.disconnect(w.host.key());
    w.settle();
    let away = w.peers[ana]
        .s
        .send_text("kept for you", &[], w.now)
        .unwrap();
    let (seq, frame) = w.peers[ana]
        .s
        .outbox()
        .map(|(s, b)| (s, b.to_vec()))
        .next()
        .expect("the frame waits in the outbox");
    assert_eq!(seq, away);
    // Ana's computer turns off too.
    let saved = close(&w, ana);
    w.hub.disconnect(key(2));
    // Alex's computer starts while Ana's is off, and takes its mailbox: the frame, then the same frame again.
    w.restart_host(|_| {});
    w.host.take_events();
    let mut sink = VecSink::default();
    w.host.handle(key(2), &frame, &mut sink, w.now);
    w.host.handle(key(2), &frame, &mut sink, w.now);
    assert_eq!(
        host_texts(&w.host.take_events(), "kept for you"),
        1,
        "shown once"
    );
    // Ana's computer starts: its outbox goes out again, the host answers from its receipts, the outbox clears.
    w.peers[ana].s = reopen(2, saved);
    assert_eq!(w.peers[ana].s.outbox_len(), 1);
    w.peers[ana].t = w.hub.connect(key(2));
    w.run_for(4_000, 250);
    assert_eq!(w.peers[ana].s.outbox_len(), 0, "the receipt cleared it");
    assert_eq!(
        w.peers[ana].s.receipt(away),
        Some(&ReceiptState::Stored),
        "stored, as the host first answered"
    );
    assert_eq!(
        host_texts(&w.host.take_events(), "kept for you"),
        0,
        "never twice"
    );
}

#[test]
fn what_the_host_owes_a_machine_that_is_off_survives_a_restart_and_is_taken_once() {
    let mut w = World::new(seq_peer::Policy::default());
    let ana = w.add(2, "ana", "Ana");
    w.host
        .local_text("seen live", &[], &mut w.hsink, w.now)
        .unwrap();
    w.settle();
    assert_eq!(member_texts(&w.peers[ana].s.take_events()), ["seen live"]);
    let head = w.host.head();
    assert!(w.host.owed(&key(2), 64).is_empty(), "Ana has everything");
    // Ana's computer is off; Alex writes twice.
    let saved = close(&w, ana);
    w.hub.disconnect(key(2));
    w.settle();
    assert!(!w.host.is_online(&key(2)));
    w.host.local_text("one", &[], &mut w.hsink, w.now).unwrap();
    w.host.local_text("two", &[], &mut w.hsink, w.now).unwrap();
    let owed: Vec<u64> = w.host.owed(&key(2), 64).iter().map(|(s, _)| *s).collect();
    assert_eq!(owed, [head + 1, head + 2]);
    // Alex's computer restarts: it still owes Ana exactly those two, not the whole log.
    w.restart_host(|_| {});
    let owed = w.host.owed(&key(2), 64);
    assert_eq!(
        owed.iter().map(|(s, _)| *s).collect::<Vec<_>>(),
        [head + 1, head + 2]
    );
    assert_eq!(w.host.owed(&key(2), 1).len(), 1, "at most max");
    // Alex's computer turns off; Ana's starts and takes them from her mailbox, twice over.
    w.hub.disconnect(w.host.key());
    let mut s = reopen(2, saved);
    let mut sink = VecSink::default();
    for (_, frame) in owed.iter().chain(owed.iter()) {
        s.handle(w.host.key(), frame, &mut sink, w.now);
    }
    assert_eq!(member_texts(&s.take_events()), ["one", "two"]);
    assert_eq!(s.upto(), head + 2);
    // Both are back: nothing is shown again.
    w.peers[ana].s = s;
    w.ht = w.hub.connect(w.host.key());
    w.peers[ana].t = w.hub.connect(key(2));
    w.run_for(4_000, 250);
    assert!(member_texts(&w.peers[ana].s.take_events()).is_empty());
    assert!(w.host.owed(&key(2), 64).is_empty(), "Ana acked them");
}
