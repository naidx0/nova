//! The roles matrix and every membership rule, each with a positive and a negative control, through the real state
//! machine (`Roster::apply`), not only the table.
use seq_peer::id::Identity;
use seq_peer::roster::{invite_hash, permitted, Action, Change, Denied, MemberOp, Role, Roster};
use seq_peer::KeyId;
use sequence_core::group::{AgentOrigin, Attribution, ChatMember};
use std::collections::HashSet;

fn k(n: u8) -> KeyId {
    Identity::from_seed(&[n; 32]).key()
}

const T: i64 = 1_000;

/// Owner alex (1), admin ana (2), member bo (3), member cy (4). Agents: alex's claude, ana's local codex,
/// bo's gemini, and a helper that bo's gemini added.
fn chat() -> Roster {
    let mut r = Roster::new("c1", "Editor", "alex", "Alex", k(1), T);
    for (id, name, n) in [("ana", "Ana", 2), ("bo", "Bo", 3), ("cy", "Cy", 4)] {
        r.apply(
            &k(1),
            &MemberOp::Admit {
                id: id.into(),
                name: name.into(),
                key: k(n),
                access: None,
            },
            T,
        )
        .unwrap();
    }
    r.apply(
        &k(1),
        &MemberOp::SetRole {
            member_id: "ana".into(),
            role: Role::Admin,
        },
        T,
    )
    .unwrap();
    let agent = |id: &str, origin| ChatMember::agent(id, id, "claude", origin);
    r.apply(
        &k(1),
        &MemberOp::AddAgent {
            member: agent("claude", AgentOrigin::AddedBy { by: "alex".into() }),
            attribution: None,
        },
        T,
    )
    .unwrap();
    r.apply(
        &k(2),
        &MemberOp::AddAgent {
            member: agent(
                "codex",
                AgentOrigin::LocalOf {
                    owner: "ana".into(),
                },
            ),
            attribution: None,
        },
        T,
    )
    .unwrap();
    r.apply(
        &k(3),
        &MemberOp::AddAgent {
            member: agent("gemini", AgentOrigin::AddedBy { by: "bo".into() }),
            attribution: None,
        },
        T,
    )
    .unwrap();
    r.apply(
        &k(3),
        &MemberOp::AddAgent {
            member: agent(
                "helper",
                AgentOrigin::AddedBy {
                    by: "gemini".into(),
                },
            ),
            attribution: None,
        },
        T,
    )
    .unwrap();
    r
}

fn role(r: &Roster, id: &str) -> Option<Role> {
    r.person(id).map(|p| p.role)
}

/// The expected matrix, written out by hand from the owner's rules.
fn expected(actor: Role, action: Action) -> Result<(), Denied> {
    use Action::*;
    use Role::*;
    let f = Err(Denied::Forbidden);
    let p = Err(Denied::OwnerIsPermanent);
    match (action, actor) {
        // SetAccess and SetDefaults are new (owner decision 6: who sees history); owner and admins only.
        (Invite | Admit | Rename | SetAccess | SetDefaults, Owner | Admin) => Ok(()),
        (Invite | Admit | Rename | SetAccess | SetDefaults, Member) => f,
        (AddOwnAgent | RemoveOwnAgent, _) => Ok(()),
        (RemovePerson(Owner), _) => p,
        // Owner decision Oct 22 2026: an admin may remove another admin (this cell was owner-only before).
        (RemovePerson(Admin), Owner | Admin) => Ok(()),
        (RemovePerson(Admin), Member) => f,
        (RemovePerson(Member), Owner | Admin) => Ok(()),
        (RemovePerson(Member), Member) => f,
        (RemoveOthersAgent, Owner | Admin) => Ok(()),
        (RemoveOthersAgent, Member) => f,
        (Leave, Owner) => p,
        (Leave, _) => Ok(()),
        (SetRole(Owner), _) => p,
        (SetRole(_), Owner) => Ok(()),
        (SetRole(_), _) => f,
        (Transfer | Delete, Owner) => Ok(()),
        (Transfer | Delete, _) => f,
        // Owner decision Oct 23 2026 (wave 18), a new action: a person's permission mode is the chat owner's alone.
        (SetMode, Owner) => Ok(()),
        (SetMode, _) => f,
    }
}

#[test]
fn the_matrix_matches_the_rules_cell_by_cell() {
    let actions = Action::all();
    let unique: HashSet<_> = actions.iter().collect();
    assert_eq!(unique.len(), actions.len(), "each action is listed once");
    // 18 since wave 18 (owner decision Oct 23 2026): `SetMode` joined the 17 actions before it.
    assert_eq!(actions.len(), 18);
    let mut cells = 0;
    for actor in Role::ALL {
        for a in &actions {
            assert_eq!(permitted(actor, *a), expected(actor, *a), "{actor:?} {a:?}");
            cells += 1;
        }
    }
    // Three roles times 18 actions (51 before `SetMode`, wave 18).
    assert_eq!(cells, 54);
    // Both answers occur for every role (no role is all-yes or all-no).
    for actor in Role::ALL {
        assert!(actions.iter().any(|a| permitted(actor, *a).is_ok()));
        assert!(actions.iter().any(|a| permitted(actor, *a).is_err()));
    }
}

#[test]
fn the_owner_cannot_be_removed_by_anyone() {
    for by in [2, 3] {
        let mut r = chat();
        assert_eq!(
            r.apply(
                &k(by),
                &MemberOp::Remove {
                    member_id: "alex".into()
                },
                T
            ),
            Err(Denied::OwnerIsPermanent)
        );
        assert_eq!(role(&r, "alex"), Some(Role::Owner));
    }
    // Positive control: the same request against a member succeeds for the owner.
    let mut r = chat();
    assert!(r
        .apply(
            &k(1),
            &MemberOp::Remove {
                member_id: "bo".into()
            },
            T
        )
        .is_ok());
}

#[test]
fn the_owner_cannot_leave_or_be_demoted_but_others_can_leave() {
    let mut r = chat();
    assert_eq!(
        r.apply(&k(1), &MemberOp::Leave, T),
        Err(Denied::OwnerIsPermanent)
    );
    assert_eq!(
        r.apply(
            &k(1),
            &MemberOp::Remove {
                member_id: "alex".into()
            },
            T
        ),
        Err(Denied::OwnerIsPermanent),
        "removing yourself is leaving"
    );
    assert_eq!(
        r.apply(
            &k(1),
            &MemberOp::SetRole {
                member_id: "alex".into(),
                role: Role::Member
            },
            T
        ),
        Err(Denied::OwnerIsPermanent)
    );
    let before = r.clone();
    assert_eq!(r, before, "a refused request changes nothing");
    assert_eq!(
        r.apply(&k(2), &MemberOp::Leave, T),
        Ok(vec![
            Change::Left { id: "ana".into() },
            Change::Removed {
                id: "codex".into(),
                by: "ana".into()
            },
        ])
    );
    assert_eq!(
        r.apply(
            &k(3),
            &MemberOp::Remove {
                member_id: "bo".into()
            },
            T
        )
        .unwrap()[0],
        Change::Left { id: "bo".into() }
    );
}

#[test]
fn owner_and_admins_remove_members_and_members_do_not() {
    let mut r = chat();
    assert!(
        r.apply(
            &k(2),
            &MemberOp::Remove {
                member_id: "cy".into()
            },
            T
        )
        .is_ok(),
        "admin removes a member"
    );
    let mut r2 = chat();
    assert!(
        r2.apply(
            &k(1),
            &MemberOp::Remove {
                member_id: "cy".into()
            },
            T
        )
        .is_ok(),
        "owner removes a member"
    );
    let mut r3 = chat();
    assert_eq!(
        r3.apply(
            &k(3),
            &MemberOp::Remove {
                member_id: "cy".into()
            },
            T
        ),
        Err(Denied::Forbidden),
        "a member does not remove another member"
    );
    assert!(r3.person("cy").is_some());
    // A removed key is remembered, so it can come back only with a new invite.
    assert!(r.removed.contains(&k(4)));
    assert_eq!(
        r.apply(&k(4), &MemberOp::Rename { title: "x".into() }, T),
        Err(Denied::NotAMember)
    );
}

/// Owner decision Oct 22 2026: an admin may remove another admin. This test said "only the owner removes an admin"
/// and asserted `Forbidden` for an admin; the contract changed, so the admin case is now the positive control and a
/// plain member is the negative one.
#[test]
fn the_owner_and_admins_remove_an_admin_and_members_do_not() {
    let with_bo_admin = || {
        let mut r = chat();
        r.apply(
            &k(1),
            &MemberOp::SetRole {
                member_id: "bo".into(),
                role: Role::Admin,
            },
            T,
        )
        .unwrap();
        r
    };
    let remove_bo = MemberOp::Remove {
        member_id: "bo".into(),
    };
    let mut r = with_bo_admin();
    assert_eq!(
        r.apply(&k(4), &remove_bo, T),
        Err(Denied::Forbidden),
        "a member does not remove an admin"
    );
    assert_eq!(role(&r, "bo"), Some(Role::Admin));
    let mut r = with_bo_admin();
    assert_eq!(
        r.apply(&k(2), &remove_bo, T).unwrap()[0],
        Change::Removed {
            id: "bo".into(),
            by: "ana".into()
        },
        "an admin removes another admin"
    );
    assert!(r.person("bo").is_none());
    let mut r = with_bo_admin();
    assert!(
        r.apply(&k(1), &remove_bo, T).is_ok(),
        "the owner removes an admin"
    );
    // Still nobody removes the owner, admins included.
    let mut r = with_bo_admin();
    assert_eq!(
        r.apply(
            &k(3),
            &MemberOp::Remove {
                member_id: "alex".into()
            },
            T
        ),
        Err(Denied::OwnerIsPermanent)
    );
}

#[test]
fn only_the_owner_deletes_the_chat() {
    for by in [2, 3] {
        let mut r = chat();
        assert_eq!(
            r.apply(&k(by), &MemberOp::Delete, T),
            Err(Denied::Forbidden)
        );
        assert!(!r.deleted);
    }
    let mut r = chat();
    assert_eq!(
        r.apply(&k(1), &MemberOp::Delete, T),
        Ok(vec![Change::Deleted])
    );
    assert!(r.deleted);
    // Nothing applies to a deleted chat, not even for the owner.
    assert_eq!(
        r.apply(&k(1), &MemberOp::Rename { title: "x".into() }, T),
        Err(Denied::ChatDeleted)
    );
    assert_eq!(
        r.apply(&k(2), &MemberOp::Leave, T),
        Err(Denied::ChatDeleted)
    );
}

#[test]
fn the_owner_transfers_ownership_to_a_person_member_only() {
    let mut r = chat();
    assert_eq!(
        r.apply(&k(2), &MemberOp::Transfer { to: "bo".into() }, T),
        Err(Denied::Forbidden),
        "an admin cannot transfer"
    );
    assert_eq!(
        r.apply(
            &k(1),
            &MemberOp::Transfer {
                to: "claude".into()
            },
            T
        ),
        Err(Denied::NotAPerson)
    );
    assert_eq!(
        r.apply(&k(1), &MemberOp::Transfer { to: "zed".into() }, T),
        Err(Denied::UnknownMember)
    );
    assert_eq!(
        r.apply(&k(1), &MemberOp::Transfer { to: "alex".into() }, T),
        Err(Denied::BadRequest)
    );
    assert_eq!(
        r.apply(&k(1), &MemberOp::Transfer { to: "bo".into() }, T),
        Ok(vec![Change::OwnerTransferred {
            from: "alex".into(),
            to: "bo".into()
        }])
    );
    assert_eq!(role(&r, "bo"), Some(Role::Owner));
    assert_eq!(
        role(&r, "alex"),
        Some(Role::Admin),
        "the old owner stays as an admin"
    );
    assert_eq!(r.people.iter().filter(|p| p.role == Role::Owner).count(), 1);
    // Powers moved with it.
    assert_eq!(r.apply(&k(1), &MemberOp::Delete, T), Err(Denied::Forbidden));
    assert_eq!(
        r.apply(
            &k(2),
            &MemberOp::Remove {
                member_id: "bo".into()
            },
            T
        ),
        Err(Denied::OwnerIsPermanent)
    );
    assert!(
        r.apply(&k(1), &MemberOp::Leave, T).is_ok(),
        "the old owner can leave now"
    );
    // alex left, so alex's claude left too.
    assert!(r.agent("claude").is_none());
}

#[test]
fn only_the_owner_appoints_and_demotes_admins() {
    let mut r = chat();
    for by in [2, 3] {
        assert_eq!(
            r.apply(
                &k(by),
                &MemberOp::SetRole {
                    member_id: "cy".into(),
                    role: Role::Admin
                },
                T
            ),
            Err(Denied::Forbidden)
        );
    }
    assert_eq!(
        r.apply(
            &k(1),
            &MemberOp::SetRole {
                member_id: "cy".into(),
                role: Role::Owner
            },
            T
        ),
        Err(Denied::BadRequest),
        "ownership moves only by transfer"
    );
    assert_eq!(
        r.apply(
            &k(1),
            &MemberOp::SetRole {
                member_id: "codex".into(),
                role: Role::Admin
            },
            T
        ),
        Err(Denied::NotAPerson)
    );
    assert_eq!(
        r.apply(
            &k(1),
            &MemberOp::SetRole {
                member_id: "cy".into(),
                role: Role::Admin
            },
            T
        ),
        Ok(vec![Change::RoleSet {
            id: "cy".into(),
            role: Role::Admin
        }])
    );
    assert!(
        r.apply(
            &k(4),
            &MemberOp::Rename {
                title: "Cy's now".into()
            },
            T
        )
        .is_ok(),
        "an admin renames"
    );
    r.apply(
        &k(1),
        &MemberOp::SetRole {
            member_id: "cy".into(),
            role: Role::Member,
        },
        T,
    )
    .unwrap();
    assert_eq!(
        r.apply(
            &k(4),
            &MemberOp::Rename {
                title: "again".into()
            },
            T
        ),
        Err(Denied::Forbidden),
        "a demoted admin lost the power"
    );
}

#[test]
fn invites_are_single_use_expire_and_die_with_their_makers_authority() {
    let mut r = chat();
    let inv = |code: &str, exp: i64| MemberOp::Invite {
        code_hash: invite_hash(code),
        expires_at: exp,
        auto_accept: false,
    };
    assert_eq!(
        r.apply(&k(3), &inv("m", T + 10), T),
        Err(Denied::Forbidden),
        "a member cannot invite"
    );
    assert_eq!(
        r.apply(&k(1), &inv("old", T), T),
        Err(Denied::BadRequest),
        "already expired"
    );
    assert_eq!(
        r.apply(
            &k(1),
            &MemberOp::Invite {
                code_hash: "XY".into(),
                expires_at: T + 10,
                auto_accept: false,
            },
            T
        ),
        Err(Denied::BadRequest)
    );
    r.apply(&k(1), &inv("one", T + 100), T).unwrap();
    r.apply(&k(2), &inv("by-ana", T + 100), T).unwrap();
    r.apply(&k(1), &inv("late", T + 5), T).unwrap();
    let join = |code: &str, id: &str| MemberOp::Join {
        id: id.into(),
        name: id.into(),
        code: code.into(),
    };
    assert_eq!(
        r.apply(&k(9), &join("nope", "dee"), T),
        Err(Denied::BadInvite)
    );
    assert_eq!(
        r.apply(&k(9), &join("late", "dee"), T + 5),
        Err(Denied::InviteExpired)
    );
    assert_eq!(
        r.apply(&k(2), &join("one", "ana2"), T),
        Err(Denied::AlreadyMember),
        "a member key cannot join twice"
    );
    assert_eq!(
        r.apply(&k(9), &join("one", "bo"), T),
        Err(Denied::AlreadyMember),
        "ids are unique"
    );
    assert_eq!(
        r.apply(&k(9), &join("one", "dee"), T),
        Ok(vec![Change::Joined { id: "dee".into() }])
    );
    assert_eq!(role(&r, "dee"), Some(Role::Member));
    assert_eq!(
        r.apply(&k(10), &join("one", "eve"), T),
        Err(Denied::InviteUsed)
    );
    // Ana's invite dies when she is no longer an admin.
    r.apply(
        &k(1),
        &MemberOp::SetRole {
            member_id: "ana".into(),
            role: Role::Member,
        },
        T,
    )
    .unwrap();
    assert_eq!(
        r.apply(&k(10), &join("by-ana", "eve"), T),
        Err(Denied::BadInvite)
    );
    r.apply(
        &k(1),
        &MemberOp::SetRole {
            member_id: "ana".into(),
            role: Role::Admin,
        },
        T,
    )
    .unwrap();
    assert!(
        r.apply(&k(10), &join("by-ana", "eve"), T).is_ok(),
        "positive control: her authority is back"
    );
}

#[test]
fn an_agent_always_bills_the_person_who_adds_it() {
    let agent = |id: &str, origin| ChatMember::agent(id, id, "codex", origin);
    let mut r = chat();
    // Positive: bo adds his own local agent, an agent "added by" himself, and an agent his own agent adds.
    assert!(r
        .apply(
            &k(3),
            &MemberOp::AddAgent {
                member: agent("b1", AgentOrigin::LocalOf { owner: "bo".into() }),
                attribution: None,
            },
            T
        )
        .is_ok());
    assert!(r
        .apply(
            &k(3),
            &MemberOp::AddAgent {
                member: agent("b2", AgentOrigin::AddedBy { by: "bo".into() }),
                attribution: None,
            },
            T
        )
        .is_ok());
    assert!(r
        .apply(
            &k(3),
            &MemberOp::AddAgent {
                member: agent(
                    "b3",
                    AgentOrigin::AddedBy {
                        by: "gemini".into()
                    }
                ),
                attribution: None,
            },
            T
        )
        .is_ok());
    for id in ["b1", "b2", "b3"] {
        assert_eq!(r.billing(id), Attribution::Person { id: "bo".into() });
    }
    // Negative: bo cannot put an agent on Alex's plan, by any spelling.
    for origin in [
        AgentOrigin::AddedBy { by: "alex".into() },
        AgentOrigin::LocalOf {
            owner: "alex".into(),
        },
        AgentOrigin::AddedBy {
            by: "claude".into(),
        },
        AgentOrigin::AddedBy {
            by: "nobody".into(),
        },
        AgentOrigin::AddedBy { by: "x1".into() },
    ] {
        assert_eq!(
            r.apply(
                &k(3),
                &MemberOp::AddAgent {
                    member: agent("x1", origin.clone()),
                    attribution: None,
                },
                T
            ),
            Err(Denied::WrongPayer),
            "{origin:?}"
        );
    }
    let mut no_origin = agent("x2", AgentOrigin::AddedBy { by: "bo".into() });
    no_origin.origin = None;
    assert_eq!(
        r.apply(
            &k(3),
            &MemberOp::AddAgent {
                member: no_origin,
                attribution: None,
            },
            T
        ),
        Err(Denied::BadRequest)
    );
    assert_eq!(
        r.apply(
            &k(3),
            &MemberOp::AddAgent {
                member: ChatMember::person("x3", "X"),
                attribution: None,
            },
            T
        ),
        Err(Denied::BadRequest),
        "people do not join as agents"
    );
}

#[test]
fn agents_are_removed_by_their_payer_or_an_admin_and_leave_with_their_payer() {
    let mut r = chat();
    assert_eq!(
        r.apply(
            &k(4),
            &MemberOp::Remove {
                member_id: "gemini".into()
            },
            T
        ),
        Err(Denied::Forbidden),
        "a member does not remove someone else's agent"
    );
    assert!(
        r.apply(
            &k(2),
            &MemberOp::Remove {
                member_id: "claude".into()
            },
            T
        )
        .is_ok(),
        "an admin removes any agent"
    );
    let mut r = chat();
    // bo removes his own gemini; the helper gemini added has no payer left and goes too.
    assert_eq!(
        r.apply(
            &k(3),
            &MemberOp::Remove {
                member_id: "gemini".into()
            },
            T
        ),
        Ok(vec![
            Change::Removed {
                id: "gemini".into(),
                by: "bo".into()
            },
            Change::Removed {
                id: "helper".into(),
                by: "bo".into()
            },
        ])
    );
    let mut r = chat();
    let changes = r
        .apply(
            &k(1),
            &MemberOp::Remove {
                member_id: "bo".into(),
            },
            T,
        )
        .unwrap();
    assert_eq!(changes.len(), 3, "{changes:?}");
    assert!(r.agent("gemini").is_none() && r.agent("helper").is_none());
    assert!(r.agent("codex").is_some(), "other people's agents stay");
    assert!(
        r.agents.iter().all(|a| r.billing(&a.id).person().is_some()),
        "no unattributed agent is left behind"
    );
}

#[test]
fn a_key_speaks_for_its_person_and_the_agents_on_its_machine_only() {
    let r = chat();
    assert!(r.speaks_for(&k(2), "ana"));
    assert!(r.speaks_for(&k(2), "codex"));
    assert!(!r.speaks_for(&k(2), "claude"));
    assert!(!r.speaks_for(&k(2), "alex"));
    assert!(
        r.speaks_for(&k(3), "helper"),
        "an agent added by bo's agent runs on bo's machine"
    );
    assert!(!r.speaks_for(&k(9), "ana"), "a stranger speaks for no one");
    assert!(r.may_run_here("claude", "alex"));
    assert!(!r.may_run_here("claude", "ana"));
    assert!(
        !r.may_run_here("ana", "ana"),
        "a person is not an agent that runs"
    );
}

#[test]
fn every_change_bumps_the_epoch_and_a_refusal_does_not() {
    let mut r = chat();
    let e = r.epoch;
    assert!(r.apply(&k(3), &MemberOp::Delete, T).is_err());
    assert_eq!(r.epoch, e);
    r.apply(
        &k(1),
        &MemberOp::Rename {
            title: "  Editor 2  ".into(),
        },
        T,
    )
    .unwrap();
    assert_eq!(r.epoch, e + 1);
    assert_eq!(r.title, "Editor 2");
    assert_eq!(
        r.apply(
            &k(1),
            &MemberOp::Rename {
                title: "   ".into()
            },
            T
        ),
        Err(Denied::BadRequest)
    );
    assert_eq!(r.apply(&k(9), &MemberOp::Leave, T), Err(Denied::NotAMember));
}

#[test]
fn only_the_owner_signs_an_entry_on_someones_behalf() {
    let mut r = chat();
    let remove_cy = MemberOp::OnBehalf {
        by: "tom".into(),
        request: Box::new(MemberOp::Remove {
            member_id: "cy".into(),
        }),
    };
    assert_eq!(
        r.apply(&k(2), &remove_cy, T),
        Err(Denied::Forbidden),
        "not even an admin"
    );
    assert_eq!(r.apply(&k(3), &remove_cy, T), Err(Denied::Forbidden));
    // Only admissions, removals and access changes go on someone's behalf.
    let delete = MemberOp::OnBehalf {
        by: "tom".into(),
        request: Box::new(MemberOp::Delete),
    };
    assert_eq!(r.apply(&k(1), &delete, T), Err(Denied::BadRequest));
    assert!(!r.deleted);
    // An `Add` is only a request to the host; it is never applied as such.
    assert_eq!(
        r.apply(
            &k(1),
            &MemberOp::Add {
                member_id: "zed".into(),
                access: None
            },
            T
        ),
        Err(Denied::BadRequest)
    );
    // The owner's key signs it, and the change names who asked.
    assert_eq!(
        r.apply(&k(1), &remove_cy, T),
        Ok(vec![Change::Removed {
            id: "cy".into(),
            by: "tom".into()
        }])
    );
    // The chat owner stays, whoever it is on behalf of.
    let remove_owner = MemberOp::OnBehalf {
        by: "tom".into(),
        request: Box::new(MemberOp::Remove {
            member_id: "alex".into(),
        }),
    };
    assert_eq!(
        r.apply(&k(1), &remove_owner, T),
        Err(Denied::OwnerIsPermanent)
    );
}
