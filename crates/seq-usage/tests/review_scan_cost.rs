//! Review measurement (prints, asserts only correctness): cost of re-scanning unchanged logs. Since
//! the head check, every unchanged file is opened and its first 64 bytes read on every scan
//! (`seqd usage ...`, `seqd watch` polls, service start), where before an unchanged file cost one
//! `metadata` call and one indexed lookup.
use seq_usage::*;
use std::time::Instant;

#[test]
fn rescan_of_unchanged_logs_cost() {
    let root = std::env::temp_dir().join(format!("sequ-review-cost-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let n = 2000;
    for i in 0..n {
        let f = root.join(format!("projects/p{}/s{i}.jsonl", i % 40));
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(
            &f,
            format!(
                r#"{{"type":"assistant","timestamp":"2026-10-21T10:00:00Z","requestId":"r{i}","message":{{"id":"m{i}","model":"claude-sonnet-4-5","usage":{{"input_tokens":10,"output_tokens":10}}}}}}"#
            ) + "\n",
        )
        .unwrap();
    }
    let r = LogRoot::claude("a", &root);
    let u = Usage::memory(jiff::tz::TimeZone::UTC).unwrap();
    assert_eq!(u.scan(&r).unwrap(), n);
    let mut best = u128::MAX;
    for _ in 0..5 {
        let t = Instant::now();
        assert_eq!(u.scan(&r).unwrap(), 0);
        best = best.min(t.elapsed().as_micros());
    }
    eprintln!("REVIEW rescan of {n} unchanged files: best of 5 = {best} us");
    let _ = std::fs::remove_dir_all(&root);
}
