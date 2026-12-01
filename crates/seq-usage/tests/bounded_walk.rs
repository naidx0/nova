//! The log walk ends on link loops and stays inside a depth and file cap.
use seq_usage::*;
#[cfg(unix)]
use std::time::{Duration, Instant};

fn line(i: usize) -> String {
    format!(
        r#"{{"type":"assistant","timestamp":"2026-10-21T10:00:00Z","requestId":"r{i}","message":{{"id":"m{i}","model":"claude-sonnet-4-5","usage":{{"input_tokens":100,"output_tokens":0}}}}}}"#
    ) + "\n"
}

#[cfg(unix)]
#[test]
fn a_link_loop_in_the_log_tree_ends_and_finds_the_real_file() {
    let root = std::env::temp_dir().join(format!("sequ-loop-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join("projects/p");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("s.jsonl"), line(0)).unwrap();
    std::os::unix::fs::symlink("..", dir.join("up1")).unwrap();
    std::os::unix::fs::symlink("../..", dir.join("up2")).unwrap();
    let r = LogRoot::claude("a", &root);
    let u = Usage::memory(jiff::tz::TimeZone::UTC).unwrap();
    let start = Instant::now();
    assert_eq!(u.scan(&r).unwrap(), 1);
    assert!(start.elapsed() < Duration::from_secs(1));
}

#[test]
fn a_tree_deeper_than_the_cap_is_not_followed_to_the_bottom() {
    let root = std::env::temp_dir().join(format!("sequ-deep-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let mut dir = root.join("projects");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("near.jsonl"), line(0)).unwrap();
    for i in 0..12 {
        dir = dir.join(format!("d{i}"));
    }
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("far.jsonl"), line(1)).unwrap();
    let r = LogRoot::claude("a", &root);
    let u = Usage::memory(jiff::tz::TimeZone::UTC).unwrap();
    assert_eq!(
        u.scan(&r).unwrap(),
        1,
        "only the near file is within the depth cap"
    );
}
