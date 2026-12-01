//! Team workspace memory (MEMORY-SYNC S10): a note a member writes is sealed by its own key, couriered to the
//! chat's host, ordered into the host log — signature intact — and delivered to every machine in host order,
//! the sender's included. Fails closed: a note signed for another person, one from outside the roster, an
//! oversized one, or a resend of an id already kept does nothing.
use crate::common::{World, CHAT, T0};
use seq_peer::host::HostEvent;
use seq_peer::id::Identity;
use seq_peer::member::MemberEvent;
use seq_peer::wire::{Frame, Payload, Refusal, SignedEnvelope, TeamNote, TEAM_TEXT_MAX};
use seq_peer::{Consent, Policy};

/// A member's team-note event, if its pump delivered one.
fn member_note(w: &mut World, i: usize) -> Option<TeamNote> {
    w.peers[i]
        .s
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            MemberEvent::TeamNote { note, .. } => Some(note),
            _ => None,
        })
}

fn host_note(w: &mut World) -> Option<TeamNote> {
    w.host.take_events().into_iter().find_map(|e| match e {
        HostEvent::TeamNote { note } => Some(note),
        _ => None,
    })
}

/// Peer `i` sends a hand-built team note as its next frame (the session's counter is untouched, so it is
/// the last thing that peer may send). Returns the bytes.
fn raw_note(w: &mut World, i: usize, uid: &str, by: &str, text: &str) -> Vec<u8> {
    let seq = w.peers[i].s.saved().seq + 1;
    let id = Identity::from_seed(&[w.peers[i].seed; 32]);
    let p = Payload {
        chat: CHAT.into(),
        seq,
        sent_at: w.now,
        frame: Frame::TeamNote {
            note: TeamNote {
                uid: uid.into(),
                by: by.into(),
                topic: String::new(),
                text: text.into(),
            },
        },
    };
    let bytes = SignedEnvelope::seal(&id, &p).unwrap().to_bytes();
    w.peers[i].s.raw_control(bytes.clone());
    w.settle();
    bytes
}

#[test]
fn a_member_note_is_ordered_by_the_host_and_everyone_gets_it() {
    let mut w = World::new(Policy::default());
    let (ana, bo) = (w.add(2, "ana", "Ana"), w.add(3, "bo", "Bo"));
    w.peers[ana]
        .s
        .send_team_note("tn:ana:1", "deploy", "Friday 10am", w.now)
        .unwrap();
    w.settle();
    // The host logged it (its own event names the note), then both members — the author too — materialized it.
    let h = host_note(&mut w).expect("the host logged no team note");
    assert_eq!((h.by.as_str(), h.text.as_str()), ("ana", "Friday 10am"));
    for i in [ana, bo] {
        let n = member_note(&mut w, i).expect("a member never got the note");
        assert_eq!(
            (
                n.uid.as_str(),
                n.by.as_str(),
                n.topic.as_str(),
                n.text.as_str()
            ),
            ("tn:ana:1", "ana", "deploy", "Friday 10am"),
        );
    }
}

#[test]
fn the_owner_writes_the_brain_directly() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    w.host
        .send_team_note("tn:alex:1", "", "owner's note", w.now)
        .unwrap();
    w.settle();
    assert_eq!(host_note(&mut w).unwrap().by, "alex");
    assert_eq!(member_note(&mut w, ana).unwrap().text, "owner's note");
}

#[test]
fn a_note_signed_for_someone_else_is_refused() {
    let mut w = World::new(Policy::default());
    let (ana, bo) = (w.add(2, "ana", "Ana"), w.add(3, "bo", "Bo"));
    // Ana's key signs a note that names the owner: the host refuses it and nobody materializes it.
    raw_note(&mut w, ana, "tn:ana:1", "alex", "forged");
    let refused = w.peers[ana]
        .s
        .take_events()
        .into_iter()
        .any(|e| matches!(e, MemberEvent::Receipt { state, .. } if matches!(state, seq_peer::wire::ReceiptState::Refused { refusal: Refusal::BadSender })));
    assert!(refused, "the forged note was not refused");
    assert!(member_note(&mut w, bo).is_none());
    assert!(host_note(&mut w).is_none());
}

#[test]
fn a_note_from_outside_the_roster_goes_nowhere() {
    let mut w = World::new(Policy::default());
    let bo = w.add(3, "bo", "Bo");
    // Eve connects without an invite: the host holds her join, so her frames are not a member's.
    let eve = w.connect(9, "eve", "Eve's machine", Policy::default());
    w.peers[eve]
        .s
        .set_consent(Consent::acknowledge(&Identity::from_seed(&[9; 32]), T0))
        .unwrap();
    let _ = w.peers[eve]
        .s
        .send_team_note("tn:eve:1", "", "outsider", w.now);
    w.settle();
    assert!(member_note(&mut w, bo).is_none());
    assert!(host_note(&mut w).is_none());
}

#[test]
fn an_oversized_note_is_refused() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    w.peers[ana]
        .s
        .send_team_note("tn:ana:big", "", &"x".repeat(TEAM_TEXT_MAX + 1), w.now)
        .unwrap();
    w.settle();
    assert!(member_note(&mut w, ana).is_none());
    assert!(host_note(&mut w).is_none());
}
