//! Your own computers as teammates (docs/PEER-CHATS-PLAN.md 17d, slice 2): a device code made on the always-on computer,
//! redeemed by the laptop, approved with one click, then a `DeviceLink` on both machines that lets profile frames flow, and
//! an unlink on either side that removes it on both. Two machines on the in-memory network, every frame sealed.
use seq_peer::code::CodeKind;
use seq_peer::codes::{
    joiner_card, open_maker, pair_number, CodeBook, CodeBookError, CodeEvent, CodeSpec,
    RedeemRefusal, RedeemReply, RedeemStep, Target, DEVICE_TTL_MS,
};
use seq_peer::id::Identity;
use seq_peer::social::{
    unlink_frame, DeviceKind, DeviceLink, DevicePlace, Profile, Social, SocialEvent, SocialFrame,
    Status, REMOTE_TTL_MS,
};
use seq_peer::team::Signed;
use seq_peer::transport::{MemHub, PeerAddr, Transport};
use seq_peer::Sealed;
use sequence_core::approval::Mode;

const T0: i64 = 1_792_600_000_000;

fn id(n: u8) -> Identity {
    Identity::from_seed(&[n; 32])
}

struct Machine {
    s: Social,
    t: Box<dyn Transport>,
    id: Identity,
}

fn machine(hub: &MemHub, n: u8, name: &str) -> Machine {
    let i = id(n);
    Machine {
        s: Social::new(i.clone(), Profile::new(name, T0), None).unwrap(),
        t: Box::new(Sealed::new(hub.connect(i.key()), i.clone())),
        id: i,
    }
}

fn settle(ms: &mut [&mut Machine], now: i64) {
    for _ in 0..200 {
        let mut moved = 0;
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

fn join(code: &seq_peer::code::Code, who: u8, name: &str, now: i64) -> RedeemStep {
    RedeemStep::join(
        code,
        joiner_card(&id(who), code, "ana", name, None, None, now),
    )
}

/// Home (1) makes the code, the laptop (2) redeems it, home says yes: the admission names the laptop, the laptop learns it
/// is in, and both sides link the other. Returns the two machines, linked.
fn pair(hub: &MemHub) -> (Machine, Machine) {
    let mut home = machine(hub, 1, "Ana");
    let mut laptop = machine(hub, 2, "Ana");
    let mut book = CodeBook::new(id(1), "ana", "Ana's home PC");
    let (code, open) = book
        .create(CodeSpec::device("Ana's home PC"), 0, T0)
        .unwrap();
    let r = book.redeem(
        &open.id,
        id(2).key(),
        &join(&code, 2, "Ana's laptop", T0),
        T0,
    );
    let RedeemReply::Pending { request, .. } = r else {
        panic!("{r:?}")
    };
    let a = book.approve(&request, T0).unwrap();
    assert!(matches!(a.target, Some(Target::Device { .. })));
    assert_eq!(a.key, laptop.id.key());
    let r = book.redeem(&open.id, id(2).key(), &RedeemStep::peek(&code), T0);
    assert!(matches!(r, RedeemReply::Accepted { .. }), "{r:?}");
    assert!(home.s.link_device(DeviceLink {
        key: a.key,
        name: a.name.clone(),
        since: T0,
        host: true,
        kind: DeviceKind::Computer,
        expires_at: None,
    }));
    assert!(laptop.s.link_device(DeviceLink {
        key: home.id.key(),
        name: "Ana's home PC".into(),
        since: T0,
        host: false,
        kind: DeviceKind::Computer,
        expires_at: None,
    }));
    settle(&mut [&mut home, &mut laptop], T0 + 1);
    (home, laptop)
}

/// Home (1) makes a remote code, the phone page (2) redeems it, home says yes: a link with `kind: remote` and no
/// circle (544, docs/design/device-to-device.md "A remote is not a member"). The page links the PC as a computer.
fn pair_remote(hub: &MemHub) -> (Machine, Machine) {
    let mut home = machine(hub, 1, "Ana");
    let mut phone = machine(hub, 2, "Ana");
    let mut book = CodeBook::new(id(1), "ana", "Ana's home PC");
    let (code, open) = book
        .create(CodeSpec::remote("Ana's home PC"), 0, T0)
        .unwrap();
    let want = Some(Target::Device {
        name: "Ana's home PC".into(),
        kind: DeviceKind::Remote,
    });
    // The offer (what the page peeked), the pending request and the admission all carry the kind, so the yes shows it.
    let RedeemReply::Offer { target, .. } =
        book.redeem(&open.id, id(2).key(), &RedeemStep::peek(&code), T0)
    else {
        panic!("not an offer")
    };
    assert_eq!(target, want);
    let r = book.redeem(
        &open.id,
        id(2).key(),
        &join(&code, 2, "Ana's phone", T0),
        T0,
    );
    let RedeemReply::Pending { request, .. } = r else {
        panic!("{r:?}")
    };
    assert_eq!(book.pending()[0].target, want);
    let a = book.approve(&request, T0).unwrap();
    assert_eq!(a.target, want);
    assert!(home.s.admit_device(
        DeviceLink {
            key: a.key,
            name: a.name.clone(),
            since: T0,
            host: true,
            kind: DeviceKind::Remote,
            expires_at: None,
        },
        "Home",
        T0
    ));
    assert!(phone.s.link_device(DeviceLink {
        key: home.id.key(),
        name: "Ana's home PC".into(),
        since: T0,
        host: false,
        kind: DeviceKind::Computer,
        expires_at: None,
    }));
    settle(&mut [&mut home, &mut phone], T0 + 1);
    (home, phone)
}

/// Home and the laptop linked as the app links them: home's yes admits the laptop into its circle (founded on that
/// yes) and the laptop joins it, so each is in the other's circle.
fn pair_circle(hub: &MemHub) -> (Machine, Machine) {
    let mut home = machine(hub, 1, "Ana");
    let mut laptop = machine(hub, 2, "Ana");
    let link = |key, name: &str, host| DeviceLink {
        key,
        name: name.into(),
        since: T0,
        host,
        kind: DeviceKind::Computer,
        expires_at: None,
    };
    assert!(home
        .s
        .admit_device(link(laptop.id.key(), "Ana's laptop", true), "Home", T0));
    assert!(laptop
        .s
        .link_device(link(home.id.key(), "Ana's home PC", false)));
    settle(&mut [&mut home, &mut laptop], T0 + 1);
    assert!(
        laptop
            .s
            .circle()
            .is_some_and(|c| c.is_member(&home.id.key())),
        "the laptop joined home's circle"
    );
    (home, laptop)
}

fn remote_link(key: seq_peer::id::KeyId, name: &str, host: bool) -> DeviceLink {
    DeviceLink {
        key,
        name: name.into(),
        since: T0,
        host,
        kind: DeviceKind::Remote,
        expires_at: None,
    }
}

#[test]
fn a_device_code_is_an_invitation_that_lives_ten_minutes_and_always_waits_for_a_yes() {
    let mut book = CodeBook::new(id(1), "ana", "Ana's home PC");
    // Asking for auto-accept or a day changes nothing for a device code.
    let spec = CodeSpec::device("Ana's home PC")
        .auto_accept(true)
        .ttl(24 * 3600 * 1000);
    let (code, open) = book.create(spec, 0, T0).unwrap();
    assert_eq!(code.kind(), CodeKind::Invitation);
    assert!(!open.auto_accept);
    assert_eq!(open.expires_at, T0 + DEVICE_TTL_MS);
    assert_eq!(DEVICE_TTL_MS, 10 * 60 * 1000);
    // Peek shows the home computer's card and the same pairing number both screens draw.
    let offer = book.redeem(&open.id, id(2).key(), &RedeemStep::peek(&code), T0);
    let RedeemReply::Offer {
        maker,
        target,
        auto_accept,
        ..
    } = offer
    else {
        panic!("{offer:?}")
    };
    assert!(!auto_accept);
    assert_eq!(
        target,
        Some(Target::Device {
            name: "Ana's home PC".into(),
            kind: DeviceKind::Computer
        })
    );
    let (home_key, _) = open_maker(&code, &maker).unwrap();
    assert_eq!(home_key, id(1).key());
    assert_eq!(
        pair_number(&home_key, &id(2).key()),
        pair_number(&id(2).key(), &home_key)
    );
    assert_ne!(
        pair_number(&home_key, &id(2).key()),
        pair_number(&home_key, &id(3).key())
    );
    // Join waits for the click, never an admission on its own.
    let r = book.redeem(
        &open.id,
        id(2).key(),
        &join(&code, 2, "Ana's laptop", T0),
        T0,
    );
    assert!(matches!(r, RedeemReply::Pending { .. }), "{r:?}");
    let ev = book.take_events();
    assert!(
        matches!(ev.as_slice(), [CodeEvent::Requested { .. }]),
        "{ev:?}"
    );
    // A device code needs a name it can show.
    assert_eq!(
        book.create(CodeSpec::device("  "), 0, T0).unwrap_err(),
        CodeBookError::BadTarget
    );
}

#[test]
fn a_device_code_expires_after_ten_minutes() {
    let mut book = CodeBook::new(id(1), "ana", "Ana's home PC");
    let (code, open) = book.create(CodeSpec::device("Home"), 0, T0).unwrap();
    let late = T0 + DEVICE_TTL_MS;
    assert_eq!(
        book.redeem(&open.id, id(2).key(), &join(&code, 2, "Laptop", late), late),
        RedeemReply::Refused {
            why: RedeemRefusal::Expired
        }
    );
    let just = T0 + DEVICE_TTL_MS - 1;
    let (code2, open2) = book.create(CodeSpec::device("Home"), 0, T0).unwrap();
    assert!(matches!(
        book.redeem(
            &open2.id,
            id(2).key(),
            &join(&code2, 2, "Laptop", just),
            just
        ),
        RedeemReply::Pending { .. }
    ));
}

#[test]
fn a_device_code_is_single_use_and_a_card_is_not_replayed_at_another_code() {
    let mut book = CodeBook::new(id(1), "ana", "Ana's home PC");
    let (code, open) = book.create(CodeSpec::device("Home"), 0, T0).unwrap();
    let first = join(&code, 2, "Laptop", T0);
    assert!(matches!(
        book.redeem(&open.id, id(2).key(), &first, T0),
        RedeemReply::Pending { .. }
    ));
    // Another machine with the same code: used.
    assert_eq!(
        book.redeem(&open.id, id(3).key(), &join(&code, 3, "Thief", T0), T0),
        RedeemReply::Refused {
            why: RedeemRefusal::Used
        }
    );
    let request = book.pending()[0].id.clone();
    book.approve(&request, T0).unwrap();
    assert_eq!(
        book.redeem(&open.id, id(3).key(), &join(&code, 3, "Thief", T0), T0),
        RedeemReply::Refused {
            why: RedeemRefusal::Used
        }
    );
    // The laptop's signed card for the first code, presented at a second code (its token stolen): refused.
    let (code2, open2) = book.create(CodeSpec::device("Home"), 0, T0).unwrap();
    let RedeemStep::Join { card, .. } = first else {
        unreachable!()
    };
    let replay = RedeemStep::join(&code2, card);
    assert_eq!(
        book.redeem(&open2.id, id(2).key(), &replay, T0),
        RedeemReply::Refused {
            why: RedeemRefusal::Malformed
        }
    );
    // A machine removed before is shown as such and still only waits.
    book.note_removed(id(4).key());
    let (code3, open3) = book.create(CodeSpec::device("Home"), 0, T0).unwrap();
    assert!(matches!(
        book.redeem(&open3.id, id(4).key(), &join(&code3, 4, "Old", T0), T0),
        RedeemReply::Pending { .. }
    ));
    assert!(book
        .pending()
        .iter()
        .any(|r| r.key == id(4).key() && r.was_removed));
}

#[test]
fn linked_computers_see_each_others_profile_and_an_unlink_on_either_removes_it_on_both() {
    let hub = MemHub::new(4096);
    let (mut home, mut laptop) = pair(&hub);
    assert!(
        laptop.s.profile_of(&home.id.key()).is_some(),
        "the link lets the profile flow"
    );
    assert!(home.s.profile_of(&laptop.id.key()).is_some());
    assert!(home.s.devices()[0].host && !laptop.s.devices()[0].host);
    // The laptop removes it: gone here at once, and on the home computer when the signed unlink arrives.
    assert!(laptop.s.unlink_device(&home.id.key(), T0 + 5));
    assert!(laptop.s.devices().is_empty());
    assert!(laptop.s.profile_of(&home.id.key()).is_none());
    settle(&mut [&mut home, &mut laptop], T0 + 6);
    assert!(home.s.devices().is_empty(), "removed on both");
    assert!(home.s.profile_of(&laptop.id.key()).is_none());
    let ev = home.s.take_events();
    assert!(
        ev.iter()
            .any(|e| matches!(e, SocialEvent::Unlinked { key } if *key == laptop.id.key())),
        "{ev:?}"
    );
    // And from the home side.
    let hub2 = MemHub::new(4096);
    let (mut home, mut laptop) = pair(&hub2);
    assert!(home.s.unlink_device(&laptop.id.key(), T0 + 5));
    settle(&mut [&mut home, &mut laptop], T0 + 6);
    assert!(laptop.s.devices().is_empty());
    assert!(
        !home.s.unlink_device(&laptop.id.key(), T0 + 7),
        "nothing left to remove"
    );
}

#[test]
fn an_unlink_is_signed_for_one_machine_and_an_old_one_replayed_after_a_new_link_does_nothing() {
    let hub = MemHub::new(4096);
    let (mut home, laptop) = pair(&hub);
    let (hk, lk) = (home.id.key(), laptop.id.key());
    let drops = |s: &mut Social| {
        s.take_events()
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    SocialEvent::Dropped {
                        why: "unlink does not verify",
                        ..
                    }
                )
            })
            .count()
    };
    let _ = home.s.take_events();
    // Signed by another key than the one the connection proved, or for another machine: dropped, the link stays.
    home.s
        .handle(lk, &unlink_frame(&id(9), &hk, T0 + 5), T0 + 5);
    home.s
        .handle(lk, &unlink_frame(&id(2), &id(7).key(), T0 + 5), T0 + 5);
    assert_eq!(drops(&mut home.s), 2);
    assert_eq!(home.s.devices().len(), 1);
    // An unlink dated before the link (one recorded from an earlier link, replayed): dropped.
    home.s
        .handle(lk, &unlink_frame(&id(2), &hk, T0 - 1), T0 + 5);
    assert_eq!(drops(&mut home.s), 1);
    assert_eq!(home.s.devices().len(), 1, "the newer link stays");
    // The real one, from the laptop's own key: gone.
    home.s
        .handle(lk, &unlink_frame(&id(2), &hk, T0 + 5), T0 + 5);
    assert!(home.s.devices().is_empty());
    // Its own machine cannot be linked, nor a nameless one.
    assert!(!home.s.link_device(DeviceLink {
        key: hk,
        name: "Me".into(),
        since: T0,
        host: true,
        kind: DeviceKind::Computer,
        expires_at: None,
    }));
    assert!(!home.s.link_device(DeviceLink {
        key: id(8).key(),
        name: " ".into(),
        since: T0,
        host: true,
        kind: DeviceKind::Computer,
        expires_at: None,
    }));
}

/// Slice 3: only a linked computer may say which mode it asks for or answer an approval; a friend's same frame is dropped,
/// and the sender refuses to queue one for a computer that is not linked.
#[test]
fn only_a_linked_computer_asks_with_a_mode_or_answers_an_approval() {
    use seq_peer::social::{Friend, SocialFrame};
    use seq_peer::transport::Route;
    use sequence_core::approval::Mode;
    let hub = MemHub::new(4096);
    let (mut home, mut laptop) = pair(&hub);
    let mut friend = machine(&hub, 3, "Bo");
    let f = |m: &Machine, name: &str| Friend {
        key: m.id.key(),
        person_id: name.to_lowercase(),
        name: name.into(),
        since: T0,
        addr: None,
    };
    let (fh, ff) = (f(&home, "Ana"), f(&friend, "Bo"));
    home.s.add_friend(ff);
    friend.s.add_friend(fh);
    settle(&mut [&mut home, &mut laptop, &mut friend], T0 + 2);
    home.s.take_events();
    assert!(laptop.s.device_ask(home.id.key(), "ab12-3", Mode::Auto));
    assert!(laptop
        .s
        .device_answer(home.id.key(), "dev-1", "ab12-3-claude", "ap1", true));
    assert!(!friend
        .s
        .device_answer(home.id.key(), "dev-1", "ab12-3-claude", "ap1", true));
    assert!(
        !laptop
            .s
            .device_answer(home.id.key(), "dev 1", "r", "ap1", true),
        "a bad id is not sent"
    );
    // The friend's frame, sent raw: dropped.
    let raw = serde_json::to_vec(&SocialFrame::DeviceAnswer {
        chat_id: "dev-1".into(),
        run: "ab12-3-claude".into(),
        id: "ap1".into(),
        allow: true,
    })
    .unwrap();
    friend.t.send(&Route::Peer(home.id.key()), raw).unwrap();
    settle(&mut [&mut home, &mut laptop, &mut friend], T0 + 3);
    let ev = home.s.take_events();
    assert!(ev.iter().any(|e| matches!(e, SocialEvent::DeviceAsk { key, mode: Mode::Auto, .. } if *key == laptop.id.key())), "{ev:?}");
    let answers: Vec<_> = ev
        .iter()
        .filter(|e| matches!(e, SocialEvent::DeviceAnswer { .. }))
        .collect();
    assert_eq!(answers.len(), 1, "{ev:?}");
    assert!(matches!(answers[0], SocialEvent::DeviceAnswer { key, .. } if *key == laptop.id.key()));
    assert!(ev.iter().any(|e| matches!(e, SocialEvent::Dropped { from, why: "not a linked computer" } if *from == friend.id.key())), "{ev:?}");
    // The unlink waits for the laptop while it is offline: its key is still parting.
    assert!(home.s.unlink_device(&laptop.id.key(), T0 + 4));
    assert_eq!(home.s.parting_keys(), vec![laptop.id.key()]);
    settle(&mut [&mut home, &mut laptop], T0 + 5);
    assert!(
        home.s.parting_keys().is_empty(),
        "sent once the laptop is online"
    );
}

/// A linked computer tells the other its work folder, now and when it changes; a friend's same frame is
/// dropped and names nothing.
#[test]
fn only_a_linked_computer_tells_its_work_folder() {
    use seq_peer::social::{Friend, SocialFrame};
    use seq_peer::transport::Route;
    let hub = MemHub::new(4096);
    let (mut home, mut laptop) = pair(&hub);
    home.s.set_work_folder(Some("/Users/devuser/work".into()));
    settle(&mut [&mut home, &mut laptop], T0 + 2);
    assert_eq!(
        laptop.s.work_folder_of(&home.id.key()),
        Some("/Users/devuser/work")
    );
    home.s.set_work_folder(Some("D:\\dev\\site".into()));
    settle(&mut [&mut home, &mut laptop], T0 + 3);
    assert_eq!(
        laptop.s.work_folder_of(&home.id.key()),
        Some("D:\\dev\\site")
    );

    let mut friend = machine(&hub, 3, "Bo");
    let f = |m: &Machine, name: &str| Friend {
        key: m.id.key(),
        person_id: name.to_lowercase(),
        name: name.into(),
        since: T0,
        addr: None,
    };
    let (fl, ff) = (f(&laptop, "Ana"), f(&friend, "Bo"));
    laptop.s.add_friend(ff);
    friend.s.add_friend(fl);
    settle(&mut [&mut home, &mut laptop, &mut friend], T0 + 4);
    laptop.s.take_events();
    let raw = serde_json::to_vec(&SocialFrame::DeviceFolder {
        folder: Some("/etc".into()),
        form: Some("server".into()),
        name: Some("Not yours".into()),
    })
    .unwrap();
    friend.t.send(&Route::Peer(laptop.id.key()), raw).unwrap();
    settle(&mut [&mut home, &mut laptop, &mut friend], T0 + 5);
    assert_eq!(laptop.s.work_folder_of(&friend.id.key()), None);
    assert_eq!(laptop.s.form_of(&friend.id.key()), None, "nor its form");
    assert_eq!(
        laptop.s.told_name_of(&friend.id.key()),
        None,
        "nor its name"
    );
    let ev = laptop.s.take_events();
    assert!(ev.iter().any(|e| matches!(e, SocialEvent::Dropped { from, why: "not a linked computer" } if *from == friend.id.key())), "{ev:?}");
}

/// A computer's name can be changed. A computer renamed here tells its linked
/// computers the new name, now and again whenever it changes; the other side shows it over the name it linked under.
/// A name that is not one plain line is not taken.
#[test]
fn a_renamed_computer_tells_its_linked_computers_its_new_name() {
    let hub = MemHub::new(4096);
    let (mut home, mut laptop) = pair(&hub);
    let hk = home.id.key();
    assert_eq!(
        laptop.s.device_name(&hk),
        "Ana's home PC",
        "control: the name it linked under"
    );
    assert_eq!(laptop.s.told_name_of(&hk), None);
    home.s.set_device_name(Some("Studio PC"));
    settle(&mut [&mut home, &mut laptop], T0 + 2);
    assert_eq!(laptop.s.told_name_of(&hk), Some("Studio PC"));
    assert_eq!(laptop.s.device_name(&hk), "Studio PC");
    home.s.set_device_name(Some("Tower"));
    settle(&mut [&mut home, &mut laptop], T0 + 3);
    assert_eq!(laptop.s.device_name(&hk), "Tower", "again on each change");
    home.s.set_device_name(Some("two\nlines"));
    settle(&mut [&mut home, &mut laptop], T0 + 4);
    assert_eq!(
        laptop.s.device_name(&hk),
        "Tower",
        "a name on two lines is never sent"
    );
    let kept = laptop.s.told_names();
    let mut again = machine(&hub, 9, "Ana");
    again.s.link_device(DeviceLink {
        key: hk,
        name: "Ana's home PC".into(),
        since: T0,
        host: false,
        kind: DeviceKind::Computer,
        expires_at: None,
    });
    again.s.restore_names(kept);
    assert_eq!(again.s.device_name(&hk), "Tower", "kept across a restart");
}

/// 544 (docs/design/device-to-device.md, "A remote is not a member"): a remote link signs no circle entry, holds a
/// 30-day expiry from the yes, and is sent nothing but the link's chat frames (the sync channel never opens to it).
#[test]
fn a_remote_signs_no_circle_entry_and_is_sent_nothing_but_chat_frames() {
    let hub = MemHub::new(4096);
    let (mut home, mut phone) = pair_remote(&hub);
    let rk = phone.id.key();
    let link = home
        .s
        .devices()
        .iter()
        .find(|d| d.key == rk)
        .unwrap()
        .clone();
    assert_eq!(link.kind, DeviceKind::Remote);
    assert_eq!(link.expires_at, Some(T0 + REMOTE_TTL_MS));
    assert_eq!(REMOTE_TTL_MS, 30 * 24 * 3600 * 1000);
    assert!(home.s.is_remote(&rk) && !home.s.may_see(&rk));
    assert!(
        home.s.circle().is_none(),
        "admitting a remote signs no circle entry"
    );
    // Nothing social reached the page; the page's own profile frame is refused too.
    assert!(phone.s.profile_of(&home.id.key()).is_none());
    assert!(home.s.profile_of(&rk).is_none());
    // A computer linking after founds the circle without the remote, and the entries never reach it.
    let mut laptop = machine(&hub, 3, "Ana");
    let lk = laptop.id.key();
    assert!(home.s.admit_device(
        DeviceLink {
            key: lk,
            name: "Ana's laptop".into(),
            since: T0 + 2,
            host: true,
            kind: DeviceKind::Computer,
            expires_at: None,
        },
        "Home",
        T0 + 2
    ));
    assert!(laptop.s.link_device(DeviceLink {
        key: home.id.key(),
        name: "Ana's home PC".into(),
        since: T0 + 2,
        host: false,
        kind: DeviceKind::Computer,
        expires_at: None,
    }));
    settle(&mut [&mut home, &mut phone, &mut laptop], T0 + 3);
    let c = home.s.circle().unwrap().clone();
    assert!(c.is_member(&lk) && c.is_member(&home.id.key()) && !c.is_member(&rk));
    assert!(
        phone.s.circle().is_none(),
        "the circle's entries never reach a remote"
    );
    assert!(
        laptop
            .s
            .circle()
            .is_some_and(|c| c.is_member(&home.id.key())),
        "a computer does join it"
    );
    // Presence from the other computers is not for the page either.
    home.s
        .set_presence(Status::Busy, Some("rendering"), T0 + 4)
        .unwrap();
    settle(&mut [&mut home, &mut phone, &mut laptop], T0 + 5);
    assert!(phone.s.presence_of(&home.id.key()).is_none());
    assert!(laptop.s.presence_of(&home.id.key()).is_some());
    // The remote stays a link for its own chat, but no computer addresses a device frame to it.
    assert!(home.s.device_keys().contains(&rk));
    assert!(!home.s.device_ask(rk, "m-1", Mode::Ask));
    assert!(!home.s.device_answer(rk, "dev-1", "r-1", "ap1", true));
    assert!(laptop.s.device_ask(home.id.key(), "m-2", Mode::Ask));
}

/// A remote may send only a prompt (DeviceAsk) and an answer (DeviceAnswer); every other frame kind is dropped with
/// a notice. (Answering only a run it started is checked where the runs live: `on_device_answer` in seq-shell.)
#[test]
fn a_remote_may_only_prompt_and_answer_everything_else_is_dropped() {
    let hub = MemHub::new(4096);
    let (mut home, mut phone) = pair_remote(&hub);
    let rk = phone.id.key();
    home.s.take_events();
    let sign = Signed::make(&phone.id, b"seq-peer/v1/test\n", "{}".into());
    let refused = [
        // Any circle entry, any memory sync frame (the entries are the sync channel), a team chain, team chats,
        // a profile, presence, a picture and its ask, an invitation, an address.
        SocialFrame::Circle {
            entries: vec![sign.clone()],
        },
        SocialFrame::Team {
            entries: vec![sign.clone()],
        },
        SocialFrame::TeamChats {
            team_id: "t".into(),
            chats: vec![],
        },
        SocialFrame::TeamHeld {
            team_id: "t".into(),
            len: 1,
            of: None,
        },
        SocialFrame::Profile {
            profile: Profile::new("Phone", T0).sign(&phone.id),
        },
        SocialFrame::Presence {
            presence: sign.clone(),
        },
        SocialFrame::Picture {
            hash: "x".into(),
            content_type: "image/png".into(),
            data: "eA==".into(),
        },
        SocialFrame::PictureWant { hash: "x".into() },
        SocialFrame::Invitation {
            invitation: sign.clone(),
        },
        SocialFrame::Address {
            addr: PeerAddr {
                relay: Some("https://r.example".into()),
                direct: vec![],
            },
        },
    ];
    for f in refused {
        home.s.handle(rk, &serde_json::to_vec(&f).unwrap(), T0 + 2);
    }
    let ev = home.s.take_events();
    assert_eq!(ev.len(), 10, "{ev:?}");
    assert!(
        ev.iter().all(|e| matches!(
            e,
            SocialEvent::Dropped {
                why: "a remote may only prompt and answer",
                ..
            }
        )),
        "{ev:?}"
    );
    assert!(home.s.is_remote(&rk), "the link itself stays");
    // Its prompt and its answer do pass; its own unlink ends the link.
    assert!(phone.s.device_ask(home.id.key(), "m-7", Mode::Ask));
    assert!(phone
        .s
        .device_answer(home.id.key(), "dev-7", "m-7-claude", "ap1", true));
    settle(&mut [&mut home, &mut phone], T0 + 3);
    let ev = home.s.take_events();
    assert!(
        ev.iter()
            .any(|e| matches!(e, SocialEvent::DeviceAsk { key, .. } if *key == rk)),
        "{ev:?}"
    );
    assert!(
        ev.iter()
            .any(|e| matches!(e, SocialEvent::DeviceAnswer { key, .. } if *key == rk)),
        "{ev:?}"
    );
    home.s
        .handle(rk, &unlink_frame(&phone.id, &home.id.key(), T0 + 4), T0 + 4);
    assert!(home.s.devices().is_empty());
}

/// After `expires_at` (30 days from the yes) the remote is closed; a frame from it is dropped with "pair again".
#[test]
fn an_expired_remote_is_closed_and_its_frames_get_pair_again() {
    let hub = MemHub::new(4096);
    let (mut home, _phone) = pair_remote(&hub);
    let rk = _phone.id.key();
    home.s.take_events();
    let ask = serde_json::to_vec(&SocialFrame::DeviceAsk {
        message_id: "m-9".into(),
        mode: Mode::Ask,
        model: None,
        effort: None,
        place: Default::default(),
    })
    .unwrap();
    // The day before: still a link and its prompt passes. The day of: closed, the frame gets a notice only.
    home.s.handle(rk, &ask, T0 + REMOTE_TTL_MS - 1);
    assert!(home.s.is_remote(&rk));
    assert!(home
        .s
        .take_events()
        .iter()
        .any(|e| matches!(e, SocialEvent::DeviceAsk { .. })));
    home.s.handle(rk, &ask, T0 + REMOTE_TTL_MS);
    let ev = home.s.take_events();
    assert!(
        ev.iter().any(|e| matches!(
            e,
            SocialEvent::Dropped {
                why: "pair again",
                ..
            }
        )),
        "{ev:?}"
    );
    assert!(
        ev.iter()
            .any(|e| matches!(e, SocialEvent::Unlinked { key } if *key == rk)),
        "{ev:?}"
    );
    assert!(!home.s.is_remote(&rk) && !home.s.device_keys().contains(&rk));
    // A remote that went quiet is closed when its day comes, without a frame: the pump sweeps it.
    let mut s = Social::new(id(5), Profile::new("Home", T0), None).unwrap();
    assert!(s.link_device(DeviceLink {
        expires_at: Some(T0 + 1000),
        ..remote_link(rk, "Phone", true)
    }));
    let mut t = Sealed::new(hub.connect(id(5).key()), id(5));
    s.pump(&mut t, T0 + 1000);
    let ev = s.take_events();
    assert!(
        ev.iter()
            .any(|e| matches!(e, SocialEvent::Unlinked { key } if *key == rk)),
        "{ev:?}"
    );
    assert!(s.devices().is_empty());
}

/// A link stored before kinds reads as a computer, and a device target with no kind too.
#[test]
fn a_stored_link_with_no_kind_reads_as_a_computer() {
    let d = DeviceLink {
        key: id(2).key(),
        name: "Laptop".into(),
        since: 7,
        host: true,
        kind: DeviceKind::Computer,
        expires_at: None,
    };
    let mut v = serde_json::to_value(&d).unwrap();
    let obj = v.as_object_mut().unwrap();
    obj.remove("kind");
    obj.remove("expires_at");
    let old: DeviceLink = serde_json::from_value(v).unwrap();
    assert_eq!(old, d);
    let t: Target = serde_json::from_value(serde_json::json!({
        "into": "device",
        "name": "Home"
    }))
    .unwrap();
    assert_eq!(
        t,
        Target::Device {
            name: "Home".into(),
            kind: DeviceKind::Computer
        }
    );
    // A remote's stored link keeps its expiry.
    let r = DeviceLink {
        expires_at: Some(T0 + 10),
        ..remote_link(id(4).key(), "Phone", true)
    };
    let r2: DeviceLink = serde_json::from_value(serde_json::to_value(&r).unwrap()).unwrap();
    assert_eq!(r2, r);
}

/// A device ask frame as an older computer sends it (the app sends none now: its place and pick ride in the prompt's
/// signed envelope), raw over the sealed session, so the receiver's checks are what is tested.
fn raw_ask(
    m: &mut Machine,
    to: seq_peer::id::KeyId,
    id: &str,
    model: Option<&str>,
    effort: Option<&str>,
    place: &DevicePlace,
) -> bool {
    let raw = serde_json::to_vec(&SocialFrame::DeviceAsk {
        message_id: id.into(),
        mode: Mode::Auto,
        model: model.map(String::from),
        effort: effort.map(String::from),
        place: place.clone(),
    })
    .unwrap();
    m.t.send(&seq_peer::transport::Route::Peer(to), raw).is_ok()
}

/// A linked computer's ask carries the model and effort its person picked; a name that is not a
/// short id travels as none, and an older computer's frame with neither still reads.
#[test]
fn a_device_ask_carries_the_picked_model_and_effort() {
    let hub = MemHub::new(4096);
    let (mut home, mut laptop) = pair(&hub);
    settle(&mut [&mut home, &mut laptop], T0 + 2);
    home.s.take_events();
    let none = DevicePlace::default();
    let to = home.id.key();
    assert!(raw_ask(
        &mut laptop,
        to,
        "ab12-4",
        Some("gpt-5.5"),
        Some("high"),
        &none
    ));
    assert!(raw_ask(
        &mut laptop,
        to,
        "ab12-5",
        Some("rm -rf /"),
        None,
        &none
    ));
    settle(&mut [&mut home, &mut laptop], T0 + 3);
    let ev = home.s.take_events();
    let pick = |want: &str| {
        ev.iter().find_map(|e| match e {
            SocialEvent::DeviceAsk {
                message_id,
                model,
                effort,
                ..
            } if message_id == want => Some((model.clone(), effort.clone())),
            _ => None,
        })
    };
    assert_eq!(
        pick("ab12-4"),
        Some((Some("gpt-5.5".into()), Some("high".into()))),
        "{ev:?}"
    );
    assert_eq!(pick("ab12-5"), Some((None, None)), "{ev:?}");
    let old: SocialFrame =
        serde_json::from_str(r#"{"kind":"device_ask","message_id":"m-1","mode":"ask"}"#).unwrap();
    assert!(matches!(
        old,
        SocialFrame::DeviceAsk {
            model: None,
            effort: None,
            ..
        }
    ));
}

/// A computer of the circle names where its ask runs there: the thread it came from (its portable id and title) and the
/// folder picked there. A thread id that is not an id, a title of more than one line and a folder with a newline travel
/// as none; an ask with no place sends none, and an older computer's frame with none still reads.
#[test]
fn a_device_ask_carries_its_thread_and_the_folder_picked_there() {
    let hub = MemHub::new(4096);
    let (mut home, mut laptop) = pair_circle(&hub);
    settle(&mut [&mut home, &mut laptop], T0 + 2);
    home.s.take_events();
    let place = DevicePlace {
        thread: Some("ab12-t1".into()),
        title: Some("Fix the site".into()),
        folder: Some("/home/me/site".into()),
        repo: None,
    };
    let bad = DevicePlace {
        thread: Some("not an id!".into()),
        title: Some("two\nlines".into()),
        folder: Some("/home/me\n/site".into()),
        repo: None,
    };
    let ask =
        |m: &mut Machine, to, id: &str, place: &DevicePlace| raw_ask(m, to, id, None, None, place);
    let to = home.id.key();
    assert!(ask(&mut laptop, to, "ab12-6", &place));
    assert!(ask(&mut laptop, to, "ab12-7", &bad));
    assert!(laptop.s.device_ask(to, "ab12-8", Mode::Auto));
    settle(&mut [&mut home, &mut laptop], T0 + 3);
    let ev = home.s.take_events();
    let got = |want: &str| {
        ev.iter().find_map(|e| match e {
            SocialEvent::DeviceAsk {
                message_id, place, ..
            } if message_id == want => Some(place.clone()),
            _ => None,
        })
    };
    assert_eq!(got("ab12-6"), Some(place), "{ev:?}");
    assert_eq!(got("ab12-7"), Some(DevicePlace::default()), "{ev:?}");
    assert_eq!(got("ab12-8"), Some(DevicePlace::default()), "{ev:?}");
    let plain = serde_json::to_string(&SocialFrame::DeviceAsk {
        message_id: "m-2".into(),
        mode: Mode::Ask,
        model: None,
        effort: None,
        place: DevicePlace::default(),
    })
    .unwrap();
    assert!(!plain.contains("place"), "no place, no field: {plain}");
    let old: SocialFrame =
        serde_json::from_str(r#"{"kind":"device_ask","message_id":"m-1","mode":"ask"}"#).unwrap();
    assert!(matches!(old, SocialFrame::DeviceAsk { place, .. } if place.is_none()));
}

/// A remote link (the phone page) is never a computer of the circle: its ask still runs, in the link's own thread and
/// work folder, but the thread and folder it names are dropped here. A circle computer's ask is placed (above).
#[test]
fn a_remote_links_ask_is_never_placed() {
    let hub = MemHub::new(4096);
    let (mut home, mut phone) = pair_remote(&hub);
    home.s.take_events();
    let place = DevicePlace {
        thread: Some("ab12-t1".into()),
        title: Some("Fix the site".into()),
        folder: Some("/home/me/site".into()),
        repo: None,
    };
    // The page links home as a computer, so it can send a place: home decides what it honours.
    assert!(raw_ask(
        &mut phone,
        home.id.key(),
        "ab12-9",
        None,
        None,
        &place
    ));
    settle(&mut [&mut home, &mut phone], T0 + 2);
    let ev = home.s.take_events();
    let got = ev.iter().find_map(|e| match e {
        SocialEvent::DeviceAsk {
            message_id, place, ..
        } if message_id == "ab12-9" => Some(place.clone()),
        _ => None,
    });
    assert_eq!(got, Some(DevicePlace::default()), "{ev:?}");
}
