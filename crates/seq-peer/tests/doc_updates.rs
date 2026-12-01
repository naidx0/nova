//! Shared docs (#1677): one edit's Yrs update is sealed by its author, ordered into the host log and delivered to
//! every machine, the author's included; a member who was away gets the edits it missed when it comes back. Fails
//! closed like a team note: an update signed for another person, an oversized one, or one from outside the roster
//! does nothing.
use crate::common::{key, World, CHAT};
use seq_peer::host::HostEvent;
use seq_peer::id::Identity;
use seq_peer::member::MemberEvent;
use seq_peer::roster::{Access, MemberOp};
use seq_peer::wire::{DocCursor, DocUpdate, Frame, Payload, SignedEnvelope, DOC_UPDATE_MAX};
use seq_peer::Policy;

fn member_docs(w: &mut World, i: usize) -> Vec<DocUpdate> {
    (w.peers[i].s.take_events().into_iter())
        .filter_map(|e| match e {
            MemberEvent::DocUpdate { doc, .. } => Some(doc),
            _ => None,
        })
        .collect()
}

fn host_syncs(w: &mut World) -> Vec<String> {
    (w.host.take_events().into_iter())
        .filter_map(|e| match e {
            HostEvent::DocSync { by } => Some(by),
            _ => None,
        })
        .collect()
}

fn host_docs(w: &mut World) -> Vec<DocUpdate> {
    (w.host.take_events().into_iter())
        .filter_map(|e| match e {
            HostEvent::DocUpdate { doc } => Some(doc),
            _ => None,
        })
        .collect()
}

#[test]
fn an_edit_reaches_every_machine_in_host_order() {
    let mut w = World::new(Policy::default());
    let (ana, bo) = (w.add(2, "ana", "Ana"), w.add(3, "bo", "Bo"));
    w.peers[ana]
        .s
        .send_doc_update("d1", "Plan", "AQID", w.now)
        .unwrap();
    w.host.send_doc_update("d1", "Plan", "BAUG", w.now).unwrap();
    w.settle();
    let mut by: Vec<String> = host_docs(&mut w).into_iter().map(|d| d.by).collect();
    by.sort();
    assert_eq!(by, ["alex", "ana"], "the host logged both edits");
    for i in [ana, bo] {
        let got: Vec<(String, String)> = member_docs(&mut w, i)
            .into_iter()
            .map(|d| (d.by, d.update))
            .collect();
        assert_eq!(
            got.len(),
            2,
            "every member, the author too, gets both edits"
        );
        assert!(
            got.contains(&("ana".into(), "AQID".into()))
                && got.contains(&("alex".into(), "BAUG".into()))
        );
    }
}

#[test]
fn a_member_who_was_away_gets_the_edits_it_missed() {
    let mut w = World::new(Policy::default());
    let (ana, bo) = (w.add(2, "ana", "Ana"), w.add(3, "bo", "Bo"));
    member_docs(&mut w, bo);
    let k = key(w.peers[bo].seed);
    w.hub.disconnect(k);
    w.settle();
    w.peers[ana]
        .s
        .send_doc_update("d1", "Plan", "AQID", w.now)
        .unwrap();
    w.settle();
    assert!(member_docs(&mut w, bo).is_empty());
    w.peers[bo].t = w.hub.connect(k);
    w.run_for(6_000, 1_000);
    let got = member_docs(&mut w, bo);
    assert_eq!(
        got.len(),
        1,
        "the edit made while Bo was away arrives on return"
    );
    assert_eq!(
        (got[0].uid.as_str(), got[0].update.as_str()),
        ("d1", "AQID")
    );
}

#[test]
fn a_forged_or_oversized_update_goes_nowhere() {
    let mut w = World::new(Policy::default());
    let (ana, bo) = (w.add(2, "ana", "Ana"), w.add(3, "bo", "Bo"));
    // Ana's key signs an update that names the owner.
    let seq = w.peers[ana].s.saved().seq + 1;
    let p = Payload {
        chat: CHAT.into(),
        seq,
        sent_at: w.now,
        frame: Frame::DocUpdate {
            doc: DocUpdate {
                uid: "d1".into(),
                by: "alex".into(),
                title: String::new(),
                update: "AQID".into(),
            },
        },
    };
    let bytes = SignedEnvelope::seal(&Identity::from_seed(&[2; 32]), &p)
        .unwrap()
        .to_bytes();
    w.peers[ana].s.raw_control(bytes);
    w.settle();
    assert!(host_docs(&mut w).is_empty() && member_docs(&mut w, bo).is_empty());
    assert!(w
        .host
        .send_doc_update("d1", "Plan", &"A".repeat(DOC_UPDATE_MAX + 1), w.now)
        .is_err());
}

#[test]
fn a_member_let_in_or_back_past_dropped_entries_gets_the_docs_whole() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    w.peers[ana]
        .s
        .send_doc_update("d1", "Plan", "AQID", w.now)
        .unwrap();
    w.settle();
    host_syncs(&mut w);
    // Bo is welcomed at his admission, past the edit: the host's machine is told to send the docs whole.
    let bo = w.add(3, "bo", "Bo");
    w.settle();
    assert_eq!(host_syncs(&mut w), ["bo"], "once, for Bo");
    // Back from a short absence with the log intact: nothing missed, nothing sent again.
    let k = key(w.peers[bo].seed);
    w.hub.disconnect(k);
    w.settle();
    w.peers[bo].t = w.hub.connect(k);
    w.run_for(6_000, 1_000);
    assert!(host_syncs(&mut w).is_empty(), "a reconnect inside the log");
    // Away while more edits come than the host keeps: back past the dropped ones, the docs go out whole again.
    w.hub.disconnect(k);
    w.settle();
    for _ in 0..=seq_peer::host::LOG_KEEP {
        w.host.send_doc_update("d1", "Plan", "AQID", w.now).unwrap();
    }
    w.settle();
    host_syncs(&mut w);
    w.peers[bo].t = w.hub.connect(k);
    w.run_for(6_000, 1_000);
    assert_eq!(host_syncs(&mut w), ["bo"], "back past dropped entries");
}

#[test]
fn a_member_without_history_access_never_gets_docs_from_before_its_join() {
    let mut w = World::new(Policy::default());
    let off = MemberOp::SetDefaults {
        access: Access {
            history: false,
            mode: None,
        },
    };
    w.host.local_op(off, w.now).unwrap();
    w.host.send_doc_update("d1", "Plan", "AQID", w.now).unwrap();
    w.settle();
    w.add(2, "ana", "Ana");
    w.settle();
    assert!(host_syncs(&mut w).is_empty());
}

fn cursor(member: &str, at: Option<u32>) -> DocCursor {
    DocCursor {
        member: member.into(),
        uid: "d1".into(),
        at,
        len: 4,
    }
}

fn member_cursors(w: &mut World, i: usize) -> Vec<DocCursor> {
    (w.peers[i].s.take_events().into_iter())
        .filter_map(|e| match e {
            MemberEvent::DocCursor { cursor } => Some(cursor),
            _ => None,
        })
        .collect()
}

/// A cursor in a shared doc reaches everyone else online, the host's own person too, and is never logged; a cursor
/// signed for someone else, a stale repeat, or an oversized doc id goes nowhere.
#[test]
fn a_cursor_reaches_the_others_and_never_the_log() {
    let mut w = World::new(Policy::default());
    let (ana, bo) = (w.add(2, "ana", "Ana"), w.add(3, "bo", "Bo"));
    w.settle();
    let logged = w.peers[bo].s.saved().upto;
    w.peers[ana]
        .s
        .send_doc_cursor(cursor("ana", Some(7)), w.now);
    w.settle();
    let at_host: Vec<DocCursor> = (w.host.take_events().into_iter())
        .filter_map(|e| match e {
            HostEvent::DocCursor { cursor } => Some(cursor),
            _ => None,
        })
        .collect();
    assert_eq!(
        at_host,
        [cursor("ana", Some(7))],
        "the host's own person sees it"
    );
    assert_eq!(member_cursors(&mut w, bo), [cursor("ana", Some(7))]);
    assert!(
        member_cursors(&mut w, ana).is_empty(),
        "not echoed to its sender"
    );
    assert_eq!(w.peers[bo].s.saved().upto, logged, "nothing was logged");
    // The host's person moves; leaving the doc is `at: None`.
    w.host.send_doc_cursor(cursor("alex", None), w.now).unwrap();
    w.settle();
    assert_eq!(member_cursors(&mut w, ana), [cursor("alex", None)]);
    assert_eq!(member_cursors(&mut w, bo), [cursor("alex", None)]);
    assert!(
        w.host
            .send_doc_cursor(cursor("ana", Some(1)), w.now)
            .is_err(),
        "only as this person"
    );
    // Ana's key signs a cursor that names Bo: dropped.
    let p = Payload {
        chat: CHAT.into(),
        seq: 0,
        sent_at: w.now + 1,
        frame: Frame::DocCursor {
            cursor: cursor("bo", Some(1)),
        },
    };
    let bytes = SignedEnvelope::seal(&Identity::from_seed(&[2; 32]), &p)
        .unwrap()
        .to_bytes();
    w.peers[ana].s.raw_control(bytes);
    let mut long = cursor("ana", Some(1));
    long.uid = "d".repeat(500);
    w.peers[ana].s.send_doc_cursor(long, w.now + 2);
    w.settle();
    assert!(member_cursors(&mut w, bo).is_empty());
}
