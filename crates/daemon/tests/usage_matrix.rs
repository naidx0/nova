//! `seqd usage matrix`: the cost matrix by kind of run, read from Nova's usage database. Every kind is listed, measured or
//! empty, and the sums are the rows' sums. Temp data folder and home only.
use seq_usage::{RunClass, RunUsage, Usage};
use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;

const NOW: &str = "2026-10-31T12:00:00Z";

fn now_ms() -> i64 {
    NOW.parse::<jiff::Timestamp>().unwrap().as_millisecond()
}

/// `seqd usage matrix <extra>` on this data folder, as of a fixed "now".
fn matrix(data: &PathBuf, extra: &[&str]) -> std::process::Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut c);
    c.env("HOME", data).env("USERPROFILE", data);
    c.args(["usage", "matrix"]).args(extra);
    c.args([
        "--data",
        data.to_str().unwrap(),
        "--now",
        NOW,
        "--tz",
        "UTC",
        "--no-scan",
    ]);
    c.output().unwrap()
}

fn data(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("seqd-matrix-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn run(session: &str, class: RunClass, ago_days: i64) -> RunUsage {
    RunUsage {
        provider: "claude".into(),
        account_id: "acc".into(),
        session_id: session.into(),
        project: "p".into(),
        model: "claude-sonnet-4-5".into(),
        ts: now_ms() - ago_days * 86_400_000,
        input: 100,
        output: 50,
        cache_write: 20,
        cache_read: 880,
        reasoning: 0,
        request_id: None,
        task_class: class,
    }
}

#[test]
fn the_matrix_lists_every_class_and_sums_the_rows() {
    let d = data("sums");
    {
        let u = Usage::open(d.join("usage.db"), jiff::tz::TimeZone::UTC).unwrap();
        for (i, c) in [
            RunClass::ChatTurn,
            RunClass::ChatTurn,
            RunClass::Child,
            RunClass::Bot,
        ]
        .into_iter()
        .enumerate()
        {
            assert!(u.insert_run(run(&format!("s{i}"), c, 1)).unwrap());
        }
        // Older than the window: not in a 7-day matrix.
        assert!(u.insert_run(run("old", RunClass::Brief, 30)).unwrap());
    }
    let out = matrix(&d, &["--json"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["days"], 7);
    let rows = v["classes"].as_array().unwrap();
    let names: Vec<&str> = rows.iter().map(|r| r["class"].as_str().unwrap()).collect();
    let all: Vec<&str> = RunClass::ALL.iter().map(|c| c.as_str()).collect();
    assert_eq!(names, all, "every class is a row, in the matrix order");
    let by = |c: &str| rows.iter().find(|r| r["class"] == c).unwrap();
    assert_eq!(by("chat_turn")["runs"], 2);
    assert_eq!(by("chat_turn")["tokens"], 2100);
    assert_eq!(by("chat_turn")["status"], "measured");
    assert_eq!(by("child")["runs"], 1);
    assert_eq!(by("bot")["runs"], 1);
    assert_eq!(
        by("brief")["runs"],
        0,
        "the 30-day-old row is outside the window"
    );
    assert_eq!(by("brief")["status"], "empty");
    assert_eq!(by("research")["status"], "empty");
    let runs: u64 = rows.iter().map(|r| r["runs"].as_u64().unwrap()).sum();
    let tokens: u64 = rows.iter().map(|r| r["tokens"].as_u64().unwrap()).sum();
    assert_eq!((runs, tokens), (4, 4 * 1050));

    // A wider window takes the old row in.
    let out = matrix(&d, &["--json", "--days", "90"]);
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    let brief = v["classes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["class"] == "brief")
        .unwrap()
        .clone();
    assert_eq!(brief["runs"], 1);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_text_table_says_which_rows_are_measured_and_which_are_empty() {
    let d = data("text");
    {
        let u = Usage::open(d.join("usage.db"), jiff::tz::TimeZone::UTC).unwrap();
        assert!(u.insert_run(run("s", RunClass::Child, 1)).unwrap());
    }
    let out = matrix(&d, &[]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let t = String::from_utf8(out.stdout).unwrap();
    for c in RunClass::ALL {
        assert!(t.contains(c.label()), "{} is a row: {t}", c.label());
    }
    let line = |label: &str| {
        t.lines()
            .find(|l| l.starts_with(label))
            .unwrap()
            .to_string()
    };
    assert!(line("Sub-agent").contains("measured"), "{t}");
    assert!(
        line("Sub-agent").contains("88.0%"),
        "cache hit 880 of 1000 context: {t}"
    );
    assert!(line("Research").contains("empty"), "{t}");
    assert!(line("Mission Control builder").contains("empty"), "{t}");
    // An empty database is all empty, never an error.
    let e = data("empty");
    let out = matrix(&e, &[]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let t = String::from_utf8(out.stdout).unwrap();
    assert_eq!(t.matches("measured").count(), 0, "{t}");
    assert_eq!(t.matches("empty").count(), RunClass::ALL.len(), "{t}");
    let _ = std::fs::remove_dir_all(&d);
    let _ = std::fs::remove_dir_all(&e);
}
