//! The software factory board (docs/plans/PLAN-software-factory.md, slice 2): reader columns, time in stage, the last
//! return note and the needs-you rules, each with a case that produces it and one that does not. Every test sits in
//! `mod factory` so `cargo test -p sequence-core factory` selects all of them.
mod factory {
    use sequence_core::control::NewGateRun;
    use sequence_core::factory::{
        apply_hygiene, branch_of, commit_on_main, duration, live_checks, parse_report,
        plan_hygiene, refuse_done_off_main, stage_since, step_key, stuck_reason, view, view_live,
        BranchCheck, Group, HygieneFix, LiveCheck, NeedAction, NeedKind, LIVE_FILE, PERSON,
        SILENT_AFTER_MS, SLOW_FACTOR, SLOW_FLOOR_MS, STUCK_AFTER_MS,
    };
    use sequence_core::process::hide_console;
    use sequence_core::tickets::{
        next_moves, transition, HistoryEvent, Link, MoveKind, NewTicket, Status, Step, Ticket,
        TicketError, TicketType, MAX_FAILED_ROUNDS,
    };
    use sequence_core::Store;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::atomic::{AtomicU32, Ordering};

    const MIN: i64 = 60_000;
    const HOUR: i64 = 60 * MIN;
    /// A fixed clock: the pure rules never read the real one.
    const T0: i64 = 1_800_000_000_000;

    #[test]
    fn allowed_transition_table_matches_every_status_pair() {
        use MoveKind::{Abandon, Advance, Escalate, Resume, Return};
        use Status::*;

        let allowed = [
            (Queued, Planning, Advance),
            (Queued, Building, Advance),
            (Planning, Building, Advance),
            (Building, Checking, Advance),
            (Checking, Gates, Advance),
            (Gates, Review, Advance),
            (Review, Done, Advance),
            (Checking, Building, Return),
            (Gates, Building, Return),
            (Review, Building, Return),
            (Queued, NeedsPerson, Escalate),
            (Planning, NeedsPerson, Escalate),
            (Building, NeedsPerson, Escalate),
            (Checking, NeedsPerson, Escalate),
            (Gates, NeedsPerson, Escalate),
            (Review, NeedsPerson, Escalate),
            (NeedsPerson, Queued, Resume),
            (NeedsPerson, Planning, Resume),
            (NeedsPerson, Building, Resume),
            // Changed contract (507 Merge): the person merges work that waited on them; done still needs its commit on main.
            (NeedsPerson, Done, Advance),
            (Queued, Failed, Abandon),
            (Planning, Failed, Abandon),
            (Building, Failed, Abandon),
            (Checking, Failed, Abandon),
            (Gates, Failed, Abandon),
            (Review, Failed, Abandon),
            (NeedsPerson, Failed, Abandon),
            // Changed contract (schema 37): Later is parked off the line; it starts into the queue or is given up.
            (Later, Queued, Advance),
            (Later, Failed, Abandon),
        ];

        for from in Status::ALL {
            for to in Status::ALL {
                let expected = allowed
                    .iter()
                    .find(|&&(source, destination, _)| source == from && destination == to)
                    .map(|&(_, _, kind)| kind);
                assert_eq!(transition(from, to), expected, "{from} -> {to}");
            }
        }
    }

    /// A ticket built event by event, the way the store would write it, at the times a test names.
    struct B(Ticket);
    impl B {
        fn new(id: i64, at: i64) -> B {
            B(Ticket {
                id,
                kind: TicketType::Ui,
                title: format!("Ticket {id}"),
                spec: String::new(),
                checks: vec![],
                acceptance: vec![],
                role: String::new(),
                agent: String::new(),
                model: String::new(),
                status: Status::Queued,
                links: vec![],
                retries: 0,
                cost_usd: None,
                parent: None,
                created_at: at,
                updated_at: at,
                // Changed contract (schema 37): the redesign's ticket fields, unset here.
                priority: None,
                pilot: None,
                prompt: None,
                spec_by: None,
                history: vec![HistoryEvent {
                    id: 1,
                    at,
                    actor: "cli".into(),
                    kind: MoveKind::Filed,
                    from: None,
                    to: Status::Queued,
                    retries: 0,
                    note: String::new(),
                }],
            })
        }
        fn push(mut self, to: Status, kind: MoveKind, at: i64, retries: u32, note: &str) -> B {
            let from = self.0.status;
            let id = self.0.history.len() as i64 + 1;
            self.0.history.push(HistoryEvent {
                id,
                at,
                actor: "orchestrator".into(),
                kind,
                from: Some(from),
                to,
                retries,
                note: note.into(),
            });
            self.0.status = to;
            self.0.retries = retries;
            self.0.updated_at = at;
            self
        }
        /// A move the table allows (not a return).
        fn to(self, to: Status, at: i64) -> B {
            let kind = transition(self.0.status, to).expect("a move the table allows");
            assert_ne!(kind, MoveKind::Return, "returns go through back()");
            let r = if kind == MoveKind::Resume {
                0
            } else {
                self.0.retries
            };
            self.push(to, kind, at, r, "")
        }
        /// A failed check, gate or review: back to building with a reason, one failed round.
        fn back(self, at: i64, note: &str) -> B {
            let r = self.0.retries + 1;
            self.push(Status::Building, MoveKind::Return, at, r, note)
        }
        /// The last failed round: to the person.
        fn escalated(self, at: i64, note: &str) -> B {
            let r = self.0.retries + 1;
            self.push(Status::NeedsPerson, MoveKind::Escalate, at, r, note)
        }
        fn note(mut self, note: &str) -> B {
            self.0.history.last_mut().unwrap().note = note.into();
            self
        }
        fn by(mut self, actor: &str) -> B {
            self.0.history.last_mut().unwrap().actor = actor.into();
            self
        }
        fn branch(mut self, b: &str) -> B {
            self.0.links.push(Link::new("branch", b));
            self
        }
        fn parent(mut self, p: i64) -> B {
            self.0.parent = Some(p);
            self
        }
        fn t(self) -> Ticket {
            self.0
        }
    }

    /// A ticket that reached `st` along the line, the last step at `at`.
    fn at_status(id: i64, st: Status, at: i64) -> Ticket {
        let path: &[Status] = match st {
            Status::Queued => &[],
            Status::Planning => &[Status::Planning],
            Status::Building => &[Status::Building],
            Status::Checking => &[Status::Building, Status::Checking],
            Status::Gates => &[Status::Building, Status::Checking, Status::Gates],
            Status::Review => &[
                Status::Building,
                Status::Checking,
                Status::Gates,
                Status::Review,
            ],
            Status::Done => &[
                Status::Building,
                Status::Checking,
                Status::Gates,
                Status::Review,
                Status::Done,
            ],
            Status::Failed => &[Status::Failed],
            Status::NeedsPerson => &[Status::NeedsPerson],
            // Changed contract (schema 37): a Later ticket is filed into Later, not moved there.
            Status::Later => {
                let mut b = B::new(id, at);
                b.0.status = Status::Later;
                b.0.history[0].to = Status::Later;
                return b.t();
            }
        };
        let start = if path.is_empty() {
            at
        } else {
            at - (path.len() as i64 + 1) * MIN
        };
        let mut b = B::new(id, start);
        for (i, s) in path.iter().enumerate() {
            let when = if i + 1 == path.len() {
                at
            } else {
                at - (path.len() - i) as i64 * MIN
            };
            b = b.to(*s, when);
        }
        b.t()
    }

    // ---------------------------------------------------------------- columns, time in stage, sent back

    #[test]
    fn every_status_has_its_column_and_needs_person_and_failed_have_none() {
        for s in Status::ALL {
            let want = match s {
                Status::Planning | Status::Building => Some(Group::Working),
                Status::Checking | Status::Gates | Status::Review => Some(Group::Checking),
                Status::Queued => Some(Group::Waiting),
                Status::Done => Some(Group::Done),
                // Changed contract (schema 37): Later has no reader column either.
                Status::Failed | Status::NeedsPerson | Status::Later => None,
            };
            assert_eq!(Group::of(s), want, "{s}");
            let v = view(vec![at_status(1, s, T0)], &[], T0, STUCK_AFTER_MS);
            assert_eq!(v.cards.len(), 1, "every ticket is a card, columned or not");
            assert_eq!(v.cards[0].group, want, "{s}");
        }
    }

    #[test]
    fn building_stuck_badge_uses_last_event_after_45_minutes() {
        let mut t = at_status(1, Status::Building, T0);
        for (now, expected) in [
            (T0 + 44 * MIN, false),
            (T0 + 45 * MIN, false),
            (T0 + 45 * MIN + 1, true),
            (T0 - 1, false),
        ] {
            assert_eq!(
                view(vec![t.clone()], &[], now, STUCK_AFTER_MS).cards[0].stuck_badge,
                expected
            );
        }
        t.status = Status::Checking;
        assert!(!view(vec![t.clone()], &[], T0 + HOUR, STUCK_AFTER_MS).cards[0].stuck_badge);
        t.status = Status::Building;
        t.history.push(HistoryEvent {
            at: T0 + 30 * MIN,
            ..t.history.last().unwrap().clone()
        });
        assert!(!view(vec![t.clone()], &[], T0 + HOUR, STUCK_AFTER_MS).cards[0].stuck_badge);
        t.history.clear();
        t.updated_at = T0;
        assert!(view(vec![t], &[], T0 + 45 * MIN + 1, STUCK_AFTER_MS).cards[0].stuck_badge);
    }

    #[test]
    fn time_in_stage_counts_from_the_event_that_put_it_there() {
        let t = B::new(1, T0 - 3 * HOUR)
            .to(Status::Building, T0 - 25 * MIN)
            .t();
        assert_eq!(stage_since(&t), T0 - 25 * MIN);
        let v = view(vec![t], &[], T0, STUCK_AFTER_MS);
        assert_eq!(v.cards[0].since, T0 - 25 * MIN);
        assert_eq!(
            v.cards[0].in_stage_ms,
            25 * MIN,
            "not from when it was filed"
        );
        // A clock behind the event never shows a negative time.
        let t = B::new(2, T0).t();
        assert_eq!(
            view(vec![t], &[], T0 - MIN, STUCK_AFTER_MS).cards[0].in_stage_ms,
            0
        );
    }

    #[test]
    fn sent_back_is_the_latest_return_note_while_the_ticket_is_open() {
        let returned = B::new(1, T0 - 4 * HOUR)
            .to(Status::Building, T0 - 3 * HOUR)
            .to(Status::Checking, T0 - 2 * HOUR)
            .back(T0 - 100 * MIN, "cargo test: 2 failed")
            .to(Status::Checking, T0 - 80 * MIN)
            .back(T0 - 60 * MIN, "clippy: unused import");
        let v = view(vec![returned.0.clone()], &[], T0, STUCK_AFTER_MS);
        assert_eq!(
            v.cards[0].sent_back.as_deref(),
            Some("clippy: unused import"),
            "the latest return"
        );
        // Still shown after it moves on: the builder's last reason stays on the card until it is done.
        let on = returned.to(Status::Checking, T0 - 10 * MIN);
        let v = view(vec![on.0.clone()], &[], T0, STUCK_AFTER_MS);
        assert_eq!(
            v.cards[0].sent_back.as_deref(),
            Some("clippy: unused import")
        );
        // Negative: done, or never returned.
        let done = on
            .to(Status::Gates, T0 - 5 * MIN)
            .to(Status::Review, T0 - 4 * MIN)
            .to(Status::Done, T0 - MIN);
        assert_eq!(
            view(vec![done.t()], &[], T0, STUCK_AFTER_MS).cards[0].sent_back,
            None
        );
        let clean = at_status(2, Status::Checking, T0);
        assert_eq!(
            view(vec![clean], &[], T0, STUCK_AFTER_MS).cards[0].sent_back,
            None
        );
        // A move with a note is not a return.
        let noted = B::new(3, T0 - HOUR)
            .to(Status::Building, T0 - MIN)
            .note("picked up")
            .t();
        assert_eq!(
            view(vec![noted], &[], T0, STUCK_AFTER_MS).cards[0].sent_back,
            None
        );
    }

    #[test]
    fn cards_offer_the_moves_of_the_table_and_fail_only_in_checking_gates_and_review() {
        for s in Status::ALL {
            let v = view(vec![at_status(1, s, T0)], &[], T0, STUCK_AFTER_MS);
            assert_eq!(v.cards[0].moves, next_moves(s), "{s}");
            assert_eq!(
                v.cards[0].can_fail,
                matches!(s, Status::Checking | Status::Gates | Status::Review),
                "{s}"
            );
        }
    }

    #[test]
    fn cards_list_the_newest_stage_entry_first() {
        let a = at_status(1, Status::Building, T0 - 30 * MIN);
        let b = at_status(2, Status::Done, T0 - 5 * MIN);
        let c = at_status(3, Status::Queued, T0 - 50 * MIN);
        let v = view(vec![a, b, c], &[], T0, STUCK_AFTER_MS);
        assert_eq!(
            v.cards.iter().map(|c| c.ticket.id).collect::<Vec<_>>(),
            vec![2, 1, 3]
        );
    }

    // ---------------------------------------------------------------- needs you

    #[test]
    fn a_ticket_sent_to_the_person_needs_you_with_decide() {
        let manual = B::new(1, T0 - HOUR)
            .to(Status::NeedsPerson, T0 - 10 * MIN)
            .note("which API?")
            .t();
        let v = view(vec![manual], &[], T0, STUCK_AFTER_MS);
        assert_eq!(v.needs.len(), 1);
        let n = &v.needs[0];
        assert_eq!(
            (n.ticket, n.kind, n.action),
            (1, NeedKind::NeedsPerson, NeedAction::Decide)
        );
        assert_eq!(n.reason, "Sent to you: which API?");
        assert_eq!(n.since, T0 - 10 * MIN);
        // After the last failed round the reason says so.
        let rounds = B::new(2, T0 - 5 * HOUR)
            .to(Status::Building, T0 - 4 * HOUR)
            .to(Status::Checking, T0 - 3 * HOUR)
            .back(T0 - 2 * HOUR, "UI tests failed")
            .to(Status::Checking, T0 - HOUR)
            .escalated(T0 - 30 * MIN, "UI tests failed again")
            .t();
        assert_eq!(rounds.retries, MAX_FAILED_ROUNDS);
        let v = view(vec![rounds], &[], T0, STUCK_AFTER_MS);
        assert_eq!(
            v.needs[0].reason,
            format!("Sent to you after {MAX_FAILED_ROUNDS} failed rounds: UI tests failed again")
        );
        // Negative: work moving along the line needs nobody.
        let v = view(
            vec![at_status(3, Status::Building, T0 - MIN)],
            &[],
            T0,
            STUCK_AFTER_MS,
        );
        assert!(v.needs.is_empty(), "{:?}", v.needs);
    }

    #[test]
    fn a_ticket_the_line_gave_up_on_needs_you_until_it_is_filed_again() {
        let failed = B::new(1, T0 - HOUR)
            .to(Status::Failed, T0 - 5 * MIN)
            .note("out of budget")
            .t();
        let v = view(vec![failed.clone()], &[], T0, STUCK_AFTER_MS);
        assert_eq!(v.needs.len(), 1);
        let n = &v.needs[0];
        assert_eq!(
            (n.kind, n.action),
            (NeedKind::Failed, NeedAction::FileAgain)
        );
        assert_eq!(n.reason, "Failed: out of budget");
        // Negative: once a ticket names it as its parent, it was filed again.
        let again = B::new(2, T0).parent(1).t();
        let v = view(vec![failed.clone(), again], &[], T0, STUCK_AFTER_MS);
        assert!(v.needs.is_empty(), "{:?}", v.needs);
        // Negative: the person gave up on it themselves.
        let mine = B::new(3, T0 - HOUR)
            .to(Status::Failed, T0 - MIN)
            .by(PERSON)
            .t();
        assert!(view(vec![mine], &[], T0, STUCK_AFTER_MS).needs.is_empty());
        // A child of another ticket does not clear this one.
        let other = B::new(4, T0).parent(99).t();
        assert_eq!(
            view(vec![failed, other], &[], T0, STUCK_AFTER_MS)
                .needs
                .len(),
            1
        );
    }

    /// A ticket that went building -> checking at `handed`, with a branch.
    fn in_checking(id: i64, handed: i64) -> B {
        B::new(id, handed - 2 * HOUR)
            .to(Status::Building, handed - HOUR)
            .to(Status::Checking, handed)
            .branch("feat/canvas")
    }

    #[test]
    fn a_failed_check_in_this_attempt_needs_you_with_send_back() {
        let t = in_checking(1, T0 - 30 * MIN).t();
        let fail = BranchCheck::new(7, "feat/canvas", "UI tests", "fail", T0 - 20 * MIN);
        let v = view(
            vec![t.clone()],
            std::slice::from_ref(&fail),
            T0,
            STUCK_AFTER_MS,
        );
        assert_eq!(v.needs.len(), 1, "{:?}", v.needs);
        let n = &v.needs[0];
        assert_eq!(
            (n.kind, n.action),
            (NeedKind::CheckFailed, NeedAction::SendBack)
        );
        assert_eq!(n.reason, "UI tests failed on feat/canvas");
        assert_eq!(n.since, T0 - 20 * MIN);
        assert_eq!(v.cards[0].last_check.as_ref(), Some(&fail));
        // Timeouts and runs that could not start say so.
        let to = BranchCheck::new(8, "feat/canvas", "Gates", "timeout", T0 - 10 * MIN);
        assert_eq!(
            view(vec![t.clone()], &[to], T0, STUCK_AFTER_MS).needs[0].reason,
            "Gates timed out on feat/canvas"
        );
        let err = BranchCheck::new(9, "feat/canvas", "Gates", "error", T0 - 10 * MIN);
        assert_eq!(
            view(vec![t.clone()], &[err], T0, STUCK_AFTER_MS).needs[0].reason,
            "Gates could not start on feat/canvas"
        );
        // In gates and review too.
        for st in [Status::Gates, Status::Review] {
            let mut b = in_checking(2, T0 - 40 * MIN).to(Status::Gates, T0 - 35 * MIN);
            if st == Status::Review {
                b = b.to(Status::Review, T0 - 30 * MIN);
            }
            assert_eq!(
                view(vec![b.t()], std::slice::from_ref(&fail), T0, STUCK_AFTER_MS)
                    .needs
                    .len(),
                1,
                "{st}"
            );
        }
    }

    #[test]
    fn a_failed_check_needs_nobody_after_a_newer_run_before_the_attempt_or_while_building() {
        let t = in_checking(1, T0 - 30 * MIN).t();
        let fail = BranchCheck::new(7, "feat/canvas", "UI tests", "fail", T0 - 20 * MIN);
        // A newer run passed.
        let pass = BranchCheck::new(8, "feat/canvas", "UI tests", "pass", T0 - 5 * MIN);
        let v = view(
            vec![t.clone()],
            &[fail.clone(), pass.clone()],
            T0,
            STUCK_AFTER_MS,
        );
        assert!(v.needs.is_empty(), "{:?}", v.needs);
        assert_eq!(
            v.cards[0].last_check.as_ref(),
            Some(&pass),
            "the latest run is the one shown"
        );
        // Same start time: the later run (higher id) is the newer one.
        let tie = BranchCheck::new(9, "feat/canvas", "UI tests", "pass", T0 - 20 * MIN);
        assert!(
            view(vec![t.clone()], &[fail.clone(), tie], T0, STUCK_AFTER_MS)
                .needs
                .is_empty()
        );
        // The failure is from before this attempt (the previous round): the new run has not finished yet.
        let old = BranchCheck::new(6, "feat/canvas", "UI tests", "fail", T0 - 45 * MIN);
        assert!(view(vec![t.clone()], &[old], T0, STUCK_AFTER_MS)
            .needs
            .is_empty());
        // Still building: the builder is iterating.
        let building = B::new(2, T0 - 2 * HOUR)
            .to(Status::Building, T0 - HOUR)
            .branch("feat/canvas")
            .t();
        assert!(view(
            vec![building],
            std::slice::from_ref(&fail),
            T0,
            STUCK_AFTER_MS
        )
        .needs
        .is_empty());
        // Another branch's failure, or no branch at all.
        let other = in_checking(3, T0 - 30 * MIN).t();
        let elsewhere = BranchCheck::new(10, "feat/other", "UI tests", "fail", T0 - 20 * MIN);
        assert!(view(vec![other], &[elsewhere], T0, STUCK_AFTER_MS)
            .needs
            .is_empty());
        let mut nobranch = in_checking(4, T0 - 30 * MIN).t();
        nobranch.links.clear();
        assert_eq!(branch_of(&nobranch), None);
        assert!(view(vec![nobranch], &[fail], T0, STUCK_AFTER_MS)
            .needs
            .is_empty());
    }

    #[test]
    fn the_branch_is_the_last_branch_link() {
        let t = B::new(1, T0).branch("feat/a").branch("feat/b").t();
        assert_eq!(branch_of(&t), Some("feat/b"));
    }

    #[test]
    fn a_ticket_in_an_open_stage_past_the_threshold_is_stuck() {
        let limit = 2 * HOUR;
        let stuck = at_status(1, Status::Building, T0 - limit - 1);
        let v = view(vec![stuck], &[], T0, limit);
        assert_eq!(v.needs.len(), 1);
        let n = &v.needs[0];
        assert_eq!((n.kind, n.action), (NeedKind::Stuck, NeedAction::Decide));
        // Contract changed Oct 30 2026 (owner: "in Building 1 h 20 min"): no "for", and hours with minutes instead of
        // decimal hours ("3.3 h" read as 3 h 18 min to nobody). Was "In building for 2 h, past 2 h".
        assert_eq!(n.reason, "In building 2 h, past 2 h");
        let later = at_status(1, Status::Gates, T0 - 200 * MIN);
        assert_eq!(
            view(vec![later], &[], T0, limit).needs[0].reason,
            "In final checks 3 h 20 min, past 2 h"
        );
        let short = at_status(1, Status::Review, T0 - 3 * HOUR);
        assert_eq!(
            view(vec![short], &[], T0, 90 * MIN).needs[0].reason,
            "In review 3 h, past 1 h 30 min"
        );
        for s in [Status::Planning, Status::Checking] {
            assert_eq!(
                view(vec![at_status(1, s, T0 - 3 * HOUR)], &[], T0, limit)
                    .needs
                    .len(),
                1,
                "{s}"
            );
        }
        // Negative: at the threshold, not past it.
        assert!(view(
            vec![at_status(1, Status::Building, T0 - limit)],
            &[],
            T0,
            limit
        )
        .needs
        .is_empty());
        // Negative: queued work waits for a free builder; done work is done.
        for s in [Status::Queued, Status::Done] {
            assert!(
                view(vec![at_status(1, s, T0 - 72 * HOUR)], &[], T0, limit)
                    .needs
                    .is_empty(),
                "{s}"
            );
        }
    }

    #[test]
    fn the_absolute_cap_is_one_hour_fifteen() {
        assert_eq!(STUCK_AFTER_MS, 75 * MIN, "owner, Oct 30 2026: 1:15");
        let v = view(
            vec![at_status(1, Status::Building, T0 - 80 * MIN)],
            &[],
            T0,
            STUCK_AFTER_MS,
        );
        assert_eq!(v.needs[0].reason, "In building 1 h 20 min, past 1 h 15 min");
        // Negative: an hour in building was stuck at 2 h and is not stuck at 1 h 15 min either.
        for held in [HOUR, 75 * MIN] {
            assert!(view(
                vec![at_status(1, Status::Building, T0 - held)],
                &[],
                T0,
                STUCK_AFTER_MS
            )
            .needs
            .is_empty());
        }
        assert_eq!(duration(45 * MIN), "45 min");
        assert_eq!(duration(2 * HOUR), "2 h");
        assert_eq!(duration(-5), "0 min", "a clock behind never reads negative");
    }

    /// A verify run going on feat/canvas since `started`, its log last grown at `out`, with usual times when given.
    fn live(started: i64, out: i64, usual: Option<i64>) -> LiveCheck {
        LiveCheck {
            id: "2026-10-30T17-41-22".into(),
            branch: "feat/canvas".into(),
            mode: "touched".into(),
            started,
            last_output: out,
            usual_ms: usual,
            step: None,
            step_started: None,
            step_usual_ms: None,
        }
    }

    /// A ticket in building for `held` on feat/canvas, with the live check `l`: its stuck reason, if any.
    fn stuck_with(held: i64, l: LiveCheck) -> Option<String> {
        let t = B::new(1, T0 - 3 * HOUR)
            .to(Status::Building, T0 - held)
            .branch("feat/canvas")
            .t();
        let v = view_live(vec![t], &[], &[l], T0, STUCK_AFTER_MS);
        assert_eq!(
            v.cards[0].live_check.as_ref().map(|c| c.branch.as_str()),
            Some("feat/canvas")
        );
        v.needs
            .into_iter()
            .find(|n| n.kind == NeedKind::Stuck)
            .map(|n| n.reason)
    }

    #[test]
    fn a_live_check_with_no_output_for_ten_minutes_is_stuck() {
        let quiet = live(T0 - 20 * MIN, T0 - 12 * MIN, None);
        assert_eq!(
            stuck_with(20 * MIN, quiet).as_deref(),
            Some("No output for 12 min")
        );
        // Negative: output 10 min ago, at the threshold, not past it; and output a minute ago.
        assert_eq!(
            stuck_with(20 * MIN, live(T0 - 20 * MIN, T0 - SILENT_AFTER_MS, None)),
            None
        );
        assert_eq!(
            stuck_with(20 * MIN, live(T0 - 20 * MIN, T0 - MIN, None)),
            None
        );
    }

    #[test]
    fn a_live_check_past_twice_its_usual_time_is_stuck() {
        let slow = live(T0 - 34 * MIN, T0 - MIN, Some(15 * MIN));
        assert_eq!(
            stuck_with(40 * MIN, slow).as_deref(),
            Some("Check running 34 min, usually 15 min")
        );
        // Negative: under twice the usual time; and no passing run to compare with (only the absolute cap applies).
        assert_eq!(
            stuck_with(40 * MIN, live(T0 - 29 * MIN, T0 - MIN, Some(15 * MIN))),
            None
        );
        assert_eq!(
            stuck_with(40 * MIN, live(T0 - 50 * MIN, T0 - MIN, None)),
            None
        );
        // Negative: past twice a usual 2 min, but under the floor (a short check is not stuck at 5 min).
        assert_eq!(
            stuck_with(40 * MIN, live(T0 - 5 * MIN, T0 - MIN, Some(2 * MIN))),
            None
        );
        assert_eq!((SLOW_FACTOR, SLOW_FLOOR_MS), (2, 10 * MIN));
    }

    #[test]
    fn a_live_step_past_twice_that_steps_usual_time_is_stuck() {
        let mut l = live(T0 - 25 * MIN, T0 - MIN, Some(60 * MIN));
        l.step = Some("ui e2e (83 files)".into());
        l.step_started = Some(T0 - 20 * MIN);
        l.step_usual_ms = Some(8 * MIN);
        assert_eq!(
            stuck_with(30 * MIN, l.clone()).as_deref(),
            Some("Step ui e2e (83 files) running 20 min, usually 8 min")
        );
        // Negative: the step is under twice its usual time.
        l.step_usual_ms = Some(11 * MIN);
        assert_eq!(stuck_with(30 * MIN, l.clone()), None);
        // Silence wins over a slow step: it is the stronger sign.
        l.step_usual_ms = Some(8 * MIN);
        l.last_output = T0 - 11 * MIN;
        assert_eq!(
            stuck_with(30 * MIN, l).as_deref(),
            Some("No output for 11 min")
        );
    }

    #[test]
    fn a_live_check_never_makes_queued_work_or_another_branch_stuck() {
        let quiet = live(T0 - 3 * HOUR, T0 - 2 * HOUR, Some(MIN));
        let queued = B::new(1, T0 - 10 * MIN).branch("feat/canvas").t();
        let v = view_live(
            vec![queued],
            &[],
            std::slice::from_ref(&quiet),
            T0,
            STUCK_AFTER_MS,
        );
        assert!(
            v.needs.is_empty(),
            "queued waits for a free builder: {:?}",
            v.needs
        );
        let other = B::new(2, T0 - HOUR)
            .to(Status::Building, T0 - 5 * MIN)
            .branch("feat/other")
            .t();
        let v = view_live(
            vec![other],
            &[],
            std::slice::from_ref(&quiet),
            T0,
            STUCK_AFTER_MS,
        );
        assert!(v.needs.is_empty() && v.cards[0].live_check.is_none());
        // Two runs on one branch: the newest start is the ticket's.
        let mut newer = live(T0 - 2 * MIN, T0 - MIN, None);
        newer.id = "2026-10-30T19-00-00".into();
        let t = B::new(3, T0 - HOUR)
            .to(Status::Building, T0 - 5 * MIN)
            .branch("feat/canvas")
            .t();
        let v = view_live(vec![t], &[], &[quiet, newer.clone()], T0, STUCK_AFTER_MS);
        assert_eq!(v.cards[0].live_check.as_ref(), Some(&newer));
        assert!(v.needs.is_empty(), "the old silent run was superseded");
    }

    const REPORT: &str = "# Verify report: touched, PASS\n\n| | |\n|---|---|\n| When | Fri Oct 30 2026 17:52:25, 600 s |\n| Branch | feat/canvas |\n\n## Steps\n\n| # | Step | Exit | Time | Result | Log |\n|---|---|---|---|---|---|\n| 01 | script tests (6 files) | 0 | 31.7 s | pass | [log](x.log) |\n| 02 | ui unit (46 files) | 0 | 0.0 s | cached (green earlier, same inputs) | none |\n| 03 | ui e2e (29 files) | 0 | 300.0 s | pass | [log](y.log) |\n";

    #[test]
    fn a_report_gives_its_mode_branch_run_time_and_step_times() {
        let r = parse_report("2026-10-30T17-52-25", REPORT).unwrap();
        assert_eq!(
            (r.mode.as_str(), r.passed, r.branch.as_str()),
            ("touched", true, "feat/canvas")
        );
        assert_eq!(r.total_ms, Some(600_000));
        assert_eq!(
            r.steps,
            vec![
                ("script tests".to_string(), 31_700, true),
                ("ui e2e".to_string(), 300_000, true)
            ],
            "a cached step took no time and says nothing about the usual time"
        );
        assert_eq!(
            step_key("cargo test sequence-core"),
            "cargo test sequence-core"
        );
        assert!(parse_report("x", "# Notes\n").is_none());
        let failed = parse_report("2026-10-30T17-00-00", &REPORT.replace("PASS", "FAIL")).unwrap();
        assert!(!failed.passed);
    }

    #[test]
    fn live_checks_read_the_running_folders_with_usual_times_from_finished_reports() {
        let tmp = Tmp::new("live");
        let d = &tmp.0;
        std::fs::create_dir_all(d).unwrap();
        // Two passing reports (600 s and 900 s, ui e2e 300 s and 500 s) and a failing one that does not count.
        std::fs::write(d.join("2026-10-30T10-00-00.md"), REPORT).unwrap();
        std::fs::write(
            d.join("2026-10-30T11-00-00.md"),
            REPORT
                .replace("600 s", "900 s")
                .replace("300.0 s", "500.0 s"),
        )
        .unwrap();
        std::fs::write(
            d.join("2026-10-30T12-00-00.md"),
            REPORT
                .replace("PASS", "FAIL")
                .replace("600 s", "9000 s")
                .replace("| pass |", "| FAIL |"),
        )
        .unwrap();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64;
        let run = |id: &str, branch: &str, report: bool| {
            let r = d.join(id);
            std::fs::create_dir_all(r.join("logs")).unwrap();
            std::fs::write(r.join("logs").join("01-x.log"), "out\n").unwrap();
            let live = serde_json::json!({ "mode": "touched", "branch": branch, "started": now - 30 * MIN, "step": "ui e2e (83 files)", "step_started": now - 20 * MIN });
            std::fs::write(r.join(LIVE_FILE), live.to_string()).unwrap();
            if report {
                // A failing report: it ends the run without changing the usual times.
                std::fs::write(
                    d.join(format!("{id}.md")),
                    REPORT
                        .replace("PASS", "FAIL")
                        .replace("| pass |", "| FAIL |"),
                )
                .unwrap();
            }
        };
        run("2026-10-30T13-00-00", "feat/live", false);
        run("2026-10-30T09-00-00", "feat/canvas", false); // superseded: feat/canvas has newer reports
        run("2026-10-30T13-30-00", "feat/done", true); // finished: its report exists
        std::fs::create_dir_all(d.join("cache")).unwrap(); // not a run
        let got = live_checks(d, now);
        assert_eq!(
            got.iter().map(|l| l.branch.as_str()).collect::<Vec<_>>(),
            vec!["feat/live"]
        );
        let l = &got[0];
        assert_eq!(
            (l.usual_ms, l.step_usual_ms),
            (Some(750_000), Some(400_000))
        );
        assert_eq!(l.step.as_deref(), Some("ui e2e (83 files)"));
        assert!(now - l.last_output < MIN, "the log was just written");
        // Its silence counts from the log: twelve minutes on, it has had no output for 12 min.
        let later = live_checks(d, now + 12 * MIN);
        assert_eq!(
            stuck_reason(
                Status::Checking,
                0,
                later.first(),
                now + 12 * MIN,
                STUCK_AFTER_MS
            )
            .as_deref(),
            Some("No output for 12 min")
        );
        // A day without output: killed, not live.
        assert!(live_checks(d, now + 25 * HOUR).is_empty());
        assert!(live_checks(&d.join("missing"), now).is_empty());
    }

    #[test]
    fn one_item_per_ticket_and_a_failed_check_wins_over_stuck() {
        let t = in_checking(1, T0 - 3 * HOUR).t();
        let fail = BranchCheck::new(7, "feat/canvas", "UI tests", "fail", T0 - 2 * HOUR);
        let v = view(vec![t], &[fail], T0, STUCK_AFTER_MS);
        assert_eq!(v.needs.len(), 1);
        assert_eq!(v.needs[0].kind, NeedKind::CheckFailed);
        // Waiting for the person a long time is still one item.
        let long = at_status(2, Status::NeedsPerson, T0 - 9 * HOUR);
        let v = view(vec![long], &[], T0, STUCK_AFTER_MS);
        assert_eq!(
            v.needs.iter().map(|n| n.kind).collect::<Vec<_>>(),
            vec![NeedKind::NeedsPerson]
        );
    }

    #[test]
    fn needs_list_the_person_first_then_failed_checks_stuck_and_failed_newest_first_within_each() {
        let tickets = vec![
            at_status(1, Status::Failed, T0 - 5 * MIN),
            at_status(2, Status::Building, T0 - 3 * HOUR),
            in_checking(3, T0 - 30 * MIN).t(),
            at_status(4, Status::NeedsPerson, T0 - 2 * HOUR),
            at_status(5, Status::NeedsPerson, T0 - HOUR),
        ];
        let fail = BranchCheck::new(7, "feat/canvas", "UI tests", "fail", T0 - 20 * MIN);
        let v = view(tickets, &[fail], T0, STUCK_AFTER_MS);
        assert_eq!(
            v.needs.iter().map(|n| n.ticket).collect::<Vec<_>>(),
            vec![5, 4, 3, 2, 1]
        );
        let kinds: Vec<NeedKind> = v.needs.iter().map(|n| n.kind).collect();
        assert_eq!(
            kinds,
            vec![
                NeedKind::NeedsPerson,
                NeedKind::NeedsPerson,
                NeedKind::CheckFailed,
                NeedKind::Stuck,
                NeedKind::Failed
            ]
        );
        assert!(
            v.needs.iter().all(|n| n.title.starts_with("Ticket ")),
            "each item names its ticket"
        );
    }

    #[test]
    fn the_view_serializes_as_core_api_says() {
        let t = in_checking(1, T0 - 30 * MIN).back(T0 - 20 * MIN, "red").t();
        let v = view(
            vec![t],
            &[BranchCheck::new(
                7,
                "feat/canvas",
                "UI tests",
                "fail",
                T0 - 25 * MIN,
            )],
            T0,
            STUCK_AFTER_MS,
        );
        let j = serde_json::to_value(&v).unwrap();
        let c = &j["cards"][0];
        assert_eq!(c["group"], "working");
        assert_eq!(c["sent_back"], "red");
        assert_eq!(
            c["moves"],
            serde_json::json!(["checking", "failed", "needs-person"]),
            "line order"
        );
        assert_eq!(c["can_fail"], false);
        assert_eq!(c["last_check"]["passed"], false);
        assert_eq!(
            c["live_check"],
            serde_json::Value::Null,
            "no run going on its branch"
        );
        assert_eq!(c["ticket"]["status"], "building");
        assert_eq!(j["stuck_after_ms"], STUCK_AFTER_MS);
        let n = view(
            vec![at_status(2, Status::NeedsPerson, T0)],
            &[],
            T0,
            STUCK_AFTER_MS,
        );
        let j = serde_json::to_value(&n).unwrap();
        assert_eq!(j["cards"][0]["group"], serde_json::Value::Null);
        assert_eq!(j["needs"][0]["kind"], "needs-person");
        assert_eq!(j["needs"][0]["action"], "decide");
        let word = |v: serde_json::Value| v.as_str().unwrap().to_string();
        assert_eq!(
            word(serde_json::to_value(NeedKind::CheckFailed).unwrap()),
            "check-failed"
        );
        assert_eq!(
            word(serde_json::to_value(NeedKind::Stuck).unwrap()),
            "stuck"
        );
        assert_eq!(
            word(serde_json::to_value(NeedKind::Failed).unwrap()),
            "failed"
        );
        assert_eq!(
            word(serde_json::to_value(NeedAction::SendBack).unwrap()),
            "send-back"
        );
        assert_eq!(
            word(serde_json::to_value(NeedAction::FileAgain).unwrap()),
            "file-again"
        );
    }

    // ---------------------------------------------------------------- the store

    struct Tmp(PathBuf);
    impl Tmp {
        fn new(tag: &str) -> Tmp {
            static N: AtomicU32 = AtomicU32::new(0);
            let p = std::env::temp_dir().join(format!(
                "seqfactory-{tag}-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Tmp(p)
        }
        fn store(&self) -> Store {
            Store::open(self.0.join("sequence.db")).unwrap()
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn file(s: &Store, title: &str) -> Ticket {
        s.file_ticket(&NewTicket {
            kind: TicketType::Backend,
            title: title.into(),
            spec: "Do it.".into(),
            checks: vec!["cargo test -p sequence-core".into()],
            acceptance: vec![],
            role: None,
            agent: "claude".into(),
            model: "sonnet-5.5-high".into(),
            parent: None,
            actor: "cli".into(),
        })
        .unwrap()
    }
    #[test]
    fn ticket_order_persists_after_reopen() {
        let tmp = Tmp::new("ticket-order");
        let s = tmp.store();
        let a = file(&s, "A");
        let b = file(&s, "B");
        let c = file(&s, "C");
        let d = file(&s, "D");
        s.order_tickets(&[c.id, a.id, c.id, 999_999]).unwrap();
        drop(s);
        let s = tmp.store();
        let e = file(&s, "E");
        assert_eq!(
            s.tickets(Some(Status::Queued))
                .unwrap()
                .iter()
                .map(|t| t.id)
                .collect::<Vec<_>>(),
            vec![c.id, a.id, b.id, d.id, e.id]
        );
    }

    #[test]
    fn ticket_order_preserves_status_and_history() {
        let tmp = Tmp::new("ticket-order-status");
        let s = tmp.store();
        let a = file(&s, "A");
        let b = file(&s, "B");
        let c = file(&s, "C");
        let d = file(&s, "D");
        s.move_ticket(a.id, Status::Building, &step("start", &[]))
            .unwrap();
        s.move_ticket(b.id, Status::Building, &step("start", &[]))
            .unwrap();
        let before = s.ticket(a.id).unwrap().unwrap();
        s.order_tickets(&[b.id, d.id, a.id, c.id]).unwrap();
        assert_eq!(s.ticket(a.id).unwrap().unwrap().history, before.history);
        assert_eq!(s.ticket(a.id).unwrap().unwrap().status, Status::Building);
        assert_eq!(
            s.tickets(Some(Status::Building))
                .unwrap()
                .iter()
                .map(|t| t.id)
                .collect::<Vec<_>>(),
            vec![b.id, a.id]
        );
        assert_eq!(
            s.tickets(Some(Status::Queued))
                .unwrap()
                .iter()
                .map(|t| t.id)
                .collect::<Vec<_>>(),
            vec![d.id, c.id]
        );
        s.move_ticket(d.id, Status::Building, &step("start", &[]))
            .unwrap();
        assert_eq!(
            s.tickets(Some(Status::Building))
                .unwrap()
                .iter()
                .map(|t| t.id)
                .collect::<Vec<_>>(),
            vec![b.id, a.id, d.id]
        );
    }

    #[test]
    fn ticket_order_migrates_existing_database() {
        let tmp = Tmp::new("ticket-order-migration");
        let s = tmp.store();
        let a = file(&s, "A");
        let b = file(&s, "B");
        let c = file(&s, "C");
        drop(s);
        let db = rusqlite::Connection::open(tmp.0.join("sequence.db")).unwrap();
        db.execute_batch("PRAGMA user_version=28;").unwrap();
        crate::common::drop_columns(&db, "tickets", &["board_order"]);
        drop(db);
        let s = tmp.store();
        assert_eq!(
            s.tickets(Some(Status::Queued))
                .unwrap()
                .iter()
                .map(|t| t.id)
                .collect::<Vec<_>>(),
            vec![a.id, b.id, c.id]
        );
        s.order_tickets(&[c.id]).unwrap();
        assert_eq!(
            s.tickets(Some(Status::Queued))
                .unwrap()
                .iter()
                .map(|t| t.id)
                .collect::<Vec<_>>(),
            vec![c.id, a.id, b.id]
        );
    }

    fn step(note: &str, links: &[(&str, &str)]) -> Step {
        Step {
            actor: "orchestrator".into(),
            note: note.into(),
            links: links.iter().map(|(k, v)| Link::new(k, v)).collect(),
            ..Step::default()
        }
    }
    fn gate_run(s: &Store, project: &str, branch: &str, outcome: &str, at: i64) {
        s.gate_record_run(
            project,
            &NewGateRun {
                gate_id: "ui".into(),
                event: "push".into(),
                branch: branch.into(),
                sha: "abc".into(),
                exit_code: Some(if outcome == "pass" { 0 } else { 1 }),
                outcome: outcome.into(),
                blocked: false,
                duration_ms: 1000,
                output: String::new(),
                source: "manual".into(),
                at,
            },
        )
        .unwrap();
    }

    #[test]
    fn the_store_view_reads_every_ticket_and_the_latest_gate_run_of_each_branch() {
        let tmp = Tmp::new("view");
        let s = tmp.store();
        assert!(
            s.factory_view(T0, STUCK_AFTER_MS).unwrap().cards.is_empty(),
            "a fresh store has an empty board"
        );
        let t = file(&s, "Canvas replaces Pages");
        s.move_ticket(
            t.id,
            Status::Building,
            &step("", &[("branch", "feat/canvas")]),
        )
        .unwrap();
        let t = s
            .move_ticket(t.id, Status::Checking, &step("", &[]))
            .unwrap();
        let handed = t.history.last().unwrap().at;
        let now = handed + MIN;
        let v = s.factory_view(now, STUCK_AFTER_MS).unwrap();
        assert_eq!(v.cards.len(), 1);
        assert_eq!(v.cards[0].group, Some(Group::Checking));
        assert!(v.needs.is_empty(), "no check ran yet");
        // A failing run on the branch, in any project, after the hand-off.
        gate_run(&s, "C:/work/app", "feat/canvas", "fail", handed + 1);
        gate_run(&s, "C:/work/app", "feat/other", "pass", handed + 2);
        let v = s.factory_view(now, STUCK_AFTER_MS).unwrap();
        assert_eq!(v.needs.len(), 1, "{:?}", v.needs);
        assert_eq!(v.needs[0].kind, NeedKind::CheckFailed);
        assert_eq!(
            v.cards[0].last_check.as_ref().map(|c| c.outcome.as_str()),
            Some("fail")
        );
        // A newer passing run clears it.
        gate_run(&s, "C:/work/app", "feat/canvas", "pass", handed + 3);
        let v = s.factory_view(now, STUCK_AFTER_MS).unwrap();
        assert!(v.needs.is_empty(), "{:?}", v.needs);
        assert_eq!(v.cards[0].last_check.as_ref().map(|c| c.passed), Some(true));
    }

    #[test]
    fn a_failed_ticket_is_filed_again_once_as_a_queued_child() {
        let tmp = Tmp::new("refile");
        let s = tmp.store();
        let t = file(&s, "Peer chats over the relay");
        s.move_ticket(
            t.id,
            Status::Building,
            &step("", &[("branch", "feat/relay")]),
        )
        .unwrap();
        // Negative: only a failed ticket is filed again.
        match s.refile_ticket(t.id, PERSON) {
            Err(TicketError::Invalid { field, .. }) => assert_eq!(field, "status"),
            other => panic!("expected a refusal, got {other:?}"),
        }
        s.move_ticket(t.id, Status::Failed, &step("out of budget", &[]))
            .unwrap();
        assert_eq!(
            s.factory_view(T0 * 2, STUCK_AFTER_MS).unwrap().needs.len(),
            1
        );
        let again = s.refile_ticket(t.id, PERSON).unwrap();
        assert_eq!((again.status, again.parent), (Status::Queued, Some(t.id)));
        assert_eq!(
            (again.title.as_str(), again.spec.as_str()),
            ("Peer chats over the relay", "Do it.")
        );
        assert_eq!(
            again.checks,
            vec!["cargo test -p sequence-core".to_string()]
        );
        assert_eq!(
            (again.kind, again.model.as_str(), again.role.as_str()),
            (TicketType::Backend, "sonnet-5.5-high", "rust-builder")
        );
        assert!(
            again.links.is_empty(),
            "the new attempt starts without the old branch"
        );
        assert_eq!(again.history[0].actor, PERSON);
        assert!(
            s.factory_view(T0 * 2, STUCK_AFTER_MS)
                .unwrap()
                .needs
                .is_empty(),
            "filed again: nothing needs you"
        );
        // Negative: twice is refused, so a double click files one ticket.
        match s.refile_ticket(t.id, PERSON) {
            Err(TicketError::Invalid { field, reason }) => {
                assert_eq!(field, "status");
                assert!(reason.contains(&format!("ticket {}", again.id)), "{reason}");
            }
            other => panic!("expected a refusal, got {other:?}"),
        }
        assert!(matches!(
            s.refile_ticket(999, PERSON),
            Err(TicketError::NoSuchTicket { id: 999 })
        ));
    }

    #[test]
    fn the_demo_seed_fills_every_column_and_the_strip_once() {
        let tmp = Tmp::new("demo");
        let s = tmp.store();
        let now = T0;
        assert!(s.seed_demo_tickets(now).unwrap());
        assert!(
            !s.seed_demo_tickets(now).unwrap(),
            "seeding twice adds nothing"
        );
        let v = s.factory_view(now, STUCK_AFTER_MS).unwrap();
        for g in [Group::Working, Group::Checking, Group::Waiting, Group::Done] {
            assert!(
                v.cards.iter().any(|c| c.group == Some(g)),
                "{g:?} has a card"
            );
        }
        assert!(
            v.cards
                .iter()
                .filter(|c| c.group == Some(Group::Done))
                .count()
                > 3,
            "Done collapses"
        );
        let kinds: Vec<NeedKind> = v.needs.iter().map(|n| n.kind).collect();
        assert_eq!(
            kinds,
            vec![
                NeedKind::NeedsPerson,
                NeedKind::CheckFailed,
                NeedKind::Stuck
            ]
        );
        assert!(v
            .cards
            .iter()
            .any(|c| c.sent_back.is_some() && c.group == Some(Group::Working)));
        assert!(v.cards.iter().all(|c| c.in_stage_ms >= 0 && c.since <= now));
        // A store with a ticket is never seeded.
        let tmp2 = Tmp::new("demo2");
        let s2 = tmp2.store();
        file(&s2, "Mine");
        assert!(!s2.seed_demo_tickets(now).unwrap());
        assert_eq!(s2.tickets(None).unwrap().len(), 1);
    }

    /// A repository with `main` and a branch `feat/canvas` that adds one file of 3 lines.
    fn repo_with_branch(dir: &std::path::Path) {
        let git = |args: &[&str]| {
            let mut c = std::process::Command::new("git");
            sequence_core::process::hide_console(&mut c);
            let out = c.arg("-C").arg(dir).args(args).output().unwrap();
            assert!(out.status.success(), "git {args:?}");
        };
        std::fs::create_dir_all(dir).unwrap();
        git(&["init", "-q", "-b", "main"]);
        git(&["config", "user.email", "t@example.com"]);
        git(&["config", "user.name", "T"]);
        git(&["config", "commit.gpgsign", "false"]);
        std::fs::write(
            dir.join("a.txt"),
            "a
",
        )
        .unwrap();
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "base"]);
        git(&["checkout", "-q", "-b", "feat/canvas"]);
        std::fs::write(
            dir.join("canvas.txt"),
            "1
2
3
",
        )
        .unwrap();
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "work"]);
        git(&["checkout", "-q", "main"]);
    }

    #[test]
    fn a_tickets_change_is_read_from_its_branch_in_the_repo_of_its_latest_gate_run_or_its_repo_link(
    ) {
        let tmp = Tmp::new("diffstat");
        let s = tmp.store();
        let repo = tmp.0.join("repo");
        repo_with_branch(&repo);
        let t = file(&s, "Canvas replaces Pages");
        // No branch yet: nothing to read, and that is an answer.
        let none = s.diff_source(t.id).unwrap().read().unwrap();
        assert!(!none.found);
        assert_eq!(none.message.as_deref(), Some("Branch not found"));
        s.move_ticket(
            t.id,
            Status::Building,
            &step("", &[("branch", "feat/canvas")]),
        )
        .unwrap();
        // A branch and no repository known yet: still an answer, not an error.
        let src = s.diff_source(t.id).unwrap();
        assert_eq!(src.branch.as_deref(), Some("feat/canvas"));
        assert_eq!(src.repo, None);
        assert_eq!(
            src.read().unwrap().message.as_deref(),
            Some("Branch not found")
        );
        // The repository is where the branch's latest gate run was.
        gate_run(&s, repo.to_str().unwrap(), "feat/canvas", "pass", T0);
        gate_run(&s, "C:/elsewhere", "feat/other", "pass", T0 + 1);
        let d = s.diff_source(t.id).unwrap().read().unwrap();
        assert!(d.found, "{d:?}");
        assert_eq!((d.files, d.added, d.removed), (1, 3, 0));
        // A `repo` link on the ticket wins over the gate run's folder, and a `base` link names the base.
        let gone = tmp.0.join("no-such-repo");
        s.move_ticket(
            t.id,
            Status::Checking,
            &step("", &[("repo", gone.to_str().unwrap()), ("base", "main")]),
        )
        .unwrap();
        let src = s.diff_source(t.id).unwrap();
        assert_eq!(src.repo.as_deref(), Some(gone.as_path()));
        assert_eq!(src.base.as_deref(), Some("main"));
        assert!(
            !src.read().unwrap().found,
            "the link's folder is not a repository"
        );
        assert!(s
            .diff_source(999)
            .unwrap_err()
            .contains("There is no ticket 999"));
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let mut c = Command::new("git");
        hide_console(&mut c);
        let o = c
            .arg("-C")
            .arg(dir)
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(args)
            .output()
            .expect("git must be installed");
        assert!(
            o.status.success(),
            "git {args:?}: {}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }

    /// A throwaway repo on main with one commit, the same shape the worktree tests use.
    fn repo(tmp: &Tmp) -> PathBuf {
        let work = tmp.0.join("work");
        std::fs::create_dir_all(&work).unwrap();
        git(&work, &["init", "-q", "-b", "main"]);
        for (k, v) in [
            ("user.name", "Test Person"),
            ("user.email", "t@example.com"),
            ("commit.gpgsign", "false"),
        ] {
            git(&work, &["config", k, v]);
        }
        std::fs::write(work.join("README.md"), "hello\n").unwrap();
        git(&work, &["add", "README.md"]);
        git(&work, &["commit", "-q", "-m", "init"]);
        work
    }

    fn to_review(s: &Store, id: i64) {
        for to in [
            Status::Building,
            Status::Checking,
            Status::Gates,
            Status::Review,
        ] {
            s.move_ticket(id, to, &step("", &[])).unwrap();
        }
    }

    #[test]
    fn done_is_refused_unless_the_commit_is_an_ancestor_of_main() {
        let tmp = Tmp::new("done-main");
        let work = repo(&tmp);
        let on_main = git(&work, &["rev-parse", "HEAD"]);
        git(&work, &["checkout", "-q", "-b", "feat/off"]);
        std::fs::write(work.join("README.md"), "side\n").unwrap();
        git(&work, &["add", "README.md"]);
        git(&work, &["commit", "-q", "-m", "side"]);
        let off_main = git(&work, &["rev-parse", "HEAD"]);
        git(&work, &["checkout", "-q", "main"]);

        let s = tmp.store();
        let t = file(&s, "Done only on main");
        to_review(&s, t.id);
        let t = s.ticket(t.id).unwrap().unwrap();
        assert!(
            refuse_done_off_main(&t, &[], &work).is_err(),
            "no commit link"
        );
        assert!(refuse_done_off_main(&t, &[Link::new("commit", &off_main)], &work).is_err());
        refuse_done_off_main(&t, &[Link::new("commit", &on_main)], &work).unwrap();
        assert!(
            commit_on_main(&work, &on_main).unwrap(),
            "the tip of main is on main"
        );
        assert!(!commit_on_main(&work, &off_main).unwrap());
        // The table itself still allows Review to Done so existing move_ticket tests stay intact.
        s.move_ticket(t.id, Status::Done, &step("", &[("commit", &off_main)]))
            .unwrap();
        assert_eq!(s.ticket(t.id).unwrap().unwrap().status, Status::Done);
    }

    #[test]
    fn hygiene_requeues_building_without_a_thread_and_reopens_done_off_main() {
        let tmp = Tmp::new("hygiene");
        let work = repo(&tmp);
        let on_main = git(&work, &["rev-parse", "HEAD"]);
        let s = tmp.store();
        let stale = file(&s, "No thread");
        s.move_ticket(stale.id, Status::Building, &step("", &[]))
            .unwrap();
        let live = file(&s, "Has a thread");
        s.move_ticket(
            live.id,
            Status::Building,
            &step("", &[("thread", "42"), ("worktree", "/tmp/wt")]),
        )
        .unwrap();
        let done_off = file(&s, "Marked done early");
        to_review(&s, done_off.id);
        s.move_ticket(
            done_off.id,
            Status::Done,
            &step("", &[("commit", "deadbeef")]),
        )
        .unwrap();
        let done_on = file(&s, "Really on main");
        to_review(&s, done_on.id);
        s.move_ticket(done_on.id, Status::Done, &step("", &[("commit", &on_main)]))
            .unwrap();

        let tickets = s.tickets(None).unwrap();
        let plan = plan_hygiene(&tickets, Some(&work), &[]).unwrap();
        assert_eq!(
            plan.iter().map(|p| (p.id, p.to)).collect::<Vec<_>>(),
            [(stale.id, Status::Queued), (done_off.id, Status::Checking)]
        );
        apply_hygiene(&s, &plan, "orchestrator").unwrap();
        assert_eq!(s.ticket(stale.id).unwrap().unwrap().status, Status::Queued);
        assert_eq!(s.ticket(live.id).unwrap().unwrap().status, Status::Building);
        assert_eq!(
            s.ticket(done_off.id).unwrap().unwrap().status,
            Status::Checking
        );
        assert_eq!(s.ticket(done_on.id).unwrap().unwrap().status, Status::Done);
        let reopened = s.ticket(done_off.id).unwrap().unwrap();
        assert_eq!(reopened.history.last().unwrap().kind, MoveKind::Reopen);
        // A normal move still treats done as an end.
        assert!(s
            .move_ticket(done_on.id, Status::Checking, &step("no", &[]))
            .is_err());
    }

    #[test]
    fn hygiene_applies_named_dedupe_and_skips_missing_ids() {
        let tmp = Tmp::new("dedupe");
        let s = tmp.store();
        // Ids 1 and 2 stand in for 62/144: failed older, queued duplicate.
        let older = file(&s, "Older copy");
        s.move_ticket(older.id, Status::Failed, &step("gave up", &[]))
            .unwrap();
        let dupe = file(&s, "Third copy");
        let fixes = [
            HygieneFix {
                id: dupe.id,
                to: Status::Failed,
                note: "duplicate of the older id",
            },
            HygieneFix {
                id: older.id,
                to: Status::Queued,
                note: "requeued; duplicate closed",
            },
            HygieneFix {
                id: 999,
                to: Status::Queued,
                note: "missing",
            },
        ];
        let plan = plan_hygiene(&s.tickets(None).unwrap(), None, &fixes).unwrap();
        assert_eq!(plan.len(), 2);
        apply_hygiene(&s, &plan, "orchestrator").unwrap();
        assert_eq!(s.ticket(older.id).unwrap().unwrap().status, Status::Queued);
        assert_eq!(s.ticket(dupe.id).unwrap().unwrap().status, Status::Failed);
        assert_eq!(
            s.ticket(older.id)
                .unwrap()
                .unwrap()
                .history
                .last()
                .unwrap()
                .kind,
            MoveKind::Reopen
        );
    }
}
