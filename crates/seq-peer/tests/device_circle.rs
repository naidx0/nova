//! The device circle (docs/redesign/research/MEMORY-SYNC.md 5, slice S6): A links B, B links C, and A takes C's frames
//! only once the circle's entries reach it; A removes C and B refuses C's next frame. Three machines on the in-memory
//! network, every frame sealed.
use seq_peer::codes::{CodeBook, CodeSpec, RedeemRefusal, RedeemReply, RedeemStep, DEVICE_TTL_MS};
use seq_peer::id::{Identity, KeyId};
use seq_peer::social::{DeviceKind, DeviceLink, Profile, Social, SocialEvent, SocialFrame};
use seq_peer::transport::{MemHub, Route, Transport};
use seq_peer::Sealed;
use sequence_core::approval::Mode;

const T0: i64 = 1_792_600_000_000;

fn id(n: u8) -> Identity {
    Identity::from_seed(&[n; 32])
}

struct Machine {
    s: Social,
    t: Box<dyn Transport>,
    key: KeyId,
}

fn machine(hub: &MemHub, n: u8) -> Machine {
    let i = id(n);
    Machine {
        s: Social::new(i.clone(), Profile::new("Ana", T0), None).unwrap(),
        t: Box::new(Sealed::new(hub.connect(i.key()), i.clone())),
        key: i.key(),
    }
}

fn settle(ms: &mut [&mut Machine], now: i64) {
    for _ in 0..200 {
        let mut moved = 0;
        // Twice a round: link events move no frame, but what they queue goes out on the next pump.
        for _ in 0..2 {
            for m in ms.iter_mut() {
                moved += m.s.pump(m.t.as_mut(), now);
            }
        }
        if moved == 0 {
            return;
        }
    }
    panic!("did not settle");
}

fn link(key: KeyId, name: &str, host: bool) -> DeviceLink {
    DeviceLink {
        key,
        name: name.into(),
        since: T0,
        host,
        kind: DeviceKind::Computer,
        expires_at: None,
    }
}

/// `from` asks `to` with a device frame, sent raw (the sealed session may need its handshake first); whether `to`
/// took it, or dropped it.
fn taken(from: &mut Machine, to: &mut Machine, now: i64) -> bool {
    let raw = serde_json::to_vec(&SocialFrame::DeviceAsk {
        message_id: "m-1".into(),
        mode: Mode::Ask,
        model: None,
        effort: None,
        place: Default::default(),
    })
    .unwrap();
    from.t.send(&Route::Peer(to.key), raw).unwrap();
    to.s.take_events();
    let mut ev = vec![];
    for _ in 0..4 {
        to.s.pump(to.t.as_mut(), now);
        ev.extend(to.s.take_events());
        from.s.pump(from.t.as_mut(), now);
    }
    let took = ev
        .iter()
        .any(|e| matches!(e, SocialEvent::DeviceAsk { key, .. } if *key == from.key));
    let dropped = ev
        .iter()
        .any(|e| matches!(e, SocialEvent::Dropped { from: f, .. } if *f == from.key));
    assert!(took || dropped, "the frame arrived: {ev:?}");
    took
}

#[test]
fn a_links_b_b_links_c_a_takes_c_after_the_circle_syncs_and_a_removal_reaches_b() {
    let hub = MemHub::new(4096);
    let (mut a, mut b, mut c) = (machine(&hub, 1), machine(&hub, 2), machine(&hub, 3));
    // A approved B's device code: A founds the circle with B in it; B links A and takes the circle from it.
    assert!(a.s.admit_device(link(b.key, "Laptop", true), "Home", T0));
    assert!(b.s.link_device(link(a.key, "Home", false)));
    settle(&mut [&mut a, &mut b], T0 + 1);
    let circle = b.s.circle().expect("B joined A's circle");
    assert_eq!(circle.id(), a.s.circle().unwrap().id());
    // C is linked to B only: A does not know it yet and refuses its frame.
    assert!(c.s.link_device(link(b.key, "Laptop", false)));
    assert!(
        !taken(&mut c, &mut a, T0 + 2),
        "a stranger to A before the circle says otherwise"
    );
    // B approved C's code: the circle grows on B and reaches A through B.
    assert!(b
        .s
        .admit_device(link(c.key, "Phone", true), "Laptop", T0 + 3));
    settle(&mut [&mut a, &mut b, &mut c], T0 + 4);
    assert!(
        a.s.is_device(&c.key) && c.s.is_device(&a.key),
        "A and C never paired directly"
    );
    let names: Vec<String> =
        a.s.circle()
            .unwrap()
            .members()
            .map(|m| m.name.clone())
            .collect();
    assert_eq!(names.len(), 3, "{names:?}");
    assert!(
        taken(&mut c, &mut a, T0 + 5),
        "A takes C's frame once the circle synced"
    );
    assert!(taken(&mut c, &mut b, T0 + 5), "and B, which linked it");
    assert!(a.s.profile_of(&c.key).is_some(), "and C's profile");
    // A removes C. B hears it before C does and refuses C's next frame; C, still unaware, sends one.
    assert!(a.s.unlink_device(&c.key, T0 + 6));
    assert!(!a.s.is_device(&c.key));
    settle(&mut [&mut a, &mut b], T0 + 7);
    assert!(
        !b.s.is_device(&c.key),
        "removed on B too, though B linked it"
    );
    assert!(c.s.is_device(&b.key), "C has not heard yet");
    let ev = b.s.take_events();
    assert!(
        ev.iter()
            .any(|e| matches!(e, SocialEvent::Unlinked { key } if *key == c.key)),
        "{ev:?}"
    );
    assert!(!taken(&mut c, &mut b, T0 + 8), "B refuses C's next frame");
    // C hears it: out of the circle, no links left.
    settle(&mut [&mut a, &mut b, &mut c], T0 + 9);
    assert!(c.s.circle().is_none() && c.s.device_keys().is_empty());
    assert!(
        b.s.is_device(&a.key) && a.s.is_device(&b.key),
        "A and B stay"
    );
}

#[test]
fn a_circle_from_a_computer_that_is_not_linked_is_dropped() {
    let hub = MemHub::new(4096);
    let (mut a, mut b, mut eve) = (machine(&hub, 1), machine(&hub, 2), machine(&hub, 9));
    assert!(a.s.admit_device(link(b.key, "Laptop", true), "Home", T0));
    let entries = a.s.circle().unwrap().entries().to_vec();
    let raw = serde_json::to_vec(&SocialFrame::Circle { entries }).unwrap();
    eve.t.send(&Route::Peer(b.key), raw).unwrap();
    b.s.pump(b.t.as_mut(), T0);
    assert!(
        b.s.circle().is_none(),
        "only a linked computer hands over a circle"
    );
    // Positive control: from A, once linked.
    assert!(b.s.link_device(link(a.key, "Home", false)));
    settle(&mut [&mut a, &mut b], T0 + 1);
    assert!(b.s.circle().is_some());
}

#[test]
fn a_computer_that_links_after_the_circle_went_out_still_gets_it() {
    let hub = MemHub::new(4096);
    let (mut a, mut b) = (machine(&hub, 1), machine(&hub, 2));
    settle(&mut [&mut a, &mut b], T0);
    // A says yes first and sends the circle at once; B hears the answer later and drops what came before its link.
    assert!(a.s.admit_device(link(b.key, "Laptop", true), "Home", T0));
    settle(&mut [&mut a, &mut b], T0 + 1);
    assert!(b.s.circle().is_none());
    assert!(b.s.link_device(link(a.key, "Home", false)));
    settle(&mut [&mut a, &mut b], T0 + 2);
    assert_eq!(
        b.s.circle().map(|c| c.id().to_string()),
        a.s.circle().map(|c| c.id().to_string()),
        "its first profile brings the circle back"
    );
}

#[test]
fn a_device_code_is_refused_at_ten_minutes_and_one_millisecond() {
    let mut book = CodeBook::new(id(1), "max", "Home");
    let (code, open) = book.create(CodeSpec::device("Home"), 0, T0).unwrap();
    let before = book.redeem(
        &open.id,
        id(2).key(),
        &RedeemStep::peek(&code),
        T0 + DEVICE_TTL_MS - 1,
    );
    assert!(matches!(before, RedeemReply::Offer { .. }), "{before:?}");
    let late = T0 + DEVICE_TTL_MS + 1;
    assert_eq!(
        book.redeem(&open.id, id(2).key(), &RedeemStep::peek(&code), late),
        RedeemReply::Refused {
            why: RedeemRefusal::Expired
        }
    );
}
