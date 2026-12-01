//! Ticket 822: a person who went out (by their own `Leave`, or removed by the host) and is let in again is a new
//! member to the host: it takes their frames from sequence number 1, stores them and answers each with a receipt, also
//! after a restart. Before, a `Leave` left the key's old count behind (the pump wrote it back after the roster change
//! dropped it), and a restore counted the earlier membership's log entries: the person's frames were ignored with no
//! receipt until their count passed the old one.
//! Fixed made-up seeds only (1 host, 2 Ana, 3 Bo).
use crate::common::{key, World, CHAT};
use seq_peer::id::Identity;
use seq_peer::member::MemberEvent;
use seq_peer::roster::{Access, MemberOp};
use seq_peer::transport::{Received, Route};
use seq_peer::wire::{Frame, Payload, ReceiptState, SignedEnvelope};
use seq_peer::{Policy, Transport};
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Out {
    /// Bo signs his own `Leave`.
    Left,
    /// The host removes him.
    Removed,
}

/// The save a restart reads, by name.
const SAVES: [&str; 3] = [
    "as saved",
    "without joined_at",
    "from before the join and the bound were saved",
];

/// Every text the host writes, in order: before anyone joined, in Bo's first membership, while he is out, and since he
/// was let in again.
const WORDS: [&str; 6] = [
    "before;", "first;", "out 0;", "out 1;", "back 0;", "back 1;",
];

/// Change the save into the one `save` names.
fn age(saved: &mut Value, save: &str) {
    if save == "as saved" {
        return;
    }
    let older = save != "without joined_at";
    if older {
        saved.as_object_mut().unwrap().remove("left_at");
    }
    let bo = serde_json::to_value(key(3)).unwrap();
    let mut held = false;
    for p in saved["peers"].as_array_mut().unwrap() {
        held |= p["key"] == bo;
        let p = p.as_object_mut().unwrap();
        assert!(p.remove("joined_at").is_some(), "the save held the join");
        if older {
            p.remove("latest_at");
        }
    }
    assert!(held, "the save held Bo before the edit");
}

fn say(w: &mut World, text: &str) {
    w.host.local_text(text, &[], &mut w.hsink, w.now).unwrap();
    w.settle();
}

/// Which of [`WORDS`] `raw` carries, in their order.
fn words_in(raw: &str) -> Vec<&'static str> {
    WORDS.into_iter().filter(|t| raw.contains(t)).collect()
}

/// Ana is let in and stays. Bo is let in, writes three frames, goes out as `out` says and is let in again a minute
/// later (one more frame than he will have written since: his old count is ahead of his new one). Two texts are
/// written while he is out. Nobody has history access. Returns the world, Ana and Bo.
fn world(out: Out) -> (World, usize, usize) {
    let mut w = World::new(Policy::default());
    let history_off = MemberOp::SetDefaults {
        access: Access {
            history: false,
            mode: None,
        },
    };
    w.host.local_op(history_off, w.now).unwrap();
    say(&mut w, "before;");
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    say(&mut w, "first;");
    for i in 0..3 {
        let text = format!("bo first {i}");
        let s = w.peers[bo].s.send_text(&text, &[], w.now).unwrap();
        w.settle();
        assert_eq!(
            w.peers[bo].s.receipt(s),
            Some(&ReceiptState::Stored),
            "control: his first membership's frame {s}"
        );
    }
    match out {
        Out::Left => {
            w.peers[bo].s.send_op(MemberOp::Leave, w.now).unwrap();
        }
        Out::Removed => {
            let remove = MemberOp::Remove {
                member_id: "bo".into(),
            };
            w.host.local_op(remove, w.now).unwrap();
        }
    }
    w.settle();
    assert!(w.host.roster().person("bo").is_none(), "{out:?}: Bo is out");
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
    assert!(
        w.host.roster().person("bo").is_some(),
        "{out:?}: Bo is back"
    );
    (w, ana, bo)
}

/// Bo writes `text` now. Like any member's frame: the host answers with a receipt, stores it as the next log entry,
/// and Ana gets it.
fn bo_writes(w: &mut World, ana: usize, bo: usize, text: &str, why: &str) {
    w.peers[ana].s.take_events();
    let head = w.host.head();
    let s = w.peers[bo].s.send_text(text, &[], w.now).unwrap();
    w.settle();
    let ana_got = w.peers[ana]
        .s
        .take_events()
        .iter()
        .any(|e| matches!(e, MemberEvent::Message { text: t, .. } if t == text));
    assert_eq!(
        (w.peers[bo].s.receipt(s), w.host.head() - head, ana_got),
        (Some(&ReceiptState::Stored), 1, true),
        "{why}: Bo's frame {s} since he was let in again (its receipt, entries stored, Ana got it)"
    );
}

/// Bo's machine connects and says Hello by hand as if it had nothing, then asks for everything again: which of
/// [`WORDS`] the host's answers carry.
fn sent_to_bo(w: &mut World, bo: usize) -> Vec<&'static str> {
    w.hub.disconnect(key(3));
    w.settle();
    w.peers[bo].t = w.hub.connect(key(3));
    let id = Identity::from_seed(&[3; 32]);
    let frames = [
        Frame::Hello {
            name: "bo".into(),
            resume_after: 0,
            next_seq: w.peers[bo].s.saved().seq + 1,
            invite: None,
            person_id: Some("bo".into()),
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
        Transport::send(&mut w.peers[bo].t, &host, bytes).unwrap();
        for _ in 0..5 {
            w.host.pump(&mut w.ht, &mut w.hsink, w.now);
        }
        while let Some(r) = Transport::try_recv(&mut w.peers[bo].t) {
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
    words_in(&raw)
}

/// Bo goes out as `out` says and is let in again; the host restarts from `save` if one is named. Before and after the
/// restart his frames are received like any member's; his machine got, and on asking for everything is sent, exactly
/// what was written since he was let in again.
fn let_in_again(out: Out, save: Option<&str>) {
    let why = format!("{out:?}, {}", save.unwrap_or("no restart"));
    let (mut w, ana, bo) = world(out);
    bo_writes(&mut w, ana, bo, "bo again 0", &why);
    say(&mut w, "back 0;");
    if let Some(save) = save {
        w.restart_host(|s| age(s, save));
        assert_eq!(w.peers[bo].s.ended(), None, "{why}: his session goes on");
    }
    bo_writes(&mut w, ana, bo, "bo again 1", &why);
    say(&mut w, "back 1;");
    // What his machine took since it connected for the readmission.
    let got: String = w.peers[bo]
        .s
        .take_events()
        .iter()
        .filter_map(|e| match e {
            MemberEvent::Message { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(words_in(&got), ["back 0;", "back 1;"], "{why}: he got");
    assert_eq!(
        sent_to_bo(&mut w, bo),
        ["back 0;", "back 1;"],
        "{why}: sent to a machine of his that says it has nothing"
    );
}

/// Case (a) of the ticket.
#[test]
fn a_person_who_left_on_their_own_and_is_let_in_again_is_received_like_any_member() {
    let_in_again(Out::Left, None);
}

/// Case (b) of the ticket.
#[test]
fn after_a_restart_a_person_removed_and_let_in_again_is_received_like_any_member() {
    for save in SAVES {
        let_in_again(Out::Removed, Some(save));
    }
}

/// Both together.
#[test]
fn after_a_restart_a_person_who_left_on_their_own_and_is_let_in_again_is_received_like_any_member()
{
    for save in SAVES {
        let_in_again(Out::Left, Some(save));
    }
}

/// Control for the specimen: with no `Leave` and no restart, the same steps pass before the fix too.
#[test]
fn control_a_person_removed_and_let_in_again_is_received_like_any_member() {
    let_in_again(Out::Removed, None);
}
