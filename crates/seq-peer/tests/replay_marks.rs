//! Ticket 731, security review round 4: what a machine's replay marks ([`seq_peer::member::Seen`]) drop must not leave
//! machines with different chats. The host refuses what members would drop (a readmitted person's frame dated back into
//! an earlier membership); a roster change a machine drops anyway (from a host that did not know that membership) is
//! resynced whatever comes after it; a hostile host cannot make a machine let go of a person's mark by sending its own
//! roster; and a machine cannot report an entry it was never sent.
use crate::common::{key, World, CHAT, T0};
use seq_peer::host::HostEvent;
use seq_peer::id::Identity;
use seq_peer::member::{Ended, MemberEvent, MemberSession};
use seq_peer::transport::{Received, Route};
use seq_peer::wire::{Frame, Payload, ReceiptState, Refusal, SignedEnvelope};
use seq_peer::{Consent, Policy, Transport};
use sequence_core::group::ChatMember;
use serde_json::{json, Value};

/// The `held_full` receipt of a note to Ana's Codex.
fn full() -> ReceiptState {
    ReceiptState::Refused {
        refusal: Refusal::HeldFull {
            agent: Some("codex".into()),
        },
    }
}

fn de<T: serde::de::DeserializeOwned>(v: Value) -> T {
    serde_json::from_value(v).unwrap()
}

/// Alex hosts with his agent `claude` (auto mode); Ana (with her agent `codex`) and Bo join.
fn world_with(history: bool) -> (World, usize, usize) {
    let mut w = World::new(Policy::default());
    if !history {
        let off = de(json!({"op": "set_defaults", "access": {"history": false, "mode": null}}));
        w.host.local_op(off, w.now).unwrap();
    }
    w.host_agent("claude");
    w.host
        .set_agent_settings("claude", de(json!({"mode": "auto"})))
        .unwrap();
    let (ana, bo) = (w.add(2, "ana", "Ana"), w.add(3, "bo", "Bo"));
    let codex = ChatMember::agent(
        "codex",
        "Codex",
        "codex",
        de(json!({"how": "local_of", "owner": "ana"})),
    );
    let op = de(json!({"op": "add_agent", "member": codex, "attribution": null}));
    w.peers[ana].s.send_op(op, w.now).unwrap();
    w.settle();
    (w, ana, bo)
}

fn world() -> (World, usize, usize) {
    world_with(true)
}

fn note(w: &mut World, i: usize, to: &str, text: &str) -> u64 {
    let s = w.peers[i].s.send_note(to, text, w.now).unwrap();
    w.settle();
    s
}

fn note_payload(seq: u64, now: i64, from: &str, to: &str, text: &str) -> Payload {
    let body = json!({"kind": "text", "text": text, "mentions": []});
    let env = json!({"v": 1, "id": format!("{from}-{seq}"), "chat_id": CHAT, "from": from, "sent_at": now, "body": body});
    let frame = json!({"kind": "chat", "env": env, "msg": {"type": "note", "to": to}});
    de(json!({"chat": CHAT, "seq": seq, "sent_at": now, "frame": frame}))
}

fn text_payload(seq: u64, now: i64, from: &str, text: &str) -> Payload {
    let body = json!({"kind": "text", "text": text, "mentions": []});
    let env = json!({"v": 1, "id": format!("{from}-{seq}"), "chat_id": CHAT, "from": from, "sent_at": now, "body": body});
    let frame = json!({"kind": "chat", "env": env});
    de(json!({"chat": CHAT, "seq": seq, "sent_at": now, "frame": frame}))
}

/// Peer `i` sends a note signed by hand (its next number, now) and the world settles: its number and bytes.
fn raw_note(w: &mut World, i: usize, from: &str, to: &str, text: &str) -> (u64, Vec<u8>) {
    let seq = w.peers[i].s.saved().seq + 1;
    let id = Identity::from_seed(&[w.peers[i].seed; 32]);
    let bytes = SignedEnvelope::seal(&id, &note_payload(seq, w.now, from, to, text))
        .unwrap()
        .to_bytes();
    w.peers[i].s.raw_control(bytes.clone());
    w.settle();
    (seq, bytes)
}

/// A `hold_refused` frame for log entry `host_seq`, signed by peer `i`'s key.
fn hold_refused(w: &World, i: usize, host_seq: u64) -> Vec<u8> {
    let id = Identity::from_seed(&[w.peers[i].seed; 32]);
    let p = Payload {
        chat: CHAT.into(),
        seq: 0,
        sent_at: w.now,
        frame: Frame::HoldRefused { host_seq },
    };
    SignedEnvelope::seal(&id, &p).unwrap().to_bytes()
}

fn report_full(w: &mut World, i: usize, host_seq: u64) {
    let bytes = hold_refused(w, i, host_seq);
    w.peers[i].s.raw_control(bytes);
    w.settle();
}

/// The owner removes Bo (peer `bo`, the last one) and lets the same key in again with invite `code`: a new machine
/// session, numbering from 1, a minute later. The new index of Bo's machine.
fn readmit_bo(w: &mut World, bo: usize, code: &str) -> usize {
    w.host
        .local_op(de(json!({"op": "remove", "member_id": "bo"})), w.now)
        .unwrap();
    w.settle();
    w.hub.disconnect(key(3));
    w.peers.remove(bo);
    w.now += 60_000;
    w.invite(code);
    let bo = w.join(3, "bo", "Bo", Some(code), Policy::default());
    if w.host.roster().person("bo").is_none() {
        w.host.admit(&key(3), w.now).unwrap();
        w.settle();
    }
    assert!(w.peers[bo]
        .s
        .roster()
        .is_some_and(|r| r.person("bo").is_some()));
    bo
}

/// A Hello signed by peer `i`'s key that says its machine has the log up to `resume_after`.
fn hello_from(w: &World, i: usize, resume_after: u64) -> Vec<u8> {
    let p = Payload {
        chat: CHAT.into(),
        seq: 0,
        sent_at: w.now,
        frame: Frame::Hello {
            name: "Ana".into(),
            resume_after,
            next_seq: w.peers[i].s.saved().seq + 1,
            invite: None,
            person_id: Some("ana".into()),
        },
    };
    let id = Identity::from_seed(&[w.peers[i].seed; 32]);
    SignedEnvelope::seal(&id, &p).unwrap().to_bytes()
}

fn replays(evs: &[MemberEvent]) -> usize {
    evs.iter()
        .filter(|e| matches!(e, MemberEvent::Dropped { why } if why.contains("replays")))
        .count()
}

/// Why the host refused peer `i`'s frame `of`, as the wire names it.
fn refusal(w: &World, i: usize, of: u64) -> Option<String> {
    let v = serde_json::to_value(w.peers[i].s.receipt(of)?).ok()?;
    v["refusal"]["why"].as_str().map(String::from)
}

/// The world up to: Bo let in again (his second membership), an admin, his mark on Ana's machine moved to it. With
/// `older_host`, the host then restarts from a save that does not bound his earlier membership (one written before
/// ticket 731 round 4) and a kept log that no longer holds it (4096 later entries pushed it out): it stores what he
/// dates back, and Ana's machine drops it.
fn readmitted_admin(older_host: bool) -> (World, usize, usize) {
    let (mut w, ana, bo) = world();
    w.peers[bo].s.send_text("hello", &[], w.now).unwrap();
    w.settle();
    let first = w.host.head() + 1;
    let bo = readmit_bo(&mut w, bo, "again");
    let admin = de(json!({"op": "set_role", "member_id": "bo", "role": "admin"}));
    w.host.local_op(admin, w.now).unwrap();
    w.peers[bo].s.send_text("back", &[], w.now).unwrap();
    w.settle();
    if older_host {
        w.restart_host_from(first, |saved| {
            saved.as_object_mut().unwrap().remove("left_at");
        });
    }
    w.peers[ana].s.take_events();
    (w, ana, bo)
}

fn admit_eve() -> seq_peer::roster::MemberOp {
    de(json!({"op": "admit", "id": "eve", "name": "Eve", "key": key(9), "access": null}))
}

// ------------------------------------------------- a roster change a machine drops: resynced whatever follows

#[test]
fn a_dropped_roster_change_that_is_the_last_entry_takes_the_hosts_roster() {
    let (mut w, ana, bo) = readmitted_admin(true);
    w.peers[bo].s.send_op(admit_eve(), T0 - 1).unwrap();
    w.settle();
    assert!(
        replays(&w.peers[ana].s.take_events()) >= 1,
        "control: dropped"
    );
    assert!(w.host.roster().person("eve").is_some());
    assert!(w.peers[ana].s.roster().unwrap().person("eve").is_some());
}

#[test]
fn one_entry_behind_a_dropped_roster_change_does_not_defeat_the_resync() {
    // Security review of 731 round 3 (B1): the same admin sends one more frame right behind the dated-back admission.
    // Ana's machine applied it before the Welcome it asked for came, then threw that Welcome away as an older roster,
    // and nothing asked again: Eve read what Ana wrote while Ana's roster never showed her.
    let (mut w, ana, bo) = readmitted_admin(true);
    w.peers[bo].s.send_op(admit_eve(), T0 - 1).unwrap();
    w.peers[bo].s.send_text("one more", &[], w.now).unwrap();
    w.settle();
    assert!(
        replays(&w.peers[ana].s.take_events()) >= 1,
        "control: dropped"
    );
    w.run_for(20_000, 1_000);
    assert!(
        w.host.roster().person("eve").is_some(),
        "the host let Eve in"
    );
    let eve = w.connect(9, "eve", "Eve", Policy::default());
    w.peers[eve].s.take_events();
    w.peers[ana]
        .s
        .send_text("for the people I see", &[], w.now)
        .unwrap();
    w.settle();
    w.run_for(20_000, 1_000);
    let read =
        w.peers[eve].s.take_events().iter().any(
            |e| matches!(e, MemberEvent::Message { text, .. } if text == "for the people I see"),
        );
    assert!(read, "control: Eve reads it");
    assert!(
        w.peers[ana].s.roster().unwrap().person("eve").is_some(),
        "so Ana's machine shows her"
    );
    let shown = w.peers[ana].s.take_events();
    assert!(
        !shown
            .iter()
            .any(|e| matches!(e, MemberEvent::Message { text, .. } if text == "one more")),
        "the entry behind it is not shown twice"
    );
}

#[test]
fn an_entry_logged_before_the_resync_does_not_defeat_it() {
    // B1 again, with nobody pipelining: the owner just happens to write right after the host takes Bo's op in.
    let (mut w, ana, bo) = readmitted_admin(true);
    w.peers[bo].s.send_op(admit_eve(), T0 - 1).unwrap();
    let (now, p) = (w.now, &mut w.peers[bo]);
    p.s.pump(&mut p.t, &mut p.sink, now);
    let mut seen = 0;
    while let Some(r) = w.ht.try_recv() {
        if let Received::Frame { from, bytes } = r {
            w.host.handle(from, &bytes, &mut w.hsink, w.now);
            seen += 1;
        }
    }
    assert!(seen > 0);
    assert!(
        w.host.roster().person("eve").is_some(),
        "the host let Eve in"
    );
    w.host
        .local_text("lunch?", &[], &mut w.hsink, w.now)
        .unwrap();
    w.settle();
    w.run_for(20_000, 1_000);
    assert!(w.peers[ana].s.roster().unwrap().person("eve").is_some());
    assert_eq!(w.peers[ana].s.upto(), w.host.head(), "and the chat went on");
}

#[test]
fn a_machine_that_catches_up_past_a_dropped_roster_change_takes_the_hosts_roster() {
    // B1 again: Ana's machine is offline when the dated-back admission is logged and the chat goes on; it reads the log
    // in one go when it is back.
    let (mut w, ana, bo) = readmitted_admin(true);
    w.hub.disconnect(key(2));
    w.settle();
    w.peers[bo].s.send_op(admit_eve(), T0 - 1).unwrap();
    w.settle();
    w.host
        .local_text("and the chat goes on", &[], &mut w.hsink, w.now)
        .unwrap();
    w.settle();
    w.peers[ana].t = w.hub.connect(key(2));
    w.settle();
    w.run_for(20_000, 1_000);
    assert!(w.host.roster().person("eve").is_some());
    assert_eq!(
        w.peers[ana].s.upto(),
        w.host.head(),
        "control: she caught up"
    );
    assert!(w.peers[ana].s.roster().unwrap().person("eve").is_some());
}

#[test]
fn an_older_welcome_does_not_end_a_resync() {
    // The Hello a dropped roster change sends is lost, and a Welcome for an earlier Hello comes instead: the machine
    // neither takes that roster nor stops asking.
    let (mut w, ana, bo) = readmitted_admin(true);
    let older = serde_json::to_value(w.peers[ana].s.roster().unwrap()).unwrap();
    let before = w.peers[ana].s.upto();
    w.peers[bo].s.send_op(admit_eve(), T0 - 1).unwrap();
    let (now, p) = (w.now, &mut w.peers[bo]);
    p.s.pump(&mut p.t, &mut p.sink, now);
    w.host.pump(&mut w.ht, &mut w.hsink, w.now);
    let (now, p) = (w.now, &mut w.peers[ana]);
    p.s.pump(&mut p.t, &mut p.sink, now);
    assert!(replays(&p.s.take_events()) >= 1, "control: dropped");
    assert!(hellos_to_host(&mut w) >= 1, "its Hello, lost on the way");
    hostile(
        &mut w,
        ana,
        de(
            json!({"kind": "welcome", "roster": older, "roster_at": before, "log_head": before, "log_from": 1}),
        ),
    );
    assert!(w.peers[ana].s.roster().unwrap().person("eve").is_none());
    w.run_for(20_000, 1_000);
    assert!(w.peers[ana].s.roster().unwrap().person("eve").is_some());
    assert_eq!(w.peers[ana].s.upto(), w.host.head());
}

/// Ana's machine is offline while Bo's dated-back admission of Eve is logged on a host that does not bound his earlier
/// membership, and Eve writes right after it. The new index of Eve's machine.
fn eve_writes_behind_a_dropped_admission(w: &mut World, bo: usize) -> usize {
    w.hub.disconnect(key(2));
    w.settle();
    w.peers[bo].s.send_op(admit_eve(), T0 - 1).unwrap();
    w.settle();
    let eve = w.connect(9, "eve", "Eve", Policy::default());
    w.peers[eve].s.send_text("hi from eve", &[], w.now).unwrap();
    w.settle();
    eve
}

fn shows_eve(evs: &[MemberEvent]) -> bool {
    evs.iter()
        .any(|e| matches!(e, MemberEvent::Message { text, .. } if text == "hi from eve"))
}

#[test]
fn what_follows_a_dropped_roster_change_waits_for_the_hosts_roster() {
    // Taken against the roster without the admission, Eve's first message would be dropped for good.
    let (mut w, ana, bo) = readmitted_admin(true);
    eve_writes_behind_a_dropped_admission(&mut w, bo);
    w.peers[ana].t = w.hub.connect(key(2));
    w.settle();
    w.run_for(20_000, 1_000);
    assert_eq!(w.peers[ana].s.upto(), w.host.head());
    assert!(shows_eve(&w.peers[ana].s.take_events()));
}

#[test]
fn what_waited_early_behind_a_dropped_roster_change_waits_for_the_hosts_roster() {
    // The same with Eve's message reaching Ana's machine before the admission (it waits in `early` for the gap).
    let (mut w, ana, bo) = readmitted_admin(true);
    eve_writes_behind_a_dropped_admission(&mut w, bo);
    let upto = w.peers[ana].s.upto();
    let entries = w.host.log_after(upto);
    assert_eq!(entries.len(), 2, "the admission, then Eve's message");
    w.peers[ana].t = w.hub.connect(key(2));
    for e in entries.iter().rev() {
        w.ht.send(&Route::Peer(key(2)), e.entry.clone().into_bytes())
            .unwrap();
    }
    let (now, p) = (w.now, &mut w.peers[ana]);
    p.s.pump(&mut p.t, &mut p.sink, now);
    w.settle();
    w.run_for(20_000, 1_000);
    assert_eq!(w.peers[ana].s.upto(), w.host.head());
    assert!(shows_eve(&w.peers[ana].s.take_events()));
}

#[test]
fn a_host_restart_does_not_let_a_machine_back_from_an_older_save_report_again() {
    // With N3 the first Hello after a host restart bounds reports by what the machine claims; one restored from a save
    // older than its report claims less, so the saved report cursor is what stops the second report.
    let (mut w, ana, bo) = world();
    let older = w.peers[ana].s.saved();
    let s = note(&mut w, bo, "codex", "for ana");
    let h = w.host.head();
    report_full(&mut w, ana, h);
    assert_eq!(w.peers[bo].s.receipt(s), Some(&full()));
    w.hub.disconnect(key(2));
    w.restart_host(|_| {});
    let id = Identity::from_seed(&[w.peers[ana].seed; 32]);
    let consent = Consent::acknowledge(&id, w.now);
    w.peers[ana].s = MemberSession::restore(id, older).unwrap();
    w.peers[ana].s.set_consent(consent).unwrap();
    w.peers[ana].t = w.hub.connect(key(2));
    w.settle();
    assert_eq!(
        w.peers[ana].s.upto(),
        w.host.head(),
        "control: it was sent the entry again"
    );
    w.peers[bo].s.take_events();
    report_full(&mut w, ana, h);
    // Told again either way: as its receipt, or, once that receipt is in, as Codex refused (ticket 796).
    let again = |e: &MemberEvent| match e {
        MemberEvent::Receipt { of, state } => *of == s && *state == full(),
        MemberEvent::PromptRefused { agent, from } => agent == "codex" && from == "bo",
        _ => false,
    };
    assert_eq!(
        w.peers[bo]
            .s
            .take_events()
            .iter()
            .filter(|e| again(e))
            .count(),
        0
    );
}

#[test]
fn a_dropped_removal_leaves_every_copy_equal() {
    let (mut w, ana, bo) = readmitted_admin(true);
    w.add(4, "cy", "Cy");
    w.peers[ana].s.take_events();
    let rm = de(json!({"op": "remove", "member_id": "cy"}));
    w.peers[bo].s.send_op(rm, T0 - 1).unwrap();
    w.settle();
    assert!(
        replays(&w.peers[ana].s.take_events()) >= 1,
        "control: dropped"
    );
    assert!(w.host.roster().person("cy").is_none());
    assert_eq!(
        serde_json::to_value(w.peers[ana].s.roster().unwrap()).unwrap(),
        serde_json::to_value(w.host.roster()).unwrap()
    );
}

#[test]
fn a_dropped_removal_of_oneself_ends_the_session() {
    // Security review of 731 round 3 (N1c): the dated-back op removes the very person whose machine drops it. Its Hello
    // got `not_a_member`, which ended only a session that had never been let in: this one went on as if still in.
    let (mut w, ana, bo) = readmitted_admin(true);
    let rm = de(json!({"op": "remove", "member_id": "ana"}));
    w.peers[bo].s.send_op(rm, T0 - 1).unwrap();
    w.settle();
    w.run_for(20_000, 1_000);
    assert!(w.host.roster().person("ana").is_none(), "control: removed");
    assert_eq!(w.peers[ana].s.ended(), Some(&Ended::Removed));
}

#[test]
fn a_burst_of_replayed_roster_changes_sends_one_hello() {
    // A hostile host replays one roster change Bo signed, fifty times under new numbers in one burst.
    let (mut w, ana, bo) = readmitted_admin(false);
    let bot = ChatMember::agent(
        "bobot",
        "Bobot",
        "codex",
        de(json!({"how": "local_of", "owner": "bo"})),
    );
    let op = de(json!({"op": "add_agent", "member": bot, "attribution": null}));
    w.peers[bo].s.send_op(op, w.now).unwrap();
    w.settle();
    assert!(w.peers[ana].s.roster().unwrap().agent("bobot").is_some());
    let entry = w
        .host
        .log_after(0)
        .iter()
        .rev()
        .find_map(|e| {
            let outer: SignedEnvelope = serde_json::from_str(&e.entry).ok()?;
            let p: Payload = serde_json::from_str(&outer.body).ok()?;
            match p.frame {
                Frame::Log { entry, .. } if entry.key == key(3) => Some(*entry),
                _ => None,
            }
        })
        .expect("Bo's op in the log");
    let host = Identity::from_seed(&[1; 32]);
    let base = w.peers[ana].s.upto();
    for n in 1..=50u64 {
        let outer = Payload {
            chat: CHAT.into(),
            seq: 0,
            sent_at: w.now,
            frame: Frame::Log {
                host_seq: base + n,
                entry: Box::new(entry.clone()),
            },
        };
        let bytes = SignedEnvelope::seal(&host, &outer).unwrap().to_bytes();
        w.ht.send(&Route::Peer(key(2)), bytes).unwrap();
    }
    let (now, p) = (w.now, &mut w.peers[ana]);
    p.s.pump(&mut p.t, &mut p.sink, now);
    assert!(replays(&w.peers[ana].s.take_events()) >= 1);
    assert_eq!(hellos_to_host(&mut w), 1);
}

/// How many Hellos are on their way to the host (taken off its transport).
fn hellos_to_host(w: &mut World) -> usize {
    let mut hellos = 0;
    while let Some(r) = w.ht.try_recv() {
        if let Received::Frame { bytes, .. } = r {
            let e: SignedEnvelope = serde_json::from_slice(&bytes).unwrap();
            let p: Payload = serde_json::from_str(&e.body).unwrap();
            if matches!(p.frame, Frame::Hello { .. }) {
                hellos += 1;
            }
        }
    }
    hellos
}

#[test]
fn a_replayed_chat_entry_asks_the_host_for_nothing() {
    // Only a roster change is the host's to apply by its number: a replayed note is just dropped.
    let (mut w, ana, bo) = world();
    let (_, bytes) = raw_note(&mut w, bo, "bo", "codex", "once");
    let entry: SignedEnvelope = serde_json::from_slice(&bytes).unwrap();
    w.peers[ana].s.take_events();
    while w.ht.try_recv().is_some() {}
    let host = Identity::from_seed(&[1; 32]);
    let outer = Payload {
        chat: CHAT.into(),
        seq: 0,
        sent_at: w.now,
        frame: Frame::Log {
            host_seq: w.peers[ana].s.upto() + 1,
            entry: Box::new(entry),
        },
    };
    let bytes = SignedEnvelope::seal(&host, &outer).unwrap().to_bytes();
    w.ht.send(&Route::Peer(key(2)), bytes).unwrap();
    let (now, p) = (w.now, &mut w.peers[ana]);
    p.s.pump(&mut p.t, &mut p.sink, now);
    assert_eq!(
        replays(&w.peers[ana].s.take_events()),
        1,
        "control: dropped"
    );
    assert_eq!(hellos_to_host(&mut w), 0);
}

// ------------------------------------------------- the host refuses what members would drop

#[test]
fn the_host_refuses_a_readmitted_persons_frame_dated_back_into_their_earlier_membership() {
    // Security review of 731 round 3 (B3): Bo, let in again, dates a prompt back. The host checked only his frame number,
    // stored it and ran it; every machine that knew his first membership dropped it as a replay; Cy, who joined later,
    // saw it.
    let (mut w, ana, bo) = world_with(false);
    let t1 = w.now;
    w.peers[bo].s.send_text("hello", &[], t1).unwrap();
    w.settle();
    let bo = readmit_bo(&mut w, bo, "again");
    w.peers[bo].s.send_text("back", &[], w.now).unwrap();
    w.settle();
    let cy = w.add(4, "cy", "Cy");
    w.peers[ana].s.take_events();
    w.peers[cy].s.take_events();
    let (head, ran_before) = (w.host.head(), w.hsink.0.len());
    let s = w.peers[bo]
        .s
        .send_prompt("do the thing quietly", &["claude".to_string()], T0 - 1)
        .unwrap();
    w.settle();
    w.run_for(10_000, 1_000);
    let saw = |evs: Vec<MemberEvent>| {
        evs.iter()
            .any(|e| matches!(e, MemberEvent::Message { text, .. } if text.contains("quietly")))
    };
    let (ana_saw, cy_saw) = (
        saw(w.peers[ana].s.take_events()),
        saw(w.peers[cy].s.take_events()),
    );
    assert_eq!(
        ana_saw, cy_saw,
        "one signed entry, shown on some machines only"
    );
    assert_eq!(refusal(&w, bo, s).as_deref(), Some("backdated"));
    assert_eq!(
        (w.host.head(), w.hsink.0.len()),
        (head, ran_before),
        "nothing stored, nothing run"
    );
    // Dated at his first membership's last frame is not past it either.
    let s = w.peers[bo].s.send_text("same time", &[], t1).unwrap();
    w.settle();
    assert_eq!(refusal(&w, bo, s).as_deref(), Some("backdated"));
    // Control: dated past his first membership, his frames are everyone's.
    w.peers[bo].s.send_text("now then", &[], w.now).unwrap();
    w.settle();
    let now_then = |evs: Vec<MemberEvent>| {
        evs.iter()
            .any(|e| matches!(e, MemberEvent::Message { text, .. } if text == "now then"))
    };
    assert!(now_then(w.peers[ana].s.take_events()) && now_then(w.peers[cy].s.take_events()));
}

#[test]
fn the_host_refuses_a_roster_change_a_readmitted_admin_dates_back_also_after_a_restart() {
    let (mut w, ana, bo) = readmitted_admin(false);
    w.restart_host(|_| {});
    let s = w.peers[bo].s.send_op(admit_eve(), T0 - 1).unwrap();
    w.settle();
    assert_eq!(refusal(&w, bo, s).as_deref(), Some("backdated"));
    assert!(w.host.roster().person("eve").is_none());
    assert_eq!(replays(&w.peers[ana].s.take_events()), 0);
    // Control: the same admission, dated now.
    w.peers[bo].s.send_op(admit_eve(), w.now).unwrap();
    w.settle();
    assert!(w.host.roster().person("eve").is_some());
    assert!(w.peers[ana].s.roster().unwrap().person("eve").is_some());
}

#[test]
fn a_host_restart_within_a_membership_keeps_what_the_next_one_must_be_dated_past() {
    // Bo's second membership reaches later than his first; the host restarts during it, removes him and lets him in a
    // third time. A frame dated between the two is one Ana's machine drops: the host must refuse it too.
    let (mut w, ana, bo) = world();
    w.peers[bo].s.send_text("one", &[], w.now).unwrap();
    w.settle();
    let bo = readmit_bo(&mut w, bo, "again");
    let t2 = w.now;
    w.peers[bo].s.send_text("two", &[], t2).unwrap();
    w.peers[bo]
        .s
        .send_text("two, dated earlier", &[], t2 - 30_000)
        .unwrap();
    w.settle();
    w.restart_host(|_| {});
    let bo = readmit_bo(&mut w, bo, "again2");
    w.peers[ana].s.take_events();
    let s = w.peers[bo].s.send_text("between", &[], t2 - 1).unwrap();
    w.settle();
    assert_eq!(refusal(&w, bo, s).as_deref(), Some("backdated"));
    assert_eq!(replays(&w.peers[ana].s.take_events()), 0);
    let s = w.peers[bo].s.send_text("three", &[], w.now).unwrap();
    w.settle();
    assert_eq!(w.peers[bo].s.receipt(s), Some(&ReceiptState::Stored));
}

// ------------------------------------------------- reports

#[test]
fn reports_about_earlier_memberships_leave_a_third_one_alone_also_after_a_restart() {
    let (mut w, ana, bo) = world();
    let s1 = note(&mut w, bo, "codex", "one");
    let h1 = w.host.head();
    let bo = readmit_bo(&mut w, bo, "again");
    let s2 = note(&mut w, bo, "codex", "two");
    let h2 = w.host.head();
    let bo = readmit_bo(&mut w, bo, "again2");
    let s3 = w.peers[bo].s.send_text("plain", &[], w.now).unwrap();
    w.settle();
    assert_eq!((s1, s2, s3), (1, 1, 1));
    let stored = Some(&ReceiptState::Stored);
    report_full(&mut w, ana, h1);
    assert_eq!(
        w.peers[bo].s.receipt(s3),
        stored,
        "first membership's report"
    );
    report_full(&mut w, ana, h2);
    assert_eq!(
        w.peers[bo].s.receipt(s3),
        stored,
        "second membership's report"
    );
    // A fresh world for the restart (reports only move forward, so h1 and h2 are spent above).
    let (mut w, ana, bo) = world();
    note(&mut w, bo, "codex", "one");
    let h1 = w.host.head();
    let bo = readmit_bo(&mut w, bo, "again");
    let s = w.peers[bo].s.send_text("plain", &[], w.now).unwrap();
    w.settle();
    w.restart_host(|_| {});
    // Ana's machine gets the old entries again, so they are ones it was sent.
    let hello = hello_from(&w, ana, 0);
    w.peers[ana].s.raw_control(hello);
    w.settle();
    report_full(&mut w, ana, h1);
    assert_eq!(w.peers[bo].s.receipt(s), stored, "after a restart");
}

#[test]
fn a_claimed_log_and_one_more_entry_do_not_make_a_skipped_entry_reportable() {
    // Security review of 731 round 3 (N3): what a machine may report is what the host sent it, kept as the furthest
    // entry sent. A Hello that claims the whole log skips Bo's note; one later entry, anyone's, is then sent, and the
    // skipped note was "sent" too.
    let (mut w, ana, bo) = world();
    w.hub.disconnect(key(2));
    let s = note(&mut w, bo, "codex", "while ana is away");
    let h = w.host.head();
    let mut t = w.hub.connect(key(2));
    let host = Route::Peer(w.host.key());
    t.send(&host, hello_from(&w, ana, u64::MAX)).unwrap();
    w.host.pump(&mut w.ht, &mut w.hsink, w.now);
    w.host
        .local_text("later", &[], &mut w.hsink, w.now)
        .unwrap();
    w.host.pump(&mut w.ht, &mut w.hsink, w.now);
    let mut got = vec![];
    while let Some(r) = t.try_recv() {
        if let Received::Frame { bytes, .. } = r {
            let e: SignedEnvelope = serde_json::from_slice(&bytes).unwrap();
            let p: Payload = serde_json::from_str(&e.body).unwrap();
            if let Frame::Log { host_seq, .. } = p.frame {
                got.push(host_seq);
            }
        }
    }
    assert_eq!(
        got,
        [h + 1],
        "control: entry {h} was never sent to her machine"
    );
    t.send(&host, hold_refused(&w, ana, h)).unwrap();
    w.host.pump(&mut w.ht, &mut w.hsink, w.now);
    let (now, p) = (w.now, &mut w.peers[bo]);
    p.s.pump(&mut p.t, &mut p.sink, now);
    assert_eq!(w.peers[bo].s.receipt(s), Some(&ReceiptState::Stored));
}

#[test]
fn a_machine_that_says_hello_again_can_still_report_what_it_was_sent() {
    // Control for the bound above: a Hello that claims no more than the host sent leaves those entries reportable.
    let (mut w, ana, bo) = world();
    let s = note(&mut w, bo, "codex", "for ana");
    let h = w.host.head();
    w.reconnect(ana);
    report_full(&mut w, ana, h);
    assert_eq!(w.peers[bo].s.receipt(s), Some(&full()));
}

#[test]
fn a_report_about_a_removed_authors_note_tells_nobody() {
    // The author left: no peer state, so no membership of theirs the entry could be from. Nothing goes to that key.
    let (mut w, ana, bo) = world();
    note(&mut w, bo, "codex", "for ana");
    let h = w.host.head();
    w.host
        .local_op(de(json!({"op": "remove", "member_id": "bo"})), w.now)
        .unwrap();
    w.settle();
    while w.peers[bo].t.try_recv().is_some() {}
    let host = Route::Peer(w.host.key());
    let report = hold_refused(&w, ana, h);
    w.peers[ana].t.send(&host, report).unwrap();
    w.host.pump(&mut w.ht, &mut w.hsink, w.now);
    let mut receipts = 0;
    while let Some(r) = w.peers[bo].t.try_recv() {
        if let Received::Frame { bytes, .. } = r {
            let e: SignedEnvelope = serde_json::from_slice(&bytes).unwrap();
            let p: Payload = serde_json::from_str(&e.body).unwrap();
            receipts += usize::from(matches!(p.frame, Frame::Receipt { .. }));
        }
    }
    assert_eq!(receipts, 0);
    // Control: the same report about a note of a person still here is turned into their receipt.
    let (mut w, ana, bo) = world();
    let s = note(&mut w, bo, "codex", "for ana");
    let h = w.host.head();
    report_full(&mut w, ana, h);
    assert_eq!(w.peers[bo].s.receipt(s), Some(&full()));
}

// ------------------------------------------------- marks a hostile host cannot make a machine let go

fn hostile(w: &mut World, i: usize, frame: Frame) {
    let at = w.now;
    hostile_at(w, i, frame, at);
}

/// [`hostile`], the frame dated `at` on the host's clock (peer `i` still pumps at the world's time).
fn hostile_at(w: &mut World, i: usize, frame: Frame, at: i64) {
    let host = Identity::from_seed(&[1; 32]);
    let p = Payload {
        chat: CHAT.into(),
        seq: 0,
        sent_at: at,
        frame,
    };
    let bytes = SignedEnvelope::seal(&host, &p).unwrap().to_bytes();
    w.ht.send(&Route::Peer(key(w.peers[i].seed)), bytes)
        .unwrap();
    let (now, p) = (w.now, &mut w.peers[i]);
    p.s.pump(&mut p.t, &mut p.sink, now);
    // The hostile host reads and ignores whatever the machine says.
    while w.ht.try_recv().is_some() {}
}

fn hostile_log(w: &mut World, i: usize, entry: &SignedEnvelope) {
    let host_seq = w.peers[i].s.upto() + 1;
    hostile(
        w,
        i,
        Frame::Log {
            host_seq,
            entry: Box::new(entry.clone()),
        },
    );
}

fn fake(n: u16) -> Identity {
    let mut b = [0xEE; 32];
    b[..2].copy_from_slice(&n.to_be_bytes());
    Identity::from_seed(&b)
}

/// A Welcome from the host's key with this roster, as of where the machine is.
fn forged_welcome(w: &mut World, i: usize, roster: &Value) {
    let upto = w.peers[i].s.upto();
    hostile(
        w,
        i,
        de(
            json!({"kind": "welcome", "roster": roster, "roster_at": upto, "log_head": upto, "log_from": 1}),
        ),
    );
}

/// Security review of 731 round 3 (B2): a hostile host sends Welcomes whose rosters (each within the 32-person limit)
/// have no Bo and no removed keys, and 30 made-up people each, who each write once, later than Bo; then a roster with
/// Bo again, and Bo's old signed note under a new number. `removed_first`: Bo is honestly removed before the attack.
/// The replay drops and the notes waiting on Ana's machine afterwards.
fn evict_and_replay(removed_first: bool) -> (usize, usize) {
    let (mut w, ana, bo) = world();
    let (_, bytes) = raw_note(&mut w, bo, "bo", "codex", "run this once");
    let entry: SignedEnvelope = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(w.peers[ana].s.held().len(), 1);
    let id = w.peers[ana].s.held()[0].0;
    assert!(w.peers[ana].s.dismiss(id), "Ana said no to it");
    let with_bo = serde_json::to_value(w.peers[ana].s.roster().unwrap()).unwrap();
    if removed_first {
        w.host
            .local_op(de(json!({"op": "remove", "member_id": "bo"})), w.now)
            .unwrap();
        w.settle();
        let r = w.peers[ana].s.roster().unwrap();
        assert!(r.person("bo").is_none() && r.removed.contains(&key(3)));
    }
    w.peers[ana].s.take_events();
    // From here the host is hostile: the real session is never pumped again.
    if !removed_first {
        hostile_log(&mut w, ana, &entry);
        assert_eq!(
            replays(&w.peers[ana].s.take_events()),
            1,
            "control: a plain replay is dropped"
        );
    }
    assert_eq!(w.peers[ana].s.held().len(), 0);
    assert!(
        w.peers[ana].s.saved().seen.contains_key(&key(3)),
        "control: Bo has a mark"
    );
    let mut base = with_bo.clone();
    let model = base["people"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "ana")
        .unwrap()
        .clone();
    base["people"]
        .as_array_mut()
        .unwrap()
        .retain(|p| p["id"] != "bo");
    base["removed"] = json!([]);
    let mut n = 0u16;
    while w.peers[ana].s.saved().seen.contains_key(&key(3)) && n < 6000 {
        let mut forged = base.clone();
        for k in n..n + 30 {
            let mut p = model.clone();
            p["id"] = json!(format!("f{k}"));
            p["name"] = json!("F");
            p["key"] = serde_json::to_value(fake(k).key()).unwrap();
            forged["people"].as_array_mut().unwrap().push(p);
        }
        forged_welcome(&mut w, ana, &forged);
        assert!(w.peers[ana].s.roster().unwrap().person("bo").is_none());
        assert_eq!(w.peers[ana].s.roster().unwrap().people.len(), 32);
        for k in n..n + 30 {
            let e = SignedEnvelope::seal(
                &fake(k),
                &text_payload(1, w.now + 1_000_000_000, &format!("f{k}"), "x"),
            )
            .unwrap();
            hostile_log(&mut w, ana, &e);
            w.peers[ana].s.take_events();
        }
        n += 30;
    }
    assert!(
        w.peers[ana].s.saved().seen.len() <= seq_peer::host::LOG_KEEP,
        "marks stay bounded"
    );
    forged_welcome(&mut w, ana, &with_bo);
    assert!(w.peers[ana].s.roster().unwrap().person("bo").is_some());
    w.peers[ana].s.take_events();
    hostile_log(&mut w, ana, &entry);
    let evs = w.peers[ana].s.take_events();
    (replays(&evs), w.peers[ana].s.held().len())
}

#[test]
fn a_host_that_sends_its_own_roster_cannot_make_a_machine_let_go_of_a_persons_mark() {
    assert_eq!(
        evict_and_replay(false),
        (1, 0),
        "the note Ana dismissed waits for her again"
    );
}

#[test]
fn a_host_that_sends_its_own_roster_cannot_make_a_machine_let_go_of_a_removed_persons_mark() {
    assert_eq!(
        evict_and_replay(true),
        (1, 0),
        "a removed person's old note waits again"
    );
}

#[test]
fn with_only_removed_peoples_marks_kept_none_goes_and_a_readmitted_persons_old_note_stays_refused()
{
    // B2 with no forged Welcome, only what an owner may do: marks of people who came, wrote once and were removed (seeded
    // into both saves here; live it is three log entries each), all later than Bo's. Bo is removed too. A new person
    // is refused (820); then Bo is let in again and the host replays his old note.
    let (mut w, ana, bo) = world();
    let (_, bytes) = raw_note(&mut w, bo, "bo", "codex", "run this once");
    let entry: SignedEnvelope = serde_json::from_slice(&bytes).unwrap();
    let id = w.peers[ana].s.held()[0].0;
    assert!(w.peers[ana].s.dismiss(id));
    w.host
        .local_op(de(json!({"op": "remove", "member_id": "bo"})), w.now)
        .unwrap();
    w.settle();
    let mut saved = w.peers[ana].s.saved();
    assert!(saved.seen.contains_key(&key(3)));
    let wrote = |at: i64| -> seq_peer::member::Seen {
        de(json!({"live": {"seq": 1, "at": at, "other": null}, "past": null}))
    };
    let mut gone = vec![];
    let mut n = 0u16;
    while saved.seen.len() < seq_peer::host::LOG_KEEP {
        let k = fake(n).key();
        saved.seen.insert(k, wrote(w.now + 1_000_000));
        gone.push(serde_json::to_value(k).unwrap());
        n += 1;
    }
    let removed_keys: Vec<seq_peer::KeyId> = (0..n).map(|i| fake(i).key()).collect();
    let mut roster = serde_json::to_value(saved.roster.as_ref().unwrap()).unwrap();
    roster["removed"]
        .as_array_mut()
        .unwrap()
        .extend(gone.clone());
    saved.roster = Some(de(roster));
    w.restart_host(|hs| {
        hs["roster"]["removed"]
            .as_array_mut()
            .unwrap()
            .extend(gone.clone());
        for r in hs["rosters"].as_array_mut().unwrap() {
            r[1]["removed"].as_array_mut().unwrap().extend(gone.clone());
        }
    });
    let sid = Identity::from_seed(&[w.peers[ana].seed; 32]);
    let consent = Consent::acknowledge(&sid, w.now);
    w.peers[ana].s = MemberSession::restore(sid, saved).unwrap();
    w.peers[ana].s.set_consent(consent).unwrap();
    w.reconnect(ana);
    w.run_for(6_000, 1_000);
    assert!(w.peers[ana].s.roster().unwrap().removed.len() > 4000);
    // 820: a chat with this many keys is one saved before the cap on them, and it lets no new key in. Zed is refused
    // at admission, where he used to be let in and what he wrote was silently not taken here (no mark free for him).
    let zed = w.add(8, "zed", "Zed");
    let full = Refusal::Denied {
        denied: seq_peer::Denied::BadRequest,
    };
    assert_eq!(
        w.peers[zed].s.ended(),
        Some(&Ended::JoinRefused { refusal: full })
    );
    assert!(w.host.roster().person("zed").is_none());
    let seen = w.peers[ana].s.saved().seen;
    assert!(seen.contains_key(&key(3)), "Bo's mark is kept");
    assert!(
        removed_keys.iter().all(|k| seen.contains_key(k)),
        "and every removed person's"
    );
    assert!(!seen.contains_key(&key(8)), "and Zed has none");
    assert!(seen.len() <= seq_peer::host::LOG_KEEP, "marks stay bounded");
    w.now += 60_000;
    w.invite("again");
    w.join(3, "bo", "Bo", Some("again"), Policy::default());
    if w.host.roster().person("bo").is_none() {
        w.host.admit(&key(3), w.now).unwrap();
        w.settle();
    }
    assert!(w.peers[ana].s.roster().unwrap().person("bo").is_some());
    w.peers[ana].s.take_events();
    let before = w.peers[ana].s.held().len();
    hostile_log(&mut w, ana, &entry);
    assert_eq!(replays(&w.peers[ana].s.take_events()), 1);
    assert_eq!(w.peers[ana].s.held().len(), before);
}

// ------------------------------------------------- round 5: the bound from a save without it, and the rest

/// Bo dates a prompt for the owner's agent back before the chat began: (shown on Ana's machine, shown on Cy's, why
/// the host refused it, prompts the host ran).
fn prompt_dated_back(
    w: &mut World,
    ana: usize,
    bo: usize,
    cy: usize,
) -> (bool, bool, Option<String>, usize) {
    w.peers[ana].s.take_events();
    w.peers[cy].s.take_events();
    let ran = w.hsink.0.len();
    let s = w.peers[bo]
        .s
        .send_prompt("do the thing quietly", &["claude".to_string()], T0 - 1)
        .unwrap();
    w.settle();
    w.run_for(10_000, 1_000);
    let saw = |evs: Vec<MemberEvent>| {
        evs.iter()
            .any(|e| matches!(e, MemberEvent::Message { text, .. } if text.contains("quietly")))
    };
    (
        saw(w.peers[ana].s.take_events()),
        saw(w.peers[cy].s.take_events()),
        refusal(w, bo, s),
        w.hsink.0.len() - ran,
    )
}

/// Control: dated now, Bo's frame is everyone's.
fn dated_now_reaches_both(w: &mut World, ana: usize, bo: usize, cy: usize) {
    w.peers[bo].s.send_text("now then", &[], w.now).unwrap();
    w.settle();
    let now_then = |evs: Vec<MemberEvent>| {
        evs.iter()
            .any(|e| matches!(e, MemberEvent::Message { text, .. } if text == "now then"))
    };
    assert!(now_then(w.peers[ana].s.take_events()) && now_then(w.peers[cy].s.take_events()));
}

/// A save as the version before round 4 wrote it: no `left_at`, no `latest_at`.
fn before_the_bound(saved: &mut Value) {
    saved.as_object_mut().unwrap().remove("left_at");
    for p in saved["peers"].as_array_mut().unwrap() {
        p.as_object_mut().unwrap().remove("latest_at");
    }
}

#[test]
fn a_person_silent_since_the_host_upgraded_cannot_date_back_once_let_in_again() {
    // Security review of 731 round 4 (F1): the host restarts from a save without the bound; Bo, still in the chat, says
    // nothing after it, is removed and let in again. His removal recorded nothing, so his dated-back prompt was run,
    // shown on Cy's machine and dropped on Ana's.
    let (mut w, ana, bo) = world_with(false);
    let t = first_membership(&mut w, bo);
    w.restart_host(before_the_bound);
    let bo = readmit_bo(&mut w, bo, "again");
    let cy = w.add(4, "cy", "Cy");
    let (ana_saw, cy_saw, why, ran) = prompt_dated_back(&mut w, ana, bo, cy);
    assert_eq!(
        ana_saw, cy_saw,
        "one signed entry, shown on some machines only"
    );
    assert_eq!((why.as_deref(), ran), (Some("backdated"), 0));
    dated_between(&mut w, bo, t);
    dated_now_reaches_both(&mut w, ana, bo, cy);
}

/// Bo writes twice, the second dated half a minute before the first (every machine takes both by their numbers): the
/// time of the first, which is what a later membership must be dated past.
fn first_membership(w: &mut World, bo: usize) -> i64 {
    let t = w.now;
    w.peers[bo].s.send_text("hello", &[], t).unwrap();
    w.peers[bo]
        .s
        .send_text("hello, dated earlier", &[], t - 30_000)
        .unwrap();
    w.settle();
    t
}

/// Dated after the first membership's last frame but before its latest one is not past it either.
fn dated_between(w: &mut World, bo: usize, t: i64) {
    let s = w.peers[bo].s.send_text("between", &[], t - 1).unwrap();
    w.settle();
    assert_eq!(refusal(w, bo, s).as_deref(), Some("backdated"));
}

#[test]
fn a_person_removed_before_the_host_upgraded_cannot_date_back_once_let_in_again() {
    // F1, the gap round 4 documented: Bo is removed before the host restarts from a save without the bound, and let in
    // again after it. The kept log still holds his first membership.
    let (mut w, ana, bo) = world_with(false);
    let t = first_membership(&mut w, bo);
    w.host
        .local_op(de(json!({"op": "remove", "member_id": "bo"})), w.now)
        .unwrap();
    w.settle();
    w.hub.disconnect(key(3));
    w.peers.remove(bo);
    w.restart_host(before_the_bound);
    let bo = let_bo_in_again(&mut w, "again");
    let cy = w.add(4, "cy", "Cy");
    let (ana_saw, cy_saw, why, ran) = prompt_dated_back(&mut w, ana, bo, cy);
    assert_eq!(
        ana_saw, cy_saw,
        "one signed entry, shown on some machines only"
    );
    assert_eq!((why.as_deref(), ran), (Some("backdated"), 0));
    dated_between(&mut w, bo, t);
    dated_now_reaches_both(&mut w, ana, bo, cy);
}

#[test]
fn a_person_let_in_again_before_the_host_upgraded_cannot_date_back() {
    // F1 (review probe b3h): removed and let in again before the restart, writing in both memberships. The kept log
    // has the first one's entries before his admission: they bound him though he is in the chat.
    let (mut w, ana, bo) = world_with(false);
    w.peers[bo].s.send_text("hello", &[], w.now).unwrap();
    w.settle();
    let bo = readmit_bo(&mut w, bo, "again");
    w.peers[bo].s.send_text("back", &[], w.now).unwrap();
    w.settle();
    w.restart_host(before_the_bound);
    // Control: what he sends in this membership is bound by his first one only (every machine takes a frame of the same
    // membership by its number, whatever its time).
    let s = w.peers[bo]
        .s
        .send_text("between", &[], w.now - 30_000)
        .unwrap();
    w.settle();
    assert_eq!(w.peers[bo].s.receipt(s), Some(&ReceiptState::Stored));
    let cy = w.add(4, "cy", "Cy");
    let (ana_saw, cy_saw, why, ran) = prompt_dated_back(&mut w, ana, bo, cy);
    assert_eq!(
        ana_saw, cy_saw,
        "one signed entry, shown on some machines only"
    );
    assert_eq!((why.as_deref(), ran), (Some("backdated"), 0));
    dated_now_reaches_both(&mut w, ana, bo, cy);
}

#[test]
fn what_a_removal_records_is_a_memberships_latest_frame_not_its_last() {
    // Without a restart (whose log fold takes the latest again), the bound is what `latest_at` kept during the membership.
    let (mut w, _ana, bo) = world_with(false);
    let t = first_membership(&mut w, bo);
    let bo = readmit_bo(&mut w, bo, "again");
    dated_between(&mut w, bo, t);
}

#[test]
fn a_save_that_does_not_know_when_a_person_was_let_in_counts_the_kept_log_as_their_membership() {
    // A save from before `joined_at` was kept: nothing tells Ana's kept entries from an earlier membership, so they bound
    // nothing, and her next frame in the same millisecond is taken (every machine takes it by its number).
    let (mut w, ana, _bo) = world();
    let t = w.now;
    w.peers[ana].s.send_text("one", &[], t).unwrap();
    w.settle();
    w.restart_host(|saved| {
        before_the_bound(saved);
        for p in saved["peers"].as_array_mut().unwrap() {
            p.as_object_mut().unwrap().remove("joined_at");
        }
    });
    let s = w.peers[ana].s.send_text("two", &[], t).unwrap();
    w.settle();
    assert_eq!(w.peers[ana].s.receipt(s), Some(&ReceiptState::Stored));
}

/// Bo was removed and his machine is gone: a minute later the owner lets the same key in again with invite `code`. The
/// index of his new machine.
fn let_bo_in_again(w: &mut World, code: &str) -> usize {
    w.now += 60_000;
    w.invite(code);
    let bo = w.join(3, "bo", "Bo", Some(code), Policy::default());
    if w.host.roster().person("bo").is_none() {
        w.host.admit(&key(3), w.now).unwrap();
        w.settle();
    }
    assert!(w.peers[bo]
        .s
        .roster()
        .is_some_and(|r| r.person("bo").is_some()));
    bo
}

#[test]
fn what_a_save_bounds_holds_once_the_kept_log_no_longer_has_the_entries() {
    // Past 4096 later entries the kept log no longer holds Bo's earlier membership: the save is all the host has. Removed
    // before the restart (`left_at`)...
    let (mut w, ana, bo) = world_with(false);
    w.peers[bo].s.send_text("hello", &[], w.now).unwrap();
    w.settle();
    let first = w.host.head() + 1;
    let bo = readmit_bo(&mut w, bo, "again");
    w.restart_host_from(first, |_| {});
    let cy = w.add(4, "cy", "Cy");
    let (ana_saw, cy_saw, why, ran) = prompt_dated_back(&mut w, ana, bo, cy);
    assert_eq!(
        (ana_saw, cy_saw, why.as_deref(), ran),
        (false, false, Some("backdated"), 0)
    );
    // ...or in the chat then (`latest_at`) and removed after it.
    let (mut w, ana, bo) = world_with(false);
    w.peers[bo].s.send_text("hello", &[], w.now).unwrap();
    w.settle();
    w.host
        .local_text("later", &[], &mut w.hsink, w.now)
        .unwrap();
    w.settle();
    w.restart_host_from(w.host.head(), |_| {});
    let bo = readmit_bo(&mut w, bo, "again");
    let cy = w.add(4, "cy", "Cy");
    let (ana_saw, cy_saw, why, ran) = prompt_dated_back(&mut w, ana, bo, cy);
    assert_eq!(
        (ana_saw, cy_saw, why.as_deref(), ran),
        (false, false, Some("backdated"), 0)
    );
}

#[test]
fn dated_back_frames_count_against_the_rate_limit_like_any_other() {
    // Security review of 731 round 4: the `backdated` check ran before the per-key message limit, so all of 300 frames
    // a readmitted key dated back at once were opened and refused, where of 300 dated now the limit lets a few through.
    let flood = |dated_back: bool| -> (usize, u64) {
        let (mut w, _ana, bo) = world();
        w.peers[bo].s.send_text("one", &[], w.now).unwrap();
        w.settle();
        let bo = readmit_bo(&mut w, bo, "again");
        w.host.take_events();
        let head = w.host.head();
        let at = if dated_back { T0 - 1 } else { w.now };
        let id = Identity::from_seed(&[3; 32]);
        let host = Route::Peer(w.host.key());
        for seq in 1..=300u64 {
            let b = SignedEnvelope::seal(&id, &text_payload(seq, at, "bo", "x"))
                .unwrap()
                .to_bytes();
            w.peers[bo].t.send(&host, b).unwrap();
        }
        w.host.pump(&mut w.ht, &mut w.hsink, w.now);
        let backdated = w
            .host
            .take_events()
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    HostEvent::Refused {
                        refusal: Refusal::Backdated,
                        ..
                    }
                )
            })
            .count();
        (backdated, w.host.head() - head)
    };
    let (_, stored) = flood(false);
    assert!(
        stored > 0 && stored < 300,
        "control: the limit lets some through"
    );
    let (refused, _) = flood(true);
    assert!(refused > 0, "control: refused as dated back");
    assert!(
        refused as u64 <= stored,
        "{refused} dated-back frames processed past the limit of {stored}"
    );
}

#[test]
fn a_readmitted_persons_mark_from_a_history_page_is_never_let_go() {
    // Security review of 731 round 4 (F2): Ana joined after Bo was removed and took his old entry from a history page
    // (not a person to her then: `known` stays false); he is let in again (no longer removed) and has not written
    // since. Only being a person now keeps his mark when a new signer needs room; let go, the host could replay his
    // old entry to her as new.
    let mut w = World::new(Policy::default());
    w.host_agent("claude");
    let bo = w.add(3, "bo", "Bo");
    let seq = w.peers[bo].s.saved().seq + 1;
    let entry = SignedEnvelope::seal(
        &Identity::from_seed(&[3; 32]),
        &text_payload(seq, w.now, "bo", "said before ana came"),
    )
    .unwrap();
    w.peers[bo].s.raw_control(entry.to_bytes());
    w.settle();
    w.host
        .local_op(de(json!({"op": "remove", "member_id": "bo"})), w.now)
        .unwrap();
    w.settle();
    w.hub.disconnect(key(3));
    w.peers.remove(bo);
    let ana = w.add(2, "ana", "Ana");
    let shown = |evs: &[MemberEvent]| {
        evs.iter().any(|e| {
            matches!(e, MemberEvent::History { items } if format!("{items:?}").contains("said before ana came"))
        })
    };
    // Ticket 788: a page no longer shows what someone no longer in the chat said (their key cannot be told from any
    // other key), but still takes it, which the mark below is the control for.
    assert!(
        !shown(&w.peers[ana].s.take_events()),
        "the page left it out"
    );
    let_bo_in_again(&mut w, "again");
    let mut saved = w.peers[ana].s.saved();
    assert!(saved.seen.contains_key(&key(3)), "control: Bo has a mark");
    assert!(
        !saved.roster.as_ref().unwrap().removed.contains(&key(3)),
        "control: no longer removed"
    );
    // Strangers' marks fill the rest (seeded into her save; live it is a hostile host's history pages), all later than
    // Bo's.
    let mut n = 0u16;
    while saved.seen.len() < seq_peer::host::LOG_KEEP {
        let wrote: seq_peer::member::Seen =
            de(json!({"live": {"seq": 1, "at": w.now + 1_000_000, "other": null}, "past": null}));
        saved.seen.insert(fake(n).key(), wrote);
        n += 1;
    }
    let sid = Identity::from_seed(&[w.peers[ana].seed; 32]);
    let consent = Consent::acknowledge(&sid, w.now);
    w.peers[ana].s = MemberSession::restore(sid, saved).unwrap();
    w.peers[ana].s.set_consent(consent).unwrap();
    w.reconnect(ana);
    w.run_for(6_000, 1_000);
    let zed = w.add(8, "zed", "Zed");
    w.peers[zed].s.send_text("hi", &[], w.now).unwrap();
    w.settle();
    let seen = w.peers[ana].s.saved().seen;
    assert!(seen.contains_key(&key(8)), "control: Zed's entry was taken");
    assert!(seen.contains_key(&key(3)), "Bo's mark is kept");
    w.peers[ana].s.take_events();
    hostile_log(&mut w, ana, &entry);
    let evs = w.peers[ana].s.take_events();
    assert_eq!(replays(&evs), 1);
    assert!(!evs
        .iter()
        .any(|e| matches!(e, MemberEvent::Message { text, .. } if text == "said before ana came")));
}

/// A receipt from the host's key about this machine's Hello (`of: 0`).
fn hello_receipt(w: &mut World, i: usize, state: ReceiptState) {
    hostile(
        w,
        i,
        Frame::Receipt {
            receipt: seq_peer::wire::Receipt {
                of: 0,
                state,
                host_seq: None,
            },
        },
    );
}

#[test]
fn a_stray_answer_to_the_hello_does_not_end_a_resync() {
    // Security review of 731 round 4 (nit): any receipt about the Hello stopped its retry while the resync stayed on;
    // with the resync's Hello lost, the machine applied nothing more and never asked again.
    let (mut w, ana, bo) = readmitted_admin(true);
    w.peers[bo].s.send_op(admit_eve(), T0 - 1).unwrap();
    let (now, p) = (w.now, &mut w.peers[bo]);
    p.s.pump(&mut p.t, &mut p.sink, now);
    w.host.pump(&mut w.ht, &mut w.hsink, w.now);
    let (now, p) = (w.now, &mut w.peers[ana]);
    p.s.pump(&mut p.t, &mut p.sink, now);
    assert!(replays(&p.s.take_events()) >= 1, "control: dropped");
    assert!(hellos_to_host(&mut w) >= 1, "its Hello, lost on the way");
    let held = ReceiptState::Held {
        why: seq_peer::wire::HoldWhy::AwaitingAdmission,
    };
    hello_receipt(&mut w, ana, held);
    w.run_for(20_000, 1_000);
    assert!(w.peers[ana].s.roster().unwrap().person("eve").is_some());
    assert_eq!(w.peers[ana].s.upto(), w.host.head());
}

#[test]
fn a_machine_removed_during_a_resync_asks_no_more() {
    // The resync's Hello stays due past a stray answer, not past the end of the session.
    let (mut w, ana, bo) = readmitted_admin(true);
    let rm = de(json!({"op": "remove", "member_id": "ana"}));
    w.peers[bo].s.send_op(rm, T0 - 1).unwrap();
    w.settle();
    w.run_for(20_000, 1_000);
    assert_eq!(
        w.peers[ana].s.ended(),
        Some(&Ended::Removed),
        "control: removed"
    );
    hellos_to_host(&mut w);
    let mut hellos = 0;
    for _ in 0..30 {
        w.now += 2_000;
        let (now, p) = (w.now, &mut w.peers[ana]);
        p.s.pump(&mut p.t, &mut p.sink, now);
        hellos += hellos_to_host(&mut w);
    }
    assert_eq!(hellos, 0);
}

#[test]
fn only_a_removal_ends_a_joined_session_whose_hello_is_refused() {
    let (mut w, ana, _bo) = world();
    let other = ReceiptState::Refused {
        refusal: Refusal::Unsupported,
    };
    hello_receipt(&mut w, ana, other);
    assert_eq!(w.peers[ana].s.ended(), None);
    // Control: the host's `not_a_member` does.
    let out = ReceiptState::Refused {
        refusal: Refusal::NotAMember,
    };
    hello_receipt(&mut w, ana, out);
    assert_eq!(w.peers[ana].s.ended(), Some(&Ended::Removed));
}

// ------------------------------------------------- a signer's clock, ahead or stepped back

/// How far past the host's clock a signer may date a frame (`seq_peer::host::AHEAD_MS`): five minutes.
const AHEAD_MS: i64 = 5 * 60 * 1000;
const HOUR: i64 = 3_600_000;
const YEAR: i64 = 365 * 24 * HOUR;

/// A chat text Bo's key signs: his frame number `seq`, dated `at` on his clock.
fn bo_text(w: &World, bo: usize, seq: u64, at: i64, text: &str) -> SignedEnvelope {
    let id = Identity::from_seed(&[w.peers[bo].seed; 32]);
    SignedEnvelope::seal(&id, &text_payload(seq, at, "bo", text)).unwrap()
}

fn says(evs: &[MemberEvent], said: &str) -> bool {
    evs.iter()
        .any(|e| matches!(e, MemberEvent::Message { text, .. } if text == said))
}

/// The host's key logs `entry` at `host_seq` for peer `i`, its log frame dated `at` on the host's clock.
fn log_at(w: &mut World, i: usize, host_seq: u64, entry: &SignedEnvelope, at: i64) {
    let entry = Box::new(entry.clone());
    hostile_at(w, i, Frame::Log { host_seq, entry }, at);
}

/// How far ahead the host said peer `i`'s frame `of` was dated, from its `clock_ahead` refusal.
fn ahead_by(w: &World, i: usize, of: u64) -> Option<i64> {
    let v = serde_json::to_value(w.peers[i].s.receipt(of)?).ok()?;
    v["refusal"]["ahead_ms"].as_i64()
}

#[test]
fn a_frame_dated_far_ahead_does_not_lock_its_signers_next_session_out() {
    // Fable review of #780, F4: Bo's frames (1, +100) (2, a year ahead) (3, +110) (4, +120); removed and let in again,
    // his next session (1, +200) .. (4, +230) never reached anyone (refused `backdated`, and dropped as replays on every
    // machine that took the year-ahead one) until that year had passed.
    let (mut w, ana, bo) = world();
    let t = w.now;
    let stamps = [
        (t + 100, "one"),
        (t + YEAR, "far"),
        (t + 110, "three"),
        (t + 120, "four"),
    ];
    let mut sent = vec![];
    for (at, text) in stamps {
        sent.push(w.peers[bo].s.send_text(text, &[], at).unwrap());
    }
    w.settle();
    assert_eq!(refusal(&w, bo, sent[1]).as_deref(), Some("clock_ahead"));
    assert_eq!(ahead_by(&w, bo, sent[1]), Some(YEAR));
    let evs = w.peers[ana].s.take_events();
    assert!(!says(&evs, "far"), "nothing dated a year ahead is stored");
    assert!(says(&evs, "one") && says(&evs, "three") && says(&evs, "four"));
    let bo = readmit_bo(&mut w, bo, "again");
    w.peers[ana].s.take_events();
    let t = w.now;
    let mut sent = vec![];
    for (i, text) in ["a", "b", "c", "d"].into_iter().enumerate() {
        let at = t + 200 + 10 * i as i64;
        sent.push(w.peers[bo].s.send_text(text, &[], at).unwrap());
    }
    w.settle();
    for s in sent {
        assert_eq!(refusal(&w, bo, s), None, "frame {s} of the next session");
    }
    let evs = w.peers[ana].s.take_events();
    assert_eq!(replays(&evs), 0);
    assert!(["a", "b", "c", "d"].iter().all(|t| says(&evs, t)));
}

#[test]
fn the_host_takes_a_frame_dated_up_to_its_bound_ahead_and_refuses_one_past_it() {
    let (mut w, ana, bo) = world();
    w.peers[ana].s.take_events();
    // Control: a clock up to five minutes ahead of the host's is taken.
    let inside = w.peers[bo]
        .s
        .send_text("inside", &[], w.now + AHEAD_MS)
        .unwrap();
    w.settle();
    assert_eq!(refusal(&w, bo, inside), None);
    assert!(says(&w.peers[ana].s.take_events(), "inside"));
    let (head, ran) = (w.host.head(), w.hsink.0.len());
    let past = w.peers[bo]
        .s
        .send_prompt("past it", &["claude".to_string()], w.now + AHEAD_MS + 1)
        .unwrap();
    w.settle();
    assert_eq!(refusal(&w, bo, past).as_deref(), Some("clock_ahead"));
    assert_eq!(ahead_by(&w, bo, past), Some(AHEAD_MS + 1));
    assert_eq!(
        (w.host.head(), w.hsink.0.len()),
        (head, ran),
        "nothing stored, nothing run"
    );
    // The refusal is final for that frame, and the next one, dated by a clock set right, is taken.
    let next = w.peers[bo].s.send_text("set right", &[], w.now).unwrap();
    w.settle();
    assert_eq!(refusal(&w, bo, next), None);
    assert!(says(&w.peers[ana].s.take_events(), "set right"));
}

#[test]
fn presence_and_workspace_status_dated_far_ahead_do_not_freeze_later_ones() {
    use seq_peer::wire::{Presence, PresenceState};
    use seq_peer::workspace::WorkspaceStatus;
    let (mut w, ana, bo) = world();
    w.peers[ana].s.take_events();
    let pr = |state| Presence {
        member: "bo".into(),
        state,
        doing: None,
        agents: vec![],
    };
    let observed_at = w.now;
    let st = |branch: &str| WorkspaceStatus {
        member: "bo".into(),
        project: "editor".into(),
        remote: String::new(),
        branch: branch.into(),
        head: "abcdef1".into(),
        upstream: None,
        ahead: 0,
        behind: 0,
        dirty: 0,
        fetched_at: None,
        observed_at,
        fetch_every_ms: None,
    };
    w.peers[bo]
        .s
        .send_presence(pr(PresenceState::Away), w.now + YEAR);
    w.peers[bo].s.send_workspace(st("far"), w.now + YEAR);
    w.settle();
    w.now += 1;
    w.peers[bo]
        .s
        .send_presence(pr(PresenceState::Online), w.now);
    w.peers[bo].s.send_workspace(st("now"), w.now);
    w.settle();
    let evs = w.peers[ana].s.take_events();
    let states: Vec<_> = evs
        .iter()
        .filter_map(|e| match e {
            MemberEvent::Presence { presence } => Some(presence.state),
            _ => None,
        })
        .collect();
    let branches: Vec<_> = evs
        .iter()
        .filter_map(|e| match e {
            MemberEvent::Workspace { status } => Some(status.branch.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(states, [PresenceState::Online]);
    assert_eq!(branches, ["now"]);
}

#[test]
fn a_machine_drops_a_logged_entry_dated_past_its_hosts_clock_before_it_touches_a_mark() {
    // A host that does not refuse it (an older one, or a hostile one) logs Bo's frame dated a year ahead: Ana's machine
    // took it, and Bo's next session (numbers from 1) was dropped there as replays until that year had passed.
    let (mut w, ana, bo) = world();
    w.peers[ana].s.take_events();
    let (h, n) = (w.peers[ana].s.upto() + 1, w.peers[bo].s.saved().seq + 1);
    let far = bo_text(&w, bo, n, w.now + YEAR, "far");
    let now = w.now;
    log_at(&mut w, ana, h, &far, now);
    let evs = w.peers[ana].s.take_events();
    assert!(!says(&evs, "far"));
    assert!(evs
        .iter()
        .any(|e| matches!(e, MemberEvent::Dropped { why } if why.contains("dated past"))));
    // The same bound, on the host's clock as its log frame says: Ana's machine is an hour slow from here, and takes
    // what the host would (up to five minutes past the host's clock), also for entries that came before the gap
    // before them filled. Bo's next session is among them: the year-ahead entry moved no mark.
    let host = w.now + HOUR;
    let at_bound = bo_text(&w, bo, 2, host + AHEAD_MS, "at the bound");
    let past_bound = bo_text(&w, bo, 3, host + AHEAD_MS + 1, "past the bound");
    let again = bo_text(&w, bo, 1, w.now + 1_000, "again");
    log_at(&mut w, ana, h + 2, &at_bound, host);
    log_at(&mut w, ana, h + 3, &past_bound, host);
    log_at(&mut w, ana, h + 1, &again, host);
    let evs = w.peers[ana].s.take_events();
    assert!(says(&evs, "again") && says(&evs, "at the bound"));
    assert!(!says(&evs, "past the bound"));
    assert_eq!(replays(&evs), 0);
}

#[test]
fn a_history_page_entry_dated_past_the_pages_clock_moves_no_mark() {
    // Bo's #1 and #2 were logged before Ana joined; she takes #3 live. Her machine asks for the history, and a host that
    // does not check dates answers with #1 dated a year ahead and #2 five minutes past the page's own date.
    let mut w = World::new(Policy::default());
    let off = de(json!({"op": "set_defaults", "access": {"history": false, "mode": null}}));
    w.host.local_op(off, w.now).unwrap();
    let bo = w.add(3, "bo", "Bo");
    let one = w.peers[bo].s.send_text("hello", &[], w.now).unwrap();
    let two = w.peers[bo].s.send_text("hi", &[], w.now).unwrap();
    w.settle();
    let ana = w.add(2, "ana", "Ana");
    w.peers[bo].s.send_text("again", &[], w.now).unwrap();
    w.settle();
    let op = de(
        json!({"op": "set_access", "member_id": "ana", "access": {"history": true, "mode": null}}),
    );
    w.host.local_op(op, w.now).unwrap();
    w.host.pump(&mut w.ht, &mut w.hsink, w.now);
    let (now, p) = (w.now, &mut w.peers[ana]);
    p.s.pump(&mut p.t, &mut p.sink, now);
    p.s.take_events();
    let before = p.s.saved().history_floor.unwrap();
    assert!(before > 2, "room for a page under Ana's join: {before}");
    let item = |host_seq, entry| seq_peer::history::HistoryItem { host_seq, entry };
    let items = vec![
        item(1, bo_text(&w, bo, one, w.now + YEAR, "far")),
        item(2, bo_text(&w, bo, two, w.now + AHEAD_MS, "at the bound")),
    ];
    let page = Frame::History {
        before,
        items,
        more: false,
        allowed: true,
    };
    hostile(&mut w, ana, page);
    let shown: Vec<String> = w.peers[ana]
        .s
        .take_events()
        .into_iter()
        .flat_map(|e| match e {
            MemberEvent::History { items } => items,
            _ => vec![],
        })
        .filter_map(|p| match p {
            seq_peer::history::Past::Message { text, .. } => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(shown, ["at the bound"], "control: the page is taken");
    // Six minutes on, Bo's next session (numbers from 1): the year-ahead entry moved no mark.
    w.now += AHEAD_MS + 60_000;
    let next = bo_text(&w, bo, 1, w.now, "next");
    hostile_log(&mut w, ana, &next);
    let evs = w.peers[ana].s.take_events();
    assert_eq!(replays(&evs), 0);
    assert!(says(&evs, "next"));
}

#[test]
fn a_signers_clock_that_stepped_back_loses_nothing_between_the_log_and_a_history_page() {
    // #780 re-review, N6: Bo's clock steps back (#1 at t+10, #2 and #3 at t+8), as when he sets it right after a
    // `clock_ahead`. Ana took #2 live, then #1 from a history page, and dropped #3 as a replay.
    let mut w = World::new(Policy::default());
    let off = de(json!({"op": "set_defaults", "access": {"history": false, "mode": null}}));
    w.host.local_op(off, w.now).unwrap();
    let bo = w.add(3, "bo", "Bo");
    let t = w.now;
    let one = w.peers[bo].s.send_text("one", &[], t + 10).unwrap();
    w.settle();
    let ana = w.add(2, "ana", "Ana");
    let two = w.peers[bo].s.send_text("two", &[], t + 8).unwrap();
    w.settle();
    let op = de(
        json!({"op": "set_access", "member_id": "ana", "access": {"history": true, "mode": null}}),
    );
    w.host.local_op(op, w.now).unwrap();
    w.settle();
    let paged = w.peers[ana].s.take_events().into_iter().any(|e| {
        matches!(e, MemberEvent::History { items } if items.iter().any(
            |p| matches!(p, seq_peer::history::Past::Message { text, .. } if text == "one")))
    });
    assert!(paged, "control: #1 came on the page");
    w.peers[bo].s.send_text("three", &[], t + 8).unwrap();
    w.settle();
    let evs = w.peers[ana].s.take_events();
    assert_eq!(replays(&evs), 0);
    assert!(says(&evs, "three"));
    // Still each entry once: the host shows #1 again live, and #2 under a new log number.
    for (seq, at, text) in [(one, t + 10, "one"), (two, t + 8, "two")] {
        let entry = bo_text(&w, bo, seq, at, text);
        hostile_log(&mut w, ana, &entry);
    }
    let evs = w.peers[ana].s.take_events();
    assert_eq!(replays(&evs), 2);
    assert!(!says(&evs, "one") && !says(&evs, "two"));
}

#[test]
fn an_entry_that_waited_early_is_measured_on_its_own_log_frame_not_the_one_that_frees_it() {
    // Review of #865: Bo's entry dated a year ahead arrives out of order on a log frame dated now and waits; the entry
    // before it then comes on a frame the host dated two years ahead. Each is held to the frame that carried it.
    let (mut w, ana, bo) = world();
    w.peers[ana].s.take_events();
    let (h, n) = (w.peers[ana].s.upto() + 1, w.peers[bo].s.saved().seq + 1);
    let now = w.now;
    let far = bo_text(&w, bo, n + 1, now + YEAR, "far");
    log_at(&mut w, ana, h + 1, &far, now);
    let near = bo_text(&w, bo, n, now, "near");
    log_at(&mut w, ana, h, &near, now + 2 * YEAR);
    let evs = w.peers[ana].s.take_events();
    assert!(says(&evs, "near") && !says(&evs, "far"));
    let past =
        |e: &MemberEvent| matches!(e, MemberEvent::Dropped { why } if why.contains("dated past"));
    assert_eq!(evs.iter().filter(|e| past(e)).count(), 1);
    assert_eq!(w.peers[ana].s.upto(), h + 1, "both log numbers are spent");
}

#[test]
fn right_after_a_page_brings_an_earlier_entry_a_replay_of_the_live_one_is_dropped() {
    // Review of #865: as N6 (Bo #1 at t+10, #2 at t+8 live, then #1 from a page), but the host replays #2 right after
    // the page, before a later live entry moves the mark on. The page moves the live mark's time, never its number.
    let mut w = World::new(Policy::default());
    let off = de(json!({"op": "set_defaults", "access": {"history": false, "mode": null}}));
    w.host.local_op(off, w.now).unwrap();
    let bo = w.add(3, "bo", "Bo");
    let t = w.now;
    w.peers[bo].s.send_text("one", &[], t + 10).unwrap();
    w.settle();
    let ana = w.add(2, "ana", "Ana");
    let two = w.peers[bo].s.send_text("two", &[], t + 8).unwrap();
    w.settle();
    let op = de(
        json!({"op": "set_access", "member_id": "ana", "access": {"history": true, "mode": null}}),
    );
    w.host.local_op(op, w.now).unwrap();
    w.settle();
    let paged = w.peers[ana].s.take_events().into_iter().any(|e| {
        matches!(e, MemberEvent::History { items } if items.iter().any(
            |p| matches!(p, seq_peer::history::Past::Message { text, .. } if text == "one")))
    });
    assert!(paged, "control: #1 came on the page");
    let entry = bo_text(&w, bo, two, t + 8, "two");
    hostile_log(&mut w, ana, &entry);
    let evs = w.peers[ana].s.take_events();
    assert_eq!(replays(&evs), 1);
    assert!(!says(&evs, "two"));
}

#[test]
fn a_roster_change_dated_past_its_hosts_clock_is_dropped_and_resynced() {
    // Review of #865: an older or hostile host logs a roster change of its own dated a year ahead, on a log frame dated
    // now. Members drop it; the host applies roster changes by number, so the machine asks for its roster (one Hello).
    let (mut w, ana, _bo) = world();
    w.peers[ana].s.take_events();
    while w.ht.try_recv().is_some() {}
    let h = w.peers[ana].s.upto() + 1;
    let op = json!({"op": "set_defaults", "access": {"history": false, "mode": null}});
    let p: Payload = de(json!({
        "chat": CHAT, "seq": w.host.saved().own_seq + 1, "sent_at": w.now + YEAR,
        "frame": {"kind": "member_op", "op": op}
    }));
    let host = Identity::from_seed(&[1; 32]);
    let entry = Box::new(SignedEnvelope::seal(&host, &p).unwrap());
    let carrier = Payload {
        chat: CHAT.into(),
        seq: 0,
        sent_at: w.now,
        frame: Frame::Log { host_seq: h, entry },
    };
    let bytes = SignedEnvelope::seal(&host, &carrier).unwrap().to_bytes();
    w.ht.send(&Route::Peer(key(2)), bytes).unwrap();
    let (now, p) = (w.now, &mut w.peers[ana]);
    p.s.pump(&mut p.t, &mut p.sink, now);
    let evs = w.peers[ana].s.take_events();
    assert!(evs
        .iter()
        .any(|e| matches!(e, MemberEvent::Dropped { why } if why.contains("dated past"))));
    assert_eq!(
        hellos_to_host(&mut w),
        1,
        "a dropped roster change asks for the host's roster"
    );
}

#[test]
fn an_entry_the_host_took_stays_on_its_history_pages_after_the_hosts_clock_steps_back() {
    // Review of #865, F3: the host took Bo's entry dated at its bound; its clock then steps back two minutes, and Cy,
    // who joins after, reads the history. A page dated by the stepped-back clock put that entry past its bound on Cy's
    // machine; a page is dated no earlier than the newest entry on it was logged.
    let (mut w, ana, bo) = world();
    w.peers[ana].s.take_events();
    w.peers[bo].s.send_text("plain", &[], w.now).unwrap();
    w.peers[bo]
        .s
        .send_text("edge", &[], w.now + AHEAD_MS)
        .unwrap();
    w.settle();
    let evs = w.peers[ana].s.take_events();
    assert!(
        says(&evs, "plain") && says(&evs, "edge"),
        "control: the host took both"
    );
    w.now -= 120_000;
    let cy = w.add(4, "cy", "Cy");
    let shown: Vec<String> = w.peers[cy]
        .s
        .take_events()
        .into_iter()
        .flat_map(|e| match e {
            MemberEvent::History { items } => items,
            _ => vec![],
        })
        .filter_map(|p| match p {
            seq_peer::history::Past::Message { text, .. } => Some(text),
            _ => None,
        })
        .collect();
    assert!(
        shown.contains(&"plain".to_string()),
        "control: Cy reads the history: {shown:?}"
    );
    assert!(shown.contains(&"edge".to_string()), "{shown:?}");
}

// ---- review 865 round 2 (ticket 881) ----
/// Restart the host with the kept log entry at `host_seq` replaced by `entry`, on a log frame the host's key dated `logged_at`
/// (as a save from before the bound may hold it).
fn rv_restart_with(w: &mut World, host_seq: u64, entry: SignedEnvelope, logged_at: i64) {
    let saved = w.host.saved();
    let mut log = w.host.log_after(0);
    let host_id = Identity::from_seed(&[1; 32]);
    let p = Payload {
        chat: CHAT.into(),
        seq: 0,
        sent_at: logged_at,
        frame: Frame::Log {
            host_seq,
            entry: Box::new(entry),
        },
    };
    let bytes = SignedEnvelope::seal(&host_id, &p).unwrap().to_bytes();
    let e = log.iter_mut().find(|e| e.seq == host_seq).unwrap();
    e.entry = String::from_utf8(bytes).unwrap();
    let id = Identity::from_seed(&[1; 32]);
    let consent = Consent::acknowledge(&id, T0);
    let host = seq_peer::HostSession::restore(id, &consent, saved, log, w.now).unwrap();
    let k = w.host.key();
    w.hub.disconnect(k);
    w.host = host;
    w.ht = w.hub.connect(k);
    w.run_for(6_000, 1_000);
}

fn rv_history(w: &mut World, i: usize) -> Vec<String> {
    w.peers[i]
        .s
        .take_events()
        .into_iter()
        .flat_map(|e| match e {
            MemberEvent::History { items } => items,
            _ => vec![],
        })
        .filter_map(|p| match p {
            seq_peer::history::Past::Message { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

#[test]
fn rv1_a_far_ahead_entry_from_an_old_save_does_not_date_its_page() {
    // F6 x F3: Bo's entry dated a year ahead sits in the log on a log frame the host dated now (an old save). The page
    // must stay dated now, so the entry is dropped and the in-bound one shown.
    let (mut w, ana, bo) = world();
    w.peers[ana].s.take_events();
    w.peers[bo].s.send_text("plain", &[], w.now).unwrap();
    let s = w.peers[bo].s.send_text("edge", &[], w.now).unwrap();
    w.settle();
    let head = w.host.saved().head;
    let t = w.now;
    let far = bo_text(&w, bo, s, t + YEAR, "far");
    rv_restart_with(&mut w, head, far, t);
    let cy = w.add(4, "cy", "Cy");
    let shown = rv_history(&mut w, cy);
    assert!(shown.contains(&"plain".to_string()), "control: {shown:?}");
    assert!(
        !shown.contains(&"edge".to_string()),
        "control: the log was rewritten: {shown:?}"
    );
    assert!(
        !shown.contains(&"far".to_string()),
        "the year-ahead entry dated its page: {shown:?}"
    );
}

#[test]
fn rv2_one_host_frame_logged_ahead_carries_an_old_far_entry_of_another_signer() {
    // The host's clock ran an hour ahead while it logged Ana's "late", then stepped back. On the same page sits Bo's
    // entry from an old save dated 50 minutes ahead on a log frame dated now. The page is dated by the late frame, so only
    // the entry-to-frame bound keeps the old far entry off it.
    let (mut w, ana, bo) = world();
    w.peers[ana].s.take_events();
    w.peers[bo].s.send_text("plain", &[], w.now).unwrap();
    let s = w.peers[bo].s.send_text("x", &[], w.now).unwrap();
    w.settle();
    let x_seq = w.host.saved().head;
    let t = w.now;
    w.now += HOUR;
    w.peers[ana].s.send_text("late", &[], w.now).unwrap();
    w.settle();
    w.now = t + 60_000;
    let old = bo_text(&w, bo, s, t + 50 * 60_000, "old-far");
    rv_restart_with(&mut w, x_seq, old, t);
    let cy = w.add(4, "cy", "Cy");
    let shown = rv_history(&mut w, cy);
    assert!(
        shown.contains(&"plain".to_string()) && shown.contains(&"late".to_string()),
        "control: {shown:?}"
    );
    assert!(
        !shown.contains(&"old-far".to_string()),
        "the late frame carried the old far entry: {shown:?}"
    );
}
