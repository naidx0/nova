//! The weekly habit review's aggregation (`seq_usage::habits`): planted habits in fixture transcripts are found in the
//! order of their planted cost, a clean week has none, rows outside the window and rows Nova's database repeats are not
//! counted, and nothing it reads is changed. Fixtures only (tests/fixtures/habits); the person's own logs are never read.
use seq_usage::habits::{scan, HabitKind, HabitReport};
use seq_usage::{pricing, LogRoot, RunUsage, Usage};
use std::path::{Path, PathBuf};

const NOW: &str = "2026-10-29T12:00:00Z";

fn fixtures(week: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/habits")
        .join(week)
}
fn roots(week: &str) -> Vec<LogRoot> {
    let d = fixtures(week);
    vec![
        LogRoot::claude("default", &d.join("claude")),
        LogRoot::codex("default", &d.join("codex")),
    ]
}
fn now() -> i64 {
    NOW.parse::<jiff::Timestamp>().unwrap().as_millisecond()
}
fn tmp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("sequ-habits-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}
fn sonnet(i: u64, o: u64, cw: u64, cr: u64) -> f64 {
    pricing::cost("claude-sonnet-4-6", i, o, cw, cr).unwrap()
}
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}
fn ids(r: &HabitReport) -> Vec<HabitKind> {
    r.habits.iter().map(|h| h.id).collect()
}
/// Every file under `dir` with its bytes, sorted by path.
fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = vec![];
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push((p.clone(), std::fs::read(&p).unwrap()));
            }
        }
    }
    out.sort();
    out
}

/// A Nova usage database with one run row (a 120k-token prompt), one log row (never taken from this database) and one
/// run row for a message the transcripts already count (dropped as a duplicate).
fn nova_db(dir: &Path) -> PathBuf {
    let path = dir.join("usage.db");
    let u = Usage::open(&path, jiff::tz::TimeZone::UTC).unwrap();
    let at = "2026-10-28T12:00:00Z"
        .parse::<jiff::Timestamp>()
        .unwrap()
        .as_millisecond();
    let run = |session: &str, input: u64, cache_read: u64, request: &str| RunUsage {
        provider: "claude".into(),
        account_id: "default".into(),
        session_id: session.into(),
        project: "C:/work/gamma".into(),
        model: "claude-sonnet-4-6".into(),
        ts: at,
        input,
        output: 50,
        cache_write: 0,
        cache_read,
        reasoning: 0,
        request_id: Some(request.into()),
        task_class: seq_usage::RunClass::Unknown,
    };
    assert!(u
        .insert_run(run("nova-1", 1000, 119_000, "nova-req-1"))
        .unwrap());
    assert!(u.insert_run(run("s-big", 1000, 499_000, "m-b2")).unwrap());
    let mut log = run("nova-log", 1000, 900_000, "nova-log-1").into_event();
    log.source = seq_usage::Source::Log;
    log.dedupe_key = "claude:nova-log-1:".into();
    assert!(u.insert(&log).unwrap());
    drop(u);
    path
}

#[test]
fn the_planted_habits_come_out_in_the_order_of_their_planted_cost() {
    let dir = tmp("dirty");
    let db = nova_db(&dir);
    let before = (snapshot(&fixtures("dirty")), std::fs::read(&db).unwrap());
    let r = scan(&roots("dirty"), Some(&db), 7, now()).unwrap();

    // Planted: 5 sub-agents of 2 requests each; 100 KB of `cat build.log` carried by 10 later requests; `cargo test`
    // failing 4 times (3 retries). Their planted costs, computed here from the price list, decide the order.
    let subagents = 10.0 * sonnet(10, 500, 5000, 30_000);
    let large = pricing::cost("claude-sonnet-4-6", 0, 0, 25_600, 25_600 * 9).unwrap();
    let retries = 3.0 * sonnet(10, 100, 1000, 50_000);
    assert!(
        subagents > large && large > retries,
        "{subagents} {large} {retries}"
    );
    assert_eq!(
        ids(&r),
        vec![
            HabitKind::ManySubagents,
            HabitKind::LargeOutputs,
            HabitKind::FailingRetries
        ],
        "{r:#?}"
    );

    let h = &r.habits[0];
    assert!(close(h.usd, subagents), "{h:#?}");
    assert_eq!(
        (h.instances, h.sessions, h.examples[0].session_id.as_str()),
        (5, 1, "s-many")
    );
    assert_eq!(h.examples[0].project, "alpha");
    let h = &r.habits[1];
    assert!(close(h.usd, large), "{h:#?}");
    assert_eq!(
        (h.tokens, h.instances, h.examples[0].session_id.as_str()),
        (256_000, 1, "s-big")
    );
    assert!(
        h.examples[0].detail.starts_with("cat build.log (1x"),
        "{}",
        h.examples[0].detail
    );
    let h = &r.habits[2];
    assert!(close(h.usd, retries), "{h:#?}");
    assert_eq!(
        (h.instances, h.examples[0].session_id.as_str()),
        (3, "s-retry")
    );
    // The command's first two words name it; its arguments never reach the report.
    assert!(
        h.examples[0].detail.starts_with("cargo test (3x"),
        "{}",
        h.examples[0].detail
    );
    assert!(!format!("{r:?}").contains("-p alpha"));

    // Below the top 3, still measured: long context (the Codex request's 150k prompt and Nova's 120k run row) and the
    // small repeat read of lib.rs. No cache misses were planted, so none are found.
    let long = 0.03 * 50.0 / 150.0 + sonnet(1000, 0, 0, 119_000) * 20.0 / 120.0;
    let reread = pricing::cost("claude-sonnet-4-6", 0, 0, 2048, 2048).unwrap();
    let considered: Vec<HabitKind> = r.considered.iter().map(|c| c.0).collect();
    assert_eq!(
        considered,
        vec![
            HabitKind::ManySubagents,
            HabitKind::LargeOutputs,
            HabitKind::FailingRetries,
            HabitKind::LongContext,
            HabitKind::RepeatedReads
        ]
    );
    assert!(close(r.considered[3].1, long), "{:?}", r.considered);
    assert!(close(r.considered[4].1, reread), "{:?}", r.considered);

    // Totals: 5 + 11 + 2 + 10 + 4 transcript requests, 2 Codex requests and Nova's one new run row. The Oct 1 session in a
    // file written now, the log row and the repeated run row are not counted.
    assert_eq!(r.totals.requests, 35, "{:#?}", r.totals);
    assert_eq!(r.read.nova_db, "1 run rows");
    assert_eq!(r.read.files, 11);
    let share = r.habits[0].share.unwrap();
    assert!(close(share, subagents / r.totals.usd));

    // Read-only: the logs and Nova's database are byte for byte as they were, and no journal file was left behind.
    assert_eq!(
        before,
        (snapshot(&fixtures("dirty")), std::fs::read(&db).unwrap())
    );
    assert!(!dir.join("usage.db-wal").exists() && !dir.join("usage.db-shm").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_clean_week_has_no_habits_and_a_window_that_misses_everything_counts_nothing() {
    let r = scan(&roots("clean"), None, 7, now()).unwrap();
    assert!(r.habits.is_empty() && r.considered.is_empty(), "{r:#?}");
    assert_eq!(r.totals.requests, 6);
    assert_eq!(r.read.nova_db, "not asked");
    // The dirty week seen from a month later: every line is older than the window.
    let later = now() + 30 * seq_usage::habits::DAY;
    let r = scan(&roots("dirty"), None, 7, later).unwrap();
    assert!(r.habits.is_empty() && r.totals.requests == 0, "{r:#?}");
    // Without Nova's database the totals lose its row, and the habits keep their order.
    let r = scan(
        &roots("dirty"),
        Some(&tmp("none").join("usage.db")),
        7,
        now(),
    )
    .unwrap();
    assert_eq!((r.totals.requests, r.read.nova_db.as_str()), (34, "none"));
    assert_eq!(
        ids(&r),
        vec![
            HabitKind::ManySubagents,
            HabitKind::LargeOutputs,
            HabitKind::FailingRetries
        ]
    );
}
