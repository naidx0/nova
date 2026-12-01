//! A scan reads the newest logs first, and a scan with a budget stops after them: a cold database shows the recent
//! days at once and the rest arrives with the next scan.
use seq_usage::*;
use std::fs::File;
use std::time::{Duration, SystemTime};

/// One assistant message of `100 * (i + 1)` input tokens.
fn line(i: usize) -> String {
    let tokens = 100 * (i + 1);
    format!(
        r#"{{"type":"assistant","timestamp":"2026-10-21T10:00:00Z","requestId":"r{i}","message":{{"id":"m{i}","model":"claude-sonnet-4-5","usage":{{"input_tokens":{tokens},"output_tokens":0}}}}}}"#
    ) + "\n"
}

#[test]
fn newest_files_go_first_and_a_budget_leaves_the_rest_for_the_next_scan() {
    let root = std::env::temp_dir().join(format!("sequ-budget-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join("projects/p");
    std::fs::create_dir_all(&dir).unwrap();
    let now = SystemTime::now();
    // File i is i days older than file 0; the names sort the other way round, so a name sort would read the oldest first.
    for i in 0..4usize {
        let f = dir.join(format!("s{}.jsonl", 9 - i));
        std::fs::write(&f, line(i)).unwrap();
        File::options()
            .write(true)
            .open(&f)
            .unwrap()
            .set_modified(now - Duration::from_secs(86_400 * i as u64))
            .unwrap();
    }
    let r = LogRoot::claude("a", &root);
    let u = Usage::memory(jiff::tz::TimeZone::UTC).unwrap();
    assert!(
        !u.has_scanned().unwrap(),
        "negative control: a cold database"
    );
    // A zero budget still reads one file, and it is the newest (100 tokens).
    assert_eq!(u.scan_budget(&r, Some(Duration::ZERO)).unwrap(), 1);
    assert!(u.has_scanned().unwrap());
    let total = |u: &Usage| {
        u.summary(30, 1_792_601_100_000, None)
            .unwrap()
            .total_tokens
            .value
    };
    assert_eq!(total(&u), 100, "the newest file was the one read");
    // The next scan takes the other three and nothing twice; a third finds nothing.
    assert_eq!(u.scan(&r).unwrap(), 3);
    assert_eq!(total(&u), 100 + 200 + 300 + 400);
    assert_eq!(u.scan(&r).unwrap(), 0);
    // Positive control: an unbudgeted scan of a cold database reads all four.
    let v = Usage::memory(jiff::tz::TimeZone::UTC).unwrap();
    assert_eq!(v.scan(&r).unwrap(), 4);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn scan_slice_reports_unfinished_when_budget_cuts_off_after_a_quiet_file() {
    let root = std::env::temp_dir().join(format!("sequ-slice-quiet-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join("projects/p");
    std::fs::create_dir_all(&dir).unwrap();
    let now = SystemTime::now();
    let quiet = dir.join("z-newest-quiet.jsonl");
    let older = dir.join("a-older-usage.jsonl");
    std::fs::write(
        &quiet,
        "{\"type\":\"user\",\"timestamp\":\"2026-10-21T11:00:00Z\"}\n",
    )
    .unwrap();
    std::fs::write(&older, line(0)).unwrap();
    File::options()
        .write(true)
        .open(&older)
        .unwrap()
        .set_modified(now - Duration::from_secs(3600))
        .unwrap();
    let r = LogRoot::claude("a", &root);
    let u = Usage::memory(jiff::tz::TimeZone::UTC).unwrap();
    // Slice 1 visits the newest quiet file (0 added) and hits budget before reaching the older file.
    assert_eq!(u.scan_slice(&r, Some(Duration::ZERO)).unwrap(), (0, false));
    // Next slice reaches the older file and reports done.
    assert_eq!(
        u.scan_slice(&r, Some(Duration::from_secs(10))).unwrap(),
        (1, true)
    );
    let _ = std::fs::remove_dir_all(&root);
}
