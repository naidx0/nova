//! Ticket 832 (L1): a restored host takes each key's `backdated` bound from the kept log's last entry letting that key
//! in, never from the saved `joined_at`. A restore of a save that did not know a join fills it with the restart's head;
//! read back by the next restore, that turned a never-removed person's own entries into an earlier membership (her next
//! frame refused `backdated`), and a save without `joined_at` held a person let in again to nothing.
use crate::common::{key, World, CHAT};
use seq_peer::id::Identity;
use seq_peer::roster::{Access, MemberOp};
use seq_peer::transport::{Received, Route};
use seq_peer::wire::{Frame, Payload, ReceiptState, SignedEnvelope};
use seq_peer::{Policy, Transport};
use serde_json::{json, Value};

/// The save the first restart reads, by name. All but "as saved" are from before `joined_at` and the bound were saved.
const SAVES: [&str; 3] = [
    "as saved",
    "before the join was saved",
    "its log starts after the joins",
];

/// How many times the host restarts, and whether Ana writes between two restarts.
const ORDERS: [(usize, bool); 3] = [(1, false), (2, false), (2, true)];

/// Change the save into the one `save` names.
fn age(saved: &mut Value, save: &str) {
    if save == "as saved" {
        return;
    }
    saved.as_object_mut().unwrap().remove("left_at");
    for p in saved["peers"].as_array_mut().unwrap() {
        let p = p.as_object_mut().unwrap();
        p.remove("joined_at");
        p.remove("latest_at");
    }
}

fn say(w: &mut World, text: &str) {
    w.host.local_text(text, &[], &mut w.hsink, w.now).unwrap();
    w.settle();
}

fn refusal(w: &World, i: usize, of: u64) -> Option<String> {
    let v = serde_json::to_value(w.peers[i].s.receipt(of)?).ok()?;
    v["refusal"]["why"].as_str().map(String::from)
}

/// Ana is let in and never removed. Bo is let in, removed, and let in again a minute later; two texts are written while
/// he is out. Both wrote at `t` (Bo in his first membership), nobody has history access. Returns the world, Ana, Bo,
/// `t`, and the first log entry after both first joins.
fn world() -> (World, usize, usize, i64, u64) {
    let mut w = World::new(Policy::default());
    let history_off = MemberOp::SetDefaults {
        access: Access {
            history: false,
            mode: None,
        },
    };
    w.host.local_op(history_off, w.now).unwrap();
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    let front = w.host.head() + 1;
    let t = w.now;
    w.peers[ana].s.send_text("ana one", &[], t).unwrap();
    w.peers[bo].s.send_text("bo first", &[], t).unwrap();
    w.settle();
    let remove = serde_json::from_value(json!({"op": "remove", "member_id": "bo"})).unwrap();
    w.host.local_op(remove, w.now).unwrap();
    w.settle();
    assert!(w.host.roster().person("bo").is_none());
    w.hub.disconnect(key(3));
    w.peers.remove(bo);
    say(&mut w, "out 0;");
    say(&mut w, "out 1;");
    w.now += 60_000;
    w.invite("again");
    let bo = w.join(3, "bo", "Bo", Some("again"), Policy::default());
    if w.host.roster().person("bo").is_none() {
        w.host.admit(&key(3), w.now).unwrap();
        w.settle();
    }
    assert!(w.host.roster().person("bo").is_some());
    let s = w.peers[bo].s.send_text("bo again", &[], w.now).unwrap();
    w.settle();
    assert_eq!(w.peers[bo].s.receipt(s), Some(&ReceiptState::Stored));
    say(&mut w, "back 0;");
    (w, ana, bo, t, front)
}

/// The host restarts as `order` says, the first time from the save `save` names. Ana's frame between two restarts, if
/// she writes one, is dated `t`: whether it was stored.
fn restarts(
    w: &mut World,
    save: &str,
    order: (usize, bool),
    ana: usize,
    t: i64,
    front: u64,
) -> bool {
    let mut stored = true;
    for r in 0..order.0 {
        if r > 0 {
            w.restart_host(|_| {});
            continue;
        }
        let first = if save == "its log starts after the joins" {
            front
        } else {
            0
        };
        w.restart_host_from(first, |s| age(s, save));
        if order.1 {
            let s = w.peers[ana].s.send_text("ana between", &[], t).unwrap();
            w.settle();
            stored = w.peers[ana].s.receipt(s) == Some(&ReceiptState::Stored);
        }
    }
    stored
}

/// Peer `i`'s machine connects and says Hello by hand as if it had nothing, then asks for everything again: every
/// frame the host answers with, as text.
fn everything_sent_to(w: &mut World, i: usize, person: &str) -> String {
    let seed = w.peers[i].seed;
    w.hub.disconnect(key(seed));
    w.settle();
    w.peers[i].t = w.hub.connect(key(seed));
    let id = Identity::from_seed(&[seed; 32]);
    let frames = [
        Frame::Hello {
            name: person.into(),
            resume_after: 0,
            next_seq: w.peers[i].s.saved().seq + 1,
            invite: None,
            person_id: Some(person.into()),
        },
        Frame::LogAck {
            upto: 0,
            resend: true,
        },
    ];
    let mut raw = String::new();
    for frame in frames {
        let p = Payload {
            chat: CHAT.into(),
            seq: 0,
            sent_at: w.now,
            frame,
        };
        let bytes = SignedEnvelope::seal(&id, &p).unwrap().to_bytes();
        let host = Route::Peer(w.host.key());
        Transport::send(&mut w.peers[i].t, &host, bytes).unwrap();
        for _ in 0..5 {
            w.host.pump(&mut w.ht, &mut w.hsink, w.now);
        }
        while let Some(r) = Transport::try_recv(&mut w.peers[i].t) {
            if let Received::Frame { bytes, .. } = r {
                raw.push_str(&String::from_utf8_lossy(&bytes));
            }
        }
    }
    raw
}

#[test]
fn a_person_never_removed_is_held_to_no_earlier_membership_however_often_the_host_restarts() {
    for save in SAVES {
        for order in ORDERS {
            let (mut w, ana, _bo, t, front) = world();
            let between = restarts(&mut w, save, order, ana, t, front);
            assert!(between, "{save}, {order:?}: between the restarts");
            // In the same millisecond as her first frame, and before it (her clock was fast, then set right): every
            // machine takes a frame of the same membership by its number, whatever its time.
            for at in [t, t - 30_000] {
                let s = w.peers[ana].s.send_text("ana next", &[], at).unwrap();
                w.settle();
                assert_eq!(
                    (w.peers[ana].s.receipt(s), refusal(&w, ana, s)),
                    (Some(&ReceiptState::Stored), None),
                    "{save}, {order:?}: Ana, never removed, dated {}",
                    at - t
                );
            }
        }
    }
}

#[test]
fn a_person_let_in_again_is_held_to_the_first_membership_and_sent_nothing_from_the_time_out() {
    for save in SAVES {
        for order in ORDERS {
            let (mut w, ana, bo, t, front) = world();
            restarts(&mut w, save, order, ana, t, front);
            // Dated at his first membership's latest frame: every machine that took that one drops this one, so it is
            // never stored under his name.
            let head = w.host.head();
            let s = w.peers[bo].s.send_text("bo dated back", &[], t).unwrap();
            w.settle();
            assert_eq!(
                (refusal(&w, bo, s).as_deref(), w.host.head()),
                (Some("backdated"), head),
                "{save}, {order:?}: Bo, let in again, dated at his first membership"
            );
            // Control: dated now, his frame is stored.
            let s = w.peers[bo].s.send_text("bo now", &[], w.now).unwrap();
            w.settle();
            assert_eq!(
                w.peers[bo].s.receipt(s),
                Some(&ReceiptState::Stored),
                "{save}, {order:?}"
            );
            // Whatever his machine says it has, nothing written while he was out is sent to it.
            let sent = everything_sent_to(&mut w, bo, "bo");
            assert!(
                !sent.contains("out 0;") && !sent.contains("out 1;"),
                "{save}, {order:?}: sent what was written while he was out"
            );
            // Control (the search finds a text that is sent): the save that knows his join sends what came after it.
            if save == "as saved" {
                assert!(sent.contains("back 0;"), "{order:?}: {sent}");
            }
        }
    }
}
