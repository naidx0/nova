//! Decision (e): a person's profile (name, status, activity, picture) and its updates reach their
//! friends and teammates only, sealed; never a stranger, never a relay in clear. Several machines share one in-memory
//! network, each social session behind a sealing layer with a tap under it that records what leaves the machine.
use seq_peer::id::Identity;
use seq_peer::social::{
    pfp_for, ChatInvitation, Friend, Profile, Social, SocialEvent, SocialFrame, Status,
};
use seq_peer::team::{TeamLog, TeamOp};
use seq_peer::transport::{LinkStatus, MemHub, Received, Route, Transport, TransportError};
use seq_peer::{Consent, KeyId, Sealed};
use sequence_core::sync::Mutex;
use std::sync::Arc;

const T0: i64 = 1_792_600_000_000;
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nAVATAR-PIXELS-OF-ALEX";

struct Tap<T: Transport> {
    inner: T,
    rec: Arc<Mutex<Vec<u8>>>,
    /// Frames sent to each key (any frame: a handshake counts).
    to: Arc<Mutex<Vec<KeyId>>>,
}

impl<T: Transport> Transport for Tap<T> {
    fn local(&self) -> KeyId {
        self.inner.local()
    }
    fn send(&mut self, to: &Route, bytes: Vec<u8>) -> Result<(), TransportError> {
        {
            let mut r = self.rec.lock().unwrap();
            r.extend_from_slice(&bytes);
            r.push(b'\n');
        }
        if let Route::Peer(k) = to {
            self.to.lock().unwrap().push(*k);
        }
        self.inner.send(to, bytes)
    }
    fn try_recv(&mut self) -> Option<Received> {
        self.inner.try_recv()
    }
    fn status(&self) -> LinkStatus {
        self.inner.status()
    }
}

struct Machine {
    s: Social,
    t: Box<dyn Transport>,
    to: Arc<Mutex<Vec<KeyId>>>,
    id: Identity,
}

fn id(n: u8) -> Identity {
    Identity::from_seed(&[n; 32])
}

fn machine(hub: &MemHub, n: u8, name: &str, rec: &Arc<Mutex<Vec<u8>>>, sealed: bool) -> Machine {
    let i = id(n);
    let to = Arc::new(Mutex::new(vec![]));
    let tap = Tap {
        inner: hub.connect(i.key()),
        rec: rec.clone(),
        to: to.clone(),
    };
    let t: Box<dyn Transport> = if sealed {
        Box::new(Sealed::new(tap, i.clone()))
    } else {
        Box::new(tap)
    };
    Machine {
        s: Social::new(i.clone(), Profile::new(name, T0), None).unwrap(),
        t,
        to,
        id: i,
    }
}

fn settle(ms: &mut [&mut Machine], now: i64) {
    for _ in 0..200 {
        let mut moved = 0;
        for m in ms.iter_mut() {
            moved += m.s.pump(m.t.as_mut(), now);
        }
        if moved == 0 {
            // Twice in a row with nothing moving (a handshake may finish on the second pass).
            let mut again = 0;
            for m in ms.iter_mut() {
                again += m.s.pump(m.t.as_mut(), now);
            }
            if again == 0 {
                return;
            }
        }
    }
    panic!("did not settle");
}

fn friend(of: &Machine, name: &str) -> Friend {
    Friend {
        key: of.id.key(),
        person_id: name.to_lowercase(),
        name: name.into(),
        since: T0,
        addr: None,
    }
}

fn alex_profile() -> Profile {
    Profile {
        name: "Alex".into(),
        status: Status::Busy,
        activity: Some("refactoring the zebra parser".into()),
        pfp: Some(pfp_for("image/png", PNG).unwrap()),
        updated_at: T0 + 1,
        mailbox: None,
    }
}

fn seen(wire: &[u8], word: &str) -> bool {
    wire.windows(word.len()).any(|w| w == word.as_bytes())
}

/// Alex and Bo are friends; Eve is on the same network and is nobody to them.
fn world(sealed: bool) -> (Machine, Machine, Machine, Arc<Mutex<Vec<u8>>>) {
    let hub = MemHub::new(4096);
    let rec = Arc::new(Mutex::new(vec![]));
    let mut alex = machine(&hub, 1, "Alex", &rec, sealed);
    let mut bo = machine(&hub, 2, "Bo", &rec, sealed);
    let eve = machine(&hub, 9, "Eve", &rec, sealed);
    alex.s
        .set_profile(alex_profile(), Some(PNG))
        .expect("a valid profile");
    alex.s.add_friend(friend(&bo, "Bo"));
    bo.s.add_friend(friend(&alex, "Alex"));
    (alex, bo, eve, rec)
}

#[test]
fn friends_get_the_profile_picture_and_updates_and_a_stranger_gets_no_frame_at_all() {
    let (mut alex, mut bo, mut eve, _) = world(true);
    settle(&mut [&mut alex, &mut bo, &mut eve], T0 + 10);
    let p =
        bo.s.profile_of(&alex.id.key())
            .expect("Bo has Alex's profile");
    assert_eq!(p.name, "Alex");
    assert_eq!(p.status, Status::Busy);
    assert_eq!(p.activity.as_deref(), Some("refactoring the zebra parser"));
    assert_eq!(
        bo.s.picture_of(&alex.id.key()),
        Some(PNG),
        "the picture, checked against its hash"
    );
    // A status change travels as a small signed frame.
    alex.s
        .set_presence(Status::Away, Some("lunch"), T0 + 20)
        .unwrap();
    settle(&mut [&mut alex, &mut bo, &mut eve], T0 + 20);
    let u = bo.s.presence_of(&alex.id.key()).unwrap();
    assert_eq!(
        (u.status, u.activity.as_deref()),
        (Status::Away, Some("lunch"))
    );
    assert!(bo
        .s
        .take_events()
        .iter()
        .any(|e| matches!(e, SocialEvent::Presence { key, .. } if *key == alex.id.key())));
    // Eve, connected all along: nothing about Alex, and not a single frame from Alex's machine (no handshake either).
    assert!(eve.s.profile_of(&alex.id.key()).is_none());
    assert!(eve.s.presence_of(&alex.id.key()).is_none());
    assert!(
        !alex.to.lock().unwrap().contains(&eve.id.key()),
        "Alex's machine sent Eve nothing"
    );
    assert!(
        !bo.to.lock().unwrap().contains(&eve.id.key()),
        "Bo's machine sent Eve nothing"
    );
    // Positive control for the counter: Alex's machine did send frames to Bo.
    assert!(alex.to.lock().unwrap().contains(&bo.id.key()));
}

#[test]
fn the_wire_carries_none_of_the_profile_sealed_and_all_of_it_unsealed() {
    let words = [
        "Alex",
        "refactoring the zebra parser",
        "AVATAR-PIXELS-OF-ALEX",
        "lunch",
    ];
    let mut wires = vec![];
    for sealed in [false, true] {
        let (mut alex, mut bo, mut eve, rec) = world(sealed);
        settle(&mut [&mut alex, &mut bo, &mut eve], T0 + 10);
        alex.s
            .set_presence(Status::Away, Some("lunch"), T0 + 20)
            .unwrap();
        settle(&mut [&mut alex, &mut bo, &mut eve], T0 + 20);
        assert_eq!(bo.s.picture_of(&alex.id.key()), Some(PNG));
        assert_eq!(
            bo.s.presence_of(&alex.id.key())
                .unwrap()
                .activity
                .as_deref(),
            Some("lunch")
        );
        wires.push(rec.lock().unwrap().clone());
    }
    let (plain, sealed) = (&wires[0], &wires[1]);
    // The control: unsealed, a tap reads the name, the activity and the picture's bytes (base64 aside, the record).
    for w in ["Alex", "refactoring the zebra parser", "lunch"] {
        assert!(seen(plain, w), "the control should show {w:?}");
    }
    assert!(sealed.len() > 1_000, "traffic went through the tap");
    for w in words {
        assert!(!seen(sealed, w), "{w:?} is readable on the wire");
    }
}

#[test]
fn an_unfriended_person_hears_nothing_more_and_their_profile_is_forgotten() {
    let (mut alex, mut bo, mut eve, _) = world(true);
    bo.s.set_presence(Status::Available, Some("writing tests"), T0 + 5)
        .unwrap();
    settle(&mut [&mut alex, &mut bo, &mut eve], T0 + 10);
    assert!(alex.s.profile_of(&bo.id.key()).is_some());
    assert!(alex.s.remove_friend(&bo.id.key()));
    assert!(alex.s.profile_of(&bo.id.key()).is_none(), "forgotten here");
    let sent_before = alex
        .to
        .lock()
        .unwrap()
        .iter()
        .filter(|k| **k == bo.id.key())
        .count();
    alex.s
        .set_presence(Status::Busy, Some("a secret project"), T0 + 30)
        .unwrap();
    settle(&mut [&mut alex, &mut bo, &mut eve], T0 + 30);
    let sent_after = alex
        .to
        .lock()
        .unwrap()
        .iter()
        .filter(|k| **k == bo.id.key())
        .count();
    assert_eq!(sent_before, sent_after, "nothing more went to Bo");
    assert_ne!(
        bo.s.presence_of(&alex.id.key())
            .and_then(|p| p.activity.clone())
            .as_deref(),
        Some("a secret project")
    );
    // And what Bo still sends is not taken.
    bo.s.set_presence(Status::Away, Some("still here"), T0 + 40)
        .unwrap();
    settle(&mut [&mut alex, &mut bo, &mut eve], T0 + 40);
    assert!(alex.s.presence_of(&bo.id.key()).is_none());
    assert!(alex.s.take_events().iter().any(|e| matches!(
        e,
        SocialEvent::Dropped { from, why: "not a friend or teammate" } if *from == bo.id.key()
    )));
}

#[test]
fn a_stranger_cannot_push_a_profile_and_a_friend_cannot_push_someone_elses() {
    let (mut alex, mut bo, mut eve, _) = world(false);
    settle(&mut [&mut alex, &mut bo, &mut eve], T0 + 10);
    // Eve sends Alex her profile directly: dropped (she is nobody to Alex).
    let frame = SocialFrame::Profile {
        profile: Profile::new("Eve", T0).sign(&eve.id),
    };
    eve.t
        .send(
            &Route::Peer(alex.id.key()),
            serde_json::to_vec(&frame).unwrap(),
        )
        .unwrap();
    // Bo, a friend, relays a profile Eve signed: dropped (a profile is only its signer's).
    let frame = SocialFrame::Profile {
        profile: Profile::new("Totally Bo", T0 + 99).sign(&eve.id),
    };
    bo.t.send(
        &Route::Peer(alex.id.key()),
        serde_json::to_vec(&frame).unwrap(),
    )
    .unwrap();
    // A picture nobody asked for, from a friend: dropped.
    let frame = SocialFrame::Picture {
        hash: "00".repeat(32),
        content_type: "image/png".into(),
        data: "AAAA".into(),
    };
    bo.t.send(
        &Route::Peer(alex.id.key()),
        serde_json::to_vec(&frame).unwrap(),
    )
    .unwrap();
    settle(&mut [&mut alex, &mut bo, &mut eve], T0 + 20);
    assert!(alex.s.profile_of(&eve.id.key()).is_none());
    assert_eq!(alex.s.profile_of(&bo.id.key()).unwrap().name, "Bo");
    let why: Vec<&'static str> = alex
        .s
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            SocialEvent::Dropped { why, .. } => Some(why),
            _ => None,
        })
        .collect();
    assert!(why.contains(&"not a friend or teammate"), "{why:?}");
    assert!(why.contains(&"profile does not verify"), "{why:?}");
    assert!(why.contains(&"a picture nobody asked for"), "{why:?}");
}

#[test]
fn teammates_see_profiles_without_a_friendship_until_they_leave_the_team() {
    let hub = MemHub::new(4096);
    let rec = Arc::new(Mutex::new(vec![]));
    let mut alex = machine(&hub, 1, "Alex", &rec, true);
    let mut tom = machine(&hub, 3, "Tom", &rec, true);
    let mut log = TeamLog::create(
        &alex.id,
        &Consent::acknowledge(&alex.id, T0),
        "acme",
        "Acme",
        "alex",
        "Alex",
        T0,
    )
    .unwrap();
    let inv = TeamLog::request(
        &alex.id,
        "acme",
        TeamOp::Invite {
            code_hash: seq_peer::roster::invite_hash("t"),
            expires_at: T0 + 3_600_000,
            role: seq_peer::TeamRole::TechnicalStaff,
        },
        T0,
    );
    log.append(&alex.id, &inv, T0).unwrap();
    let enroll = TeamLog::enroll_request(
        &tom.id,
        &Consent::acknowledge(&tom.id, T0),
        "acme",
        "tom",
        "Tom",
        "t",
        T0,
    )
    .unwrap();
    log.append(&alex.id, &enroll, T0).unwrap();
    alex.s.set_profile(alex_profile(), Some(PNG)).unwrap();
    alex.s.set_team(log.team());
    tom.s.set_team(log.team());
    settle(&mut [&mut alex, &mut tom], T0 + 10);
    assert!(!alex.s.is_friend(&tom.id.key()) && alex.s.is_teammate(&tom.id.key()));
    assert_eq!(tom.s.profile_of(&alex.id.key()).unwrap().name, "Alex");
    // Tom leaves the team (on Alex's machine, the team's new state): nothing more goes to him.
    let leave = TeamLog::request(&tom.id, "acme", TeamOp::Leave, T0 + 20);
    log.append(&alex.id, &leave, T0 + 20).unwrap();
    alex.s.set_team(log.team());
    assert!(!alex.s.may_see(&tom.id.key()));
    let before = alex.to.lock().unwrap().len();
    alex.s
        .set_presence(Status::Away, Some("after tom left"), T0 + 30)
        .unwrap();
    settle(&mut [&mut alex, &mut tom], T0 + 30);
    assert_eq!(alex.to.lock().unwrap().len(), before);
    assert_ne!(
        tom.s
            .presence_of(&alex.id.key())
            .and_then(|p| p.activity.clone())
            .as_deref(),
        Some("after tom left")
    );
}

#[test]
fn a_chat_invitation_goes_only_to_a_friend_and_arrives_signed() {
    let (mut alex, mut bo, mut eve, _) = world(true);
    let host = alex.id.key();
    let inv = |to: KeyId| ChatInvitation {
        chat_id: "c1".into(),
        title: "Design review".into(),
        host,
        host_addr: None,
        by: "alex".into(),
        by_name: "Alex".into(),
        to,
        expires_at: T0 + 3_600_000,
        sender: None,
        at: None,
    };
    assert!(
        alex.s.invite(&inv(eve.id.key())).is_err(),
        "Eve is a stranger"
    );
    alex.s.invite(&inv(bo.id.key())).unwrap();
    settle(&mut [&mut alex, &mut bo, &mut eve], T0 + 10);
    // Changed contract (839, 964): what is kept also says whose key sent it and when it came.
    let got = bo.s.invitations()[0].clone();
    assert_eq!(got.sender, Some(host));
    assert!(got.at.is_some_and(|at| at >= T0));
    let sent = ChatInvitation {
        sender: got.sender,
        at: got.at,
        ..inv(bo.id.key())
    };
    assert_eq!(bo.s.invitations(), [sent]);
    assert!(eve.s.invitations().is_empty());
    // An expired invitation is not shown.
    let mut old = inv(bo.id.key());
    old.chat_id = "c2".into();
    old.expires_at = T0;
    alex.s.invite(&old).unwrap();
    settle(&mut [&mut alex, &mut bo, &mut eve], T0 + 20);
    assert_eq!(bo.s.invitations().len(), 1);
    assert_eq!(bo.s.take_invitation("c1").unwrap().title, "Design review");
}

#[test]
fn activity_stays_out_of_a_chat_of_strangers_unless_everyone_there_may_see_it() {
    let (alex, bo, eve, _) = world(false);
    let people = [alex.id.key(), bo.id.key()];
    assert!(alex.s.all_may_see(&people));
    let with_eve = [alex.id.key(), bo.id.key(), eve.id.key()];
    assert!(!alex.s.all_may_see(&with_eve));
}
