//! `seqd usage ... --no-scan` answers from what the usage database already holds and does not read the logs again: the
//! app asks for its summary this way, so a page does not wait behind a scan of every log (its watcher and `usage rescan`
//! keep the database current). A database that never read a log fills itself from the newest logs on its first read.
//! Fixtures only.
use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

fn seqd() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut c);
    c
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn json(c: &mut Command) -> Value {
    let o = c.output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    serde_json::from_slice(&o.stdout).unwrap()
}

const WHEN: [&str; 6] = [
    "--days",
    "30",
    "--now",
    "2026-10-21T16:45:00Z",
    "--tz",
    "UTC",
];

#[test]
fn a_no_scan_read_does_not_read_new_logs_until_a_rescan() {
    let d = std::env::temp_dir().join(format!("seqd-nscan-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let logs = d.join("logs");
    let proj = logs.join("projects/-home-u-app");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::copy(
        root().join("tests/fixtures/usage/claude/projects/-home-u-app/s1.jsonl"),
        proj.join("s1.jsonl"),
    )
    .unwrap();
    let data = d.join("data").to_string_lossy().to_string();
    let dir = format!("acc_claude_work={}", logs.display());
    let read = |flags: &[&str]| -> (u64, f64) {
        let mut c = seqd();
        c.args(["usage", "summary"])
            .args(WHEN)
            .args(["--data", &data, "--claude-dir", &dir])
            .args(flags);
        let t = Instant::now();
        let s = json(&mut c);
        (
            s["total_tokens"]["value"].as_u64().unwrap(),
            t.elapsed().as_secs_f64() * 1000.0,
        )
    };
    // Cold database: the first fast read is not empty, it takes in the newest logs itself.
    let (cold, cold_ms) = read(&["--no-scan"]);
    assert_eq!(cold, 68200);
    // A log written after that is not read by a fast read (this is what makes it fast) ...
    std::fs::write(
        proj.join("s2.jsonl"),
        r#"{"type":"assistant","timestamp":"2026-10-21T16:40:00.000Z","sessionId":"s2","requestId":"req_9","message":{"id":"msg_9","model":"claude-opus-4-6","usage":{"input_tokens":700,"output_tokens":300}}}"#.to_string() + "\n",
    )
    .unwrap();
    let (warm, warm_ms) = read(&["--no-scan"]);
    assert_eq!(warm, 68200, "--no-scan must not read the new log");
    // ... a read that scans does (the negative control for the flag), and then the fast read has it too.
    assert_eq!(read(&[]).0, 69200);
    assert_eq!(read(&["--no-scan"]).0, 69200);
    // `rescan` always scans, even with the flag.
    std::fs::write(
        proj.join("s3.jsonl"),
        r#"{"type":"assistant","timestamp":"2026-10-21T16:41:00.000Z","sessionId":"s3","requestId":"req_10","message":{"id":"msg_10","model":"claude-opus-4-6","usage":{"input_tokens":50,"output_tokens":50}}}"#.to_string() + "\n",
    )
    .unwrap();
    let r = json(seqd().args([
        "usage",
        "rescan",
        "--no-scan",
        "--data",
        &data,
        "--claude-dir",
        &dir,
    ]));
    assert_eq!(r["ingested"], 1);
    assert_eq!(read(&["--no-scan"]).0, 69300);
    eprintln!("usage summary --no-scan: cold database {cold_ms:.0} ms (fills itself), warm database {warm_ms:.0} ms");
}
