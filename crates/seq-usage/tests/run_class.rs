//! Ticket 32: every run Nova records carries the task class it ran as, and the matrix (`by_class`) sums those rows.
use rusqlite::Connection;
use seq_usage::*;
use std::path::PathBuf;

const UTC: fn() -> jiff::tz::TimeZone = || jiff::tz::TimeZone::UTC;
const T0: i64 = 1_800_000_000_000;

fn tmp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("sequ-class-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn run(session: &str, class: RunClass, ts: i64) -> RunUsage {
    RunUsage {
        provider: "claude".into(),
        account_id: "acc".into(),
        session_id: session.into(),
        project: "p".into(),
        model: "claude-sonnet-4-5".into(),
        ts,
        input: 100,
        output: 50,
        cache_write: 20,
        cache_read: 880,
        reasoning: 0,
        request_id: None,
        task_class: class,
    }
}

/// The classes are a closed set; the matrix lists every one of them, measured or empty, in this order.
#[test]
fn the_class_set_is_closed_named_and_round_trips() {
    let names: Vec<&str> = RunClass::ALL.iter().map(|c| c.as_str()).collect();
    assert_eq!(
        names,
        [
            "chat_turn",
            "brief",
            "child",
            "bot",
            "automation",
            "factory",
            "research",
            "unknown"
        ]
    );
    for c in RunClass::ALL {
        assert_eq!(RunClass::parse(c.as_str()), c, "{c:?} round-trips");
        assert!(!c.label().is_empty());
    }
    assert_eq!(RunClass::parse("something-new"), RunClass::Unknown);
    assert_eq!(RunClass::default(), RunClass::Unknown);
}

/// Each run kind lands with its class, and a stored row reads back with it.
#[test]
fn each_run_kind_lands_with_its_class() {
    let u = Usage::memory(UTC()).unwrap();
    // Derived from the set, not hand-listed: a class added later is covered without touching this test.
    for (i, c) in RunClass::ALL
        .into_iter()
        .filter(|c| *c != RunClass::Unknown)
        .enumerate()
    {
        assert!(u
            .insert_run(run(&format!("s-{}", c.as_str()), c, T0 + i as i64 * 60_000))
            .unwrap());
    }
    let rows = u.events(0, None).unwrap();
    for c in RunClass::ALL
        .into_iter()
        .filter(|c| *c != RunClass::Unknown)
    {
        let mine: Vec<_> = rows
            .iter()
            .filter(|e| e.session_id == format!("s-{}", c.as_str()))
            .collect();
        assert_eq!(mine.len(), 1, "one row for {c:?}");
        assert_eq!(mine[0].task_class, c);
        assert_eq!(mine[0].source, Source::Run);
    }
}

/// Negative control: a run that never started writes no row, and so no class.
#[test]
fn a_run_that_never_starts_writes_nothing() {
    let u = Usage::memory(UTC()).unwrap();
    assert!(u.events(0, None).unwrap().is_empty());
    let m = by_class(&u.events(0, None).unwrap());
    assert_eq!(m.len(), RunClass::ALL.len(), "every class has a row");
    assert!(m.iter().all(|r| r.runs == 0 && r.tokens == 0));
    assert!(m.iter().all(|r| r.status == ClassStatus::Empty));
}

/// Rows written before the column existed (and rows ingested from a CLI's own log) read as "unknown".
#[test]
fn old_rows_read_as_unknown_and_migration_keeps_them() {
    let dir = tmp("migrate");
    let path = dir.join("usage.db");
    {
        // A database as the build before this one wrote it: no `task_class`, user_version 1, one run row, one log row.
        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            "CREATE TABLE usage_events(id INTEGER PRIMARY KEY, provider TEXT NOT NULL, account_id TEXT NOT NULL,
               session_id TEXT, project TEXT, model TEXT NOT NULL, ts INTEGER NOT NULL, day TEXT NOT NULL,
               input INTEGER NOT NULL, output INTEGER NOT NULL, cache_write INTEGER NOT NULL, cache_read INTEGER NOT NULL,
               reasoning INTEGER NOT NULL, cost_usd REAL, cost_source TEXT NOT NULL, dedupe_key TEXT NOT NULL UNIQUE,
               sidechain INTEGER NOT NULL DEFAULT 0, agent_id TEXT NOT NULL DEFAULT '', source TEXT NOT NULL DEFAULT 'log',
               request_id TEXT NOT NULL DEFAULT '');
             INSERT INTO usage_events(provider,account_id,session_id,project,model,ts,day,input,output,cache_write,cache_read,
               reasoning,cost_usd,cost_source,dedupe_key,source)
               VALUES('claude','acc','old-run','p','claude-sonnet-4-5',1800000000000,'2027-01-15',10,5,0,0,0,0.01,'estimate','run:old','run'),
                     ('claude','acc','old-log','p','claude-sonnet-4-5',1800000060000,'2027-01-15',20,5,0,0,0,0.02,'log','log:old','log');
             PRAGMA user_version = 1;",
        )
        .unwrap();
    }
    // Read-only, before any migration, the old rows already read as unknown.
    {
        let ro = Usage::open_read_only(&path, UTC()).unwrap();
        let rows = ro.events(0, None).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|e| e.task_class == RunClass::Unknown));
    }
    let u = Usage::open(&path, UTC()).unwrap();
    let rows = u.events(0, None).unwrap();
    assert_eq!(rows.len(), 2, "no row lost by the schema step");
    assert!(rows.iter().all(|e| e.task_class == RunClass::Unknown));
    assert_eq!(rows[0].input, 10);
    assert_eq!(rows[1].input, 20);
    // The schema step is recorded, and a second open is a no-op.
    let v: i64 = Connection::open(&path)
        .unwrap()
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, 2, "user_version 2 is the task_class step");
    drop(u);
    let again = Usage::open(&path, UTC()).unwrap();
    assert_eq!(again.events(0, None).unwrap().len(), 2);
    // New rows beside the old ones keep their own class.
    assert!(again
        .insert_run(run("new", RunClass::Child, T0 + 120_000))
        .unwrap());
    let rows = again.events(0, None).unwrap();
    assert_eq!(
        rows.iter()
            .filter(|e| e.task_class == RunClass::Child)
            .count(),
        1
    );
    assert_eq!(
        rows.iter()
            .filter(|e| e.task_class == RunClass::Unknown)
            .count(),
        2
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The matrix sums are exactly the rows': nothing counted twice, nothing dropped, per class and in total.
#[test]
fn the_matrix_sums_match_the_rows() {
    let u = Usage::memory(UTC()).unwrap();
    let mut n = 0;
    for (class, rows) in [
        (RunClass::ChatTurn, 3),
        (RunClass::Child, 2),
        (RunClass::Bot, 1),
        (RunClass::Brief, 4),
    ] {
        for i in 0..rows {
            n += 1;
            assert!(u
                .insert_run(run(
                    &format!("{}-{i}", class.as_str()),
                    class,
                    T0 + n * 60_000
                ))
                .unwrap());
        }
    }
    // A row from a CLI log carries no class.
    let log = UsageEvent {
        provider: "claude".into(),
        account_id: "acc".into(),
        session_id: "logged".into(),
        project: "p".into(),
        model: "claude-sonnet-4-5".into(),
        ts: T0 + 99 * 60_000,
        input: 500,
        output: 100,
        cache_write: 0,
        cache_read: 0,
        reasoning: 0,
        cost_usd: Some(0.5),
        cost_source: CostSource::Log,
        dedupe_key: "log:1".into(),
        sidechain: false,
        agent_id: String::new(),
        source: Source::Log,
        request_id: String::new(),
        task_class: RunClass::Unknown,
    };
    assert!(u.insert(&log).unwrap());

    let evs = u.events(0, None).unwrap();
    let m = by_class(&evs);
    let get = |c: RunClass| m.iter().find(|r| r.class == c).unwrap();
    assert_eq!(get(RunClass::ChatTurn).runs, 3);
    assert_eq!(get(RunClass::Child).runs, 2);
    assert_eq!(get(RunClass::Bot).runs, 1);
    assert_eq!(get(RunClass::Brief).runs, 4);
    assert_eq!(get(RunClass::Research).runs, 0);
    assert_eq!(get(RunClass::Research).status, ClassStatus::Empty);
    assert_eq!(get(RunClass::Child).status, ClassStatus::Measured);
    assert_eq!(
        get(RunClass::Unknown).runs,
        0,
        "a log row is not a Nova run"
    );
    assert_eq!(get(RunClass::Unknown).log_rows, 1);
    assert_eq!(get(RunClass::Unknown).status, ClassStatus::Unattributed);
    // Per-row figure: 100 + 50 + 20 + 880 = 1050 tokens, 1000 of them context, 880 of those read from cache.
    assert_eq!(get(RunClass::ChatTurn).tokens, 3 * 1050);
    assert_eq!(get(RunClass::ChatTurn).cache_read, 3 * 880);
    assert!((get(RunClass::ChatTurn).cache_hit.unwrap() - 0.88).abs() < 1e-9);
    assert_eq!(get(RunClass::Research).cache_hit, None, "no rows, no share");
    // The whole matrix equals the whole table.
    assert_eq!(
        m.iter().map(|r| r.tokens).sum::<u64>(),
        evs.iter().map(|e| e.tokens()).sum::<u64>()
    );
    assert_eq!(
        m.iter().map(|r| r.runs + r.log_rows).sum::<usize>(),
        evs.len()
    );
    let usd: f64 = m.iter().filter_map(|r| r.usd).sum();
    let rows_usd: f64 = evs.iter().filter_map(|e| e.cost_usd).sum();
    assert!((usd - rows_usd).abs() < 1e-9, "{usd} vs {rows_usd}");
    assert!(get(RunClass::ChatTurn).usd.unwrap() > 0.0);
}

/// A model the price list does not know leaves the class's dollars out and says how many rows are unpriced.
#[test]
fn an_unpriced_row_is_counted_not_zeroed() {
    let u = Usage::memory(UTC()).unwrap();
    let mut r = run("s", RunClass::Child, T0);
    r.model = "no-such-model-9".into();
    assert!(u.insert_run(r).unwrap());
    let m = by_class(&u.events(0, None).unwrap());
    let c = m.iter().find(|r| r.class == RunClass::Child).unwrap();
    assert_eq!((c.runs, c.unpriced), (1, 1));
    assert_eq!(c.usd, None);
}

/// Double counting with the log scan: a run row and the log row of the same request stay one row, whichever arrives
/// first, and the class survives either order.
#[test]
fn the_log_scan_never_double_counts_and_never_loses_the_class() {
    // The run row first: the log row of the same request is dropped, the class stays.
    let u = Usage::memory(UTC()).unwrap();
    let mut r = run("s1", RunClass::Bot, T0);
    r.request_id = Some("msg_1".into());
    assert!(u.insert_run(r).unwrap());
    let log = |request: &str, ts: i64| UsageEvent {
        provider: "claude".into(),
        account_id: "acc".into(),
        session_id: "s1".into(),
        project: "p".into(),
        model: "claude-sonnet-4-5".into(),
        ts,
        input: 100,
        output: 50,
        cache_write: 20,
        cache_read: 880,
        reasoning: 0,
        cost_usd: Some(0.001),
        cost_source: CostSource::Log,
        dedupe_key: format!("log:{request}"),
        sidechain: false,
        agent_id: String::new(),
        source: Source::Log,
        request_id: request.into(),
        task_class: RunClass::Unknown,
    };
    assert!(!u.insert(&log("msg_1", T0 + 500)).unwrap());
    let rows = u.events(0, None).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].task_class, RunClass::Bot);

    // The log row first: the run row is the duplicate, and it hands its class to the row that counted the request.
    let u = Usage::memory(UTC()).unwrap();
    assert!(u.insert(&log("msg_2", T0)).unwrap());
    let mut r = run("s1", RunClass::Automation, T0 + 500);
    r.request_id = Some("msg_2".into());
    assert!(!u.insert_run(r).unwrap(), "the request is counted once");
    let rows = u.events(0, None).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].source, Source::Log);
    assert_eq!(rows[0].task_class, RunClass::Automation);
    let m = by_class(&rows);
    let a = m.iter().find(|r| r.class == RunClass::Automation).unwrap();
    assert_eq!(a.tokens, 1050, "counted once, under the class");
    assert_eq!(m.iter().map(|r| r.tokens).sum::<u64>(), 1050);
}

/// A research-topic chat is research, whatever turn or side thread ran it; nothing else changes class.
#[test]
fn only_chat_turns_and_children_become_research() {
    for c in RunClass::ALL {
        let r = c.with_topic("research");
        match c {
            RunClass::ChatTurn | RunClass::Child => assert_eq!(r, RunClass::Research),
            _ => assert_eq!(r, c, "{c:?} keeps its class"),
        }
        assert_eq!(c.with_topic("code"), c);
        assert_eq!(c.with_topic("chat"), c);
    }
}
