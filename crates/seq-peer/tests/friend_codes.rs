//! Codes end to end, without a network: the code book on the maker's machine, the chat's host and the team's chain.
//! A code only ever gets an answer; what lets anyone in is the maker's admission, checked again by the host or the
//! team's chain. Every rule has a case that trips it and one that passes.

use crate::common::{key, World, T0};
use seq_peer::code::{Code, CodeKind};
use seq_peer::codes::{
    joiner_card, open_maker, CodeBook, CodeEvent, CodeSpec, RedeemRefusal, RedeemReply, RedeemStep,
    Target,
};
use seq_peer::id::Identity;
use seq_peer::roster::{invite_hash, Denied, MemberOp, Role};
use seq_peer::team::{TeamError, TeamLog, TeamOp, TeamRole};
use seq_peer::{Consent, Policy};

fn id(n: u8) -> Identity {
    Identity::from_seed(&[n; 32])
}

fn into_c1(w: &World) -> Target {
    Target::Chat {
        chat_id: "c1".into(),
        title: "Editor".into(),
        host: w.host.key(),
        host_addr: None,
    }
}

fn join(code: &Code, who: u8, name: &str, now: i64) -> RedeemStep {
    RedeemStep::join(
        code,
        joiner_card(&id(who), code, &name.to_lowercase(), name, None, None, now),
    )
}

/// The maker's app acts on an admission into a chat it hosts: a roster entry signed by the maker.
fn admit(w: &mut World, a: &seq_peer::codes::Admission) -> Result<(), Denied> {
    w.host
        .local_op(
            MemberOp::Admit {
                id: a.person_id.clone(),
                name: a.name.clone(),
                key: a.key,
                access: None,
            },
            w.now,
        )
        .map(|_| ())
}

#[test]
fn an_invitation_code_brings_a_stranger_in_only_after_one_yes() {
    let mut w = World::new(Policy::default());
    let mut book = CodeBook::new(id(1), "alex", "Alex");
    let (code, open) = book
        .create(CodeSpec::invitation(into_c1(&w)), 0, w.now)
        .unwrap();
    // The link and the code are the same invite.
    assert_eq!(Code::parse(&code.link()).unwrap(), code);
    assert_eq!(code.kind(), CodeKind::Invitation);
    // Bo sees what he is joining before he says who he is.
    let offer = book.redeem(&open.id, key(3), &RedeemStep::peek(&code), w.now);
    let RedeemReply::Offer { maker, target, .. } = offer else {
        panic!("{offer:?}")
    };
    assert_eq!(target, Some(into_c1(&w)));
    assert_eq!(open_maker(&code, &maker).unwrap().0, w.host.key());
    let r = book.redeem(&open.id, key(3), &join(&code, 3, "Bo", w.now), w.now);
    assert!(matches!(r, RedeemReply::Pending { .. }), "{r:?}");
    // Before the yes, Bo's machine connecting to the host gets him nowhere.
    let bo = w.connect(3, "bo", "Bo", Policy::default());
    assert!(w.host.roster().person("bo").is_none());
    // The yes: the maker's app admits him, and he is welcomed on the connection he already has.
    let request = book.pending()[0].id.clone();
    let a = book.approve(&request, w.now).unwrap();
    admit(&mut w, &a).unwrap();
    w.settle();
    assert_eq!(w.host.roster().person("bo").unwrap().key, key(3));
    assert!(w.peers[bo].s.roster().unwrap().person("bo").is_some());
    assert!(matches!(
        book.redeem(&open.id, key(3), &join(&code, 3, "Bo", w.now), w.now),
        RedeemReply::Accepted { .. }
    ));
}

#[test]
fn an_auto_accept_code_admits_the_first_redeemer_and_refuses_the_next() {
    let mut w = World::new(Policy::default());
    let mut book = CodeBook::new(id(1), "alex", "Alex");
    let (code, open) = book
        .create(
            CodeSpec::invitation(into_c1(&w)).auto_accept(true),
            0,
            w.now,
        )
        .unwrap();
    let r = book.redeem(&open.id, key(3), &join(&code, 3, "Bo", w.now), w.now);
    assert!(matches!(r, RedeemReply::Accepted { .. }), "{r:?}");
    let ev = book.take_events();
    let Some(CodeEvent::Admitted { admission }) = ev.first() else {
        panic!("{ev:?}")
    };
    admit(&mut w, admission).unwrap();
    w.connect(3, "bo", "Bo", Policy::default());
    assert!(w.host.roster().person("bo").is_some());
    assert_eq!(
        book.redeem(&open.id, key(4), &join(&code, 4, "Cy", w.now), w.now),
        RedeemReply::Refused {
            why: RedeemRefusal::Used
        }
    );
    assert!(book.take_events().is_empty());
}

#[test]
fn a_team_code_enrolls_a_machine_only_after_the_yes() {
    let alex = id(1);
    let mut log = TeamLog::create(
        &alex,
        &Consent::acknowledge(&alex, T0),
        "acme",
        "Acme",
        "alex",
        "Alex",
        T0,
    )
    .unwrap();
    let mut book = CodeBook::new(alex.clone(), "alex", "Alex");
    let target = Target::Team {
        team_id: "acme".into(),
        name: "Acme".into(),
        role: TeamRole::Member,
    };
    let (code, open) = book.create(CodeSpec::invitation(target), 0, T0).unwrap();
    let bo = id(5);
    // Bo learns the team from the offer, then signs his own enrollment with the code's team secret.
    let RedeemReply::Offer {
        target: Some(Target::Team { team_id, .. }),
        ..
    } = book.redeem(&open.id, bo.key(), &RedeemStep::peek(&code), T0)
    else {
        panic!("an offer for a team")
    };
    let enroll = TeamLog::enroll_request(
        &bo,
        &Consent::acknowledge(&bo, T0),
        &team_id,
        "bo",
        "Bo",
        &code.team_secret(),
        T0,
    )
    .unwrap();
    // Nobody adds themselves: the chain has no invite for this code until the maker says yes.
    assert_eq!(
        log.clone().append(&alex, &enroll, T0).err(),
        Some(TeamError::Denied(Denied::BadInvite))
    );
    let card = joiner_card(&bo, &code, "bo", "Bo", None, Some(enroll.clone()), T0);
    let r = book.redeem(&open.id, bo.key(), &RedeemStep::join(&code, card), T0);
    assert!(matches!(r, RedeemReply::Pending { .. }), "{r:?}");
    let request = book.pending()[0].id.clone();
    let a = book.approve(&request, T0 + 1).unwrap();
    let secret = a.team_secret.clone().expect("a team code's secret");
    let inv = TeamLog::request(
        &alex,
        "acme",
        TeamOp::Invite {
            code_hash: invite_hash(&secret),
            expires_at: T0 + 600_000,
            role: TeamRole::Member,
        },
        T0 + 1,
    );
    log.append(&alex, &inv, T0 + 1).unwrap();
    log.append(&alex, a.enroll.as_ref().unwrap(), T0 + 1)
        .unwrap();
    assert_eq!(log.team().role_of(&bo.key()), Some(TeamRole::Member));
    // A card without the enrollment, or with someone else's, is refused for a team code.
    let (code2, open2) = book
        .create(
            CodeSpec::invitation(Target::Team {
                team_id: "acme".into(),
                name: "Acme".into(),
                role: TeamRole::Member,
            }),
            0,
            T0,
        )
        .unwrap();
    let bare = joiner_card(&id(6), &code2, "cy", "Cy", None, None, T0);
    assert_eq!(
        book.redeem(&open2.id, id(6).key(), &RedeemStep::join(&code2, bare), T0),
        RedeemReply::Refused {
            why: RedeemRefusal::Malformed
        }
    );
    let stolen = joiner_card(&id(6), &code2, "bo", "Bo", None, Some(enroll), T0);
    assert_eq!(
        book.redeem(
            &open2.id,
            id(6).key(),
            &RedeemStep::join(&code2, stolen),
            T0
        ),
        RedeemReply::Refused {
            why: RedeemRefusal::Malformed
        }
    );
}

#[test]
fn a_code_made_by_an_admin_who_lost_the_role_brings_nobody_in() {
    let mut w = World::new(Policy::default());
    w.add(2, "ana", "Ana");
    w.host
        .local_op(
            MemberOp::SetRole {
                member_id: "ana".into(),
                role: Role::Admin,
            },
            w.now,
        )
        .unwrap();
    w.settle();
    let mut anas = CodeBook::new(id(2), "ana", "Ana");
    let (code, open) = anas
        .create(
            CodeSpec::invitation(into_c1(&w)).auto_accept(true),
            0,
            w.now,
        )
        .unwrap();
    w.host
        .local_op(
            MemberOp::SetRole {
                member_id: "ana".into(),
                role: Role::Member,
            },
            w.now,
        )
        .unwrap();
    w.settle();
    // Her book does not know yet, so it answers; the host does not take her admission.
    let r = anas.redeem(&open.id, key(3), &join(&code, 3, "Bo", w.now), w.now);
    assert!(matches!(r, RedeemReply::Accepted { .. }));
    let Some(CodeEvent::Admitted { admission: a }) = anas.take_events().pop() else {
        panic!()
    };
    let ana = 0;
    let s = w.peers[ana]
        .s
        .send_op(
            MemberOp::Admit {
                id: a.person_id.clone(),
                name: a.name.clone(),
                key: a.key,
                access: None,
            },
            w.now,
        )
        .unwrap();
    w.settle();
    assert_eq!(
        w.peers[ana].s.receipt(s),
        Some(&seq_peer::ReceiptState::Refused {
            refusal: seq_peer::Refusal::Denied {
                denied: Denied::Forbidden
            }
        })
    );
    assert!(w.host.roster().person("bo").is_none());
    // Once her app learns, it closes every code into the chat.
    let (_, _) = anas
        .create(CodeSpec::invitation(into_c1(&w)), 0, w.now)
        .unwrap();
    assert_eq!(anas.revoke_into("c1"), 1);
}

#[test]
fn a_removed_member_redeeming_a_fresh_auto_accept_code_waits_for_a_yes() {
    let mut w = World::new(Policy::default());
    w.add(3, "bo", "Bo");
    w.host
        .local_op(
            MemberOp::Remove {
                member_id: "bo".into(),
            },
            w.now,
        )
        .unwrap();
    w.settle();
    let mut book = CodeBook::new(id(1), "alex", "Alex");
    // The app tells the book whom it removed.
    for k in w.host.roster().removed.clone() {
        book.note_removed(k);
    }
    let (code, open) = book
        .create(
            CodeSpec::invitation(into_c1(&w)).auto_accept(true),
            0,
            w.now,
        )
        .unwrap();
    let r = book.redeem(&open.id, key(3), &join(&code, 3, "Bo", w.now), w.now);
    assert!(matches!(r, RedeemReply::Pending { .. }), "{r:?}");
    assert!(book.pending()[0].was_removed);
    assert!(book
        .take_events()
        .iter()
        .all(|e| !matches!(e, CodeEvent::Admitted { .. })));
    // And the host on its own keeps him out: a removed key that just connects is refused.
    let bo2 = w.connect(3, "bo", "Bo", Policy::default());
    assert!(w.host.roster().person("bo").is_none());
    assert!(w.peers[bo2].s.ended().is_some());
}
