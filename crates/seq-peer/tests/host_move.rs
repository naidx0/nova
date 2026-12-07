//! The owner moves their chat to another of their own computers (the host they picked): the old host logs the move
//! of the owner's machine key and retires, the new computer takes up what it saved, and members follow it with their
//! place in the log, so nothing is lost and nothing is applied twice.
use crate::common::{key, World, CHAT, T0};
use seq_peer::history::{HistoryItem, Past};
use seq_peer::host::RestoreError;
use seq_peer::id::Identity;
use seq_peer::member::{Ended, MemberEvent};
use seq_peer::prompt::VecSink;
use seq_peer::roster::{invite_hash, Access, Change, Denied, MemberOp};
use seq_peer::team::{TeamChange, TeamError, TeamLog, TeamOp, TeamRole};
use seq_peer::transport::{PeerAddr, Route};
use seq_peer::wire::{Frame, Payload, ReceiptState, Refusal, SignedEnvelope};
use seq_peer::{ChatSpec, Consent, HostSession, HostState, Policy, Transport};

fn texts(evs: &[MemberEvent]) -> Vec<(u64, String, String)> {
    evs.iter()
        .filter_map(|e| match e {
            MemberEvent::Message {
                host_seq,
                from,
                text,
                ..
            } => Some((*host_seq, from.clone(), text.clone())),
            _ => None,
        })
        .collect()
}

fn dropped(evs: &[MemberEvent]) -> Vec<String> {
    evs.iter()
        .filter_map(|e| match e {
            MemberEvent::Dropped { why } => Some(why.clone()),
            _ => None,
        })
        .collect()
}

/// What a machine was shown as history, in host order: the text said or the file's name.
fn past(evs: &[MemberEvent]) -> Vec<String> {
    let mut v: Vec<(u64, String)> = evs
        .iter()
        .filter_map(|e| match e {
            MemberEvent::History { items } => Some(items.clone()),
            _ => None,
        })
        .flatten()
        .filter_map(|p| match p {
            Past::Message { host_seq, text, .. } => Some((host_seq, text)),
            Past::Artifact { host_seq, name, .. } => Some((host_seq, name)),
            _ => None,
        })
        .collect();
    v.sort();
    v.into_iter().map(|(_, t)| t).collect()
}

fn history(on: bool) -> Access {
    Access {
        history: on,
        mode: None,
    }
}

/// A retired host never starts a turn: a prompt it still holds is not released to its runner, and a run asked to
/// begin on it is refused as the chat is gone from it.
#[test]
fn a_retired_host_never_releases_a_prompt_or_starts_a_run() {
    let mut w = World::new(Policy::hold_prompts());
    w.host_agent("claude");
    let ana = w.add(2, "ana", "Ana");
    w.peers[ana]
        .s
        .send_text("@claude run it", &["claude".to_string()], w.now)
        .unwrap();
    w.settle();
    assert_eq!(w.host.held().len(), 1);
    let held = w.host.held()[0].id;
    w.move_host(9);
    let old = &mut w.retired[0].0;
    assert!(matches!(old.state(), HostState::Retired { .. }));
    let mut sink = VecSink::default();
    assert!(old.release(held, &mut sink, w.now).is_err());
    assert!(sink.0.is_empty(), "nothing was released to the runner");
    assert_eq!(old.held().len(), 1, "the prompt stays held");
    assert_eq!(
        old.agent_started("run-1", "claude"),
        Err(Refusal::ChatDeleted)
    );
}

#[test]
fn someone_who_joins_after_the_move_reads_what_the_owner_said_and_shared_before_it() {
    let mut w = World::new(Policy::default());
    w.host
        .local_text("said on the old computer", &[], &mut w.hsink, w.now)
        .unwrap();
    w.host
        .share("plan.txt", "text/plain", b"the plan", None, w.now)
        .unwrap();
    let bo = w.add(3, "bo", "Bo");
    w.peers[bo]
        .s
        .send_text("bo before the move", &[], w.now)
        .unwrap();
    w.settle();
    w.move_host(9);
    w.settle();
    w.host
        .local_text("said on the new computer", &[], &mut w.hsink, w.now)
        .unwrap();
    let ana = w.add(2, "ana", "Ana");
    let ev = w.peers[ana].s.take_events();
    assert!(dropped(&ev).is_empty(), "{:?}", dropped(&ev));
    assert_eq!(
        past(&ev),
        [
            "said on the old computer",
            "plan.txt",
            "bo before the move",
            "said on the new computer"
        ]
    );
}

/// The old computer's key speaks for the owner only in the log before its move: an entry it signed for a place at or
/// after the move is never shown as the owner's, even on a page the new host sends.
#[test]
fn an_entry_the_old_computer_signed_for_after_the_move_is_never_the_owners() {
    let mut w = World::new(Policy::default());
    w.move_host(9);
    w.settle();
    let moved = w.retired[0].0.head();
    let off = MemberOp::SetDefaults {
        access: history(false),
    };
    w.host.local_op(off, w.now).unwrap();
    let ana = w.add(2, "ana", "Ana");
    let on = MemberOp::SetAccess {
        member_id: "ana".into(),
        access: history(true),
    };
    w.host.local_op(on, w.now).unwrap();
    w.host.pump(&mut w.ht, &mut w.hsink, w.now);
    let (now, p) = (w.now, &mut w.peers[ana]);
    p.s.pump(&mut p.t, &mut p.sink, now);
    p.s.take_events();
    let before = p.s.saved().history_floor.unwrap();
    assert!(
        before > moved + 1,
        "room for a page past the move: {before}"
    );
    let old = Identity::from_seed(&[1; 32]);
    let said = |seq: u64, at: i64, text: &str| {
        let env = serde_json::json!({"v": 1, "id": format!("alex-{seq}"), "chat_id": CHAT, "from": "alex",
            "sent_at": at, "body": {"kind": "text", "text": text, "mentions": []}});
        let p: Payload =
            serde_json::from_value(serde_json::json!({"chat": CHAT, "seq": seq, "sent_at": at,
            "frame": {"kind": "chat", "env": env}}))
            .unwrap();
        SignedEnvelope::seal(&old, &p).unwrap()
    };
    let items = vec![
        HistoryItem {
            host_seq: moved - 1,
            entry: said(1, w.now - 2, "before the move"),
        },
        HistoryItem {
            host_seq: moved,
            entry: said(2, w.now - 1, "at the move"),
        },
        HistoryItem {
            host_seq: moved + 1,
            entry: said(3, w.now, "after the move"),
        },
    ];
    let page = Payload {
        chat: CHAT.into(),
        seq: 0,
        sent_at: w.now,
        frame: Frame::History {
            before,
            items,
            more: false,
            allowed: true,
        },
    };
    let bytes = SignedEnvelope::seal(&Identity::from_seed(&[9; 32]), &page)
        .unwrap()
        .to_bytes();
    w.ht.send(&Route::Peer(key(2)), bytes).unwrap();
    let (now, p) = (w.now, &mut w.peers[ana]);
    p.s.pump(&mut p.t, &mut p.sink, now);
    let ev = w.peers[ana].s.take_events();
    assert_eq!(past(&ev), ["before the move"], "control: the page is taken");
    let refused: Vec<String> = dropped(&ev)
        .into_iter()
        .filter(|why| why.contains("does not speak for its author"))
        .collect();
    assert_eq!(refused.len(), 2, "{refused:?}");
}

/// The bytes of a file the owner shared stay on the old computer; the new host serves the file once they come (the app
/// ships them in the move), and takes bytes of no other file.
#[test]
fn a_file_the_owner_shared_before_the_move_is_served_by_the_new_host_once_its_bytes_come() {
    let mut w = World::new(Policy::default());
    let bo = w.add(3, "bo", "Bo");
    w.host
        .share("plan.txt", "text/plain", b"the plan", None, w.now)
        .unwrap();
    w.settle();
    let hash = seq_peer::blob::file_hash(b"the plan");
    assert_eq!(
        w.host
            .own_files()
            .iter()
            .map(|m| &m.hash)
            .collect::<Vec<_>>(),
        [&hash]
    );
    assert!(w.host.files_missing().is_empty());
    w.move_host(9);
    w.settle();
    assert_eq!(
        w.host.files_missing(),
        std::slice::from_ref(&hash),
        "its bytes stayed on the old computer"
    );
    let bytes = w.retired[0]
        .0
        .file_bytes(&hash)
        .expect("the old computer has them");
    assert!(w.host.take_file(b"not a file of this chat").is_err());
    w.host.take_file(&bytes).unwrap();
    assert!(w.host.files_missing().is_empty());
    w.peers[bo].s.fetch(&hash, w.now).unwrap();
    w.run_for(3_000, 50);
    assert_eq!(w.peers[bo].s.file(&hash), Some(&b"the plan"[..]));
}

#[test]
fn moving_the_host_carries_the_chat_and_members_follow_it() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    w.peers[ana].s.send_text("before", &[], w.now).unwrap();
    w.settle();
    let head = w.host.head();
    let changes = w
        .host
        .local_op(
            MemberOp::MoveHost {
                key: key(9),
                addr: None,
            },
            w.now,
        )
        .unwrap();
    assert_eq!(
        changes,
        vec![Change::HostMoved {
            id: "alex".into(),
            key: key(9)
        }]
    );
    assert_eq!(w.host.state(), &HostState::Retired { host: key(9) });
    assert_eq!(w.host.head(), head + 1, "the move is one log entry");
    // The rest of the handover, as the app ships it: the new computer takes up the retired host's save.
    let saved = w.host.saved();
    let log = w.host.log_after(0);
    let id = Identity::from_seed(&[9; 32]);
    let consent = Consent::acknowledge(&id, w.now);
    let new = HostSession::take_over(id, &consent, saved, log, w.now).unwrap();
    assert_eq!(new.state(), &HostState::Active);
    assert_eq!(new.head(), head + 1);
    assert_eq!(new.roster().owner().unwrap().key, key(9));
    let t = w.hub.connect(new.key());
    let old = std::mem::replace(&mut w.host, new);
    let old_t = std::mem::replace(&mut w.ht, t);
    w.retired.push((old, old_t));
    for i in [ana, bo] {
        w.peers[i].s.take_events();
    }
    w.settle();
    for i in [ana, bo] {
        assert_eq!(w.peers[i].s.ended(), None, "member {i} follows, never ends");
        assert_eq!(
            w.peers[i].s.host(),
            key(9),
            "member {i} talks to the new host"
        );
        assert_eq!(w.peers[i].s.upto(), head + 1);
    }
    let seq = w.peers[ana].s.send_text("after", &[], w.now).unwrap();
    w.settle();
    w.host
        .local_text("from the new computer", &[], &mut w.hsink, w.now)
        .unwrap();
    w.settle();
    let a = w.peers[ana].s.take_events();
    let b = w.peers[bo].s.take_events();
    assert!(dropped(&a).is_empty(), "{:?}", dropped(&a));
    assert!(dropped(&b).is_empty(), "{:?}", dropped(&b));
    let want = vec![
        (head + 2, "ana".to_string(), "after".to_string()),
        (
            head + 3,
            "alex".to_string(),
            "from the new computer".to_string(),
        ),
    ];
    assert_eq!(texts(&a), want, "the log goes on from the move, in order");
    assert_eq!(texts(&b), want);
    assert_eq!(w.peers[ana].s.receipt(seq), Some(&ReceiptState::Stored));
    assert_eq!(w.host.acked(&key(2)), Some(w.host.head()));
    // The new computer keeps the chat across its own restart: everything it holds is its own now.
    let id = Identity::from_seed(&[9; 32]);
    let consent = Consent::acknowledge(&id, w.now);
    let again = HostSession::restore(id, &consent, w.host.saved(), w.host.log_after(0), w.now)
        .expect("the new host restores what it saved");
    assert_eq!(again.head(), w.host.head());
}

#[test]
fn a_member_away_during_the_move_follows_when_it_is_back_and_its_frame_lands_once() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    w.hub.disconnect(key(2));
    w.settle();
    // Written while away: it waits in the outbox.
    let seq = w.peers[ana]
        .s
        .send_text("written offline", &[], w.now)
        .unwrap();
    w.move_host(9);
    w.settle();
    assert_eq!(w.peers[bo].s.host(), key(9));
    w.peers[ana].t = w.hub.connect(key(2));
    w.run_for(6_000, 1_000);
    assert_eq!(w.peers[ana].s.ended(), None);
    assert_eq!(w.peers[ana].s.host(), key(9));
    assert_eq!(w.peers[ana].s.receipt(seq), Some(&ReceiptState::Stored));
    let b = texts(&w.peers[bo].s.take_events());
    let offline: Vec<_> = b
        .iter()
        .filter(|(_, _, t)| t == "written offline")
        .collect();
    assert_eq!(offline.len(), 1, "taken by the new host once: {b:?}");
    assert!(
        offline[0].0 > w.retired[0].0.head(),
        "logged after the move"
    );
}

#[test]
fn a_frame_the_retired_host_refused_goes_to_the_new_one() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    // The move happens before Ana's frame reaches the host: the retired host refuses it with the new key.
    let seq = w.peers[ana]
        .s
        .send_text("racing the move", &[], w.now)
        .unwrap();
    w.host
        .local_op(
            MemberOp::MoveHost {
                key: key(9),
                addr: None,
            },
            w.now,
        )
        .unwrap();
    let saved = w.host.saved();
    let log = w.host.log_after(0);
    let id = Identity::from_seed(&[9; 32]);
    let consent = Consent::acknowledge(&id, w.now);
    let new = HostSession::take_over(id, &consent, saved, log, w.now).unwrap();
    let t = w.hub.connect(new.key());
    let old = std::mem::replace(&mut w.host, new);
    let old_t = std::mem::replace(&mut w.ht, t);
    w.retired.push((old, old_t));
    w.run_for(6_000, 1_000);
    assert_eq!(w.peers[ana].s.ended(), None);
    assert_eq!(w.peers[ana].s.receipt(seq), Some(&ReceiptState::Stored));
    let logged = w.host.log_after(w.retired[0].0.head());
    assert_eq!(logged.len(), 1, "Ana's frame, once");
}

#[test]
fn only_the_owner_moves_the_host_and_never_onto_someone_elses_key() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    assert_eq!(
        w.host
            .local_op(
                MemberOp::MoveHost {
                    key: key(2),
                    addr: None
                },
                w.now
            )
            .unwrap_err(),
        Denied::AlreadyMember
    );
    assert_eq!(
        w.host
            .local_op(
                MemberOp::MoveHost {
                    key: key(1),
                    addr: None
                },
                w.now
            )
            .unwrap_err(),
        Denied::BadRequest,
        "onto the key it has already"
    );
    w.peers[ana]
        .s
        .send_op(
            MemberOp::MoveHost {
                key: key(9),
                addr: None,
            },
            w.now,
        )
        .unwrap();
    w.settle();
    assert_eq!(
        w.host.state(),
        &HostState::Active,
        "a member cannot move it"
    );
    assert_eq!(w.host.roster().owner().unwrap().key, key(1));
}

#[test]
fn a_computer_takes_up_only_a_chat_moved_to_it_and_signed_by_its_old_host() {
    let mut w = World::new(Policy::default());
    w.add(2, "ana", "Ana");
    let take = |seed: u8, saved, log| {
        let id = Identity::from_seed(&[seed; 32]);
        let consent = Consent::acknowledge(&id, 0);
        HostSession::take_over(id, &consent, saved, log, 0).map(|_| ())
    };
    // A chat still running where it is: nothing to take up.
    assert_eq!(
        take(9, w.host.saved(), w.host.log_after(0)),
        Err(RestoreError::NotOurs)
    );
    w.host
        .local_op(
            MemberOp::MoveHost {
                key: key(9),
                addr: None,
            },
            w.now,
        )
        .unwrap();
    // Moved to another computer.
    assert_eq!(
        take(8, w.host.saved(), w.host.log_after(0)),
        Err(RestoreError::NotOurs)
    );
    // An entry its old host did not sign.
    let mut log = w.host.log_after(0);
    let other = w.host.log_after(0).remove(0);
    let forged = {
        let mut f = seq_peer::wire::SignedEnvelope::open(other.entry.as_bytes())
            .unwrap()
            .payload;
        f.chat = CHAT.into();
        seq_peer::wire::SignedEnvelope::seal(&Identity::from_seed(&[7; 32]), &f)
            .unwrap()
            .to_bytes()
    };
    log[0].entry = String::from_utf8(forged).unwrap();
    assert!(matches!(
        take(9, w.host.saved(), log),
        Err(RestoreError::Log(_))
    ));
    // The real save, whole.
    assert_eq!(take(9, w.host.saved(), w.host.log_after(0)), Ok(()));
}

#[test]
fn ownership_moving_to_another_person_still_ends_the_chat_for_members() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    w.host
        .local_op(MemberOp::Transfer { to: "ana".into() }, w.now)
        .unwrap();
    w.settle();
    assert_eq!(
        w.peers[bo].s.ended(),
        Some(&Ended::HostMoved { host: key(2) }),
        "a new owner's computer has none of the chat: members are told"
    );
    assert_eq!(w.peers[ana].s.host(), key(1));
}

/// `joiner` enrolls in "acme" as a member with a code the team host `host` made.
fn enroll(team: &mut TeamLog, host: &Identity, joiner: &Identity, id: &str, now: i64) {
    let code = format!("code-{id}");
    let invite = TeamOp::Invite {
        code_hash: invite_hash(&code),
        expires_at: now + 3_600_000,
        role: TeamRole::Member,
    };
    let req = TeamLog::request(host, "acme", invite, now);
    team.append(host, &req, now).unwrap();
    let consent = Consent::acknowledge(joiner, now);
    let req = TeamLog::enroll_request(joiner, &consent, "acme", id, id, &code, now).unwrap();
    team.append(host, &req, now).unwrap();
}

#[test]
fn a_team_chat_moves_with_its_owners_place_in_the_team_and_teammates_follow() {
    let alex = Identity::from_seed(&[1; 32]);
    let consent = Consent::acknowledge(&alex, T0);
    let mut team = TeamLog::create(&alex, &consent, "acme", "Acme", "alex", "Alex", T0).unwrap();
    enroll(&mut team, &alex, &Identity::from_seed(&[2; 32]), "ana", T0);
    let spec = ChatSpec::new(CHAT, "Editor", "alex", "Alex").in_team(team.team());
    let host = HostSession::open(alex.clone(), &consent, spec, Policy::default(), T0).unwrap();
    let mut w = World::with_host(host, 4096);
    w.host
        .local_op(
            MemberOp::Add {
                member_id: "ana".into(),
                access: None,
            },
            w.now,
        )
        .unwrap();
    let ana = w.connect(2, "ana", "ana", Policy::default());
    w.peers[ana].s.send_text("before", &[], w.now).unwrap();
    w.settle();
    // The chat goes to Alex's new computer, then his place in the team: his old one, the team host until then, appends
    // the move it signed.
    let new = Identity::from_seed(&[9; 32]);
    w.move_host(9);
    let req = TeamLog::request(&alex, "acme", TeamOp::MoveHost { key: new.key() }, w.now);
    let (_, changes) = team.append(&alex, &req, w.now).unwrap();
    assert_eq!(
        changes,
        vec![TeamChange::HostMoved {
            id: "alex".into(),
            key: new.key()
        }]
    );
    // The new computer holds the team as it stands now.
    w.host.set_team(team.team().clone()).unwrap();
    w.peers[ana].s.take_events();
    w.settle();
    assert_eq!(w.peers[ana].s.ended(), None, "Ana follows, never ends");
    assert_eq!(w.peers[ana].s.host(), new.key());
    let head = w.host.head();
    w.peers[ana].s.send_text("after", &[], w.now).unwrap();
    w.settle();
    let got = texts(&w.peers[ana].s.take_events());
    assert_eq!(
        got,
        vec![(head + 1, "ana".to_string(), "after".to_string())]
    );
    // The chain with the move verifies on every machine: the team host is the new computer.
    let mut replica = TeamLog::from_entries(team.entries()).unwrap();
    assert_eq!(&replica, &team);
    assert_eq!(replica.team().owner().unwrap().key, new.key());
    // From now on the new computer changes the team, the old one does not.
    let rename = |by: &Identity| {
        let op = TeamOp::Rename {
            name: "Acme Inc".into(),
        };
        TeamLog::request(by, "acme", op, w.now)
    };
    assert_eq!(
        team.clone().append(&alex, &rename(&new), w.now).err(),
        Some(TeamError::NotTheHost)
    );
    assert_eq!(
        team.clone().append(&new, &rename(&alex), w.now).err(),
        Some(TeamError::Denied(Denied::NotATeamMember))
    );
    let (entry, _) = team.append(&new, &rename(&new), w.now).unwrap();
    replica.accept(&entry).unwrap();
    assert_eq!(replica.team().name, "Acme Inc");
    // A new teammate joins through the team at the new computer, and so into the chat.
    enroll(&mut team, &new, &Identity::from_seed(&[6; 32]), "cy", w.now);
    w.host.set_team(team.team().clone()).unwrap();
    w.host
        .local_op(
            MemberOp::Add {
                member_id: "cy".into(),
                access: None,
            },
            w.now,
        )
        .unwrap();
    w.connect(6, "cy", "cy", Policy::default());
    assert_eq!(w.host.roster().person("cy").map(|p| p.key), Some(key(6)));
}

/// The app's move holds the entry until the new computer has the chat: members are not told and their frames wait
/// unanswered, so they never talk to a computer that has nothing yet. Once released they follow, and what they wrote
/// meanwhile lands on the new host, once.
#[test]
fn a_held_move_reaches_members_only_once_the_new_host_has_the_chat() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let head = w.host.head();
    w.host.move_host(key(9), None, w.now).unwrap();
    assert_eq!(w.host.state(), &HostState::Retired { host: key(9) });
    assert!(w.host.move_held());
    assert_eq!(w.host.head(), head, "the move is not in the log yet");
    let seq = w.peers[ana]
        .s
        .send_text("while it moves", &[], w.now)
        .unwrap();
    w.run_for(6_000, 1_000);
    assert_eq!(w.peers[ana].s.host(), key(1), "not told yet");
    assert_eq!(w.peers[ana].s.upto(), head);
    assert_eq!(w.peers[ana].s.receipt(seq), None, "it waits, unanswered");
    let (saved, log) = w.host.move_save();
    let id = Identity::from_seed(&[9; 32]);
    let consent = Consent::acknowledge(&id, w.now);
    let new = HostSession::take_over(id, &consent, saved, log, w.now).unwrap();
    assert_eq!(new.head(), head + 1, "the new host has the move last");
    let t = w.hub.connect(new.key());
    let old = std::mem::replace(&mut w.host, new);
    let old_t = std::mem::replace(&mut w.ht, t);
    w.retired.push((old, old_t));
    assert!(w.retired[0].0.release_move());
    assert!(!w.retired[0].0.move_held());
    assert_eq!(w.retired[0].0.head(), head + 1);
    w.run_for(6_000, 1_000);
    assert_eq!(w.peers[ana].s.host(), key(9));
    assert_eq!(w.peers[ana].s.ended(), None);
    assert_eq!(w.peers[ana].s.receipt(seq), Some(&ReceiptState::Stored));
    assert_eq!(w.host.log_after(head + 1).len(), 1, "her frame, once");
}

/// The app's held move keeps the owner's old key among their earlier keys as a logged one does, so someone who joins
/// after it still reads what the owner said on the old computer.
#[test]
fn after_a_held_move_someone_who_joins_reads_what_the_owner_said_before_it() {
    let mut w = World::new(Policy::default());
    w.host
        .local_text("said on the old computer", &[], &mut w.hsink, w.now)
        .unwrap();
    w.host.move_host(key(9), None, w.now).unwrap();
    let (saved, log) = w.host.move_save();
    let id = Identity::from_seed(&[9; 32]);
    let consent = Consent::acknowledge(&id, w.now);
    let new = HostSession::take_over(id, &consent, saved, log, w.now).unwrap();
    let t = w.hub.connect(new.key());
    let old = std::mem::replace(&mut w.host, new);
    let old_t = std::mem::replace(&mut w.ht, t);
    w.retired.push((old, old_t));
    assert!(w.retired[0].0.release_move());
    w.settle();
    let ana = w.add(2, "ana", "Ana");
    let ev = w.peers[ana].s.take_events();
    assert!(dropped(&ev).is_empty(), "{:?}", dropped(&ev));
    assert_eq!(past(&ev), ["said on the old computer"]);
}

/// A member that never met the new host learns from the move where to reach it: the address the old host names with
/// the move, whether the member takes the move's entry or comes back after it.
#[test]
fn members_follow_the_new_host_with_the_address_the_move_names() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    w.hub.disconnect(key(2));
    w.settle();
    let at = PeerAddr {
        relay: Some("https://relay.example.net/".into()),
        direct: vec!["192.0.2.7:4433".into()],
    };
    w.host.move_host(key(9), Some(at.clone()), w.now).unwrap();
    let (saved, log) = w.host.move_save();
    let id = Identity::from_seed(&[9; 32]);
    let consent = Consent::acknowledge(&id, w.now);
    let new = HostSession::take_over(id, &consent, saved, log, w.now).unwrap();
    let t = w.hub.connect(new.key());
    let old = std::mem::replace(&mut w.host, new);
    let old_t = std::mem::replace(&mut w.ht, t);
    w.retired.push((old, old_t));
    assert!(w.retired[0].0.release_move());
    w.settle();
    w.peers[ana].t = w.hub.connect(key(2));
    w.run_for(6_000, 1_000);
    for p in [bo, ana] {
        let followed: Vec<_> = (w.peers[p].s.take_events().into_iter())
            .filter_map(|e| match e {
                MemberEvent::HostFollowed { host, addr } => Some((host, addr)),
                _ => None,
            })
            .collect();
        assert_eq!(followed, [(key(9), Some(at.clone()))], "member {p}");
    }
}

/// A held move taken back leaves the chat as it was: same roster and log, members never followed, and what they
/// wrote meanwhile is taken here. A copy the new computer took up meanwhile reaches nobody: members take log entries
/// only from the host they talk to.
#[test]
fn a_held_move_taken_back_runs_on_where_it_was_and_the_new_copy_reaches_nobody() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    w.peers[ana].s.send_text("before", &[], w.now).unwrap();
    w.settle();
    let (head, roster) = (w.host.head(), w.host.roster().clone());
    w.host.move_host(key(9), None, w.now).unwrap();
    let seq = w.peers[ana]
        .s
        .send_text("while it moves", &[], w.now)
        .unwrap();
    w.run_for(4_000, 1_000);
    let (saved, log) = w.host.move_save();
    let id = Identity::from_seed(&[9; 32]);
    let consent = Consent::acknowledge(&id, w.now);
    let copy = HostSession::take_over(id, &consent, saved, log, w.now).unwrap();
    assert!(w.host.undo_move());
    assert!(!w.host.undo_move(), "once");
    assert_eq!(w.host.state(), &HostState::Active);
    assert_eq!(w.host.roster(), &roster);
    assert_eq!(w.host.head(), head);
    w.run_for(6_000, 1_000);
    w.host
        .local_text("after", &[], &mut w.hsink, w.now)
        .unwrap();
    w.settle();
    assert_eq!(w.peers[ana].s.host(), key(1));
    assert_eq!(w.peers[ana].s.ended(), None);
    assert_eq!(w.peers[ana].s.receipt(seq), Some(&ReceiptState::Stored));
    let got = texts(&w.peers[ana].s.take_events());
    let want = [
        (head + 1, "ana".to_string(), "while it moves".to_string()),
        (head + 2, "alex".to_string(), "after".to_string()),
    ];
    assert_eq!(
        &got[got.len() - 2..],
        &want[..],
        "the log goes on as if no move began"
    );
    // The copy's move entry, signed by the new computer, is dropped: she still talks to the computer she knew.
    let moved = copy.log_after(head).remove(0);
    let upto = w.peers[ana].s.upto();
    let mut sink = seq_peer::prompt::NoSink;
    w.peers[ana]
        .s
        .handle(key(9), moved.entry.as_bytes(), &mut sink, w.now);
    assert_eq!(w.peers[ana].s.host(), key(1));
    assert_eq!(w.peers[ana].s.upto(), upto);
    assert_eq!(
        dropped(&w.peers[ana].s.take_events()),
        ["not from this chat's host"]
    );
}

/// A held move is saved held: a restart neither tells it nor loses it.
#[test]
fn a_held_move_stays_held_across_a_restart() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let head = w.host.head();
    w.host.move_host(key(9), None, w.now).unwrap();
    w.restart_host(|_| {});
    assert!(w.host.move_held());
    assert_eq!(w.host.state(), &HostState::Retired { host: key(9) });
    assert_eq!(
        w.peers[ana].s.host(),
        key(1),
        "her Hello is welcomed without it"
    );
    assert_eq!(w.host.move_save().0.head, head + 1);
    // A held move whose entry is not this host's move is not opened.
    let id = Identity::from_seed(&[1; 32]);
    let consent = Consent::acknowledge(&id, w.now);
    let mut saved = w.host.saved();
    saved.state = seq_peer::host::SavedState::Retired { host: key(8) };
    assert!(matches!(
        HostSession::restore(id, &consent, saved, w.host.log_after(0), w.now),
        Err(RestoreError::Log(_))
    ));
    assert!(w.host.release_move());
    w.settle();
    assert_eq!(w.peers[ana].s.host(), key(9), "told once released");
}

/// A chat moved by a previous build has no `earlier` keys or `key_from` in its saved roster or roster snapshots.
/// Restoring it rebuilds the owner's missing `earlier` ranges from the `move_host` entries in the kept log, so friends
/// paging history see the owner's messages and files from before the move, while each key still speaks only in the
/// entries it held.
#[test]
fn restoring_a_chat_moved_by_an_older_build_rebuilds_earlier_keys_for_history() {
    let mut w = World::new(Policy::default());
    w.host
        .local_text("said on the old computer", &[], &mut w.hsink, w.now)
        .unwrap();
    w.host
        .share("plan.txt", "text/plain", b"the plan", None, w.now)
        .unwrap();
    let bo = w.add(3, "bo", "Bo");
    w.peers[bo]
        .s
        .send_text("bo before the move", &[], w.now)
        .unwrap();
    w.settle();
    w.move_host(9);
    let move_seq = w.retired[0].0.head();
    w.settle();
    w.host
        .local_text("said on the new computer", &[], &mut w.hsink, w.now)
        .unwrap();
    // Simulate a save written by the previous build: no `earlier`, no `key_from`, in roster or snapshots.
    let mut saved = w.host.saved();
    let log = w.host.log_after(0);
    for r in std::iter::once(&mut saved.roster).chain(saved.rosters.iter_mut().map(|(_, r)| r)) {
        for p in &mut r.people {
            p.earlier.clear();
            p.key_from = 0;
        }
    }
    let id = Identity::from_seed(&[9; 32]);
    let consent = Consent::acknowledge(&id, w.now);
    w.host = HostSession::restore(id, &consent, saved, log, w.now).unwrap();
    let owner = w.host.roster().owner().unwrap();
    assert_eq!(
        owner.earlier,
        [seq_peer::roster::EarlierKey {
            key: key(1),
            from: 0,
            until: move_seq,
        }]
    );
    assert_eq!(owner.key_from, move_seq);
    assert!(!w.host.roster().spoke_for(&key(1), "alex", move_seq));
    assert!(!w.host.roster().spoke_for(&key(9), "alex", move_seq - 1));
    let plan_hash = seq_peer::blob::file_hash(b"the plan");
    assert_eq!(
        w.host.files_missing(),
        std::slice::from_ref(&plan_hash),
        "owner's pre-move file is recognized as the owner's"
    );
    w.host.take_file(b"the plan").unwrap();
    assert_eq!(w.host.own_files().len(), 1);
    let ana = w.add(2, "ana", "Ana");
    let ev = w.peers[ana].s.take_events();
    assert!(dropped(&ev).is_empty(), "{:?}", dropped(&ev));
    assert_eq!(
        past(&ev),
        [
            "said on the old computer",
            "plan.txt",
            "bo before the move",
            "said on the new computer"
        ]
    );
}

/// Taking over a chat whose earlier move was made by a previous build (missing `earlier` and `key_from` in the shipped
/// save) rebuilds every move in the kept log and narrows any over-wide range to what the log proves.
#[test]
fn taking_over_a_chat_moved_before_by_an_older_build_rebuilds_earlier_keys() {
    let mut w = World::new(Policy::default());
    w.host
        .local_text("on first computer", &[], &mut w.hsink, w.now)
        .unwrap();
    w.move_host(9);
    let m1 = w.retired[0].0.head();
    w.host
        .local_text("on second computer", &[], &mut w.hsink, w.now)
        .unwrap();
    w.host.move_host(key(8), None, w.now).unwrap();
    let (mut saved, log) = w.host.move_save();
    let m2 = saved.head;
    // Simulate a save whose first move came from a previous build: key 9's earlier range was widened to 0..m2 and
    // key 1 was missing completely.
    for r in std::iter::once(&mut saved.roster).chain(saved.rosters.iter_mut().map(|(_, r)| r)) {
        if let Some(o) = r.people.iter_mut().find(|p| p.id == "alex") {
            o.earlier = if o.key == key(8) {
                vec![seq_peer::roster::EarlierKey {
                    key: key(9),
                    from: 0,
                    until: m2,
                }]
            } else {
                vec![]
            };
            o.key_from = 0;
        }
    }
    let id = Identity::from_seed(&[8; 32]);
    let consent = Consent::acknowledge(&id, w.now);
    let took = HostSession::take_over(id, &consent, saved, log, w.now).unwrap();
    let owner = took.roster().owner().unwrap();
    assert_eq!(owner.key, key(8));
    assert_eq!(owner.key_from, m2);
    assert_eq!(
        owner.earlier,
        [
            seq_peer::roster::EarlierKey {
                key: key(1),
                from: 0,
                until: m1,
            },
            seq_peer::roster::EarlierKey {
                key: key(9),
                from: m1,
                until: m2,
            },
        ]
    );
    assert!(took.roster().spoke_for(&key(1), "alex", m1 - 1));
    assert!(!took.roster().spoke_for(&key(1), "alex", m1));
    assert!(took.roster().spoke_for(&key(9), "alex", m1));
    assert!(!took.roster().spoke_for(&key(9), "alex", m1 - 1));
    assert!(!took.roster().spoke_for(&key(9), "alex", m2));
    assert!(!took.roster().spoke_for(&key(8), "alex", m2 - 1));
}

/// Rebuilding `earlier` from a trimmed log never widens a range past the first kept entry, never invents a range when
/// the move is the first kept entry, and preserves already-recorded narrower ranges from before the trim.
#[test]
fn rebuilding_earlier_from_a_trimmed_log_never_widens_past_what_the_log_proves() {
    let mut w = World::new(Policy::default());
    w.host
        .local_text("first", &[], &mut w.hsink, w.now)
        .unwrap();
    w.move_host(9);
    let m1 = w.retired[0].0.head();
    w.host
        .local_text("mid 1", &[], &mut w.hsink, w.now)
        .unwrap();
    w.host
        .local_text("mid 2", &[], &mut w.hsink, w.now)
        .unwrap();
    w.move_host(8);
    let m2 = w.retired[1].0.head();
    w.host.local_text("last", &[], &mut w.hsink, w.now).unwrap();

    let id = Identity::from_seed(&[8; 32]);
    let consent = Consent::acknowledge(&id, w.now);
    let full_saved = w.host.saved();
    let full_log = w.host.log_after(0);

    // Case A: trimmed log starts at m1 + 2 (Move 1 scrolled off), roster has no earlier/key_from.
    let first_kept = m1 + 2;
    let trimmed: Vec<_> = full_log
        .iter()
        .filter(|e| e.seq >= first_kept)
        .cloned()
        .collect();
    let mut old_saved = full_saved.clone();
    for r in
        std::iter::once(&mut old_saved.roster).chain(old_saved.rosters.iter_mut().map(|(_, r)| r))
    {
        for p in &mut r.people {
            p.earlier.clear();
            p.key_from = 0;
        }
    }
    let restored =
        HostSession::restore(id.clone(), &consent, old_saved, trimmed.clone(), w.now).unwrap();
    let owner = restored.roster().owner().unwrap();
    assert_eq!(owner.key_from, m2);
    assert_eq!(
        owner.earlier,
        [seq_peer::roster::EarlierKey {
            key: key(9),
            from: first_kept,
            until: m2,
        }]
    );
    assert!(restored.roster().spoke_for(&key(9), "alex", first_kept));
    assert!(
        !restored.roster().spoke_for(&key(9), "alex", first_kept - 1),
        "never widened before the first kept log entry"
    );

    // Case B: roster already has the full earlier ranges from the current build -> trimmed log preserves them.
    let preserved =
        HostSession::restore(id.clone(), &consent, full_saved.clone(), trimmed, w.now).unwrap();
    assert_eq!(
        preserved.roster().owner().unwrap().earlier,
        full_saved.roster.owner().unwrap().earlier
    );

    // Case C: trimmed log starts AT m2 (no entries before m2) -> key_from = m2, no invented earlier range.
    let at_move: Vec<_> = full_log.iter().filter(|e| e.seq >= m2).cloned().collect();
    let mut bare = full_saved;
    for r in std::iter::once(&mut bare.roster).chain(bare.rosters.iter_mut().map(|(_, r)| r)) {
        for p in &mut r.people {
            p.earlier.clear();
            p.key_from = 0;
        }
    }
    let at_m2 = HostSession::restore(id, &consent, bare, at_move, w.now).unwrap();
    let owner = at_m2.roster().owner().unwrap();
    assert_eq!(owner.key_from, m2);
    assert!(owner.earlier.is_empty());
}

/// An ownership transfer (`Transfer`) stops the `MoveHost` chain: the previous owner's earlier keys never attach to the
/// new owner.
#[test]
fn rebuilding_earlier_stops_at_an_ownership_transfer() {
    let mut w = World::new(Policy::default());
    w.host
        .local_text("alice on 1", &[], &mut w.hsink, w.now)
        .unwrap();
    w.move_host(9);
    let _bo = w.add(2, "bo", "Bo");
    w.host
        .local_op(MemberOp::Transfer { to: "bo".into() }, w.now)
        .unwrap();
    let transfer_seq = w.host.head();
    // Simulate a chat hosted by Bo (key 2) after Transfer, who then moved to key 8 on an older build.
    // Build the moved log cleanly by having Bo move key 2 -> key 8.
    let mut saved = w.host.saved();
    let mut log = w.host.log_after(0);
    // Re-sign log as key 2 so Bo hosts after transfer, then Bo logs MoveHost to key 8.
    let bo_id = Identity::from_seed(&[2; 32]);
    let bo_consent = Consent::acknowledge(&bo_id, w.now);
    for e in &mut log {
        let p = SignedEnvelope::open(e.entry.as_bytes()).unwrap().payload;
        e.entry = String::from_utf8(SignedEnvelope::seal(&bo_id, &p).unwrap().to_bytes()).unwrap();
    }
    saved.person = "bo".into();
    saved.state = seq_peer::host::SavedState::Active;
    let mut bo_host = HostSession::restore(bo_id, &bo_consent, saved, log, w.now).unwrap();
    bo_host
        .local_text("bo on 2", &[], &mut w.hsink, w.now)
        .unwrap();
    bo_host.move_host(key(8), None, w.now).unwrap();
    let (mut moved_saved, moved_log) = bo_host.move_save();
    let bo_move_seq = moved_saved.head;
    for r in std::iter::once(&mut moved_saved.roster)
        .chain(moved_saved.rosters.iter_mut().map(|(_, r)| r))
    {
        for p in &mut r.people {
            p.earlier.clear();
            p.key_from = 0;
        }
    }
    let id8 = Identity::from_seed(&[8; 32]);
    let consent8 = Consent::acknowledge(&id8, w.now);
    let took = HostSession::take_over(id8, &consent8, moved_saved, moved_log, w.now).unwrap();
    let owner = took.roster().owner().unwrap();
    assert_eq!(owner.id, "bo");
    assert_eq!(owner.key, key(8));
    assert_eq!(owner.key_from, bo_move_seq);
    assert_eq!(
        owner.earlier,
        [seq_peer::roster::EarlierKey {
            key: key(2),
            from: transfer_seq,
            until: bo_move_seq,
        }]
    );
    assert!(
        !owner
            .earlier
            .iter()
            .any(|e| e.key == key(1) || e.key == key(9)),
        "Alice's keys never attach to Bo"
    );
}

/// Only the owner's files ship with the move: a friend's files are on the friend's computer. Once the friend follows,
/// the new host pulls every one of them again, past the few it pulls at once, and checks each as any upload, so the
/// rest of the chat still gets them.
#[test]
fn a_friends_files_are_served_by_the_new_host_once_they_follow() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    let mut files = vec![];
    for i in 0..=seq_peer::host::MAX_UPLOADS_PER_MEMBER {
        let bytes = format!("ana's notes {i} from before the move").into_bytes();
        w.peers[ana]
            .s
            .share(&format!("notes-{i}.txt"), "text/plain", &bytes, None, w.now)
            .unwrap();
        w.settle();
        files.push((seq_peer::blob::file_hash(&bytes), bytes));
    }
    for (hash, _) in &files {
        assert!(w.host.blob(hash).is_some(), "the old host took it");
    }
    w.move_host(9);
    w.run_for(6_000, 50);
    assert_eq!(w.peers[ana].s.host(), key(9));
    assert_eq!(w.peers[bo].s.host(), key(9));
    for (i, (hash, bytes)) in files.iter().enumerate() {
        w.peers[bo].s.fetch(hash, w.now).unwrap();
        w.run_for(5_000, 50);
        assert_eq!(
            w.peers[bo].s.file(hash),
            Some(&bytes[..]),
            "Bo gets Ana's file {i} from the new host"
        );
    }
}

/// The new host takes a member's file only from a key that spoke for its announcement in the log, and only bytes
/// that match it: not from another member, not from a new key given the same member id, not a forged chunk.
#[test]
fn the_new_host_takes_a_members_file_only_from_its_announcer_and_only_its_bytes() {
    use seq_peer::blob::{self, BlobChunk};
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    let bytes = b"ana's own file".to_vec();
    let hash = blob::file_hash(&bytes);
    w.peers[ana]
        .s
        .share("ana.txt", "text/plain", &bytes, None, w.now)
        .unwrap();
    w.settle();
    // Ana is away when the chat moves, so the new host has no bytes of her file.
    w.hub.disconnect(key(2));
    w.move_host(9);
    w.run_for(6_000, 50);
    assert!(w.host.blob(&hash).is_none());
    let (_, chunks) = blob::chunk("ana.txt", "text/plain", &bytes, "ana", None).unwrap();
    let push = |w: &mut World, who: usize, seed: u8, chunks: &[BlobChunk]| {
        let id = Identity::from_seed(&[seed; 32]);
        for chunk in chunks {
            let p = Payload {
                chat: CHAT.into(),
                seq: 0,
                sent_at: w.now,
                frame: Frame::BlobChunk {
                    chunk: chunk.clone(),
                },
            };
            w.peers[who]
                .s
                .raw_control(SignedEnvelope::seal(&id, &p).unwrap().to_bytes());
        }
        w.run_for(1_000, 50);
    };

    push(&mut w, bo, 3, &chunks);
    assert!(w.host.blob(&hash).is_none(), "Bo did not announce it");

    // Ana leaves; a new key joins as the same member id. It never spoke for the announcement.
    w.host
        .local_op(
            MemberOp::Remove {
                member_id: "ana".into(),
            },
            w.now,
        )
        .unwrap();
    w.settle();
    let eve = w.add(4, "ana", "Ana");
    w.run_for(1_000, 50);
    push(&mut w, eve, 4, &chunks);
    assert!(
        w.host.blob(&hash).is_none(),
        "a key that did not announce the file is never asked for it"
    );

    // Bo's own file, answered with other bytes after the host restarts: refused, and never served.
    let mine = b"bo's real file".to_vec();
    let mine_hash = blob::file_hash(&mine);
    w.peers[bo]
        .s
        .share("bo.txt", "text/plain", &mine, None, w.now)
        .unwrap();
    w.settle();
    w.peers[bo].s.cancel_share(&mine_hash, w.now);
    let id9 = Identity::from_seed(&[9; 32]);
    let saved = w.host.saved();
    let log = w.host.log_after(0);
    w.hub.disconnect(key(9));
    w.host = HostSession::restore(
        id9.clone(),
        &Consent::acknowledge(&id9, T0),
        saved,
        log,
        w.now,
    )
    .unwrap();
    w.ht = w.hub.connect(key(9));
    w.reconnect(bo);
    let (_, mut forged) =
        blob::chunk("bo.txt", "text/plain", b"other bytes!!!", "bo", None).unwrap();
    for c in &mut forged {
        c.hash = mine_hash.clone();
    }
    push(&mut w, bo, 3, &forged);
    assert!(
        w.host.blob(&mine_hash).is_none(),
        "bytes off the hash are refused"
    );
    assert!(
        w.host.take_events().iter().any(
            |e| matches!(e, seq_peer::HostEvent::BlobFailed { hash: h, .. } if *h == mine_hash)
        ),
        "the host says the pull failed"
    );
}
