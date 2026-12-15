//! Slice 6: a host and a member restart in the middle of a chat (their saved state goes through JSON, as the app
//! stores it) and nothing is lost, nothing is applied twice, a removed member stays out, and saved state that does not
//! check out is refused (fail closed). Also the owner's own workspace status (decision 8).
use crate::common::{key, World, CHAT, T0};
use seq_peer::host::{HostSaved, RestoreError, SavedEntry};
use seq_peer::id::Identity;
use seq_peer::member::{MemberEvent, MemberSaved, MemberSession};
use seq_peer::roster::MemberOp;
use seq_peer::transport::{Route, Transport};
use seq_peer::wire::{Frame, MessageKind, Payload, ReceiptState, Refusal, SignedEnvelope};
use seq_peer::workspace::WorkspaceStatus;
use seq_peer::{Consent, HostEvent, HostSession};
use sequence_core::group::{Envelope, EnvelopeBody};

fn host_id() -> Identity {
    Identity::from_seed(&[1; 32])
}

/// The host's saved state and log through JSON, the way the app's store keeps them.
fn save_host(w: &World) -> (String, String) {
    (
        serde_json::to_string(&w.host.saved()).unwrap(),
        serde_json::to_string(&w.host.log_after(0)).unwrap(),
    )
}

fn restore_host(saved: &str, log: &str, now: i64) -> Result<HostSession, RestoreError> {
    let id = host_id();
    let consent = Consent::acknowledge(&id, T0);
    let saved: HostSaved = serde_json::from_str(saved).unwrap();
    let log: Vec<SavedEntry> = serde_json::from_str(log).unwrap();
    HostSession::restore(id, &consent, saved, log, now)
}

/// The host machine goes away (its inbox is lost with it) and comes back with `host`.
fn restart_host(w: &mut World, host: HostSession) {
    let k = w.host.key();
    w.hub.disconnect(k);
    w.host = host;
    w.ht = w.hub.connect(k);
}

fn host_texts(evs: &[HostEvent], text: &str) -> usize {
    evs.iter()
        .filter(|e| matches!(e, HostEvent::Message { text: t, .. } if t == text))
        .count()
}

fn member_texts(evs: &[MemberEvent]) -> Vec<(u64, String)> {
    evs.iter()
        .filter_map(|e| match e {
            MemberEvent::Message { host_seq, text, .. } => Some((*host_seq, text.clone())),
            _ => None,
        })
        .collect()
}

/// Ana's sequenced chat frame `seq`, signed by her key (a replay).
fn ana_frame(seq: u64, text: &str) -> Vec<u8> {
    let id = Identity::from_seed(&[2; 32]);
    let p = Payload {
        chat: CHAT.into(),
        seq,
        sent_at: T0,
        frame: Frame::Chat {
            env: Envelope {
                v: 1,
                id: format!("{}-{seq}", id.key().short()),
                chat_id: CHAT.into(),
                from: "ana".into(),
                sent_at: T0,
                reply_to: None,
                body: EnvelopeBody::Text {
                    text: text.into(),
                    mentions: vec![],
                },
            },
            hops: 0,
            msg: MessageKind::Channel,
            run: None,
            chain: vec![],
            attribution: vec![],
            pilot_envelope: None,
        },
    };
    SignedEnvelope::seal(&id, &p).unwrap().to_bytes()
}

#[test]
fn a_host_restart_mid_chat_loses_nothing_and_applies_nothing_twice() {
    let mut w = World::new(seq_peer::Policy::default());
    let ana = w.add(2, "ana", "Ana");
    w.peers[ana].s.send_text("one", &[], w.now).unwrap();
    w.settle();
    assert_eq!(host_texts(&w.host.take_events(), "one"), 1);
    let head = w.host.head();
    let (saved, log) = save_host(&w);
    // The host is gone; Ana keeps writing into her outbox.
    w.hub.disconnect(w.host.key());
    w.now += 1_000;
    let two = w.peers[ana].s.send_text("two", &[], w.now).unwrap();
    for p in w.peers.iter_mut() {
        p.s.pump(&mut p.t, &mut p.sink, w.now);
    }
    assert_eq!(w.peers[ana].s.outbox_len(), 1);
    w.peers[ana].s.take_events();
    // The host comes back from what it stored, and Ana's machine reconnects to it.
    let restored = restore_host(&saved, &log, w.now).unwrap();
    assert_eq!(restored.head(), head);
    assert_eq!(restored.roster().person("ana").unwrap().key, key(2));
    restart_host(&mut w, restored);
    w.reconnect(ana);
    w.run_for(3_000, 250);
    let hev = w.host.take_events();
    assert_eq!(host_texts(&hev, "two"), 1, "the waiting frame arrived once");
    assert_eq!(
        host_texts(&hev, "one"),
        0,
        "the old one was not applied again"
    );
    assert_eq!(w.host.head(), head + 1);
    assert_eq!(
        w.peers[ana].s.receipt(two),
        Some(&ReceiptState::Stored),
        "Ana has her receipt"
    );
    assert_eq!(w.peers[ana].s.outbox_len(), 0);
    let seen = member_texts(&w.peers[ana].s.take_events());
    assert_eq!(seen, vec![(head + 1, "two".to_string())], "each entry once");
    // A replay of Ana's first frame after the restart is answered from the saved receipts, never applied.
    w.peers[ana].s.raw_control(ana_frame(1, "one"));
    w.settle();
    assert_eq!(host_texts(&w.host.take_events(), "one"), 0);
    assert_eq!(w.host.head(), head + 1);
}

#[test]
fn sequence_numbers_used_before_a_restart_come_from_the_log_when_the_saved_peers_lag() {
    let mut w = World::new(seq_peer::Policy::default());
    let ana = w.add(2, "ana", "Ana");
    w.peers[ana].s.send_text("one", &[], w.now).unwrap();
    w.peers[ana].s.send_text("two", &[], w.now).unwrap();
    w.settle();
    w.host.take_events();
    let (saved, log) = save_host(&w);
    // A saved state written before those frames: no peers, no receipts. The log still says what was applied.
    let mut stale: HostSaved = serde_json::from_str(&saved).unwrap();
    stale.peers.clear();
    let stale = serde_json::to_string(&stale).unwrap();
    let restored = restore_host(&stale, &log, w.now).unwrap();
    restart_host(&mut w, restored);
    // Someone replays Ana's old frames straight at the restarted host, before her machine says Hello (a Hello would
    // move the host's cursor on by itself): the numbers in the log are taken already.
    let mut replay = w.hub.connect(key(2));
    for (seq, text) in [(1, "one"), (2, "two")] {
        replay
            .send(&Route::Peer(w.host.key()), ana_frame(seq, text))
            .unwrap();
    }
    let mut sink = seq_peer::prompt::VecSink::default();
    w.host.pump(&mut w.ht, &mut sink, w.now);
    let ev = w.host.take_events();
    assert_eq!(host_texts(&ev, "one") + host_texts(&ev, "two"), 0, "{ev:?}");
    assert_eq!(w.host.head(), 3);
    // Positive control: the next number is taken.
    w.reconnect(ana);
    w.peers[ana].s.send_text("three", &[], w.now).unwrap();
    w.settle();
    assert_eq!(host_texts(&w.host.take_events(), "three"), 1);
}

#[test]
fn a_member_restart_keeps_its_outbox_and_its_place_in_the_log() {
    let mut w = World::new(seq_peer::Policy::default());
    let ana = w.add(2, "ana", "Ana");
    w.host
        .local_text("before", &[], &mut w.hsink, w.now)
        .unwrap();
    w.settle();
    assert_eq!(member_texts(&w.peers[ana].s.take_events()).len(), 1);
    // The host is unreachable; Ana writes, then her app closes.
    w.hub.disconnect(w.host.key());
    let away = w.peers[ana]
        .s
        .send_text("written while away", &[], w.now)
        .unwrap();
    let json = serde_json::to_string(&w.peers[ana].s.saved()).unwrap();
    let saved: MemberSaved = serde_json::from_str(&json).unwrap();
    assert_eq!(saved.outbox.len(), 1);
    let id = Identity::from_seed(&[2; 32]);
    let mut back = MemberSession::restore(id.clone(), saved).unwrap();
    back.set_consent(Consent::acknowledge(&id, T0)).unwrap();
    assert_eq!(back.outbox_len(), 1);
    w.peers[ana].s = back;
    let k = w.host.key();
    w.ht = w.hub.connect(k);
    w.reconnect(ana);
    w.run_for(3_000, 250);
    assert_eq!(host_texts(&w.host.take_events(), "written while away"), 1);
    assert_eq!(w.peers[ana].s.receipt(away), Some(&ReceiptState::Stored));
    let seen = member_texts(&w.peers[ana].s.take_events());
    assert_eq!(
        seen.len(),
        1,
        "the entry from before the restart is not shown again: {seen:?}"
    );
    assert_eq!(seen[0].1, "written while away");
    // The next frame takes the next number: stored, not a repeat or a gap.
    let next = w.peers[ana].s.send_text("after", &[], w.now).unwrap();
    assert_eq!(next, away + 1);
    w.settle();
    assert_eq!(w.peers[ana].s.receipt(next), Some(&ReceiptState::Stored));
}

#[test]
fn a_removed_member_stays_out_after_the_host_restarts() {
    let mut w = World::new(seq_peer::Policy::default());
    let ana = w.add(2, "ana", "Ana");
    w.host
        .local_op(
            MemberOp::Remove {
                member_id: "ana".into(),
            },
            w.now,
        )
        .unwrap();
    w.settle();
    let (saved, log) = save_host(&w);
    let restored = restore_host(&saved, &log, w.now).unwrap();
    assert!(restored.roster().person("ana").is_none());
    assert!(restored.roster().removed.contains(&key(2)));
    restart_host(&mut w, restored);
    w.reconnect(ana);
    w.host.take_events();
    w.peers[ana].s.raw_control(ana_frame(9, "still here?"));
    w.settle();
    let ev = w.host.take_events();
    assert_eq!(host_texts(&ev, "still here?"), 0);
    assert!(
        ev.iter()
            .any(|e| matches!(e, HostEvent::Dropped { from, why } if *from == key(2) && why == "not a member")),
        "{ev:?}"
    );
}

#[test]
fn restore_refuses_saved_state_that_does_not_check_out() {
    let mut w = World::new(seq_peer::Policy::default());
    let ana = w.add(2, "ana", "Ana");
    w.peers[ana].s.send_text("one", &[], w.now).unwrap();
    w.peers[ana].s.send_text("two", &[], w.now).unwrap();
    w.settle();
    let (saved, log) = save_host(&w);
    // Positive control: the untouched state opens.
    assert!(restore_host(&saved, &log, w.now).is_ok());
    let entries: Vec<SavedEntry> = serde_json::from_str(&log).unwrap();
    assert_eq!(entries.len(), 3, "Ana's admission, one, two");
    // A changed byte in an entry: its signature fails.
    let mut tampered = entries.clone();
    tampered[1].entry = tampered[1].entry.replacen("one", "0ne", 1);
    assert!(tampered[1].entry.contains("0ne"));
    let t = serde_json::to_string(&tampered).unwrap();
    assert!(matches!(
        restore_host(&saved, &t, w.now),
        Err(RestoreError::Log(_))
    ));
    // An entry missing at the end, or in the middle.
    let short = serde_json::to_string(&entries[..2]).unwrap();
    assert!(matches!(
        restore_host(&saved, &short, w.now),
        Err(RestoreError::Log(_))
    ));
    let mut gap = entries.clone();
    gap.remove(1);
    let g = serde_json::to_string(&gap).unwrap();
    assert!(matches!(
        restore_host(&saved, &g, w.now),
        Err(RestoreError::Log(_))
    ));
    // An entry of another chat's host, put in this log.
    let mut planted = entries.clone();
    let eve = Identity::from_seed(&[7; 32]);
    let p = Payload {
        chat: CHAT.into(),
        seq: 0,
        sent_at: T0,
        frame: Frame::LogSkip { host_seq: 3 },
    };
    planted[2].entry =
        String::from_utf8(SignedEnvelope::seal(&eve, &p).unwrap().to_bytes()).unwrap();
    let pl = serde_json::to_string(&planted).unwrap();
    assert!(matches!(
        restore_host(&saved, &pl, w.now),
        Err(RestoreError::Log(_))
    ));
    // Another machine cannot host it, and this one not without its acknowledgement of the risk notice.
    let other = Identity::from_seed(&[9; 32]);
    let s: HostSaved = serde_json::from_str(&saved).unwrap();
    let l: Vec<SavedEntry> = serde_json::from_str(&log).unwrap();
    assert_eq!(
        HostSession::restore(
            other.clone(),
            &Consent::acknowledge(&other, T0),
            s.clone(),
            l.clone(),
            w.now
        )
        .err(),
        Some(RestoreError::NotOurs)
    );
    assert!(matches!(
        HostSession::restore(
            host_id(),
            &Consent::acknowledge(&other, T0),
            s.clone(),
            l.clone(),
            w.now
        ),
        Err(RestoreError::Consent(_))
    ));
    let mut newer = s;
    newer.v += 1;
    assert_eq!(
        HostSession::restore(
            host_id(),
            &Consent::acknowledge(&host_id(), T0),
            newer,
            l,
            w.now
        )
        .err(),
        Some(RestoreError::Version)
    );
    // A member's outbox holding a frame it did not sign, or under a number above its own sequence.
    w.hub.disconnect(w.host.key());
    w.peers[ana].s.send_text("waiting", &[], w.now).unwrap();
    let good = w.peers[ana].s.saved();
    let id = Identity::from_seed(&[2; 32]);
    assert!(MemberSession::restore(id.clone(), good.clone()).is_ok());
    let mut forged = good.clone();
    let bo = Identity::from_seed(&[3; 32]);
    let p = Payload {
        chat: CHAT.into(),
        seq: forged.outbox[0].0,
        sent_at: T0,
        frame: Frame::MemberOp {
            op: MemberOp::Leave,
        },
    };
    forged.outbox[0].1 =
        String::from_utf8(SignedEnvelope::seal(&bo, &p).unwrap().to_bytes()).unwrap();
    assert!(matches!(
        MemberSession::restore(id.clone(), forged),
        Err(RestoreError::Log(_))
    ));
    let mut ahead = good;
    ahead.seq = 0;
    assert!(matches!(
        MemberSession::restore(id, ahead),
        Err(RestoreError::Log(_))
    ));
}

#[test]
fn the_owners_workspace_status_reaches_members_and_a_path_or_credential_is_refused() {
    let mut w = World::new(seq_peer::Policy::default());
    let ana = w.add(2, "ana", "Ana");
    w.peers[ana].s.take_events();
    let status = WorkspaceStatus {
        member: "alex".into(),
        project: "editor".into(),
        remote: "https://github.com/acme/editor.git".into(),
        branch: "main".into(),
        head: "0123456789abcdef".into(),
        upstream: Some("origin/main".into()),
        ahead: 1,
        behind: 0,
        dirty: 2,
        fetched_at: Some(T0),
        observed_at: T0,
        fetch_every_ms: Some(300_000),
    };
    w.host.local_workspace(status.clone(), w.now).unwrap();
    w.settle();
    let got: Vec<WorkspaceStatus> = w.peers[ana]
        .s
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            MemberEvent::Workspace { status } => Some(status),
            _ => None,
        })
        .collect();
    assert_eq!(got, vec![status.clone()]);
    for bad in [
        WorkspaceStatus {
            project: "C:/Users/alex/editor".into(),
            ..status.clone()
        },
        WorkspaceStatus {
            remote: "https://alex:token@github.com/acme/editor.git".into(),
            ..status.clone()
        },
        WorkspaceStatus {
            member: "ana".into(),
            ..status.clone()
        },
    ] {
        assert_eq!(w.host.local_workspace(bad, w.now), Err(Refusal::BadSender));
    }
    w.settle();
    assert!(!w.peers[ana]
        .s
        .take_events()
        .iter()
        .any(|e| matches!(e, MemberEvent::Workspace { .. })));
}
