//! The factory store setting (ticket 93, docs/research/nightly/2026-10-31/council-factory.md): the path of the database the
//! software factory's tickets live in, kept beside the app's other settings and checked before it is saved; and the events
//! read the Factory page's log pages over. Every store here is a temp file; nothing of the person's is opened.
mod factory_store {
    use sequence_core::factorystore;
    use sequence_core::tickets::{MoveKind, NewTicket, Status, Step, TicketType};
    use sequence_core::Store;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    struct Tmp(PathBuf);
    impl Tmp {
        fn new(tag: &str) -> Tmp {
            static N: AtomicU32 = AtomicU32::new(0);
            let p = std::env::temp_dir().join(format!(
                "seqfactorystore-{tag}-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Tmp(p)
        }
        fn db(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
        fn setting(&self) -> PathBuf {
            factorystore::setting_path(&self.0)
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn version(path: &Path) -> i64 {
        rusqlite::Connection::open(path)
            .unwrap()
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap()
    }

    fn file(s: &Store, title: &str) -> i64 {
        s.file_ticket(&NewTicket {
            kind: TicketType::Ui,
            title: title.into(),
            spec: String::new(),
            checks: vec![],
            acceptance: vec![],
            role: None,
            agent: "claude".into(),
            model: "m".into(),
            parent: None,
            actor: "cli".into(),
        })
        .unwrap()
        .id
    }

    fn step(actor: &str, note: &str) -> Step {
        Step {
            actor: actor.into(),
            note: note.into(),
            ..Step::default()
        }
    }

    #[test]
    fn the_setting_round_trips_and_clears() {
        let t = Tmp::new("round");
        let db = t.db("factory.db");
        Store::open(&db).unwrap();
        assert_eq!(factorystore::load(&t.setting()).unwrap(), None, "unset");
        let saved = factorystore::save(&t.setting(), &db).unwrap();
        assert!(saved.is_absolute(), "{saved:?}");
        assert_eq!(factorystore::load(&t.setting()).unwrap(), Some(saved));
        assert_eq!(
            t.setting().file_name().unwrap(),
            "factory.json",
            "next to the other settings files in the data folder"
        );
        assert!(factorystore::clear(&t.setting()).unwrap(), "it was set");
        assert_eq!(factorystore::load(&t.setting()).unwrap(), None);
        assert!(!factorystore::clear(&t.setting()).unwrap(), "already clear");
    }

    #[test]
    fn a_path_that_is_not_a_readable_sequence_store_is_refused_and_nothing_is_saved() {
        let t = Tmp::new("refuse");
        let missing = t.db("nope.db");
        let e = factorystore::save(&t.setting(), &missing).unwrap_err();
        assert!(e.contains("does not exist"), "{e}");
        assert!(
            !missing.exists(),
            "checking never creates the store it was pointed at"
        );
        let e = factorystore::save(&t.setting(), &t.0).unwrap_err();
        assert!(e.contains("not a file"), "{e}");
        let text = t.db("notes.txt");
        std::fs::write(&text, "hello").unwrap();
        let e = factorystore::save(&t.setting(), &text).unwrap_err();
        assert!(e.contains("not a Sequence store"), "{e}");
        let other = t.db("other.db");
        rusqlite::Connection::open(&other)
            .unwrap()
            .execute_batch("CREATE TABLE notes(a); INSERT INTO notes VALUES(1);")
            .unwrap();
        let e = factorystore::save(&t.setting(), &other).unwrap_err();
        assert!(e.contains("not a Sequence store"), "{e}");
        let e = factorystore::save(&t.setting(), Path::new("")).unwrap_err();
        assert!(e.contains("no path"), "{e}");
        assert!(
            !t.setting().exists(),
            "every refusal left the setting alone"
        );
        // Positive control: a real store passes the same check.
        let good = t.db("good.db");
        Store::open(&good).unwrap();
        factorystore::save(&t.setting(), &good).unwrap();
    }

    #[test]
    fn saving_does_not_migrate_the_store() {
        let t = Tmp::new("nomigrate");
        let db = t.db("old.db");
        let s = Store::open(&db).unwrap();
        drop(s);
        rusqlite::Connection::open(&db)
            .unwrap()
            .execute_batch("PRAGMA user_version=26;")
            .unwrap();
        factorystore::save(&t.setting(), &db).unwrap();
        assert_eq!(
            version(&db),
            26,
            "the schema is brought forward by the app on open, not by the check"
        );
        // And the app's open does bring it forward, so the setting can point at an older factory.
        Store::open(&db).unwrap();
        assert!(version(&db) > 26);
    }

    #[test]
    fn an_unreadable_setting_is_an_error_never_the_default_store() {
        let t = Tmp::new("corrupt");
        std::fs::write(t.setting(), "{ not json").unwrap();
        let e = factorystore::load(&t.setting()).unwrap_err();
        assert!(
            e.contains("factory.json") && e.contains("--clear"),
            "says what to do: {e}"
        );
        std::fs::write(t.setting(), r#"{"path":""}"#).unwrap();
        assert!(factorystore::load(&t.setting()).is_err(), "an empty path");
        // The way out works on a broken file.
        assert!(factorystore::clear(&t.setting()).unwrap());
        assert_eq!(factorystore::load(&t.setting()).unwrap(), None);
    }

    #[test]
    fn events_page_newest_first_across_a_page_boundary_without_gaps_or_repeats() {
        let s = Store::memory_db().unwrap();
        let (a, b, c) = (file(&s, "Alpha"), file(&s, "Beta"), file(&s, "Gamma"));
        s.move_ticket(a, Status::Building, &step("builder", "go"))
            .unwrap();
        s.move_ticket(b, Status::Building, &step("builder", ""))
            .unwrap();
        s.move_ticket(a, Status::Checking, &step("builder", ""))
            .unwrap();
        s.fail_ticket(a, &step("orchestrator", "2 tests failed"))
            .unwrap();
        s.move_ticket(c, Status::Planning, &step("person", ""))
            .unwrap();
        // 3 filed + 5 steps.
        let all: Vec<i64> = {
            let p = s.factory_events(None, 100).unwrap();
            assert_eq!(p.next_before, None, "everything fits one page");
            p.events.iter().map(|e| e.id).collect()
        };
        assert_eq!(all.len(), 8);
        assert!(all.windows(2).all(|w| w[0] > w[1]), "newest first: {all:?}");
        // Pages of 3 (8 = 3 + 3 + 2), of 4 (8 = 4 + 4, the boundary lands exactly on the end), and others.
        for size in [3usize, 4, 1, 7, 8] {
            let mut seen = vec![];
            let mut before = None;
            let mut pages = 0;
            loop {
                let p = s.factory_events(before, size).unwrap();
                assert!(p.events.len() <= size);
                seen.extend(p.events.iter().map(|e| e.id));
                pages += 1;
                assert!(pages < 20, "paging ends");
                match p.next_before {
                    Some(n) => {
                        assert_eq!(
                            Some(n),
                            p.events.last().map(|e| e.id),
                            "the cursor is the last id of the page"
                        );
                        before = Some(n);
                    }
                    None => break,
                }
            }
            assert_eq!(seen, all, "page size {size}");
        }
        // A page that ends exactly at the end says so (no empty last page).
        let p = s.factory_events(None, 8).unwrap();
        assert_eq!(p.next_before, None);
        let p = s.factory_events(None, 7).unwrap();
        assert!(p.next_before.is_some());
    }

    #[test]
    fn an_event_carries_its_ticket_and_what_changed() {
        let s = Store::memory_db().unwrap();
        let a = file(&s, "Alpha");
        s.move_ticket(a, Status::Building, &step("builder", "picked up"))
            .unwrap();
        s.move_ticket(a, Status::Checking, &step("builder", ""))
            .unwrap();
        s.fail_ticket(a, &step("orchestrator", "2 tests failed"))
            .unwrap();
        let p = s.factory_events(None, 10).unwrap();
        let e = &p.events[0];
        assert_eq!(
            (e.ticket_id, e.ticket_title.as_str(), e.actor.as_str()),
            (a, "Alpha", "orchestrator")
        );
        assert_eq!(
            (e.kind, e.from, e.to),
            (MoveKind::Return, Some(Status::Checking), Status::Building)
        );
        assert_eq!(e.note, "2 tests failed");
        let j = serde_json::to_value(&p).unwrap();
        for k in [
            "id",
            "ticket_id",
            "ticket_title",
            "at",
            "actor",
            "kind",
            "from",
            "to",
            "note",
        ] {
            assert!(j["events"][0].get(k).is_some(), "wire field {k}");
        }
        assert_eq!(j["events"][0]["kind"], "return");
        assert_eq!(j["events"][0]["from"], "checking");
        assert!(j["next_before"].is_null());
        let filed = p.events.last().unwrap();
        assert_eq!((filed.kind, filed.from), (MoveKind::Filed, None));
        assert!(serde_json::to_value(filed).unwrap()["from"].is_null());
        // `before` is exclusive, and the first page starts at the newest id.
        let rest = s.factory_events(Some(e.id), 10).unwrap();
        assert!(rest.events.iter().all(|x| x.id < e.id));
        assert_eq!(s.factory_events(None, 1).unwrap().events[0].id, e.id);
    }

    #[test]
    fn empty_store_has_no_events_and_a_zero_limit_is_one_row() {
        let s = Store::memory_db().unwrap();
        let p = s.factory_events(None, 50).unwrap();
        assert!(p.events.is_empty() && p.next_before.is_none());
        assert_eq!(s.ticket_count().unwrap(), 0);
        file(&s, "Alpha");
        file(&s, "Beta");
        assert_eq!(s.ticket_count().unwrap(), 2);
        assert_eq!(
            s.factory_events(None, 0).unwrap().events.len(),
            1,
            "a limit below 1 is read as 1, so a page always moves"
        );
    }

    #[test]
    fn rule_from_failure_preserves_event_and_parent() {
        let s = Store::memory_db().unwrap();
        let id = file(&s, "Source");
        let source = s
            .move_ticket(id, Status::Failed, &step("reviewer", "failure evidence"))
            .unwrap();
        let event = source.history.last().unwrap();
        let rule = s.file_rule_from_failure(id, event.id, "owner").unwrap();
        assert_eq!(rule.kind, TicketType::Test);
        assert_eq!(rule.title, "Make this a rule: Source");
        assert_eq!(rule.status, Status::Queued);
        assert_eq!(rule.parent, Some(id));
        assert_eq!(rule.role, TicketType::Test.default_role());
        assert!(rule.agent.is_empty() && rule.model.is_empty() && rule.checks.is_empty());
        assert_eq!(rule.history[0].actor, "owner");
        for evidence in [
            format!("Source ticket: {id}"),
            format!("Event: {}", event.id),
            format!("Timestamp: {}", event.at),
            format!("Actor: {}", event.actor),
            format!("Kind: {}", event.kind.as_str()),
            format!("Failure note: {}", event.note),
        ] {
            assert!(
                rule.spec.contains(&evidence),
                "missing {evidence}: {}",
                rule.spec
            );
        }
    }

    #[test]
    fn rule_from_failure_rejects_missing_or_nonfailure_event() {
        let s = Store::memory_db().unwrap();
        let id = file(&s, "Source");
        let other = file(&s, "Other");
        let event = s.ticket(id).unwrap().unwrap().history[0].id;
        let other_event = s
            .move_ticket(other, Status::Failed, &step("reviewer", "failed"))
            .unwrap()
            .history
            .last()
            .unwrap()
            .id;
        let count = s.ticket_count().unwrap();
        assert!(s.file_rule_from_failure(9999, event, "owner").is_err());
        assert!(s.file_rule_from_failure(id, other_event, "owner").is_err());
        assert!(s.file_rule_from_failure(id, 9999, "owner").is_err());
        assert!(s.file_rule_from_failure(id, event, "owner").is_err());
        assert_eq!(s.ticket_count().unwrap(), count);
    }

    #[test]
    fn factory_tickets_are_isolated_and_legacy_tickets_stay_unscoped() {
        let s = Store::memory_db().unwrap();
        let new = |title: &str| NewTicket {
            kind: TicketType::Ui,
            title: title.into(),
            spec: String::new(),
            checks: vec![],
            acceptance: vec![],
            role: None,
            agent: "claude".into(),
            model: "m".into(),
            parent: None,
            actor: "cli".into(),
        };
        let a = s.file_ticket_for_factory(&new("A"), "alpha").unwrap().id;
        let b = s.file_ticket_for_factory(&new("B"), "beta").unwrap().id;
        let legacy = file(&s, "Legacy");
        let alpha = s.tickets_for_factory("alpha", None).unwrap();
        assert_eq!(alpha.iter().map(|t| t.id).collect::<Vec<_>>(), [a]);
        assert_eq!(alpha[0].history.len(), 1, "its filed event");
        let beta = s.tickets_for_factory("beta", None).unwrap();
        assert_eq!(beta.iter().map(|t| t.id).collect::<Vec<_>>(), [b]);
        assert!(s
            .tickets_for_factory("alpha", Some(Status::Building))
            .unwrap()
            .is_empty());
        assert_eq!(
            s.tickets_for_factory("alpha", Some(Status::Queued))
                .unwrap()
                .len(),
            1
        );
        assert!(s.tickets_for_factory("gamma", None).unwrap().is_empty());
        let all: Vec<i64> = s.tickets(None).unwrap().iter().map(|t| t.id).collect();
        assert_eq!(all, [a, b, legacy]);
        assert!(s.file_ticket_for_factory(&new("C"), " ").is_err());
    }
}
