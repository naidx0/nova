//! `seqd watch`: status checks are paced and never leave a zombie. Fake binaries only.
#![cfg(unix)]
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn seqd() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut c);
    c.env("SEQUENCE_DATA", "");
    c
}

/// A bin dir whose `fake-claude` logs each call then runs `body`.
fn bin_dir(root: &Path, body: &str) -> PathBuf {
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let real = repo().join("tests/fixtures/fake-bins/fake-claude");
    let script = format!(
        "#!/bin/sh\necho \"$$ $*\" >> \"{log}\"\n{body}\n",
        log = root.join("calls.log").display(),
        body = body.replace("REAL", &real.display().to_string()),
    );
    let p = bin.join("fake-claude");
    std::fs::write(&p, script).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

fn setup(name: &str, body: &str) -> (PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!("seqd-watch-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let data = root.join("data");
    let st = seqd()
        .args(["accounts", "add", "claude", "Work", "--data"])
        .arg(&data)
        .output()
        .unwrap();
    assert!(
        st.status.success(),
        "{}",
        String::from_utf8_lossy(&st.stderr)
    );
    let bin = bin_dir(&root, body);
    (root, bin)
}

fn calls(root: &Path) -> usize {
    std::fs::read_to_string(root.join("calls.log"))
        .map(|s| s.lines().filter(|l| l.contains("auth status")).count())
        .unwrap_or(0)
}

#[test]
fn status_is_checked_once_per_period() {
    let (root, bin) = setup("count", "exec REAL \"$@\"");
    let mut child = seqd()
        .args([
            "watch",
            "--interval",
            "100",
            "--status-every",
            "10000",
            "--bin-dir",
        ])
        .arg(&bin)
        .arg("--data")
        .arg(root.join("data"))
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    // Wait for the first check itself (bounded): under load seqd may not have made it yet. A 60 s
    // `--status-every` would make a missed first check cost the whole budget before the next try —
    // the deadline used to race the period itself — so the test asks on a 10 s period instead; the
    // once-per-period assert below still catches a watcher that checks every tick.
    let deadline = Instant::now() + Duration::from_secs(60);
    while calls(&root) == 0 && Instant::now() < deadline {
        // wait: the real seqd child logs its first status check on its own schedule; poll the call log
        std::thread::sleep(Duration::from_millis(50));
    }
    let first = calls(&root);
    // wait: keep the real watcher running for 15 `--interval` ticks (100 ms each) after the first check
    std::thread::sleep(Duration::from_millis(1500));
    let after = calls(&root);
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(first, 1, "the first status check never came within 60 s");
    assert_eq!(after, 1, "one status check per account per period");
}

#[test]
fn a_new_line_is_ingested_by_the_live_tail_in_seconds_while_the_full_rescan_waits_ten_minutes() {
    use std::io::{BufRead, BufReader};
    let root = std::env::temp_dir().join(format!("seqd-watch-tail-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let logs = root.join("cfg/projects/p");
    std::fs::create_dir_all(&logs).unwrap();
    let line = |id: u64| {
        format!(
            "{}\n",
            r#"{"type":"assistant","timestamp":"2026-10-21T10:00:00Z","requestId":"rID","message":{"id":"mID","model":"claude-sonnet-4-5","usage":{"input_tokens":100,"output_tokens":0}}}"#
                .replace("ID", &id.to_string())
        )
    };
    let before = logs.join("before.jsonl");
    std::fs::write(&before, line(1)).unwrap();
    let mut child = seqd()
        .args([
            "watch",
            "--interval",
            "5000",
            "--rescan-every",
            "600000",
            "--status-every",
            "600000",
        ])
        .arg("--claude-dir")
        .arg(format!("a={}", root.join("cfg").display()))
        .arg("--data")
        .arg(root.join("data"))
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let out = child.stdout.take().unwrap();
    std::thread::spawn(move || {
        for l in BufReader::new(out).lines().map_while(Result::ok) {
            let _ = tx.send(l);
        }
    });
    // True once `want` rows in all were reported ingested.
    let mut rows = 0;
    let mut ingested = |want: u64, budget: Duration| {
        let start = Instant::now();
        while rows < want && start.elapsed() < budget {
            if let Ok(l) = rx.recv_timeout(Duration::from_millis(50)) {
                let v: serde_json::Value = serde_json::from_str(&l).unwrap_or_default();
                if v["event"] == "usage://ingested" {
                    rows += v["payload"]["count"].as_u64().unwrap_or(0);
                }
            }
        }
        rows >= want
    };
    // The tail scans once its watcher is on (row 1). From then on a new line is in within seconds whether or not FSEvents
    // reports it: the tail also looks at the logs written lately every second.
    let ready = ingested(1, Duration::from_secs(60));
    let seen = ready && {
        std::fs::write(logs.join("s.jsonl"), line(2)).unwrap();
        ingested(2, Duration::from_secs(3))
    };
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(
        ready,
        "the watch never reported the log it was started on within 60 s"
    );
    assert!(seen, "no usage://ingested within 3 s of the new line");
}
