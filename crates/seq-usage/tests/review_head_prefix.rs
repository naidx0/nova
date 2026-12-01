//! Review repro: the 64-byte head check cannot tell two Claude logs apart, because real Claude Code
//! session files start with the same 64 bytes (`{"type":"queue-operation","operation":"enqueue",
//! "timestamp":"202...`). A log rewritten in place (Windows has no inode, so the head is the only
//! guard) keeps the old offset and silently skips the lines before it.
use seq_usage::*;
use std::path::PathBuf;

fn tmp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("sequ-review-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

/// The first line of a current Claude Code session log (shape copied from Claude Code 2.x logs).
fn queue_line(ts: &str, session: &str) -> String {
    format!(
        r#"{{"type":"queue-operation","operation":"enqueue","timestamp":"{ts}","sessionId":"{session}"}}"#
    )
}

fn assistant(id: &str) -> String {
    format!(
        r#"{{"type":"assistant","timestamp":"2026-10-21T10:00:{id:0>2}Z","requestId":"r{id}","message":{{"id":"m{id}","model":"claude-sonnet-4-5","usage":{{"input_tokens":10,"output_tokens":10}}}}}}"#
    )
}

#[test]
fn rewritten_claude_log_with_the_same_64_byte_prefix_is_reread_from_zero() {
    let root = tmp("prefix");
    let f = root.join("projects/p/s.jsonl");
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    let r = LogRoot::claude("a", &root);
    let u = Usage::memory(jiff::tz::TimeZone::UTC).unwrap();
    let q1 = queue_line("2026-10-21T09:00:00.000Z", "aaaaaaaa");
    let q2 = queue_line("2026-10-22T11:30:00.000Z", "bbbbbbbb");
    // Precondition of the scenario: both first lines share the 64 bytes the cursor remembers.
    assert_eq!(q1.as_bytes()[..64], q2.as_bytes()[..64]);
    std::fs::write(&f, format!("{q1}\n{}\n", assistant("1"))).unwrap();
    assert_eq!(u.scan(&r).unwrap(), 1);
    // The log is rewritten in place with different, longer content.
    std::fs::write(
        &f,
        format!(
            "{q2}\n{}\n{}\n{}\n",
            assistant("2"),
            assistant("3"),
            assistant("4")
        ),
    )
    .unwrap();
    assert_eq!(
        u.scan(&r).unwrap(),
        3,
        "every line of the rewritten log (m2, m3, m4)"
    );
    let _ = std::fs::remove_dir_all(&root);
}
