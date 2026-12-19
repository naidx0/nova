//! Group chat store: members round trip, usage lands on whoever the attribution rule bills,
//! and the audit trail pairs approvals with their decisions.
use sequence_core::event::AgentEvent;
use sequence_core::group::{AgentOrigin, Attribution, ChatMember, Unattributed};
use sequence_core::Store;

fn team() -> Store {
    let s = Store::memory_db().unwrap();
    s.create_chat("c1", "Team sync").unwrap();
    for m in [
        ChatMember::person("alex", "Alex"),
        ChatMember::person("ana", "Ana"),
        ChatMember::agent(
            "claude",
            "Claude Code",
            "claude",
            AgentOrigin::AddedBy { by: "alex".into() },
        ),
        ChatMember::agent(
            "codex",
            "Codex",
            "codex",
            AgentOrigin::LocalOf {
                owner: "ana".into(),
            },
        ),
    ] {
        s.add_chat_member("c1", &m).unwrap();
    }
    s
}

#[test]
fn members_round_trip_in_join_order() {
    let s = team();
    let m = s.chat_members("c1").unwrap();
    assert_eq!(
        m.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
        ["alex", "ana", "claude", "codex"]
    );
    assert_eq!(
        m[2].origin,
        Some(AgentOrigin::AddedBy { by: "alex".into() })
    );
    assert_eq!(
        m[3].origin,
        Some(AgentOrigin::LocalOf {
            owner: "ana".into()
        })
    );
    assert_eq!(m[0].origin, None);
    assert_eq!(s.chats().unwrap().len(), 1);
    // Re-adding replaces in place: the order does not change.
    s.add_chat_member(
        "c1",
        &ChatMember::agent(
            "claude",
            "Claude",
            "claude",
            AgentOrigin::AddedBy { by: "ana".into() },
        ),
    )
    .unwrap();
    let m = s.chat_members("c1").unwrap();
    assert_eq!(m.len(), 4);
    assert_eq!(m[2].name, "Claude");
    assert_eq!(m[2].origin, Some(AgentOrigin::AddedBy { by: "ana".into() }));
}

#[test]
fn attribution_comes_from_the_stored_members() {
    let a = team().chat_attribution("c1").unwrap();
    assert_eq!(
        a,
        vec![
            (
                "claude".to_string(),
                Attribution::Person { id: "alex".into() }
            ),
            (
                "codex".to_string(),
                Attribution::Person { id: "ana".into() }
            ),
        ]
    );
}

#[test]
fn usage_is_billed_to_the_attributed_person() {
    let s = team();
    assert_eq!(
        s.record_chat_usage("c1", "claude", "d1", 1, 1000, 200, 50)
            .unwrap(),
        Attribution::Person { id: "alex".into() }
    );
    s.record_chat_usage("c1", "claude", "d1", 1, 500, 100, 0)
        .unwrap();
    s.record_chat_usage("c1", "codex", "d1", 1, 300, 40, 0)
        .unwrap();
    let u = s.chat_usage("c1").unwrap();
    assert_eq!(u.len(), 2);
    assert_eq!(
        (
            u[0].billed_to.as_str(),
            u[0].runs,
            u[0].input_tokens,
            u[0].output_tokens,
            u[0].cache_read_tokens
        ),
        ("alex", 2, 1500, 300, 50)
    );
    assert_eq!((u[1].billed_to.as_str(), u[1].input_tokens), ("ana", 300));
}

#[test]
fn unattributed_usage_stays_visible_and_is_never_billed_to_a_guess() {
    let s = team();
    s.add_chat_member(
        "c1",
        &ChatMember::agent(
            "ghost",
            "Ghost",
            "gemini",
            AgentOrigin::AddedBy {
                by: "nobody".into(),
            },
        ),
    )
    .unwrap();
    let who = s
        .record_chat_usage("c1", "ghost", "d1", 1, 700, 0, 0)
        .unwrap();
    assert_eq!(
        who,
        Attribution::Unattributed {
            why: Unattributed::UnknownMember
        }
    );
    let u = s.chat_usage("c1").unwrap();
    assert_eq!((u[0].billed_to.as_str(), u[0].input_tokens), ("", 700));
    // Removing the adder leaves their agent's later usage unattributed, not moved to someone else.
    assert!(s.remove_chat_member("c1", "alex").unwrap());
    assert_eq!(
        s.record_chat_usage("c1", "claude", "d1", 1, 10, 0, 0)
            .unwrap(),
        Attribution::Unattributed {
            why: Unattributed::UnknownMember
        }
    );
}

#[test]
fn usage_of_one_chat_is_not_mixed_into_another() {
    let s = team();
    s.create_chat("c2", "Other").unwrap();
    s.add_chat_member("c2", &ChatMember::person("alex", "Alex"))
        .unwrap();
    s.add_chat_member(
        "c2",
        &ChatMember::agent(
            "claude",
            "Claude Code",
            "claude",
            AgentOrigin::AddedBy { by: "alex".into() },
        ),
    )
    .unwrap();
    s.record_chat_usage("c1", "claude", "d1", 1, 100, 0, 0)
        .unwrap();
    s.record_chat_usage("c2", "claude", "d1", 1, 7, 0, 0)
        .unwrap();
    assert_eq!(s.chat_usage("c1").unwrap()[0].input_tokens, 100);
    assert_eq!(s.chat_usage("c2").unwrap()[0].input_tokens, 7);
}

fn ev(s: &Store, thread: i64, e: AgentEvent) {
    s.record_event(thread, "codex", "d1", &e).unwrap();
}
fn ask(id: &str, label: &str) -> AgentEvent {
    AgentEvent::Approval {
        id: id.into(),
        label: label.into(),
        tool: "Bash".into(),
        input: serde_json::Value::Null,
    }
}
fn resolve(id: &str, d: sequence_core::approval::Decision) -> AgentEvent {
    AgentEvent::ApprovalResolved {
        id: id.into(),
        decision: d,
    }
}

#[test]
fn audit_pairs_approvals_with_decisions_newest_first() {
    use sequence_core::approval::Decision::*;
    let s = Store::memory_db().unwrap();
    let t1 = s.create_thread("Fix onboarding", "codex", None).unwrap();
    let t2 = s.create_thread("Bundle installer", "claude", None).unwrap();
    ev(&s, t1, ask("ap1", "Bash: git fetch"));
    ev(&s, t1, resolve("ap1", Allow));
    // The same id in another thread is a different approval.
    ev(&s, t2, ask("ap1", "Bash: rm -rf node_modules"));
    ev(&s, t2, resolve("ap1", Deny));
    ev(&s, t1, ask("ap2", "Bash: curl api.github.com"));
    ev(&s, t1, resolve("ap2", AllowAlways));
    ev(&s, t1, ask("ap3", "Bash: git push"));
    // A text message is not an approval.
    ev(
        &s,
        t1,
        AgentEvent::Text {
            delta: "hello".into(),
            phase: None,
        },
    );
    let a = s.audit(10).unwrap();
    let got: Vec<_> = a
        .iter()
        .map(|r| (r.label.as_str(), r.decision.as_deref(), r.thread.as_str()))
        .collect();
    assert_eq!(
        got,
        vec![
            ("Bash: git push", None, "Fix onboarding"),
            (
                "Bash: curl api.github.com",
                Some("allow_always"),
                "Fix onboarding"
            ),
            (
                "Bash: rm -rf node_modules",
                Some("deny"),
                "Bundle installer"
            ),
            ("Bash: git fetch", Some("allow"), "Fix onboarding"),
        ]
    );
    assert_eq!(a[2].agent, "claude");
    assert_eq!(s.audit(2).unwrap().len(), 2);
    assert!(Store::memory_db().unwrap().audit(10).unwrap().is_empty());
}

#[test]
fn a_member_never_changes_kind_on_re_add() {
    let s = team();
    // A person typing an agent's id, and an agent taking a person's id: both refused, nothing moves.
    assert!(s
        .add_chat_member("c1", &ChatMember::person("claude", "Claude"))
        .is_err());
    assert!(s
        .add_chat_member(
            "c1",
            &ChatMember::agent(
                "alex",
                "Fake",
                "claude",
                AgentOrigin::AddedBy { by: "ana".into() }
            )
        )
        .is_err());
    let m = s.chat_members("c1").unwrap();
    assert_eq!(m.len(), 4);
    assert_eq!(m[0].name, "Alex");
    assert_eq!(m[2].name, "Claude Code");
    assert_eq!(
        s.record_chat_usage("c1", "claude", "d1", 1, 10, 1, 0)
            .unwrap(),
        Attribution::Person { id: "alex".into() }
    );
}

#[test]
fn an_agent_keeps_its_role_in_the_chat_and_only_presets_are_stored() {
    let s = team();
    // No role until one is set; the JSON shape of a member without one is unchanged.
    assert!(s
        .chat_members("c1")
        .unwrap()
        .iter()
        .all(|m| m.role.is_none()));
    assert!(s.set_chat_role("c1", "codex", Some("Review")).unwrap());
    let role = |id: &str| {
        s.chat_members("c1")
            .unwrap()
            .into_iter()
            .find(|m| m.id == id)
            .and_then(|m| m.role)
    };
    assert_eq!(role("codex").as_deref(), Some("review"), "stored by id");
    // Re-adding the member without a role keeps it; adding with a role sets it.
    s.add_chat_member(
        "c1",
        &ChatMember::agent(
            "codex",
            "Codex",
            "codex",
            AgentOrigin::AddedBy { by: "alex".into() },
        ),
    )
    .unwrap();
    assert_eq!(role("codex").as_deref(), Some("review"));
    s.add_chat_member(
        "c1",
        &ChatMember {
            role: Some("image generation".into()),
            ..ChatMember::agent(
                "gemini",
                "Gemini CLI",
                "gemini",
                AgentOrigin::AddedBy { by: "alex".into() },
            )
        },
    )
    .unwrap();
    assert_eq!(role("gemini").as_deref(), Some("image"));
    // A name that is not a preset is refused and nothing changes; people have no role; clearing removes it.
    assert!(s.set_chat_role("c1", "codex", Some("pirate")).is_err());
    assert_eq!(role("codex").as_deref(), Some("review"));
    assert!(
        !s.set_chat_role("c1", "alex", Some("lead")).unwrap(),
        "a person has no role"
    );
    assert!(!s.set_chat_role("c1", "nobody", Some("lead")).unwrap());
    assert!(s.set_chat_role("c1", "codex", None).unwrap());
    assert_eq!(role("codex"), None);
}

#[test]
fn an_agent_member_can_pin_an_account_scope_and_usage_records_it() {
    let s = team();
    let mut work = ChatMember::agent(
        "claude-work",
        "Claude Work",
        "claude",
        AgentOrigin::AddedBy { by: "alex".into() },
    );
    work.account = Some("pilot:work".into());
    s.add_chat_member("c1", &work).unwrap();
    let m = s.chat_members("c1").unwrap();
    let stored = m.iter().find(|x| x.id == "claude-work").unwrap();
    assert_eq!(stored.account.as_deref(), Some("pilot:work"));
    // Everyone else has no pin; a member without one keeps the JSON shape it always had.
    assert!(m
        .iter()
        .all(|x| x.id == "claude-work" || x.account.is_none()));
    assert!(
        serde_json::to_value(&m[2])
            .unwrap()
            .get("account")
            .is_none(),
        "no account key without a pin"
    );
    assert_eq!(
        serde_json::to_value(stored).unwrap()["account"],
        "pilot:work"
    );
    // The pin does not move the bill: the owner still pays; the scope says which of their accounts.
    assert_eq!(
        s.record_chat_usage("c1", "claude-work", "d1", 1, 10, 5, 0)
            .unwrap(),
        Attribution::Person { id: "alex".into() }
    );
    let u = s.chat_usage("c1").unwrap();
    assert_eq!(u.len(), 1);
    assert_eq!(
        (u[0].billed_to.as_str(), u[0].account.as_str()),
        ("alex", "pilot:work")
    );
}

#[test]
fn an_unpinned_agent_records_the_scope_chain_and_a_second_pin_its_own_account() {
    let s = team();
    // Same provider, same owner, a different account pin: two plans under one person.
    let mut personal = ChatMember::agent(
        "claude-perso",
        "Claude Personal",
        "claude",
        AgentOrigin::AddedBy { by: "alex".into() },
    );
    personal.account = Some("pilot:personal".into());
    s.add_chat_member("c1", &personal).unwrap();
    s.record_chat_usage("c1", "claude", "d1", 1, 100, 0, 0)
        .unwrap();
    s.record_chat_usage("c1", "claude-perso", "d1", 1, 40, 0, 0)
        .unwrap();
    let u = s.chat_usage("c1").unwrap();
    let rows: Vec<(&str, &str, i64)> = u
        .iter()
        .map(|r| (r.billed_to.as_str(), r.account.as_str(), r.input_tokens))
        .collect();
    // The unpinned member's runs record "" (the scope chain resolves them); the pinned one's their scope.
    assert_eq!(rows, [("alex", "", 100), ("alex", "pilot:personal", 40)]);
}

#[test]
fn a_malformed_account_scope_or_a_pin_on_a_person_is_refused_whole() {
    let s = team();
    for scope in ["team:x", "", "pilot:", "Pilot:a"] {
        let mut bad = ChatMember::agent(
            "ghost",
            "Ghost",
            "claude",
            AgentOrigin::AddedBy { by: "alex".into() },
        );
        bad.account = Some(scope.into());
        assert!(
            s.add_chat_member("c1", &bad).is_err(),
            "scope {scope:?} must be refused"
        );
    }
    let mut p = ChatMember::person("priya", "Priya");
    p.account = Some("global".into());
    assert!(s.add_chat_member("c1", &p).is_err(), "a person has no pin");
    // Nothing was written: the chat still has its four members.
    assert_eq!(s.chat_members("c1").unwrap().len(), 4);
    // Positive controls: the four scope shapes all pin.
    for scope in ["global", "pilot:work", "project:nova", "workspace:ws1"] {
        let mut ok = ChatMember::agent(
            &format!("a-{}", scope.replace(':', "-")),
            "A",
            "claude",
            AgentOrigin::AddedBy { by: "alex".into() },
        );
        ok.account = Some(scope.into());
        s.add_chat_member("c1", &ok).unwrap();
        let m = s.chat_members("c1").unwrap();
        assert_eq!(m.last().unwrap().account.as_deref(), Some(scope));
    }
}

#[test]
fn an_old_store_without_the_account_columns_opens_and_records() {
    let dir = std::env::temp_dir().join(format!("seq-grp-pin-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("s.db");
    {
        let s = Store::open(&path).unwrap();
        s.create_chat("c", "Old").unwrap();
        s.add_chat_member("c", &ChatMember::person("me", "Me"))
            .unwrap();
        s.add_chat_member(
            "c",
            &ChatMember::agent(
                "claude",
                "Claude",
                "claude",
                AgentOrigin::AddedBy { by: "me".into() },
            ),
        )
        .unwrap();
    }
    {
        // The tables as an older store kept them: no `account` anywhere.
        let c = rusqlite::Connection::open(&path).unwrap();
        crate::common::drop_columns(&c, "chat_members", &["account"]);
        crate::common::drop_columns(&c, "chat_usage", &["account"]);
    }
    let s = Store::open(&path).unwrap();
    let m = s.chat_members("c").unwrap();
    assert_eq!(m.len(), 2);
    assert!(m.iter().all(|x| x.account.is_none()));
    s.record_chat_usage("c", "claude", "d1", 1, 5, 1, 0)
        .unwrap();
    assert_eq!(s.chat_usage("c").unwrap()[0].account, "");
    let _ = std::fs::remove_dir_all(&dir);
}
