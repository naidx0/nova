//! Ticket 218: a reaction message kind (`MessageKind::Reaction { target, emoji, on }`, a signed chat frame) —
//! the host places it on a kept message its author may read, every member sees it in the log order, a member who
//! missed it gets it on replay and a late joiner in history; it fails closed on bad targets, bad emoji and peers
//! that do not know the kind.
use crate::common::{key, World, CHAT};
use seq_peer::history::Past;
use seq_peer::id::Identity;
use seq_peer::member::MemberEvent;
use seq_peer::wire::{
    Frame, MessageKind, Payload, ReceiptState, Refusal, SignedEnvelope, WireError,
};
use seq_peer::{HostEvent, Policy};
use sequence_core::group::{Envelope, EnvelopeBody};

/// (host_seq, text) of each chat text a member saw: a reaction is a Message event, not a text.
fn member_msgs(evs: &[MemberEvent]) -> Vec<(u64, String)> {
    evs.iter()
        .filter_map(|e| match e {
            MemberEvent::Message {
                host_seq,
                text,
                kind,
                ..
            } if !matches!(kind, MessageKind::Reaction { .. }) => Some((*host_seq, text.clone())),
            _ => None,
        })
        .collect()
}

/// (target, from, emoji, on) of each reaction a member saw.
fn member_reactions(evs: &[MemberEvent]) -> Vec<(u64, String, String, bool)> {
    evs.iter()
        .filter_map(|e| match e {
            MemberEvent::Message {
                kind: MessageKind::Reaction { target, emoji, on },
                from,
                ..
            } => Some((*target, from.clone(), emoji.clone(), *on)),
            _ => None,
        })
        .collect()
}

fn host_reactions(evs: &[HostEvent]) -> Vec<(u64, String, String, bool)> {
    evs.iter()
        .filter_map(|e| match e {
            HostEvent::Message {
                kind: MessageKind::Reaction { target, emoji, on },
                from,
                ..
            } => Some((*target, from.clone(), emoji.clone(), *on)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_reaction_reaches_every_machine_and_replays() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    w.peers[ana].s.send_text("ship it?", &[], w.now).unwrap();
    w.settle();
    let target = member_msgs(&w.peers[bo].s.take_events())
        .iter()
        .find(|(_, t)| t == "ship it?")
        .unwrap()
        .0;
    w.peers[ana].s.take_events();
    w.host.take_events();
    // Bo is away; Ana reacts on her own message.
    w.hub.disconnect(key(3));
    let seq = w.peers[ana]
        .s
        .send_reaction(target, "👍", true, w.now)
        .unwrap();
    w.settle();
    assert_eq!(w.peers[ana].s.receipt(seq), Some(&ReceiptState::Stored));
    // The host shows it and the author sees her own commit.
    assert_eq!(
        host_reactions(&w.host.take_events()),
        vec![(target, "ana".into(), "👍".into(), true)]
    );
    let aev = w.peers[ana].s.take_events();
    assert_eq!(
        member_reactions(&aev),
        vec![(target, "ana".into(), "👍".into(), true)]
    );
    assert_eq!(
        member_msgs(&aev).len(),
        0,
        "a reaction is not a message: {aev:?}"
    );
    // Bo reconnects: the host resends the entries Bo missed, the reaction included.
    w.reconnect(bo);
    let bev = w.peers[bo].s.take_events();
    assert_eq!(
        member_reactions(&bev),
        vec![(target, "ana".into(), "👍".into(), true)],
        "{bev:?}"
    );
    // Ana takes it back; everyone sees the removal.
    w.peers[ana]
        .s
        .send_reaction(target, "👍", false, w.now)
        .unwrap();
    w.settle();
    assert_eq!(
        member_reactions(&w.peers[bo].s.take_events()),
        vec![(target, "ana".into(), "👍".into(), false)]
    );
    // A late joiner sees both reaction events in history, in order.
    let cy = w.add(4, "cy", "Cy");
    let cev = w.peers[cy].s.take_events();
    let in_history: Vec<(u64, String, bool)> = cev
        .iter()
        .filter_map(|e| match e {
            MemberEvent::History { items } => Some(items),
            _ => None,
        })
        .flatten()
        .filter_map(|i| match i {
            Past::Reaction {
                target: t,
                from,
                on,
                ..
            } => Some((*t, from.clone(), *on)),
            _ => None,
        })
        .collect();
    assert_eq!(
        in_history,
        vec![(target, "ana".into(), true), (target, "ana".into(), false)],
        "{cev:?}"
    );
}

#[test]
fn a_reaction_to_nothing_kept_or_a_bad_emoji_is_refused() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let op_seq = w.host.head(); // Ana's admission: a member op, not a message.
    w.peers[ana].s.send_text("one", &[], w.now).unwrap();
    w.settle();
    let upto = w.peers[ana].s.upto();
    // Refused on this machine: a target past the log, seq 0, or an emoji that is not one.
    for (target, emoji) in [
        (upto + 10, "👍"),
        (0, "👍"),
        (upto, ""),
        (upto, "looks good"),
        (upto, "a\u{E0067}"),
        (upto, &"👍".repeat(20)),
    ] {
        assert_eq!(
            w.peers[ana].s.send_reaction(target, emoji, true, w.now),
            Err(Refusal::BadReaction),
            "target {target} emoji {emoji:?}"
        );
    }
    // A target the host cannot place as a message (Ana's admission is a member op): refused there.
    let id = Identity::from_seed(&[2; 32]);
    let next = w.peers[ana].s.saved().seq + 1;
    let p = Payload {
        chat: CHAT.into(),
        seq: next,
        sent_at: w.now,
        frame: Frame::Chat {
            env: Envelope {
                v: 1,
                id: format!("ana-{next}"),
                chat_id: CHAT.into(),
                from: "ana".into(),
                sent_at: w.now,
                reply_to: None,
                body: EnvelopeBody::Text {
                    text: "".into(),
                    mentions: vec![],
                },
            },
            hops: 0,
            msg: MessageKind::Reaction {
                target: op_seq,
                emoji: "👍".into(),
                on: true,
            },
            run: None,
            chain: vec![],
            attribution: vec![],
            pilot_envelope: None,
        },
    };
    w.peers[ana]
        .s
        .raw_control(SignedEnvelope::seal(&id, &p).unwrap().to_bytes());
    w.settle();
    assert_eq!(
        w.peers[ana].s.receipt(next),
        Some(&ReceiptState::Refused {
            refusal: Refusal::BadReaction
        })
    );
    assert_eq!(host_reactions(&w.host.take_events()).len(), 0);
}

#[test]
fn a_reaction_inside_a_side_thread_stays_in_it() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    let cy = w.add(4, "cy", "Cy");
    w.peers[ana]
        .s
        .send_thread("psst", &["bo".into()], w.now)
        .unwrap();
    w.settle();
    let bev = w.peers[bo].s.take_events();
    let target = bev
        .iter()
        .find_map(|e| match e {
            MemberEvent::Thread { host_seq, .. } => Some(*host_seq),
            _ => None,
        })
        .unwrap();
    w.peers[ana].s.take_events();
    w.peers[cy].s.take_events();
    w.host.take_events();
    // Bo (in the thread) reacts; Ana (in the thread) sees it; Cy and the owner (not in it) do not.
    w.peers[bo]
        .s
        .send_reaction(target, "🤫", true, w.now)
        .unwrap();
    w.settle();
    assert_eq!(
        member_reactions(&w.peers[ana].s.take_events()),
        vec![(target, "bo".into(), "🤫".into(), true)]
    );
    let cev = w.peers[cy].s.take_events();
    assert_eq!(member_reactions(&cev).len(), 0, "{cev:?}");
    assert_eq!(member_msgs(&cev).len(), 0, "{cev:?}");
    let hev = w.host.take_events();
    assert_eq!(host_reactions(&hev).len(), 0, "{hev:?}");
    assert!(
        !hev.iter().any(|e| matches!(e, HostEvent::Thread { .. })),
        "{hev:?}"
    );
    // An outsider's own reaction to the skipped entry is refused.
    let s = w.peers[cy]
        .s
        .send_reaction(target, "👀", true, w.now)
        .unwrap();
    w.settle();
    assert_eq!(
        w.peers[cy].s.receipt(s),
        Some(&ReceiptState::Refused {
            refusal: Refusal::BadReaction
        })
    );
}

#[test]
fn a_kind_an_old_peer_does_not_know_fails_closed() {
    // What an old build does to "reaction": the body's msg type is unknown to it, the payload does not parse and
    // the envelope never opens. Here an invented kind proves the path: signed bytes, still closed.
    let id = Identity::from_seed(&[2; 32]);
    let body = r#"{"chat":"c1","seq":1,"sent_at":5,"frame":{"kind":"chat","env":{"v":1,"id":"a-1","chat_id":"c1","from":"ana","sent_at":5,"body":{"kind":"text","text":"hi","mentions":[]}},"hops":0,"msg":{"type":"pigeon"},"chain":[]}}"#;
    let e = SignedEnvelope::sign_body(&id, body.to_string()).unwrap();
    assert!(matches!(
        SignedEnvelope::open(&e.to_bytes()),
        Err(WireError::Malformed(_))
    ));
    // The reaction kind itself round-trips.
    let p = Payload {
        chat: CHAT.into(),
        seq: 1,
        sent_at: 5,
        frame: Frame::Chat {
            env: Envelope {
                v: 1,
                id: "a-1".into(),
                chat_id: CHAT.into(),
                from: "ana".into(),
                sent_at: 5,
                reply_to: None,
                body: EnvelopeBody::Text {
                    text: "".into(),
                    mentions: vec![],
                },
            },
            hops: 0,
            msg: MessageKind::Reaction {
                target: 7,
                emoji: "👍".into(),
                on: true,
            },
            run: None,
            chain: vec![],
            attribution: vec![],
            pilot_envelope: None,
        },
    };
    let e = SignedEnvelope::seal(&id, &p).unwrap();
    assert_eq!(SignedEnvelope::open(&e.to_bytes()).unwrap().payload, p);
}
