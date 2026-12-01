//! Team workspace roles (owner decision 5) and one authorization per machine (decision 7): the team matrix cell by
//! cell, every team cell through the real team state machine, the team matrix combined with the chat matrix cell by
//! cell, and every team power in someone else's chat through a real host session on simulated machines.
use crate::common::{key, World, T0};
use seq_peer::id::Identity;
use seq_peer::roster::{invite_hash, permitted, Access, Action, Denied, MemberOp, Role};
use seq_peer::team::{
    chat_permitted, team_permitted, TeamAction, TeamDefaults, TeamError, TeamLog, TeamOp, TeamRole,
};
use seq_peer::wire::{ReceiptState, Refusal};
use seq_peer::{ChatSpec, Consent, HostSession, OpenError, Policy};
use sequence_core::group::{AgentOrigin, ChatMember};
use std::collections::HashSet;

fn id(n: u8) -> Identity {
    Identity::from_seed(&[n; 32])
}

/// The team "acme": owner alex (1), admin ana (2), technical staff tom (3), member mia (4), member bo (5), member
/// cy (6), admin adam (7), staff sam (8), member max (9), member eve (10), member dan (11). Built once (signing is
/// slow in debug builds) and cloned.
fn acme() -> TeamLog {
    static ACME: std::sync::OnceLock<TeamLog> = std::sync::OnceLock::new();
    ACME.get_or_init(build_acme).clone()
}

fn build_acme() -> TeamLog {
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
    let people = [
        ("ana", 2, TeamRole::Admin),
        ("tom", 3, TeamRole::TechnicalStaff),
        ("mia", 4, TeamRole::Member),
        ("bo", 5, TeamRole::Member),
        ("cy", 6, TeamRole::Member),
        ("adam", 7, TeamRole::Admin),
        ("sam", 8, TeamRole::TechnicalStaff),
        ("max", 9, TeamRole::Member),
        ("eve", 10, TeamRole::Member),
        ("dan", 11, TeamRole::Member),
    ];
    for (pid, n, role) in people {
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
        let me = id(n);
        let req = TeamLog::enroll_request(
            &me,
            &Consent::acknowledge(&me, T0),
            "acme",
            pid,
            pid,
            &code,
            T0,
        )
        .unwrap();
        log.append(&alex, &req, T0).unwrap();
    }
    log
}

/// The person of each role who acts in the walks.
fn actor(r: TeamRole) -> (&'static str, u8) {
    match r {
        TeamRole::Owner => ("alex", 1),
        TeamRole::Admin => ("ana", 2),
        TeamRole::TechnicalStaff => ("tom", 3),
        TeamRole::Member => ("dan", 11),
    }
}

/// A target of each role that is never one of the actors.
fn target(r: TeamRole) -> &'static str {
    match r {
        TeamRole::Owner => "alex",
        TeamRole::Admin => "adam",
        TeamRole::TechnicalStaff => "sam",
        TeamRole::Member => "max",
    }
}

/// The team matrix, written out by hand from the owner's words.
fn expected(actor: TeamRole, a: TeamAction) -> Result<(), Denied> {
    use TeamAction::*;
    use TeamRole::*;
    let f = Err(Denied::Forbidden);
    match (a, actor) {
        (Invite(Owner), _) => Err(Denied::BadRequest),
        (Remove(Owner) | SetRole(Owner), _) => Err(Denied::OwnerIsPermanent),
        (Leave, Owner) => Err(Denied::OwnerIsPermanent),
        (Leave | CreateChat, _) => Ok(()),
        // Admins manage members, an admin may remove (or demote) another admin.
        (Invite(_) | Remove(_) | SetRole(_), Owner | Admin) => Ok(()),
        (Invite(_) | Remove(_) | SetRole(_), _) => f,
        (Rename | SetDefaults, Owner | Admin) => Ok(()),
        (Rename | SetDefaults, _) => f,
        (Transfer | Delete, Owner) => Ok(()),
        (Transfer | Delete, _) => f,
        (AddToOthersChat | SeeAllChats, Owner | Admin | TechnicalStaff) => Ok(()),
        (AddToOthersChat | SeeAllChats, Member) => f,
        (RemoveFromOthersChat | ManageOthersChat, Owner | Admin) => Ok(()),
        (RemoveFromOthersChat | ManageOthersChat, _) => f,
    }
}

#[test]
fn the_team_matrix_matches_the_rules_cell_by_cell() {
    let actions = TeamAction::all();
    let unique: HashSet<_> = actions.iter().collect();
    assert_eq!(unique.len(), actions.len(), "each action is listed once");
    assert_eq!(actions.len(), 22);
    let mut cells = 0;
    for r in TeamRole::ALL {
        for a in &actions {
            assert_eq!(team_permitted(r, *a), expected(r, *a), "{r:?} {a:?}");
            cells += 1;
        }
        // Both answers occur for every role.
        assert!(actions.iter().any(|a| team_permitted(r, *a).is_ok()));
        assert!(actions.iter().any(|a| team_permitted(r, *a).is_err()));
    }
    assert_eq!(cells, 88);
    // The ladder: each role can do strictly more than the one below it.
    let count = |r: TeamRole| {
        actions
            .iter()
            .filter(|a| team_permitted(r, **a).is_ok())
            .count()
    };
    assert!(count(TeamRole::Owner) > count(TeamRole::Admin));
    assert!(count(TeamRole::Admin) > count(TeamRole::TechnicalStaff));
    assert!(count(TeamRole::TechnicalStaff) > count(TeamRole::Member));
}

/// The request for a team action, by the actor of `who`, against a target that is never the actor.
fn op_for(a: TeamAction, i: usize) -> Option<TeamOp> {
    Some(match a {
        TeamAction::Invite(role) => TeamOp::Invite {
            code_hash: invite_hash(&format!("walk-{i}")),
            expires_at: T0 + 10_000,
            role,
        },
        TeamAction::Remove(r) => TeamOp::Remove {
            member_id: target(r).into(),
        },
        TeamAction::SetRole(r) => TeamOp::SetRole {
            member_id: target(r).into(),
            role: if r == TeamRole::Member {
                TeamRole::Admin
            } else {
                TeamRole::Member
            },
        },
        TeamAction::Leave => TeamOp::Leave,
        TeamAction::Transfer => TeamOp::Transfer { to: "max".into() },
        TeamAction::Rename => TeamOp::Rename {
            name: "Acme 2".into(),
        },
        TeamAction::SetDefaults => TeamOp::SetDefaults {
            defaults: TeamDefaults { history: false },
        },
        TeamAction::Delete => TeamOp::Delete,
        // Chat actions: walked through a real host session below.
        _ => return None,
    })
}

#[test]
fn every_team_cell_goes_through_the_real_team_state_machine() {
    let base = acme();
    let mut walked = 0;
    for r in TeamRole::ALL {
        for (i, a) in TeamAction::all().into_iter().enumerate() {
            let Some(op) = op_for(a, i) else {
                continue;
            };
            let (_, seed) = actor(r);
            let mut log = base.clone();
            let req = TeamLog::request(&id(seed), "acme", op.clone(), T0 + 1);
            let got = log.append(&id(1), &req, T0 + 1).map(|_| ());
            let want = team_permitted(r, a).map_err(TeamError::Denied);
            assert_eq!(got, want, "{r:?} {a:?} {op:?}");
            // A replica that replays the chain agrees, step for step.
            let copy = TeamLog::from_entries(log.entries()).unwrap();
            assert_eq!(copy.team(), log.team(), "{r:?} {a:?}");
            walked += 1;
        }
    }
    assert_eq!(walked, 4 * 17);
}

#[test]
fn enrollment_invites_are_single_use_expire_and_die_with_their_makers_authority() {
    let mut log = acme();
    let alex = id(1);
    let inv = |by: u8, code: &str, exp: i64, role| {
        TeamLog::request(
            &id(by),
            "acme",
            TeamOp::Invite {
                code_hash: invite_hash(code),
                expires_at: exp,
                role,
            },
            T0,
        )
    };
    let enroll = |n: u8, pid: &str, code: &str| {
        TeamLog::enroll_request(
            &id(n),
            &Consent::acknowledge(&id(n), T0),
            "acme",
            pid,
            pid,
            code,
            T0,
        )
        .unwrap()
    };
    // A member cannot invite; an admin can, up to admin.
    assert_eq!(
        log.append(&alex, &inv(4, "m", T0 + 10, TeamRole::Member), T0)
            .err(),
        Some(TeamError::Denied(Denied::Forbidden))
    );
    log.append(&alex, &inv(2, "by-ana", T0 + 100, TeamRole::Admin), T0)
        .unwrap();
    log.append(&alex, &inv(1, "late", T0 + 5, TeamRole::Member), T0)
        .unwrap();
    assert_eq!(
        log.append(&alex, &enroll(20, "zoe", "nope"), T0).err(),
        Some(TeamError::Denied(Denied::BadInvite))
    );
    assert_eq!(
        log.append(&alex, &enroll(20, "zoe", "late"), T0 + 5).err(),
        Some(TeamError::Denied(Denied::InviteExpired))
    );
    // Ana's invite dies when she is no longer an admin, and works again when she is.
    let demote = TeamLog::request(
        &alex,
        "acme",
        TeamOp::SetRole {
            member_id: "ana".into(),
            role: TeamRole::Member,
        },
        T0,
    );
    log.append(&alex, &demote, T0).unwrap();
    assert_eq!(
        log.append(&alex, &enroll(20, "zoe", "by-ana"), T0).err(),
        Some(TeamError::Denied(Denied::BadInvite))
    );
    let promote = TeamLog::request(
        &alex,
        "acme",
        TeamOp::SetRole {
            member_id: "ana".into(),
            role: TeamRole::Admin,
        },
        T0,
    );
    log.append(&alex, &promote, T0).unwrap();
    log.append(&alex, &enroll(20, "zoe", "by-ana"), T0).unwrap();
    assert_eq!(log.team().role_of(&key(20)), Some(TeamRole::Admin));
    assert_eq!(
        log.append(&alex, &enroll(21, "zed", "by-ana"), T0).err(),
        Some(TeamError::Denied(Denied::InviteUsed))
    );
    // The same machine cannot enroll twice, even with a fresh invite.
    log.append(&alex, &inv(1, "again", T0 + 100, TeamRole::Member), T0)
        .unwrap();
    assert_eq!(
        log.append(&alex, &enroll(20, "zoe2", "again"), T0).err(),
        Some(TeamError::Denied(Denied::AlreadyMember))
    );
    // Every replica rebuilds the same team from the chain.
    assert_eq!(
        TeamLog::from_entries(log.entries()).unwrap().team(),
        log.team()
    );
}

// The chat matrix with team roles on top.

fn expected_in_chat(chat: Option<Role>, team: Option<TeamRole>, a: Action) -> Result<(), Denied> {
    use Action::*;
    if matches!(a, RemovePerson(Role::Owner) | SetRole(Role::Owner)) {
        return Err(Denied::OwnerIsPermanent);
    }
    let by_chat = chat.map_or(Err(Denied::NotAMember), |r| permitted(r, a));
    if by_chat.is_ok() || by_chat == Err(Denied::OwnerIsPermanent) {
        return by_chat;
    }
    let by_team = matches!(
        (team, a),
        (
            Some(TeamRole::Owner | TeamRole::Admin | TeamRole::TechnicalStaff),
            Admit
        ) | (
            Some(TeamRole::Owner | TeamRole::Admin),
            RemovePerson(_) | RemoveOthersAgent | SetAccess
        )
    );
    if by_team {
        Ok(())
    } else {
        by_chat
    }
}

#[test]
fn the_chat_matrix_with_team_roles_on_top_matches_cell_by_cell() {
    let chats = [
        None,
        Some(Role::Owner),
        Some(Role::Admin),
        Some(Role::Member),
    ];
    let teams = [
        None,
        Some(TeamRole::Owner),
        Some(TeamRole::Admin),
        Some(TeamRole::TechnicalStaff),
        Some(TeamRole::Member),
    ];
    let mut cells = 0;
    let mut by_team_only = 0;
    for c in chats {
        for t in teams {
            for a in Action::all() {
                let got = chat_permitted(c, t, a);
                assert_eq!(got, expected_in_chat(c, t, a), "{c:?} {t:?} {a:?}");
                if got.is_ok() && c.is_none_or(|r| permitted(r, a).is_err()) {
                    by_team_only += 1;
                }
                cells += 1;
            }
        }
    }
    // 18 actions since wave 18 (owner decision Oct 23 2026: `SetMode`, which no team role gives in someone else's chat).
    assert_eq!(cells, 4 * 5 * 18);
    assert!(
        by_team_only > 0,
        "some cells are allowed only by a team role"
    );
    // What no team role ever gives in someone else's chat: deleting it, transferring it, renaming it, appointing
    // its admins, removing its owner, or deciding a person's permission mode there (wave 18).
    for t in TeamRole::ALL {
        for a in [
            Action::Delete,
            Action::Transfer,
            Action::Rename,
            Action::SetRole(Role::Member),
            Action::RemovePerson(Role::Owner),
            Action::SetMode,
        ] {
            assert!(
                chat_permitted(Some(Role::Member), Some(t), a).is_err(),
                "{t:?} {a:?}"
            );
            assert!(chat_permitted(None, Some(t), a).is_err(), "{t:?} {a:?}");
        }
    }
}

/// Mia's chat in the team (mia is a team member: she fully controls her own chat). In it: mia (owner), bo (member),
/// cy (chat admin) and bo's agent bo-bot. `actor` is in the chat as a member when `inside`.
fn mias_chat(actor_seed: u8, actor_id: &str, inside: bool) -> (World, usize) {
    let log = acme();
    let mia = id(4);
    let host = HostSession::open(
        mia.clone(),
        &Consent::acknowledge(&mia, T0),
        ChatSpec::new("m1", "Mia's", "mia", "mia").in_team(log.team()),
        Policy::default(),
        T0,
    )
    .unwrap();
    let mut w = World::with_host(host, 4096);
    for pid in ["bo", "cy"] {
        w.host
            .local_op(
                MemberOp::Add {
                    member_id: pid.into(),
                    access: None,
                },
                T0,
            )
            .unwrap();
    }
    // An `Add` is an invitation (owner decision Oct 23 2026): bo and cy are in the moment they accept, which is
    // their machine connecting. Cy becomes an admin once she is in.
    let bo = w.connect(5, "bo", "bo", Policy::default());
    w.connect(6, "cy", "cy", Policy::default());
    w.host
        .local_op(
            MemberOp::SetRole {
                member_id: "cy".into(),
                role: Role::Admin,
            },
            T0,
        )
        .unwrap();
    w.settle();
    w.peers[bo]
        .s
        .send_op(
            MemberOp::AddAgent {
                member: ChatMember::agent(
                    "bo-bot",
                    "bo-bot",
                    "codex",
                    AgentOrigin::LocalOf { owner: "bo".into() },
                ),
                attribution: None,
            },
            T0,
        )
        .unwrap();
    w.settle();
    if inside {
        w.host
            .local_op(
                MemberOp::Add {
                    member_id: actor_id.into(),
                    access: None,
                },
                T0,
            )
            .unwrap();
    }
    let a = w.connect(actor_seed, actor_id, actor_id, Policy::default());
    (w, a)
}

#[test]
fn every_team_power_in_someone_elses_chat_goes_through_a_real_host() {
    struct Case {
        name: &'static str,
        op: MemberOp,
        action: Action,
        done: fn(&World) -> bool,
    }
    let cases = [
        // Owner decision Oct 23 2026: an `Add` is an invitation; eve is in the moment she accepts (her machine
        // connects, tested in `invitations.rs`). This case said "eve is in the roster" right after the Add; the
        // contract changed, so it now checks the invitation the host keeps for her.
        Case {
            name: "add eve",
            op: MemberOp::Add {
                member_id: "eve".into(),
                access: None,
            },
            action: Action::Admit,
            done: |w| {
                w.host
                    .invitations()
                    .iter()
                    .any(|v| v.id == "eve" && v.key == key(10))
            },
        },
        Case {
            name: "remove bo (member)",
            op: MemberOp::Remove {
                member_id: "bo".into(),
            },
            action: Action::RemovePerson(Role::Member),
            done: |w| w.host.roster().person("bo").is_none(),
        },
        Case {
            name: "remove cy (chat admin)",
            op: MemberOp::Remove {
                member_id: "cy".into(),
            },
            action: Action::RemovePerson(Role::Admin),
            done: |w| w.host.roster().person("cy").is_none(),
        },
        Case {
            name: "remove bo's agent",
            op: MemberOp::Remove {
                member_id: "bo-bot".into(),
            },
            action: Action::RemoveOthersAgent,
            done: |w| w.host.roster().agent("bo-bot").is_none(),
        },
        Case {
            name: "history off for bo",
            op: MemberOp::SetAccess {
                member_id: "bo".into(),
                access: Access {
                    history: false,
                    mode: None,
                },
            },
            action: Action::SetAccess,
            done: |w| {
                w.host
                    .roster()
                    .person("bo")
                    .is_some_and(|p| !p.access.history)
            },
        },
        // Owner decision Oct 23 2026 (wave 18): a person's permission mode is the chat owner's alone, so no team role
        // decides one in someone else's chat, neither for someone in it nor for someone it adds.
        Case {
            name: "skip for bo",
            op: MemberOp::SetAccess {
                member_id: "bo".into(),
                access: Access {
                    history: true,
                    mode: Some(sequence_core::approval::Mode::Skip),
                },
            },
            action: Action::SetMode,
            done: |w| {
                w.host
                    .roster()
                    .person("bo")
                    .is_some_and(|p| p.access.mode.is_some())
            },
        },
        Case {
            name: "add eve on skip",
            op: MemberOp::Add {
                member_id: "eve".into(),
                access: Some(Access {
                    history: true,
                    mode: Some(sequence_core::approval::Mode::Skip),
                }),
            },
            action: Action::SetMode,
            done: |w| w.host.invitations().iter().any(|v| v.id == "eve"),
        },
        Case {
            name: "remove mia (chat owner)",
            op: MemberOp::Remove {
                member_id: "mia".into(),
            },
            action: Action::RemovePerson(Role::Owner),
            done: |w| w.host.roster().person("mia").is_none(),
        },
    ];
    let mut allowed = 0;
    let mut refused = 0;
    for r in TeamRole::ALL {
        let (actor_id, seed) = actor(r);
        for inside in [false, true] {
            for c in &cases {
                let (mut w, a) = mias_chat(seed, actor_id, inside);
                let chat_role = inside.then_some(Role::Member);
                // The hand-written matrix, not the code under test, says what should happen.
                let want = expected_in_chat(chat_role, Some(r), c.action).is_ok();
                let epoch = w.host.roster().epoch;
                let seq = w.peers[a].s.send_op(c.op.clone(), w.now).unwrap();
                w.settle();
                let what = format!("{r:?} inside={inside} {}", c.name);
                if want {
                    assert_eq!(
                        w.peers[a].s.receipt(seq),
                        Some(&ReceiptState::Stored),
                        "{what}"
                    );
                    assert!((c.done)(&w), "{what}");
                    // Every member's copy replays the host's entry to the same roster.
                    for p in &w.peers {
                        if let Some(copy) = p.s.roster() {
                            if copy.person_by_key(&key(p.seed)).is_some() {
                                assert_eq!(copy.epoch, w.host.roster().epoch, "{what}");
                                assert_eq!(copy.people, w.host.roster().people, "{what}");
                            }
                        }
                    }
                    allowed += 1;
                } else {
                    assert_ne!(
                        w.peers[a].s.receipt(seq),
                        Some(&ReceiptState::Stored),
                        "{what}"
                    );
                    assert!(!(c.done)(&w), "{what}");
                    assert_eq!(w.host.roster().epoch, epoch, "{what}: nothing changed");
                    refused += 1;
                }
            }
        }
    }
    assert_eq!(allowed + refused, 4 * 2 * cases.len());
    assert!(allowed > 0 && refused > 0);
}

#[test]
fn a_machine_is_authorized_once_and_chats_add_it_by_roster_entry() {
    let log = acme();
    let ana = id(2);
    // Two chats in the team on two machines: Alex's and Mia's. Ana is added to both by roster entry.
    let mut alexs = World::with_host(
        HostSession::open(
            id(1),
            &Consent::acknowledge(&id(1), T0),
            ChatSpec::new("a1", "Alex's", "alex", "alex").in_team(log.team()),
            Policy::default(),
            T0,
        )
        .unwrap(),
        4096,
    );
    let mut mias = World::with_host(
        HostSession::open(
            id(4),
            &Consent::acknowledge(&id(4), T0),
            ChatSpec::new("m1", "Mia's", "mia", "mia").in_team(log.team()),
            Policy::default(),
            T0,
        )
        .unwrap(),
        4096,
    );
    for w in [&mut alexs, &mut mias] {
        let changes = w
            .host
            .local_op(
                MemberOp::Add {
                    member_id: "ana".into(),
                    access: None,
                },
                T0,
            )
            .unwrap();
        assert!(!changes.is_empty());
        let a = w.connect(2, "ana", "ana", Policy::default());
        let r = w.peers[a].s.roster().unwrap();
        assert_eq!(
            r.person("ana").unwrap().key,
            ana.key(),
            "the key the team enrolled"
        );
        assert!(w.peers[a].s.ended().is_none());
        let s = w.peers[a].s.send_text("hi", &[], w.now).unwrap();
        w.settle();
        assert_eq!(w.peers[a].s.receipt(s), Some(&ReceiptState::Stored));
    }
    // A team chat has no invite links, and lets in only keys the team enrolled.
    assert_eq!(
        alexs.host.local_op(
            MemberOp::Invite {
                code_hash: invite_hash("x"),
                expires_at: T0 + 10,
                auto_accept: false,
            },
            T0
        ),
        Err(Denied::BadRequest)
    );
    assert_eq!(
        alexs.host.local_op(
            MemberOp::Add {
                member_id: "stranger".into(),
                access: None
            },
            T0
        ),
        Err(Denied::NotATeamMember)
    );
    assert_eq!(
        alexs.host.local_op(
            MemberOp::Admit {
                id: "bo".into(),
                name: "bo".into(),
                key: key(30),
                access: None
            },
            T0
        ),
        Err(Denied::NotATeamMember),
        "bo's id with another machine's key"
    );
    // A stranger's machine that connects is only a join request, and cannot be admitted into a team chat.
    let s = alexs.connect(30, "zed", "Zed", Policy::default());
    assert!(alexs.peers[s].s.roster().is_none());
    assert_eq!(alexs.host.admit(&key(30), T0), Err(Denied::NotATeamMember));
    // Someone who left the team is no longer added once the host has the new team state.
    let mut after = log.clone();
    let leave = TeamLog::request(&id(5), "acme", TeamOp::Leave, T0);
    after.append(&id(1), &leave, T0).unwrap();
    alexs.host.set_team(after.team().clone()).unwrap();
    assert_eq!(
        alexs.host.local_op(
            MemberOp::Add {
                member_id: "bo".into(),
                access: None
            },
            T0
        ),
        Err(Denied::NotATeamMember)
    );
    // Positive control: someone still enrolled is added.
    assert!(alexs
        .host
        .local_op(
            MemberOp::Add {
                member_id: "cy".into(),
                access: None
            },
            T0
        )
        .is_ok());
}

#[test]
fn every_role_starts_its_own_team_chat_and_only_enrolled_machines_can() {
    let log = acme();
    for r in TeamRole::ALL {
        let (pid, seed) = actor(r);
        let me = id(seed);
        let h = HostSession::open(
            me.clone(),
            &Consent::acknowledge(&me, T0),
            ChatSpec::new("x", "Mine", pid, pid).in_team(log.team()),
            Policy::default(),
            T0,
        )
        .unwrap();
        assert_eq!(h.roster().owner().unwrap().id, pid, "{r:?} owns the chat");
        assert_eq!(h.roster().team.as_deref(), Some("acme"));
    }
    let outsider = id(40);
    assert_eq!(
        HostSession::open(
            outsider.clone(),
            &Consent::acknowledge(&outsider, T0),
            ChatSpec::new("x", "Mine", "zed", "Zed").in_team(log.team()),
            Policy::default(),
            T0,
        )
        .err(),
        Some(OpenError::Team(Denied::NotATeamMember))
    );
    // Claiming an enrolled id from another machine does not work either.
    assert_eq!(
        HostSession::open(
            outsider.clone(),
            &Consent::acknowledge(&outsider, T0),
            ChatSpec::new("x", "Mine", "mia", "mia").in_team(log.team()),
            Policy::default(),
            T0,
        )
        .err(),
        Some(OpenError::Team(Denied::NotATeamMember))
    );
}

#[test]
fn in_a_team_chat_the_chat_owner_stays_and_only_they_delete_or_transfer_it() {
    // Alex owns the team, not Mia's chat: inside it he is a member with team powers.
    let (mut w, a) = mias_chat(1, "alex", true);
    for op in [
        MemberOp::Delete,
        MemberOp::Transfer { to: "bo".into() },
        MemberOp::Rename {
            title: "Alex's now".into(),
        },
        MemberOp::SetRole {
            member_id: "bo".into(),
            role: Role::Admin,
        },
        MemberOp::Remove {
            member_id: "mia".into(),
        },
    ] {
        let seq = w.peers[a].s.send_op(op.clone(), w.now).unwrap();
        w.settle();
        assert!(
            matches!(
                w.peers[a].s.receipt(seq),
                Some(ReceiptState::Refused {
                    refusal: Refusal::Denied { .. }
                })
            ),
            "{op:?}: {:?}",
            w.peers[a].s.receipt(seq)
        );
    }
    assert_eq!(w.host.roster().owner().unwrap().id, "mia");
    assert!(!w.host.roster().deleted);
    // Anyone can leave, the team owner included.
    let seq = w.peers[a].s.send_op(MemberOp::Leave, w.now).unwrap();
    w.settle();
    assert_eq!(w.peers[a].s.receipt(seq), Some(&ReceiptState::Stored));
    assert!(w.host.roster().person("alex").is_none());
}

#[test]
fn a_team_member_cannot_manage_someone_elses_chat_from_outside_it() {
    // Dan is a plain team member outside Mia's chat: his requests are not even taken.
    let (mut w, a) = mias_chat(11, "dan", false);
    let head = w.host.head();
    let seq = w.peers[a]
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
    assert_eq!(w.host.head(), head);
    assert_ne!(w.peers[a].s.receipt(seq), Some(&ReceiptState::Stored));
    assert!(w.host.roster().person("dan").is_none());
    // Positive control: Tom (technical staff) adds Dan from outside.
    let (mut w, t) = mias_chat(3, "tom", false);
    let seq = w.peers[t]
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
    assert_eq!(w.peers[t].s.receipt(seq), Some(&ReceiptState::Stored));
    // The Add is an invitation (owner decision Oct 23 2026): Dan is in the moment he accepts, when his machine
    // connects, and not before.
    assert!(w.host.roster().person("dan").is_none());
    assert!(w
        .host
        .invitations()
        .iter()
        .any(|v| v.id == "dan" && v.key == key(11) && v.by == "tom"));
    w.connect(11, "dan", "dan", Policy::default());
    let dan = w.host.roster().person("dan").unwrap();
    assert_eq!(dan.key, key(11));
    // The log says who asked, while the host signed the entry.
    let roster_changes: Vec<_> = w
        .host
        .take_events()
        .into_iter()
        .filter(|e| matches!(e, seq_peer::HostEvent::Roster { .. }))
        .collect();
    assert!(!roster_changes.is_empty());
}
