//! Owner decisions of Oct 23 2026 on getting into a chat, each rule with a case that trips it and one that passes:
//! (b) a friend or teammate invited by someone who may is in the moment they accept, with no second screening;
//! (c) anyone else comes in with an invitation (a link's secret here, a code in `friend_codes.rs`), auto-accept only
//!     if its maker said so, otherwise one approval;
//! (d) team admins and technical staff ask for access, and the chat owner accepts or declines with one click;
//! and nobody adds themselves to a chat.

use crate::common::{key, World, T0};
use seq_peer::id::Identity;
use seq_peer::member::MemberEvent;
use seq_peer::roster::{invite_hash, Change, Denied, MemberOp, Role};
use seq_peer::team::{TeamLog, TeamOp, TeamRole};
use seq_peer::wire::{HoldWhy, ReceiptState, Refusal};
use seq_peer::{ChatSpec, Consent, HostEvent, HostSession, Policy};

fn add_known(id: &str, seed: u8) -> MemberOp {
    MemberOp::AddKnown {
        id: id.into(),
        name: id.into(),
        key: key(seed),
        access: None,
    }
}

fn denied(d: Denied) -> ReceiptState {
    ReceiptState::Refused {
        refusal: Refusal::Denied { denied: d },
    }
}

#[test]
fn a_friend_invited_into_a_chat_is_in_the_moment_they_accept_and_not_before() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let changes = w.host.local_op(add_known("bo", 3), w.now).unwrap();
    assert_eq!(
        changes,
        [Change::InvitedPerson {
            id: "bo".into(),
            by: "alex".into()
        }]
    );
    let head = w.host.head();
    w.settle();
    assert!(
        w.host.roster().person("bo").is_none(),
        "not in before accepting"
    );
    assert_eq!(w.host.head(), head, "an invitation is not logged");
    assert!(w.peers[ana].s.roster().unwrap().person("bo").is_none());
    // Bo accepts: his machine connects. In at once, nobody screens him again.
    let bo = w.connect(3, "bo", "Bo", Policy::default());
    assert_eq!(w.host.roster().person("bo").unwrap().key, key(3));
    assert!(w.host.invitations().is_empty());
    assert!(w.peers[bo]
        .s
        .take_events()
        .iter()
        .any(|e| matches!(e, MemberEvent::Welcome { .. })));
    assert!(w.peers[bo].s.roster().unwrap().person("bo").is_some());
    assert!(
        w.peers[ana].s.roster().unwrap().person("bo").is_some(),
        "every copy replays the admission"
    );
    // Negative control: a stranger who connects the same way is held as a join request.
    w.connect(9, "eve", "Eve", Policy::default());
    assert!(w.host.roster().person("eve").is_none());
    assert!(w.host.join_requests().iter().any(|(k, _, _)| *k == key(9)));
}

#[test]
fn an_admins_invitation_is_logged_on_their_behalf_and_dies_with_their_role() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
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
    let s = w.peers[ana].s.send_op(add_known("bo", 3), w.now).unwrap();
    w.settle();
    assert_eq!(w.peers[ana].s.receipt(s), Some(&ReceiptState::Stored));
    assert_eq!(w.host.invitations()[0].by, "ana");
    w.host.take_events();
    w.connect(3, "bo", "Bo", Policy::default());
    assert!(w.host.roster().person("bo").is_some());
    assert!(w
        .host
        .take_events()
        .iter()
        .any(|e| matches!(e, HostEvent::Joined { id } if id == "bo")));
    // Ana invites Cy, then loses the admin role before Cy accepts: the invitation died with it.
    let s = w.peers[ana].s.send_op(add_known("cy", 4), w.now).unwrap();
    w.settle();
    assert_eq!(w.peers[ana].s.receipt(s), Some(&ReceiptState::Stored));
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
    w.connect(4, "cy", "Cy", Policy::default());
    assert!(w.host.roster().person("cy").is_none(), "held, not in");
    assert!(w.host.join_requests().iter().any(|(k, _, _)| *k == key(4)));
}

#[test]
fn a_member_cannot_invite_and_nobody_invites_or_admits_themselves() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let s = w.peers[ana].s.send_op(add_known("bo", 3), w.now).unwrap();
    w.settle();
    assert_eq!(w.peers[ana].s.receipt(s), Some(&denied(Denied::Forbidden)));
    assert!(w.host.invitations().is_empty());
    // An admin may invite others but not her own key.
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
    for op in [
        add_known("ana2", 2),
        MemberOp::Admit {
            id: "ana2".into(),
            name: "Ana".into(),
            key: key(2),
            access: None,
        },
    ] {
        let s = w.peers[ana].s.send_op(op.clone(), w.now).unwrap();
        w.settle();
        assert_eq!(
            w.peers[ana].s.receipt(s),
            Some(&denied(Denied::SelfAdd)),
            "{op:?}"
        );
    }
    // Positive control: the same admin invites Bo.
    let s = w.peers[ana].s.send_op(add_known("bo", 3), w.now).unwrap();
    w.settle();
    assert_eq!(w.peers[ana].s.receipt(s), Some(&ReceiptState::Stored));
}

#[test]
fn an_invite_link_waits_for_one_yes_unless_it_is_auto_accept() {
    let mut w = World::new(Policy::default());
    let invite = |w: &mut World, code: &str, auto_accept: bool| {
        w.host
            .local_op(
                MemberOp::Invite {
                    code_hash: invite_hash(code),
                    expires_at: w.now + 3_600_000,
                    auto_accept,
                },
                w.now,
            )
            .unwrap();
    };
    invite(&mut w, "asks", false);
    let bo = w.join(3, "bo", "Bo", Some("asks"), Policy::default());
    assert!(w.host.roster().person("bo").is_none(), "waits for a yes");
    assert!(w.host.take_events().iter().any(|e| matches!(
        e,
        HostEvent::JoinRequest { id, via_invite: true, .. } if id == "bo"
    )));
    assert_eq!(w.host.invited_joins(), [key(3)]);
    assert!(w.peers[bo].s.take_events().contains(&MemberEvent::Receipt {
        of: 0,
        state: ReceiptState::Held {
            why: HoldWhy::AwaitingAdmission
        }
    }));
    // The secret is spent on Bo: someone else with it is refused.
    let eve = w.join(9, "eve", "Eve", Some("asks"), Policy::default());
    assert!(w.peers[eve]
        .s
        .take_events()
        .contains(&MemberEvent::Receipt {
            of: 0,
            state: denied(Denied::InviteUsed)
        }));
    assert!(!w.host.join_requests().iter().any(|(k, _, _)| *k == key(9)));
    // One yes.
    w.host.admit(&key(3), w.now).unwrap();
    w.settle();
    assert!(w.host.roster().person("bo").is_some());
    assert!(w.host.invited_joins().is_empty());
    assert!(w.peers[bo].s.roster().unwrap().person("bo").is_some());
    // Positive control: an auto-accept invite lets Cy in at once.
    invite(&mut w, "auto", true);
    w.join(4, "cy", "Cy", Some("auto"), Policy::default());
    assert!(w.host.roster().person("cy").is_some());
    // A machine removed from the chat is never let in automatically, even with an auto-accept invite.
    w.host
        .local_op(
            MemberOp::Remove {
                member_id: "cy".into(),
            },
            w.now,
        )
        .unwrap();
    w.settle();
    invite(&mut w, "again", true);
    w.join(4, "cy", "Cy", Some("again"), Policy::default());
    assert!(w.host.roster().person("cy").is_none());
    assert!(w.host.join_requests().iter().any(|(k, _, _)| *k == key(4)));
}

/// Acme: alex (owner, 1), ana (admin, 2), tom (technical staff, 3), mia (member, 4), bo (member, 5),
/// sam (technical staff, 8), dan (member, 11).
fn acme() -> TeamLog {
    let alex = Identity::from_seed(&[1; 32]);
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
    for (pid, n, role) in [
        ("ana", 2, TeamRole::Admin),
        ("tom", 3, TeamRole::TechnicalStaff),
        ("mia", 4, TeamRole::Member),
        ("bo", 5, TeamRole::Member),
        ("sam", 8, TeamRole::TechnicalStaff),
        ("dan", 11, TeamRole::Member),
    ] {
        let code = format!("code-{pid}");
        let inv = TeamLog::request(
            &alex,
            "acme",
            TeamOp::Invite {
                code_hash: invite_hash(&code),
                expires_at: T0 + 3_600_000,
                role,
            },
            T0,
        );
        log.append(&alex, &inv, T0).unwrap();
        let me = Identity::from_seed(&[n; 32]);
        let enroll = TeamLog::enroll_request(
            &me,
            &Consent::acknowledge(&me, T0),
            "acme",
            pid,
            pid,
            &code,
            T0,
        )
        .unwrap();
        log.append(&alex, &enroll, T0).unwrap();
    }
    log
}

/// Mia's chat in Acme with Bo in it.
fn mias_chat() -> World {
    let log = acme();
    let mia = Identity::from_seed(&[4; 32]);
    let host = HostSession::open(
        mia.clone(),
        &Consent::acknowledge(&mia, T0),
        ChatSpec::new("m1", "Mia's", "mia", "mia").in_team(log.team()),
        Policy::default(),
        T0,
    )
    .unwrap();
    let mut w = World::with_host(host, 4096);
    w.host
        .local_op(
            MemberOp::Add {
                member_id: "bo".into(),
                access: None,
            },
            T0,
        )
        .unwrap();
    w.connect(5, "bo", "bo", Policy::default());
    assert!(w.host.roster().person("bo").is_some());
    w
}

#[test]
fn team_admins_and_staff_ask_for_access_and_the_owner_answers_with_one_click() {
    let mut w = mias_chat();
    let tom = w.connect(3, "tom", "tom", Policy::default());
    let s = w.peers[tom]
        .s
        .send_op(MemberOp::RequestAccess, w.now)
        .unwrap();
    w.settle();
    assert_eq!(
        w.peers[tom].s.receipt(s),
        Some(&ReceiptState::Held {
            why: HoldWhy::AwaitingAccess
        })
    );
    assert!(
        w.host.roster().person("tom").is_none(),
        "asking is not being in"
    );
    let req = w.host.access_requests()[0].clone();
    assert_eq!(
        (req.id.as_str(), req.team_role, req.key),
        ("tom", TeamRole::TechnicalStaff, key(3))
    );
    assert!(w.host.take_events().iter().any(|e| matches!(
        e,
        HostEvent::AccessRequested { id, team_role: TeamRole::TechnicalStaff, .. } if id == "tom"
    )));
    // Asking again is the same request, not a second one.
    let s2 = w.peers[tom]
        .s
        .send_op(MemberOp::RequestAccess, w.now)
        .unwrap();
    w.settle();
    assert_eq!(w.host.access_requests().len(), 1);
    // One click: accepted.
    w.host.resolve_request(req.request, true, w.now).unwrap();
    w.settle();
    assert!(w.host.roster().person("tom").is_some());
    assert_eq!(w.peers[tom].s.receipt(s2), Some(&ReceiptState::Stored));
    assert!(w.peers[tom].s.roster().unwrap().person("tom").is_some());
    assert!(w.peers[0].s.roster().unwrap().person("tom").is_some());
    // Sam (staff) asks and is declined: told so, and not in.
    let sam = w.connect(8, "sam", "sam", Policy::default());
    let s = w.peers[sam]
        .s
        .send_op(MemberOp::RequestAccess, w.now)
        .unwrap();
    w.settle();
    let r = w.host.access_requests()[0].request;
    w.host.resolve_request(r, false, w.now).unwrap();
    w.settle();
    assert_eq!(w.peers[sam].s.receipt(s), Some(&ReceiptState::Declined));
    assert!(w.host.roster().person("sam").is_none());
    assert!(w.host.access_requests().is_empty());
    // Ana (team admin) asks: the same flow, answered by the owner.
    let ana = w.connect(2, "ana", "ana", Policy::default());
    let s = w.peers[ana]
        .s
        .send_op(MemberOp::RequestAccess, w.now)
        .unwrap();
    w.settle();
    assert_eq!(
        w.peers[ana].s.receipt(s),
        Some(&ReceiptState::Held {
            why: HoldWhy::AwaitingAccess
        })
    );
    // A plain team member cannot ask, and someone already in has nothing to ask.
    let dan = w.connect(11, "dan", "dan", Policy::default());
    let s = w.peers[dan]
        .s
        .send_op(MemberOp::RequestAccess, w.now)
        .unwrap();
    w.settle();
    assert_eq!(w.peers[dan].s.receipt(s), Some(&denied(Denied::Forbidden)));
    let s = w.peers[0]
        .s
        .send_op(MemberOp::RequestAccess, w.now)
        .unwrap();
    w.settle();
    assert_eq!(
        w.peers[0].s.receipt(s),
        Some(&denied(Denied::AlreadyMember))
    );
}

#[test]
fn nobody_adds_themselves_to_a_team_chat_but_staff_invite_others_who_are_in_on_accepting() {
    let mut w = mias_chat();
    let sam = w.connect(8, "sam", "sam", Policy::default());
    let s = w.peers[sam]
        .s
        .send_op(
            MemberOp::Add {
                member_id: "sam".into(),
                access: None,
            },
            w.now,
        )
        .unwrap();
    w.settle();
    assert_eq!(w.peers[sam].s.receipt(s), Some(&denied(Denied::SelfAdd)));
    assert!(w.host.roster().person("sam").is_none());
    assert!(w.host.invitations().is_empty());
    // Positive control: Sam (staff, outside the chat) invites Dan; Dan is in when he accepts, logged on Sam's behalf
    // and replayed by every member.
    let s = w.peers[sam]
        .s
        .send_op(
            MemberOp::Add {
                member_id: "dan".into(),
                access: None,
            },
            w.now,
        )
        .unwrap();
    w.settle();
    assert_eq!(w.peers[sam].s.receipt(s), Some(&ReceiptState::Stored));
    assert!(w.host.roster().person("dan").is_none());
    w.connect(11, "dan", "dan", Policy::default());
    assert_eq!(w.host.roster().person("dan").unwrap().key, key(11));
    let bo = w.peers[0].s.roster().unwrap();
    assert_eq!(bo.person("dan").map(|p| p.key), Some(key(11)));
    assert_eq!(bo.epoch, w.host.roster().epoch);
}

#[test]
fn a_join_let_in_by_an_auto_accept_invite_is_no_longer_marked_invited() {
    let mut w = World::new(Policy::default());
    let invite = |w: &mut World, code: &str, auto_accept: bool| {
        w.host
            .local_op(
                MemberOp::Invite {
                    code_hash: invite_hash(code),
                    expires_at: w.now + 3_600_000,
                    auto_accept,
                },
                w.now,
            )
            .unwrap();
    };
    invite(&mut w, "asks", false);
    w.join(3, "bo", "Bo", Some("asks"), Policy::default());
    assert_eq!(w.host.invited_joins(), [key(3)]);
    invite(&mut w, "auto", true);
    w.join(3, "bo", "Bo", Some("auto"), Policy::default());
    assert!(w.host.roster().person_by_key(&key(3)).is_some());
    assert!(w.host.join_requests().is_empty());
    assert!(w.host.invited_joins().is_empty());
}

#[test]
fn a_restored_invite_mark_without_its_join_request_is_dropped() {
    let mut w = World::new(Policy::default());
    w.restart_host(|saved| {
        saved["via_invite"] = serde_json::json!([key(3)]);
    });
    assert!(w.host.join_requests().is_empty());
    assert!(w.host.invited_joins().is_empty());
}
