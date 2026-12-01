//! Ticket 859: a host restored from a save that does not know when a person was let in (a save from before
//! `joined_at`, or one without that person's peer state) takes the join from its saved roster snapshots, so a person
//! without history access still gets what was written after their join while they were offline, and nothing else.
use crate::common::{key, World, CHAT};
use seq_peer::id::Identity;
use seq_peer::roster::{Access, MemberOp};
use seq_peer::transport::{Received, Route};
use seq_peer::wire::{Frame, Payload, SignedEnvelope};
use seq_peer::{Policy, Transport};
use serde_json::{json, Value};

/// Every save an older version (or a lost peer state) could have left for the person with key `her`, by name.
const SAVES: [&str; 4] = [
    "as saved",
    "without joined_at",
    "without her",
    "not in any snapshot",
];

/// Change the save into the one `save` names.
fn age(saved: &mut Value, save: &str, her: &Value) {
    let peers = saved["peers"].as_array_mut().unwrap();
    assert!(peers.iter().any(|p| p["key"] == *her), "{peers:?}");
    match save {
        "as saved" => {}
        "without her" => peers.retain(|p| p["key"] != *her),
        _ => {
            for p in peers.iter_mut() {
                p.as_object_mut().unwrap().remove("joined_at");
            }
        }
    }
    if save == "not in any snapshot" {
        let mut held = 0;
        for snap in saved["rosters"].as_array_mut().unwrap() {
            let people = snap[1]["people"].as_array_mut().unwrap();
            let n = people.len();
            people.retain(|p| p["key"] != *her);
            held += n - people.len();
        }
        assert!(held > 0, "the snapshots held her before the edit");
    }
}

fn history_off() -> MemberOp {
    MemberOp::SetDefaults {
        access: Access {
            history: false,
            mode: None,
        },
    }
}

fn say(w: &mut World, text: &str) {
    w.host.local_text(text, &[], &mut w.hsink, w.now).unwrap();
    w.settle();
}

fn offline(w: &mut World, i: usize) {
    w.hub.disconnect(key(w.peers[i].seed));
    w.settle();
}

/// Peer `i`'s machine (offline until now) connects and says Hello by hand as if it had the log up to `resume_after`,
/// then asks for everything again. Which of `words` the host's answers carry, in the order of `words`.
fn hello_resuming(
    w: &mut World,
    i: usize,
    person: &str,
    resume_after: u64,
    words: &[&str],
) -> Vec<String> {
    let seed = w.peers[i].seed;
    w.hub.disconnect(key(seed));
    w.settle();
    w.peers[i].t = w.hub.connect(key(seed));
    let id = Identity::from_seed(&[seed; 32]);
    let frames = [
        Frame::Hello {
            name: person.into(),
            resume_after,
            next_seq: w.peers[i].s.saved().seq + 1,
            invite: None,
            person_id: Some(person.into()),
        },
        Frame::LogAck {
            upto: 0,
            resend: true,
        },
    ];
    let (mut raw, mut welcomes) = (String::new(), 0);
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
                if let Ok(Frame::Welcome { .. }) =
                    SignedEnvelope::open(&bytes).map(|o| o.payload.frame)
                {
                    welcomes += 1;
                }
                raw.push_str(&String::from_utf8_lossy(&bytes));
            }
        }
    }
    assert!(welcomes > 0, "the Hello was answered");
    words
        .iter()
        .filter(|t| raw.contains(*t))
        .map(|t| t.to_string())
        .collect()
}

#[test]
fn a_restored_host_sends_a_person_without_history_what_was_written_after_their_join_while_they_were_away(
) {
    let words = ["before 0", "before 1", "away 0", "away 1", "away 2"];
    for save in SAVES {
        let mut w = World::new(Policy::default());
        w.host.local_op(history_off(), w.now).unwrap();
        say(&mut w, "before 0");
        say(&mut w, "before 1");
        let ana = w.add(2, "ana", "Ana");
        let joined = w.host.head();
        offline(&mut w, ana);
        for text in &words[2..] {
            say(&mut w, text);
        }
        assert_eq!(w.host.head(), joined + 3);
        let her = serde_json::to_value(key(2)).unwrap();
        w.restart_host(|s| age(s, save, &her));
        // She says what she has (the log up to her join), then that she has nothing.
        for claim in [joined, 0] {
            let got = hello_resuming(&mut w, ana, "ana", claim, &words);
            if save == "not in any snapshot" {
                // Nothing tells her join: it counts as the restart's head, as before 859 (fail closed).
                assert_eq!(got, ["away 2"], "{save}, claim {claim}");
            } else {
                assert_eq!(got, &words[2..], "{save}, claim {claim}");
            }
        }
    }
}

#[test]
fn a_person_let_in_again_is_sent_only_what_was_written_since_and_never_what_was_said_while_they_were_out(
) {
    let words = ["before", "first", "out 0", "out 1", "back 0", "back 1"];
    for save in SAVES {
        let mut w = World::new(Policy::default());
        w.host.local_op(history_off(), w.now).unwrap();
        say(&mut w, "before");
        let ana = w.add(2, "ana", "Ana");
        let first_join = w.host.head();
        say(&mut w, "first");
        let remove = serde_json::from_value(json!({"op": "remove", "member_id": "ana"})).unwrap();
        w.host.local_op(remove, w.now).unwrap();
        w.settle();
        assert!(w.host.roster().person("ana").is_none());
        w.hub.disconnect(key(2));
        w.peers.remove(ana);
        say(&mut w, "out 0");
        say(&mut w, "out 1");
        w.now += 60_000;
        w.invite("again");
        let ana = w.join(2, "ana", "Ana", Some("again"), Policy::default());
        if w.host.roster().person("ana").is_none() {
            w.host.admit(&key(2), w.now).unwrap();
            w.settle();
        }
        assert!(w.host.roster().person("ana").is_some());
        let back = w.host.head();
        assert!(first_join + 3 < back);
        offline(&mut w, ana);
        say(&mut w, "back 0");
        say(&mut w, "back 1");
        let her = serde_json::to_value(key(2)).unwrap();
        w.restart_host(|s| age(s, save, &her));
        // She says she has nothing, then the log up to her first join: both claims are from before she was let in again.
        for claim in [0, first_join] {
            let got = hello_resuming(&mut w, ana, "ana", claim, &words);
            if save == "not in any snapshot" {
                assert_eq!(got, ["back 1"], "{save}, claim {claim}");
            } else {
                assert_eq!(got, ["back 0", "back 1"], "{save}, claim {claim}");
            }
        }
    }
}

/// Ana joins, is removed, is let in again (auto or by the owner's yes). Returns (her peer index, first join, removal,
/// readmission) as log positions. `out` texts are written while she is out.
fn in_out_in(w: &mut World, out: usize) -> (usize, u64, u64, u64) {
    w.host.local_op(history_off(), w.now).unwrap();
    say(w, "before");
    let ana = w.add(2, "ana", "Ana");
    let first_join = w.host.head();
    say(w, "first");
    let remove = serde_json::from_value(json!({"op": "remove", "member_id": "ana"})).unwrap();
    w.host.local_op(remove, w.now).unwrap();
    w.settle();
    assert!(w.host.roster().person("ana").is_none());
    let removed = w.host.head();
    w.hub.disconnect(key(2));
    w.peers.remove(ana);
    for i in 0..out {
        w.host
            .local_text(&format!("out {i};"), &[], &mut w.hsink, w.now)
            .unwrap();
        if i % 100 == 99 {
            w.settle();
        }
    }
    w.settle();
    w.now += 60_000;
    w.invite("again");
    let ana = w.join(2, "ana", "Ana", Some("again"), Policy::default());
    if w.host.roster().person("ana").is_none() {
        w.host.admit(&key(2), w.now).unwrap();
        w.settle();
    }
    assert!(w.host.roster().person("ana").is_some());
    let back = w.host.head();
    assert_eq!(
        removed + out as u64 + 1,
        back,
        "one entry lets her in again"
    );
    offline(w, ana);
    say(w, "back 0;");
    say(w, "back 1;");
    (ana, first_join, removed, back)
}

/// From the review of PR 1007, as the reviewer wrote it: real pruning (more than LOG_KEEP entries), a removal whose
/// snapshot is the OLDEST kept one with part of the out period still in the kept log, then a readmission.
#[test]
fn a_removal_whose_snapshot_is_the_oldest_kept_one_still_ends_the_membership() {
    let words = ["out 298;", "out 299;", "back 0;", "back 1;"];
    for save in SAVES {
        let mut w = World::new(Policy::default());
        let (ana, first_join, removed, back) = in_out_in(&mut w, 300);
        // Enough entries that the kept log (4096) starts inside the out period, then a membership entry (Bo joins),
        // which is what prunes the snapshots.
        let target = removed + 4095 + 150;
        let mut n = 0;
        while w.host.head() < target {
            w.host
                .local_text(&format!("fill {n};"), &[], &mut w.hsink, w.now)
                .unwrap();
            n += 1;
            if n % 100 == 0 {
                w.settle();
            }
        }
        w.settle();
        w.add(3, "bo", "Bo");
        assert!(w.host.roster().person("bo").is_some());
        // The specimen is what this test is about: the log starts inside the out period, her first join's snapshot is
        // gone, and the removal's is the oldest kept.
        let saved = serde_json::to_value(w.host.saved()).unwrap();
        let snaps: Vec<u64> = saved["rosters"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s[0].as_u64().unwrap())
            .collect();
        let log = serde_json::to_value(w.host.log_after(0)).unwrap();
        let front = log[0]["seq"].as_u64().unwrap();
        assert!(removed < front && front < back, "{removed} {front} {back}");
        assert_eq!(snaps[0], removed, "{snaps:?}");
        assert!(!snaps.contains(&first_join), "{snaps:?}");
        assert!(snaps.contains(&back), "{snaps:?}");
        eprintln!("rev1007 [{save}] snapshots {snaps:?} log front {front} join {first_join} removed {removed} back {back} head {}", w.host.head());
        let her = serde_json::to_value(key(2)).unwrap();
        w.restart_host(|s| age(s, save, &her));
        for claim in [0, first_join] {
            let got = hello_resuming(&mut w, ana, "ana", claim, &words);
            eprintln!("rev1007 [{save}] claim {claim}: {got:?}");
            assert!(
                !got.iter().any(|g| g.starts_with("out")),
                "{save}, claim {claim}: {got:?}"
            );
            if save == "not in any snapshot" {
                assert!(got.is_empty(), "{save}, claim {claim}: {got:?}");
            } else {
                assert_eq!(got, ["back 0;", "back 1;"], "{save}, claim {claim}");
            }
        }
    }
}

/// Ticket 1008: a save with a HOLE in its snapshots (the removal's gone from the MIDDLE of the list, her first join's
/// still there; real pruning drops from the front only, so a damaged or edited save). The two memberships read as one
/// run of snapshots, and its start is not the entry that let her in last: the derived join is not used, she resumes
/// from the restart's head, and nothing from her first membership or from the out period is sent.
#[test]
fn a_save_missing_the_removal_snapshot_sends_nothing_from_the_out_period() {
    let words = ["before", "first", "out 0;", "out 1;", "back 0;", "back 1;"];
    for save in ["as saved", "without joined_at", "without her"] {
        let mut w = World::new(Policy::default());
        let (ana, first_join, removed, back) = in_out_in(&mut w, 2);
        let her = serde_json::to_value(key(2)).unwrap();
        w.restart_host(|s| {
            age(s, save, &her);
            let snaps = s["rosters"].as_array_mut().unwrap();
            let n = snaps.len();
            snaps.retain(|x| x[0].as_u64() != Some(removed));
            assert_eq!(snaps.len() + 1, n, "the removal had a snapshot");
            let at: Vec<u64> = snaps.iter().map(|x| x[0].as_u64().unwrap()).collect();
            assert!(at.contains(&first_join) && at.contains(&back), "{at:?}");
        });
        for claim in [0, first_join] {
            let got = hello_resuming(&mut w, ana, "ana", claim, &words);
            if save == "as saved" {
                // The save knows her join: the snapshots are not asked.
                assert_eq!(got, ["back 0;", "back 1;"], "{save}, claim {claim}");
            } else {
                assert_eq!(
                    got,
                    ["back 1;"],
                    "HOLE [{save}], claim {claim}: sent {got:?}"
                );
            }
        }
    }
}
