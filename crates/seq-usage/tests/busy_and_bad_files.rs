//! A short write lock held by another connection is waited out, and one unreadable file does not stop a scan.
use seq_usage::*;

fn line(i: usize) -> String {
    format!(
        r#"{{"type":"assistant","timestamp":"2026-10-21T10:00:00Z","requestId":"r{i}","message":{{"id":"m{i}","model":"claude-sonnet-4-5","usage":{{"input_tokens":100,"output_tokens":0}}}}}}"#
    ) + "\n"
}

fn tree(name: &str, files: usize) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("sequ-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join("projects/p");
    std::fs::create_dir_all(&dir).unwrap();
    for i in 0..files {
        std::fs::write(dir.join(format!("s{i}.jsonl")), line(i)).unwrap();
    }
    root
}

#[test]
fn a_scan_waits_for_a_short_write_lock_and_skips_nothing() {
    let root = tree("busy", 3);
    let db = root.join("usage.db");
    let u = Usage::open(&db, jiff::tz::TimeZone::UTC).unwrap();
    let locker = rusqlite::Connection::open(&db).unwrap();
    locker.execute_batch("BEGIN IMMEDIATE;").unwrap();
    let release = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        locker.execute_batch("COMMIT;").unwrap();
    });
    let r = LogRoot::claude("a", &root);
    assert_eq!(u.scan(&r).unwrap(), 3);
    release.join().unwrap();
}

#[cfg(unix)]
#[test]
fn one_unreadable_file_does_not_stop_the_scan() {
    let root = tree("badfile", 3);
    // A dangling link named like a log: it is listed, and cannot be read.
    std::os::unix::fs::symlink("/nonexistent/gone", root.join("projects/p/s9.jsonl")).unwrap();
    let u = Usage::memory(jiff::tz::TimeZone::UTC).unwrap();
    let r = LogRoot::claude("a", &root);
    assert_eq!(u.scan(&r).unwrap(), 3);
}
