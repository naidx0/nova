//! The software factory's ticket engine (docs/plans/PLAN-software-factory.md, slice 1): the allowed-transition table,
//! the failure loop, history, persistence and the schema step. Every test sits in `mod tickets` so the gate
//! `cargo test -p sequence-core tickets` selects all of them.
mod tickets {
    use sequence_core::tickets::{
        decide, next_moves, transition, AcceptanceItem, Action, Decision, Link, MoveKind,
        NewTicket, Status, Step, TicketEdit, TicketError, TicketType, MAX_FAILED_ROUNDS,
    };
    use sequence_core::Store;
    use std::collections::BTreeSet;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[test]
    fn ticket_creation_json_valid() {
        use sequence_core::tickets::validate_ticket_creation;
        use serde_json::json;
        for value in [
            json!({"type":"backend", "title":"Build", "spec":""}),
            json!({"type":"ui", "title":"Build", "spec":"Details", "checks":["", "test"], "acceptance":[{"id":"a", "text":"Works", "passes":true}], "role":null, "agent":"", "model":"", "parent":null, "actor":"cli", "extra":1}),
            json!({"type":"docs", "title":"Build", "spec":"", "parent":-1, "acceptance":[{"id":"a", "text":"Works"}]}),
        ] {
            assert!(validate_ticket_creation(&value).is_ok(), "{value}");
        }
    }

    #[test]
    fn ticket_creation_json_errors_name_fields() {
        use sequence_core::tickets::validate_ticket_creation;
        use serde_json::json;
        let schema: serde_json::Value =
            serde_json::from_str(include_str!("../../../docs/schemas/ticket.json")).unwrap();
        assert_eq!(schema["required"], json!(["type", "title", "spec"]));
        assert_eq!(
            schema["properties"]["type"]["enum"],
            json!(["ui", "backend", "test", "docs", "security", "bench"])
        );
        assert_eq!(schema["properties"]["parent"]["minimum"], json!(i64::MIN));
        assert_eq!(schema["properties"]["parent"]["maximum"], json!(i64::MAX));
        assert_eq!(
            schema["properties"]["acceptance"]["items"]["required"],
            json!(["id", "text"])
        );
        let base = json!({"type":"backend", "title":"Build", "spec":""});
        for field in ["type", "title", "spec"] {
            let mut value = base.clone();
            value.as_object_mut().unwrap().remove(field);
            assert!(validate_ticket_creation(&value)
                .unwrap_err()
                .to_string()
                .contains(field));
        }
        for (field, invalid) in [
            ("type", json!("other")),
            ("type", json!(3)),
            ("title", json!("  ")),
            ("title", json!(null)),
            ("spec", json!(false)),
            ("checks", json!([3])),
            ("acceptance", json!([{"id":"", "text":"x"}])),
            ("acceptance", json!([{"id":"a"}])),
            ("acceptance", json!([{"id":"a", "text":"x", "passes":3}])),
            (
                "acceptance",
                json!([{"id":"a", "text":"x"}, {"id":" a ", "text":"y"}]),
            ),
            ("role", json!(3)),
            ("agent", json!(null)),
            ("model", json!([])),
            ("parent", json!(9223372036854775808u64)),
            ("parent", json!(1.5)),
            ("actor", json!(" ")),
            ("actor", json!(false)),
        ] {
            let mut value = base.clone();
            value[field] = invalid;
            assert!(
                validate_ticket_creation(&value)
                    .unwrap_err()
                    .to_string()
                    .contains(field),
                "{value}"
            );
        }
    }

    #[test]
    fn acceptance_item_json_round_trip() {
        let item = sequence_core::tickets::AcceptanceItem {
            id: " item-1 ".into(),
            text: "Works".into(),
            passes: true,
        };
        let json = serde_json::json!({"id": " item-1 ", "text": "Works", "passes": true});
        assert_eq!(serde_json::to_value(&item).unwrap(), json);
        assert_eq!(
            serde_json::from_value::<sequence_core::tickets::AcceptanceItem>(json).unwrap(),
            item
        );
    }

    #[test]
    fn acceptance_contract_validation() {
        use sequence_core::tickets::{validate_acceptance, AcceptanceItem};
        let item = AcceptanceItem {
            id: " one ".into(),
            text: "same".into(),
            passes: false,
        };
        let other = AcceptanceItem {
            id: "two".into(),
            text: "same".into(),
            passes: true,
        };
        let items = vec![item.clone(), other];
        assert!(validate_acceptance(&items).is_ok());
        assert_eq!(items[0], item);
        for (id, text, field) in [
            ("", "text", "acceptance.id"),
            ("  ", "text", "acceptance.id"),
            ("id", "", "acceptance.text"),
            ("id", " \t", "acceptance.text"),
        ] {
            let invalid = AcceptanceItem {
                id: id.into(),
                text: text.into(),
                passes: false,
            };
            assert!(
                matches!(validate_acceptance(&[invalid]), Err(TicketError::Invalid { field: f, .. }) if f == field)
            );
        }
        let duplicate = AcceptanceItem {
            id: "one".into(),
            text: "different".into(),
            passes: true,
        };
        assert!(
            matches!(validate_acceptance(&[item, duplicate]), Err(TicketError::Invalid { field, .. }) if field == "acceptance.id")
        );
    }

    #[test]
    fn acceptance_contract_completion() {
        use sequence_core::tickets::{acceptance_complete, AcceptanceItem};
        let mut item = AcceptanceItem {
            id: "id".into(),
            text: "text".into(),
            passes: true,
        };
        assert!(!acceptance_complete(&[]));
        assert!(acceptance_complete(&[item.clone(), item.clone()]));
        item.passes = false;
        assert!(!acceptance_complete(&[
            AcceptanceItem {
                passes: true,
                ..item.clone()
            },
            item
        ]));
    }

    struct Tmp(PathBuf);
    impl Tmp {
        fn new(tag: &str) -> Tmp {
            static N: AtomicU32 = AtomicU32::new(0);
            let p = std::env::temp_dir().join(format!(
                "seqtickets-{tag}-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Tmp(p)
        }
        fn db(&self) -> PathBuf {
            self.0.join("sequence.db")
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn version(path: &std::path::Path) -> i64 {
        rusqlite::Connection::open(path)
            .unwrap()
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap()
    }

    /// Exhaustive on purpose: a new status does not compile until it has a place here, and the test below then fails
    /// until `Status::ALL` lists it. So the subject set of the table test is every status, derived, not hand-listed.
    fn index(s: Status) -> usize {
        match s {
            Status::Queued => 0,
            Status::Planning => 1,
            Status::Building => 2,
            Status::Checking => 3,
            Status::Gates => 4,
            Status::Review => 5,
            Status::Done => 6,
            Status::Failed => 7,
            Status::NeedsPerson => 8,
            // Changed contract (schema 37): Later, off the line, after the person.
            Status::Later => 9,
        }
    }

    fn new(kind: TicketType, title: &str) -> NewTicket {
        NewTicket {
            kind,
            title: title.into(),
            spec: format!("spec of {title}"),
            checks: vec!["cargo test -p sequence-core tickets".into()],
            acceptance: vec![],
            role: None,
            agent: String::new(),
            model: String::new(),
            parent: None,
            actor: "orchestrator".into(),
        }
    }

    #[test]
    fn acceptance_items_validate_persist_and_round_trip() {
        let tmp = Tmp::new("acceptance");
        let store = Store::open(tmp.db()).unwrap();
        let mut ticket = new(TicketType::Backend, "Acceptance");
        ticket.acceptance = vec![
            AcceptanceItem {
                id: "  build  ".into(),
                text: "  cargo build  ".into(),
                passes: true,
            },
            AcceptanceItem {
                id: "test".into(),
                text: "cargo test".into(),
                passes: true,
            },
        ];
        let filed = store.file_ticket(&ticket).unwrap();
        assert_eq!(
            filed.acceptance,
            [
                AcceptanceItem {
                    id: "build".into(),
                    text: "cargo build".into(),
                    passes: false
                },
                AcceptanceItem {
                    id: "test".into(),
                    text: "cargo test".into(),
                    passes: false
                }
            ]
        );
        drop(store);
        let reopened = Store::open(tmp.db()).unwrap();
        let loaded = reopened.ticket(filed.id).unwrap().unwrap();
        assert_eq!(loaded.acceptance, filed.acceptance);
        assert_eq!(
            serde_json::to_value(&loaded.acceptance).unwrap(),
            serde_json::json!([
                {"id": "build", "text": "cargo build", "passes": false},
                {"id": "test", "text": "cargo test", "passes": false}
            ])
        );

        for (id, text) in [("", "text"), ("id", "  ")] {
            let mut invalid = new(TicketType::Backend, "Invalid");
            invalid.acceptance = vec![AcceptanceItem {
                id: id.into(),
                text: text.into(),
                passes: false,
            }];
            assert!(matches!(
                reopened.file_ticket(&invalid),
                Err(TicketError::Invalid { .. })
            ));
        }
        let mut duplicate = new(TicketType::Backend, "Duplicate");
        duplicate.acceptance = vec![
            AcceptanceItem {
                id: "same".into(),
                text: "one".into(),
                passes: false,
            },
            AcceptanceItem {
                id: "same".into(),
                text: "two".into(),
                passes: false,
            },
        ];
        assert!(matches!(
            reopened.file_ticket(&duplicate),
            Err(TicketError::Invalid { .. })
        ));
        assert_eq!(reopened.ticket_count().unwrap(), 1);
    }

    #[test]
    fn old_ticket_rows_open_with_empty_acceptance() {
        let tmp = Tmp::new("old-ticket-acceptance");
        {
            let c = rusqlite::Connection::open(tmp.db()).unwrap();
            c.execute_batch(
                    "CREATE TABLE tickets(
                       id INTEGER PRIMARY KEY, type TEXT NOT NULL, title TEXT NOT NULL, spec TEXT NOT NULL DEFAULT '',
                       checks TEXT NOT NULL DEFAULT '[]', role TEXT NOT NULL DEFAULT '', agent TEXT NOT NULL DEFAULT '',
                       model TEXT NOT NULL DEFAULT '', status TEXT NOT NULL, links TEXT NOT NULL DEFAULT '[]',
                       retries INTEGER NOT NULL DEFAULT 0, cost_usd REAL, parent_id INTEGER,
                       created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
                     CREATE TABLE ticket_events(
                       id INTEGER PRIMARY KEY, ticket_id INTEGER NOT NULL, at INTEGER NOT NULL,
                       actor TEXT NOT NULL, kind TEXT NOT NULL, from_status TEXT, to_status TEXT NOT NULL,
                       retries INTEGER NOT NULL DEFAULT 0, note TEXT NOT NULL DEFAULT '');
                     INSERT INTO tickets(id,type,title,spec,checks,role,agent,model,status,links,created_at,updated_at)
                     VALUES(7,'backend','Old','spec','[\"old check\"]','','','','queued','[]',1,1);
                     PRAGMA user_version=26;"
                )
                .unwrap();
        }
        let store = Store::open(tmp.db()).unwrap();
        let ticket = store.ticket(7).unwrap().unwrap();
        assert!(ticket.acceptance.is_empty());
        assert_eq!(ticket.checks, ["old check"]);
    }

    #[test]
    fn native_gate_queue_persists_fifo() {
        let tmp = Tmp::new("gate-fifo");
        let s = Store::open(tmp.db()).unwrap();
        let a = s.file_ticket(&new(TicketType::Backend, "first")).unwrap();
        let b = s.file_ticket(&new(TicketType::Backend, "second")).unwrap();
        for id in [a.id, b.id] {
            s.move_ticket(id, Status::Building, &by("builder")).unwrap();
        }
        s.enqueue_native_gate(b.id, "  /work/b  ", " branch-b ")
            .unwrap();
        s.enqueue_native_gate(a.id, " /work/a ", "  branch-a  ")
            .unwrap();
        drop(s);
        let s = Store::open(tmp.db()).unwrap();
        assert_eq!(
            s.native_gate_queue().unwrap(),
            vec![
                (b.id, "/work/b".to_string(), "branch-b".to_string()),
                (a.id, "/work/a".to_string(), "branch-a".to_string()),
            ]
        );
        assert_eq!(s.ticket(a.id).unwrap().unwrap().status, Status::Building);
    }

    #[test]
    fn native_gate_queue_rejects_invalid_entries() {
        let tmp = Tmp::new("gate-invalid");
        let s = Store::open(tmp.db()).unwrap();
        let a = s
            .file_ticket(&new(TicketType::Backend, "building"))
            .unwrap();
        let b = s.file_ticket(&new(TicketType::Backend, "queued")).unwrap();
        s.move_ticket(a.id, Status::Building, &by("builder"))
            .unwrap();
        s.enqueue_native_gate(a.id, "work", "branch").unwrap();
        assert!(matches!(
            s.enqueue_native_gate(999, "work", "branch"),
            Err(TicketError::NoSuchTicket { id: 999 })
        ));
        assert!(s.enqueue_native_gate(b.id, "work", "branch").is_err());
        assert!(s.enqueue_native_gate(a.id, "  ", "branch").is_err());
        assert!(s.enqueue_native_gate(a.id, "work", " ").is_err());
        assert!(s.enqueue_native_gate(a.id, "other", "other").is_err());
        assert_eq!(
            s.native_gate_queue().unwrap(),
            vec![(a.id, "work".to_string(), "branch".to_string())]
        );
    }

    #[test]
    fn native_gate_queue_migrates_v28() {
        let tmp = Tmp::new("gate-migrate");
        let s = Store::open(tmp.db()).unwrap();
        let ticket = s
            .file_ticket(&new(TicketType::Backend, "preserved"))
            .unwrap();
        s.move_ticket(ticket.id, Status::Building, &by("builder"))
            .unwrap();
        let ticket = s.ticket(ticket.id).unwrap().unwrap();
        drop(s);
        let c = rusqlite::Connection::open(tmp.db()).unwrap();
        c.execute_batch("DROP TABLE IF EXISTS native_gate_queue; PRAGMA user_version=28;")
            .unwrap();
        drop(c);
        let s = Store::open(tmp.db()).unwrap();
        assert_eq!(s.ticket(ticket.id).unwrap().unwrap(), ticket);
        assert!(s.native_gate_queue().unwrap().is_empty());
        s.enqueue_native_gate(ticket.id, "work", "branch").unwrap();
        drop(s);
        let s = Store::open(tmp.db()).unwrap();
        assert_eq!(s.ticket(ticket.id).unwrap().unwrap(), ticket);
        assert_eq!(
            s.native_gate_queue().unwrap(),
            vec![(ticket.id, "work".to_string(), "branch".to_string())]
        );
    }

    #[test]
    fn ticket_spec_edit_round_trips_and_preserves_ticket() {
        let tmp = Tmp::new("spec-edit");
        let store = Store::open(tmp.db()).unwrap();
        let filed = store.file_ticket(&new(TicketType::Ui, "Ticket")).unwrap();
        let original = store
            .edit_ticket(
                filed.id,
                &TicketEdit {
                    spec: filed.spec.clone(),
                    role: filed.role.clone(),
                    agent: filed.agent.clone(),
                    model: filed.model.clone(),
                    acceptance: vec![AcceptanceItem {
                        id: "done".into(),
                        text: "Done".into(),
                        passes: true,
                    }],
                },
            )
            .unwrap();
        let spec = "  first line
second line
 ";
        let updated = store.edit_ticket_spec(original.id, spec).unwrap();
        let loaded = store.ticket(original.id).unwrap().unwrap();
        assert_eq!(updated, loaded);
        assert_eq!(loaded.spec, spec);
        assert_eq!(loaded.id, original.id);
        assert_eq!(loaded.checks, original.checks);
        assert_eq!(loaded.acceptance, original.acceptance);
        assert_eq!(loaded.status, original.status);
        assert_eq!(loaded.links, original.links);
        assert_eq!(loaded.history, original.history);
        assert!(loaded.updated_at >= original.updated_at);
        let mut expected = original;
        expected.spec = spec.into();
        expected.updated_at = loaded.updated_at;
        assert_eq!(loaded, expected);
    }

    #[test]
    fn ticket_spec_edit_rejects_missing_ticket() {
        let tmp = Tmp::new("spec-edit-missing");
        let store = Store::open(tmp.db()).unwrap();
        assert!(matches!(
            store.edit_ticket_spec(999, "spec"),
            Err(TicketError::NoSuchTicket { id: 999 })
        ));
    }

    #[test]
    fn retitle_updates_the_existing_ticket_without_adding_history() {
        let tmp = Tmp::new("retitle");
        let store = Store::open(tmp.db()).unwrap();
        let original = store
            .file_ticket(&new(TicketType::Ui, "Old title"))
            .unwrap();
        let updated = store.retitle_ticket(original.id, "  New title  ").unwrap();
        assert_eq!(updated.title, "New title");
        assert_eq!(updated.id, original.id);
        assert_eq!(updated.status, original.status);
        assert_eq!(updated.spec, original.spec);
        assert_eq!(updated.checks, original.checks);
        assert!(updated.updated_at >= original.updated_at);
        assert_eq!(updated.history, original.history);
    }

    #[test]
    fn retitle_rejects_blank_titles_and_unknown_tickets() {
        let tmp = Tmp::new("retitle-errors");
        let store = Store::open(tmp.db()).unwrap();
        let ticket = store.file_ticket(&new(TicketType::Ui, "Title")).unwrap();
        assert!(matches!(
            store.retitle_ticket(ticket.id, "  "),
            Err(TicketError::Invalid { field, .. }) if field == "title"
        ));
        assert!(matches!(
            store.retitle_ticket(999, "Title"),
            Err(TicketError::NoSuchTicket { id: 999 })
        ));
    }

    #[test]
    fn edit_changes_the_fields_but_not_the_title_or_history() {
        let tmp = Tmp::new("edit");
        let store = Store::open(tmp.db()).unwrap();
        let original = store.file_ticket(&new(TicketType::Ui, "Keep me")).unwrap();
        let edit = TicketEdit {
            spec: " New spec ".into(),
            role: "ui-builder".into(),
            agent: "codex".into(),
            model: "gpt-5".into(),
            acceptance: vec![AcceptanceItem {
                id: "a1".into(),
                text: "It opens".into(),
                passes: true,
            }],
        };
        let updated = store.edit_ticket(original.id, &edit).unwrap();
        assert_eq!(
            (
                updated.spec.as_str(),
                updated.role.as_str(),
                updated.agent.as_str(),
                updated.model.as_str()
            ),
            ("New spec", "ui-builder", "codex", "gpt-5")
        );
        assert_eq!(updated.acceptance, edit.acceptance);
        assert_eq!(
            (updated.title, updated.status, updated.history),
            (original.title, original.status, original.history)
        );
        let blank = TicketEdit {
            acceptance: vec![AcceptanceItem {
                id: "a1".into(),
                text: " ".into(),
                passes: false,
            }],
            ..edit.clone()
        };
        assert!(matches!(
            store.edit_ticket(original.id, &blank),
            Err(TicketError::Invalid { .. })
        ));
        assert!(matches!(
            store.edit_ticket(999, &edit),
            Err(TicketError::NoSuchTicket { id: 999 })
        ));
    }

    #[test]
    fn ticket_approvals_round_trip_preserves_ticket() {
        let tmp = Tmp::new("approval-round-trip");
        let store = Store::open(tmp.db()).unwrap();
        let ticket = store.file_ticket(&new(TicketType::Ui, "Approval")).unwrap();
        let edit = TicketEdit {
            spec: "Persist spec".into(),
            role: "ui-builder".into(),
            agent: "".into(),
            model: "".into(),
            acceptance: vec![AcceptanceItem {
                id: "check-1".into(),
                text: "Done".into(),
                passes: true,
            }],
        };
        store.edit_ticket(ticket.id, &edit).unwrap();
        let mut approvals = std::collections::BTreeMap::from([
            ("design".to_string(), true),
            ("security".to_string(), false),
        ]);
        store.set_ticket_approvals(ticket.id, &approvals).unwrap();
        drop(store);
        let store = Store::open(tmp.db()).unwrap();
        assert_eq!(store.ticket_approvals(ticket.id).unwrap(), approvals);
        let loaded = store.ticket(ticket.id).unwrap().unwrap();
        assert_eq!(loaded.spec, edit.spec);
        assert_eq!(loaded.acceptance, edit.acceptance);
        assert!(!approvals.contains_key("unanswered"));
        approvals.insert("design".into(), false);
        store.set_ticket_approvals(ticket.id, &approvals).unwrap();
        assert_eq!(store.ticket_approvals(ticket.id).unwrap(), approvals);
    }

    #[test]
    fn ticket_approvals_migrate_and_reject_invalid() {
        let tmp = Tmp::new("approval-migration");
        let store = Store::open(tmp.db()).unwrap();
        let ticket = store
            .file_ticket(&new(TicketType::Backend, "Old ticket"))
            .unwrap();
        drop(store);
        let conn = rusqlite::Connection::open(tmp.db()).unwrap();
        conn.execute_batch("PRAGMA user_version=33;").unwrap();
        crate::common::drop_columns(&conn, "tickets", &["approvals"]);
        drop(conn);
        let store = Store::open(tmp.db()).unwrap();
        assert!(store.ticket_approvals(ticket.id).unwrap().is_empty());
        assert_eq!(store.ticket(ticket.id).unwrap().unwrap(), ticket);
        assert!(store.ticket_approvals(999).is_err());
        assert!(store
            .set_ticket_approvals(999, &Default::default())
            .is_err());
        assert!(store
            .set_ticket_approvals(
                ticket.id,
                &std::collections::BTreeMap::from([("  ".into(), true)])
            )
            .is_err());
    }

    #[test]
    fn delete_removes_the_ticket_and_its_events_and_frees_its_children() {
        let tmp = Tmp::new("delete");
        let store = Store::open(tmp.db()).unwrap();
        let parent = store.file_ticket(&new(TicketType::Ui, "Parent")).unwrap();
        let mut child = new(TicketType::Ui, "Child");
        child.parent = Some(parent.id);
        let child = store.file_ticket(&child).unwrap();
        store
            .move_ticket(parent.id, Status::Building, &by("builder"))
            .unwrap();
        store
            .enqueue_native_gate(parent.id, "work", "branch")
            .unwrap();
        store.delete_ticket(parent.id).unwrap();
        assert!(store.ticket(parent.id).unwrap().is_none());
        let events: i64 = rusqlite::Connection::open(tmp.db())
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM ticket_events WHERE ticket_id=?1",
                [parent.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(events, 0);
        assert!(store.native_gate_queue().unwrap().is_empty());
        assert_eq!(store.ticket(child.id).unwrap().unwrap().parent, None);
        assert!(matches!(
            store.delete_ticket(parent.id),
            Err(TicketError::NoSuchTicket { .. })
        ));
    }

    fn by(actor: &str) -> Step {
        Step {
            actor: actor.into(),
            ..Step::default()
        }
    }

    fn because(actor: &str, reason: &str) -> Step {
        Step {
            actor: actor.into(),
            note: reason.into(),
            ..Step::default()
        }
    }

    #[test]
    fn every_status_is_listed_once_and_round_trips_through_its_name() {
        assert_eq!(Status::ALL.len(), 10); // Changed contract (schema 37): `later` is the tenth status.
        for (i, s) in Status::ALL.iter().enumerate() {
            assert_eq!(index(*s), i, "{s:?} is out of place in Status::ALL");
            assert_eq!(Status::parse(s.as_str()), Some(*s));
            assert_eq!(
                serde_json::to_value(s).unwrap(),
                serde_json::json!(s.as_str()),
                "the JSON name is the CLI name"
            );
        }
        assert_eq!(Status::NeedsPerson.as_str(), "needs-person");
        assert_eq!(Status::parse("needs_person"), None, "one spelling only");
        for t in TicketType::ALL {
            assert_eq!(TicketType::parse(t.as_str()), Some(t));
        }
        let names: Vec<&str> = TicketType::ALL.iter().map(|t| t.as_str()).collect();
        assert_eq!(
            names,
            ["ui", "backend", "test", "docs", "security", "bench"]
        );
    }

    /// The table, tested as a set: every status against every status, and the allowed set must be exactly this.
    #[test]
    fn the_transition_table_allows_exactly_the_line_and_nothing_else() {
        use MoveKind::*;
        use Status::*;
        let expected: BTreeSet<(Status, Status, MoveKind)> = [
            // The line, one stage forward; planning is optional.
            (Queued, Planning, Advance),
            (Queued, Building, Advance),
            (Planning, Building, Advance),
            (Building, Checking, Advance),
            (Checking, Gates, Advance),
            (Gates, Review, Advance),
            (Review, Done, Advance),
            // A failing check, gate or review returns the work to the builder.
            (Checking, Building, Return),
            (Gates, Building, Return),
            (Review, Building, Return),
            // Any open stage can go to the person.
            (Queued, NeedsPerson, Escalate),
            (Planning, NeedsPerson, Escalate),
            (Building, NeedsPerson, Escalate),
            (Checking, NeedsPerson, Escalate),
            (Gates, NeedsPerson, Escalate),
            (Review, NeedsPerson, Escalate),
            // The person gives it back to the line.
            (NeedsPerson, Queued, Resume),
            (NeedsPerson, Planning, Resume),
            (NeedsPerson, Building, Resume),
            // Changed contract (507 Merge): the person merges work that waited on them; done still needs its commit on main.
            (NeedsPerson, Done, Advance),
            // Anything not finished can be given up.
            (Queued, Failed, Abandon),
            (Planning, Failed, Abandon),
            (Building, Failed, Abandon),
            (Checking, Failed, Abandon),
            (Gates, Failed, Abandon),
            (Review, Failed, Abandon),
            (NeedsPerson, Failed, Abandon),
            // Changed contract (schema 37): Later starts into the queue or is given up; nothing else.
            (Later, Queued, Advance),
            (Later, Failed, Abandon),
        ]
        .into_iter()
        .collect();
        let mut actual = BTreeSet::new();
        let mut pairs = 0;
        for from in Status::ALL {
            for to in Status::ALL {
                pairs += 1;
                if let Some(kind) = transition(from, to) {
                    actual.insert((from, to, kind));
                }
            }
        }
        assert_eq!(pairs, 100, "every pair was asked"); // Changed contract (schema 37): ten statuses.
        assert_eq!(actual, expected);
        // Done and failed are the ends of the line.
        for to in Status::ALL {
            assert_eq!(transition(Done, to), None);
            assert_eq!(transition(Failed, to), None);
        }
    }

    #[test]
    fn a_move_the_table_does_not_allow_is_refused_and_names_the_moves_that_are() {
        let mut refused = 0;
        for from in Status::ALL {
            for to in Status::ALL {
                let got = decide(from, 0, Action::Move(to));
                match transition(from, to) {
                    None => {
                        refused += 1;
                        assert_eq!(
                            got,
                            Err(TicketError::Illegal {
                                id: None,
                                from,
                                to,
                                allowed: next_moves(from)
                            }),
                            "{from:?} -> {to:?}"
                        );
                    }
                    // Back to building only through a failure, which counts the round.
                    Some(MoveKind::Return) => {
                        assert_eq!(got, Err(TicketError::ReturnNeedsFail { id: None, from }))
                    }
                    Some(kind) => assert_eq!(got.map(|d| (d.to, d.kind)), Ok((to, kind))),
                }
            }
        }
        assert_eq!(refused, 100 - 29); // Changed contract (schema 37): ten statuses, two moves from Later; (507) needs-person to done.
                                       // The allowed list is what a move can do: no return edges, nothing from the ends.
        assert_eq!(
            next_moves(Status::Checking),
            [Status::Gates, Status::Failed, Status::NeedsPerson]
        );
        assert!(next_moves(Status::Done).is_empty());
    }

    #[test]
    fn fail_applies_only_where_something_was_checked() {
        for s in Status::ALL {
            let got = decide(s, 0, Action::Fail);
            if matches!(s, Status::Checking | Status::Gates | Status::Review) {
                assert_eq!(
                    got,
                    Ok(Decision {
                        to: Status::Building,
                        kind: MoveKind::Return,
                        retries: 1
                    })
                );
            } else {
                assert_eq!(
                    got,
                    Err(TicketError::NothingToFail {
                        id: None,
                        status: s
                    })
                );
            }
        }
    }

    #[test]
    fn the_second_failed_round_goes_to_the_person_and_a_resume_starts_the_count_again() {
        assert_eq!(MAX_FAILED_ROUNDS, 2);
        // Pure: the first failure goes back to building, the second to the person.
        assert_eq!(
            decide(Status::Review, 1, Action::Fail),
            Ok(Decision {
                to: Status::NeedsPerson,
                kind: MoveKind::Escalate,
                retries: 2
            })
        );
        assert_eq!(
            decide(Status::NeedsPerson, 2, Action::Move(Status::Building)),
            Ok(Decision {
                to: Status::Building,
                kind: MoveKind::Resume,
                retries: 0
            })
        );
        // Through the store, along the line.
        let s = Store::memory_db().unwrap();
        let t = s.file_ticket(&new(TicketType::Backend, "engine")).unwrap();
        for to in [Status::Planning, Status::Building, Status::Checking] {
            s.move_ticket(t.id, to, &by("orchestrator")).unwrap();
        }
        let back = s
            .fail_ticket(t.id, &because("cross-check", "gate red: tickets::history"))
            .unwrap();
        assert_eq!((back.status, back.retries), (Status::Building, 1));
        for to in [Status::Checking, Status::Gates] {
            s.move_ticket(t.id, to, &by("orchestrator")).unwrap();
        }
        let person = s
            .fail_ticket(t.id, &because("gates", "touched: clippy red"))
            .unwrap();
        assert_eq!((person.status, person.retries), (Status::NeedsPerson, 2));
        // It stays with the person: the line cannot take it on by itself.
        assert!(matches!(
            s.move_ticket(t.id, Status::Checking, &by("orchestrator")),
            Err(TicketError::Illegal { .. })
        ));
        assert!(matches!(
            s.fail_ticket(t.id, &because("gates", "again")),
            Err(TicketError::NothingToFail { .. })
        ));
        let resumed = s
            .move_ticket(t.id, Status::Building, &by("person"))
            .unwrap();
        assert_eq!((resumed.status, resumed.retries), (Status::Building, 0));
    }

    #[test]
    fn history_records_every_step_in_order_with_its_actor_time_and_reason() {
        let s = Store::memory_db().unwrap();
        let t = s.file_ticket(&new(TicketType::Ui, "board")).unwrap();
        assert_eq!(t.status, Status::Queued);
        assert_eq!(t.role, "ui-builder", "the plan's role for the type");
        s.move_ticket(t.id, Status::Building, &by("orchestrator"))
            .unwrap();
        s.move_ticket(t.id, Status::Checking, &by("builder"))
            .unwrap();
        s.fail_ticket(t.id, &because("reviewer", "no screenshot"))
            .unwrap();
        s.move_ticket(
            t.id,
            Status::NeedsPerson,
            &because("orchestrator", "owner call"),
        )
        .unwrap();
        let t = s.move_ticket(t.id, Status::Failed, &by("person")).unwrap();
        type Event<'a> = (MoveKind, Option<Status>, Status, &'a str, u32, &'a str);
        let got: Vec<Event> = t
            .history
            .iter()
            .map(|e| {
                (
                    e.kind,
                    e.from,
                    e.to,
                    e.actor.as_str(),
                    e.retries,
                    e.note.as_str(),
                )
            })
            .collect();
        use MoveKind::*;
        use Status::*;
        assert_eq!(
            got,
            [
                (Filed, None, Queued, "orchestrator", 0, ""),
                (Advance, Some(Queued), Building, "orchestrator", 0, ""),
                (Advance, Some(Building), Checking, "builder", 0, ""),
                (
                    Return,
                    Some(Checking),
                    Building,
                    "reviewer",
                    1,
                    "no screenshot"
                ),
                (
                    Escalate,
                    Some(Building),
                    NeedsPerson,
                    "orchestrator",
                    1,
                    "owner call"
                ),
                (Abandon, Some(NeedsPerson), Failed, "person", 1, ""),
            ]
        );
        assert!(t.history.windows(2).all(|w| w[0].at <= w[1].at));
        assert!(t.history.windows(2).all(|w| w[0].id < w[1].id));
        assert_eq!(t.updated_at, t.history.last().unwrap().at);
        // An end is an end.
        assert!(s.move_ticket(t.id, Status::Queued, &by("person")).is_err());
        assert_eq!(s.ticket(t.id).unwrap().unwrap().history.len(), 6);
    }

    #[test]
    fn a_refused_step_changes_nothing_and_a_step_whose_history_write_fails_is_rolled_back() {
        let tmp = Tmp::new("tx");
        let s = Store::open(tmp.db()).unwrap();
        let t = s.file_ticket(&new(TicketType::Docs, "readme")).unwrap();
        let before = s.ticket(t.id).unwrap().unwrap();
        assert!(s
            .move_ticket(t.id, Status::Done, &by("orchestrator"))
            .is_err());
        assert!(s.fail_ticket(t.id, &because("gates", "red")).is_err());
        assert_eq!(s.ticket(t.id).unwrap().unwrap(), before);
        // The history row is written after the ticket row: if it cannot be written, the status change must not stay.
        let c = rusqlite::Connection::open(tmp.db()).unwrap();
        c.execute_batch(
            "CREATE TRIGGER no_advance BEFORE INSERT ON ticket_events WHEN NEW.kind='advance'
             BEGIN SELECT RAISE(ABORT, 'history is full'); END;",
        )
        .unwrap();
        let err = s
            .move_ticket(
                t.id,
                Status::Planning,
                &Step {
                    actor: "orchestrator".into(),
                    links: vec![Link::new("branch", "feat/x")],
                    cost_usd: Some(1.5),
                    ..Step::default()
                },
            )
            .unwrap_err();
        assert!(matches!(err, TicketError::Store { .. }), "{err:?}");
        assert_eq!(s.ticket(t.id).unwrap().unwrap(), before);
        // Control: without the trigger the same step goes through.
        c.execute_batch("DROP TRIGGER no_advance").unwrap();
        let moved = s
            .move_ticket(t.id, Status::Planning, &by("orchestrator"))
            .unwrap();
        assert_eq!(moved.status, Status::Planning);
    }

    #[test]
    fn a_ticket_with_links_cost_and_a_parent_is_the_same_after_reopening_the_store() {
        let tmp = Tmp::new("reopen");
        let (parent, child) = {
            let s = Store::open(tmp.db()).unwrap();
            let p = s.file_ticket(&new(TicketType::Backend, "engine")).unwrap();
            assert_eq!(p.cost_usd, None, "nothing recorded is unpriced, never $0");
            let mut n = new(TicketType::Test, "flaky reopen test");
            n.parent = Some(p.id);
            n.checks = vec![
                "cargo test -p sequence-core tickets".into(),
                "  ".into(),
                "verify touched".into(),
            ];
            n.agent = "claude".into();
            n.model = "sonnet-5.5".into();
            n.role = Some("test-fixer".into());
            let c = s.file_ticket(&n).unwrap();
            assert_eq!(
                c.checks,
                ["cargo test -p sequence-core tickets", "verify touched"]
            );
            s.move_ticket(
                c.id,
                Status::Building,
                &Step {
                    actor: "orchestrator".into(),
                    links: vec![
                        Link::new("branch", "feat/fix"),
                        Link::new("worktree", "C:/w/fix"),
                    ],
                    cost_usd: Some(0.5),
                    model: Some("opus-5.5".into()),
                    ..Step::default()
                },
            )
            .unwrap();
            let c = s
                .move_ticket(
                    c.id,
                    Status::Checking,
                    &Step {
                        actor: "builder".into(),
                        links: vec![
                            Link::new("commit", "abc123"),
                            Link::new("branch", "feat/fix"),
                        ],
                        cost_usd: Some(0.25),
                        ..Step::default()
                    },
                )
                .unwrap();
            assert_eq!(
                c.links,
                [
                    Link::new("branch", "feat/fix"),
                    Link::new("worktree", "C:/w/fix"),
                    Link::new("commit", "abc123")
                ],
                "a link already there is not added twice"
            );
            assert_eq!(c.cost_usd, Some(0.75));
            assert_eq!((c.agent.as_str(), c.model.as_str()), ("claude", "opus-5.5"));
            (p, c)
        };
        let s = Store::open(tmp.db()).unwrap();
        assert_eq!(s.ticket(child.id).unwrap().unwrap(), child);
        assert_eq!(s.ticket(parent.id).unwrap().unwrap(), parent);
        assert_eq!(child.parent, Some(parent.id));
        let all = s.tickets(None).unwrap();
        assert_eq!(all, [parent.clone(), child.clone()]);
        assert_eq!(s.tickets(Some(Status::Checking)).unwrap(), [child]);
        assert_eq!(s.tickets(Some(Status::Queued)).unwrap(), [parent]);
        assert!(s.tickets(Some(Status::Done)).unwrap().is_empty());
        assert_eq!(s.ticket(999).unwrap(), None);
    }

    #[test]
    fn filing_and_stepping_refuse_bad_input() {
        let s = Store::memory_db().unwrap();
        let mut n = new(TicketType::Security, "  ");
        assert!(matches!(
            s.file_ticket(&n),
            Err(TicketError::Invalid { ref field, .. }) if field == "title"
        ));
        n.title = "audit".into();
        n.parent = Some(42);
        assert_eq!(s.file_ticket(&n), Err(TicketError::NoSuchTicket { id: 42 }));
        n.parent = None;
        n.actor = String::new();
        assert!(matches!(
            s.file_ticket(&n),
            Err(TicketError::Invalid { ref field, .. }) if field == "actor"
        ));
        n.actor = "person".into();
        let t = s.file_ticket(&n).unwrap();
        assert_eq!(t.role, "security-reviewer");
        assert!(s.tickets(None).unwrap().len() == 1, "nothing half-filed");
        assert_eq!(
            s.move_ticket(77, Status::Planning, &by("x")),
            Err(TicketError::NoSuchTicket { id: 77 })
        );
        for to in [Status::Building, Status::Checking] {
            s.move_ticket(t.id, to, &by("orchestrator")).unwrap();
        }
        assert!(matches!(
            s.fail_ticket(t.id, &because("gates", "   ")),
            Err(TicketError::Invalid { ref field, .. }) if field == "reason"
        ));
        for (link, cost) in [
            (Link::new("", "v"), None),
            (Link::new("Branch Name", "v"), None),
            (Link::new("branch", " "), None),
            (Link::new("branch", "ok"), Some(-1.0)),
            (Link::new("branch", "ok"), Some(f64::NAN)),
        ] {
            let step = Step {
                actor: "orchestrator".into(),
                links: vec![link.clone()],
                cost_usd: cost,
                ..Step::default()
            };
            assert!(
                matches!(
                    s.move_ticket(t.id, Status::Gates, &step),
                    Err(TicketError::Invalid { .. })
                ),
                "{link:?} {cost:?}"
            );
        }
        let t = s.ticket(t.id).unwrap().unwrap();
        assert_eq!(
            (t.status, t.retries, t.history.len()),
            (Status::Checking, 0, 3)
        );
    }

    /// The schema step: a database from before tickets (24, and 25 from the lane that took that number) upgrades to the
    /// current version keeping its rows, and its tickets work.
    #[test]
    fn an_older_store_gains_the_tickets_tables_and_keeps_its_rows() {
        for old in [24, 25] {
            let tmp = Tmp::new("migrate");
            let thread = {
                let s = Store::open(tmp.db()).unwrap();
                let id = s.create_thread("kept chat", "claude", None).unwrap();
                s.add_message(id, "user", "text", "hello").unwrap();
                s.remember("p", "k", "kept note", "claude").unwrap();
                id
            };
            let current = version(&tmp.db());
            assert_eq!(current, crate::common::current_schema_version());
            {
                let c = rusqlite::Connection::open(tmp.db()).unwrap();
                c.execute_batch(&format!(
                    "DROP TABLE ticket_events; DROP TABLE tickets; PRAGMA user_version={old};"
                ))
                .unwrap();
                let has: i64 = c
                    .query_row(
                        "SELECT count(*) FROM sqlite_master WHERE name IN ('tickets','ticket_events')",
                        [],
                        |r| r.get(0),
                    )
                    .unwrap();
                assert_eq!(has, 0, "the old store has no tickets tables");
            }
            let s = Store::open(tmp.db()).unwrap();
            assert_eq!(version(&tmp.db()), current, "from {old}");
            assert_eq!(s.thread(thread).unwrap().unwrap().title, "kept chat");
            assert_eq!(s.messages(thread, 0, 10).unwrap().len(), 1);
            assert_eq!(s.recall("kept", 5).unwrap()[0].body, "kept note");
            let t = s
                .file_ticket(&new(TicketType::Bench, "hard bench"))
                .unwrap();
            assert_eq!(s.tickets(None).unwrap(), [t]);
            drop(s);
            // Opening again at the current version keeps the tickets (the step is not repeated over them).
            let s = Store::open(tmp.db()).unwrap();
            assert_eq!(s.tickets(None).unwrap().len(), 1);
        }
    }

    #[test]
    fn factory_queue_persists_fifo() {
        let tmp = Tmp::new("queue-fifo");
        let entries = {
            let s = Store::open(tmp.db()).unwrap();
            let a = s.file_ticket(&new(TicketType::Backend, "a")).unwrap();
            let b = s.file_ticket(&new(TicketType::Backend, "b")).unwrap();
            for id in [a.id, b.id] {
                for status in [Status::Building, Status::Checking] {
                    s.move_ticket(id, status, &by("builder")).unwrap();
                }
            }
            s.enqueue_factory(b.id, "/work/b", "branch-b").unwrap();
            s.enqueue_factory(a.id, "/work/a", "branch-a").unwrap();
            let entries = s.factory_queue().unwrap();
            assert_eq!(
                entries.iter().map(|e| e.ticket_id).collect::<Vec<_>>(),
                [b.id, a.id]
            );
            assert!(entries[0].id < entries[1].id);
            assert_eq!(
                (&*entries[0].worktree, &*entries[0].branch),
                ("/work/b", "branch-b")
            );
            entries
        };
        assert_eq!(
            Store::open(tmp.db()).unwrap().factory_queue().unwrap(),
            entries
        );
    }

    #[test]
    fn factory_queue_rejects_invalid() {
        let tmp = Tmp::new("queue-invalid");
        let s = Store::open(tmp.db()).unwrap();
        let a = s.file_ticket(&new(TicketType::Backend, "a")).unwrap();
        let b = s.file_ticket(&new(TicketType::Backend, "b")).unwrap();
        for status in [Status::Building, Status::Checking] {
            s.move_ticket(a.id, status, &by("builder")).unwrap();
        }
        assert_eq!(
            s.enqueue_factory(999, "/work", "branch"),
            Err(TicketError::NoSuchTicket { id: 999 })
        );
        assert!(matches!(
            s.enqueue_factory(b.id, "/work", "branch"),
            Err(TicketError::Invalid { .. })
        ));
        assert!(matches!(
            s.enqueue_factory(a.id, "  ", "branch"),
            Err(TicketError::Invalid { .. })
        ));
        assert!(matches!(
            s.enqueue_factory(a.id, "/work", "  "),
            Err(TicketError::Invalid { .. })
        ));
        assert!(s.factory_queue().unwrap().is_empty());
        s.enqueue_factory(a.id, "/work", "branch").unwrap();
        let before = s.factory_queue().unwrap();
        assert!(matches!(
            s.enqueue_factory(a.id, "/other", "other"),
            Err(TicketError::Invalid { .. })
        ));
        assert_eq!(s.factory_queue().unwrap(), before);
    }

    #[test]
    fn factory_queue_migrates_existing_store() {
        let tmp = Tmp::new("queue-migrate");
        let ticket = {
            let s = Store::open(tmp.db()).unwrap();
            let t = s.file_ticket(&new(TicketType::Backend, "kept")).unwrap();
            for status in [Status::Building, Status::Checking] {
                s.move_ticket(t.id, status, &by("builder")).unwrap();
            }
            s.ticket(t.id).unwrap().unwrap()
        };
        let c = rusqlite::Connection::open(tmp.db()).unwrap();
        c.execute_batch("DROP TABLE IF EXISTS factory_queue; PRAGMA user_version=28;")
            .unwrap();
        drop(c);
        let s = Store::open(tmp.db()).unwrap();
        assert_eq!(s.ticket(ticket.id).unwrap().unwrap(), ticket);
        s.enqueue_factory(ticket.id, "/work", "branch").unwrap();
        assert_eq!(s.factory_queue().unwrap()[0].ticket_id, ticket.id);
    }
}
