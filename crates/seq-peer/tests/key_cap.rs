//! Ticket 820: a chat has at most [`MAX_KEYS_EVER`] different keys over its whole life (its people plus everyone
//! removed). Before the cap, an admin letting a made-up key in that then leaves, once a second, was never refused: a
//! member's machine ended up holding a mark for each key until none was free (a new person's lines were then dropped
//! as replays), and the roster's `removed` list, which a Welcome carries and the host's save keeps once per membership
//! entry, grew without end.
use crate::common::{World, CHAT};
use seq_peer::host::LOG_KEEP;
use seq_peer::id::Identity;
use seq_peer::member::MemberEvent;
use seq_peer::roster::{Denied, MemberOp, MAX_KEYS_EVER};
use seq_peer::transport::{Received, Route};
use seq_peer::wire::{Frame, Payload, ReceiptState, Refusal, SignedEnvelope, MAX_AUTHORED_BYTES};
use seq_peer::{Policy, Transport};
use serde_json::json;

/// The marks a machine has room for are many more than the keys a chat may ever have.
const _: () = assert!(MAX_KEYS_EVER * 8 <= LOG_KEEP);

fn fake(n: u16) -> Identity {
    let mut b = [0xEE; 32];
    b[..2].copy_from_slice(&n.to_be_bytes());
    Identity::from_seed(&b)
}

fn admit(id: &str, n: u16) -> MemberOp {
    MemberOp::Admit {
        id: id.into(),
        name: "Made up".into(),
        key: fake(n).key(),
        access: None,
    }
}

fn keys_ever(w: &World) -> usize {
    w.host.roster().people.len() + w.host.roster().removed.len()
}

fn as_json<T: serde::Serialize>(v: &T) -> serde_json::Value {
    serde_json::to_value(v).unwrap()
}

/// The ticket's path, once: the owner lets made-up key `n` in, its machine says one line, and it is removed, a second
/// before the next. `Err` when the host did not let it in.
fn churn_one(w: &mut World, n: u16) -> Result<(), Denied> {
    let (who, id) = (fake(n), format!("m{n}"));
    w.host.local_op(admit(&id, n), w.now)?;
    let mut t = w.hub.connect(who.key());
    let body = json!({"kind": "text", "text": format!("hi from {id}"), "mentions": []});
    let env = json!({"v": 1, "id": format!("{id}-1"), "chat_id": CHAT, "from": id, "sent_at": w.now, "body": body});
    let frame = json!({"kind": "chat", "env": env});
    let p: Payload =
        serde_json::from_value(json!({"chat": CHAT, "seq": 1, "sent_at": w.now, "frame": frame}))
            .unwrap();
    let bytes = SignedEnvelope::seal(&who, &p).unwrap().to_bytes();
    t.send(&Route::Peer(w.host.key()), bytes).unwrap();
    w.settle();
    w.host
        .local_op(MemberOp::Remove { member_id: id }, w.now)
        .unwrap();
    w.settle();
    w.hub.disconnect(who.key());
    w.now += 1_000;
    Ok(())
}

/// Alex hosts, Ana is in, and the owner tries eight more made-up keys than the cap, one after another.
struct Churned {
    w: World,
    ana: usize,
    let_in: usize,
    refused: usize,
    /// Everything Ana's machine reported on the way.
    seen_by_ana: Vec<MemberEvent>,
}

fn churned() -> Churned {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let (mut let_in, mut refused, mut seen_by_ana) = (0, 0, vec![]);
    for n in 0..MAX_KEYS_EVER as u16 + 8 {
        match churn_one(&mut w, n) {
            Ok(()) => let_in += 1,
            Err(Denied::TooManyKeys) => refused += 1,
            Err(d) => panic!("key {n}: {d:?}"),
        }
        seen_by_ana.extend(w.peers[ana].s.take_events());
    }
    Churned {
        w,
        ana,
        let_in,
        refused,
        seen_by_ana,
    }
}

/// An honest roster can never fill a machine's marks: the churn stops at the cap (every further new key is refused at
/// admission), so Ana's machine holds at most one mark per key the chat ever had, far fewer than the `LOG_KEEP` it has
/// room for, and it showed the line of every key that was let in: none was dropped as a replay.
#[test]
fn key_churn_is_refused_at_the_cap_and_never_fills_a_machines_marks() {
    let c = churned();
    // Alex and Ana are two of the chat's keys.
    assert_eq!((c.let_in, c.refused), (MAX_KEYS_EVER - 2, 10));
    assert_eq!(keys_ever(&c.w), MAX_KEYS_EVER);
    let marks = c.w.peers[c.ana].s.saved().seen.len();
    assert!(marks <= MAX_KEYS_EVER, "{marks} marks");
    let shown = |e: &&MemberEvent| matches!(e, MemberEvent::Message { text, .. } if text.starts_with("hi from m"));
    assert_eq!(c.seen_by_ana.iter().filter(shown).count(), c.let_in);
    let replay =
        |e: &MemberEvent| matches!(e, MemberEvent::Dropped { why } if why.contains("replays"));
    assert!(!c.seen_by_ana.iter().any(replay));
    assert_eq!(
        as_json(c.w.peers[c.ana].s.roster().unwrap()),
        as_json(c.w.host.roster())
    );
}

/// What grows with the keys stops growing at the cap and stays small: the Welcome the host sends Ana (the frame as it
/// travels) is a small part of what one frame may be, and the host's save is a few MiB. The save keeps one roster per
/// kept membership entry, so at the very worst (all `LOG_KEEP` kept entries roster changes of a chat at the cap) it is
/// that many rosters: stated here from the roster's measured size.
#[test]
fn past_the_cap_the_welcome_and_the_save_stop_growing_and_stay_small() {
    let Churned { mut w, ana, .. } = churned();
    let hello = Payload {
        chat: CHAT.into(),
        seq: 0,
        sent_at: w.now,
        frame: Frame::Hello {
            name: "Ana".into(),
            resume_after: w.host.head(),
            next_seq: w.peers[ana].s.saved().seq + 1,
            invite: None,
            person_id: Some("ana".into()),
        },
    };
    let bytes = SignedEnvelope::seal(&Identity::from_seed(&[2; 32]), &hello)
        .unwrap()
        .to_bytes();
    w.peers[ana]
        .t
        .send(&Route::Peer(w.host.key()), bytes)
        .unwrap();
    for _ in 0..4 {
        w.host.pump(&mut w.ht, &mut w.hsink, w.now);
    }
    let mut welcome = None;
    while let Some(r) = w.peers[ana].t.try_recv() {
        let Received::Frame { bytes, .. } = r else {
            continue;
        };
        if let Frame::Welcome { roster, .. } = SignedEnvelope::open(&bytes).unwrap().payload.frame {
            welcome = Some((bytes.len(), roster));
        }
    }
    let (welcome, roster) = welcome.expect("the host welcomes Ana");
    assert_eq!(roster.people.len() + roster.removed.len(), MAX_KEYS_EVER);
    let save = serde_json::to_vec(&w.host.saved()).unwrap().len();
    let one = serde_json::to_vec(w.host.roster()).unwrap().len();
    let worst = one * (LOG_KEEP + 1);
    println!(
        "820 at the cap of {MAX_KEYS_EVER} keys: welcome {welcome} B, save {save} B, one roster {one} B, \
         worst save {worst} B"
    );
    assert!(welcome <= 32 * 1024, "a Welcome of {welcome} B");
    assert!(welcome * 8 <= MAX_AUTHORED_BYTES);
    assert!(save <= 8 * 1024 * 1024, "a save of {save} B");
    assert!(
        worst <= 96 * 1024 * 1024,
        "a save of {worst} B at the worst"
    );
}

/// A chat saved before the cap with more keys than it allows: the host loads it, Ana's machine takes its roster, her
/// lines are stored, roles still change, and a key the chat knew is let in again (by Ana, an admin, from her machine).
/// Only a new key is refused: the owner's machine names the reason, Ana's gets a refusal every build reads.
#[test]
fn a_chat_saved_over_the_cap_still_runs_for_its_people_and_refuses_only_new_keys() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let gone: Vec<_> = (0..MAX_KEYS_EVER as u16 + 10)
        .map(|n| as_json(&fake(n).key()))
        .collect();
    w.restart_host(|saved| {
        saved["roster"]["removed"] = json!(gone);
        for r in saved["rosters"].as_array_mut().unwrap() {
            r[1]["removed"] = json!(gone);
        }
    });
    assert_eq!(keys_ever(&w), MAX_KEYS_EVER + 12);
    let said = w.peers[ana].s.send_text("still here", &[], w.now).unwrap();
    w.settle();
    assert_eq!(w.peers[ana].s.receipt(said), Some(&ReceiptState::Stored));
    let admin = MemberOp::SetRole {
        member_id: "ana".into(),
        role: seq_peer::Role::Admin,
    };
    w.host.local_op(admin, w.now).unwrap();
    w.settle();
    let back = w.peers[ana].s.send_op(admit("back", 0), w.now).unwrap();
    w.settle();
    assert_eq!(w.peers[ana].s.receipt(back), Some(&ReceiptState::Stored));
    assert!(w.host.roster().person("back").is_some());
    assert_eq!(
        w.host.local_op(admit("new", 9000), w.now),
        Err(Denied::TooManyKeys)
    );
    let new = w.peers[ana].s.send_op(admit("new", 9001), w.now).unwrap();
    w.settle();
    let refused = ReceiptState::Refused {
        refusal: Refusal::Denied {
            denied: Denied::BadRequest,
        },
    };
    assert_eq!(w.peers[ana].s.receipt(new), Some(&refused));
    assert!(w.host.roster().person("new").is_none());
    assert_eq!(keys_ever(&w), MAX_KEYS_EVER + 12);
    assert_eq!(
        as_json(w.peers[ana].s.roster().unwrap()),
        as_json(w.host.roster())
    );
}
