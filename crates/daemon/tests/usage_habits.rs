//! `seqd usage habits`: the weekly habit review's measured input. It reads the person's default homes (here a temporary
//! home holding the fixture week, never the real one), finds the planted habits, and changes nothing: the instruction
//! files and logs stay byte for byte as they were and no data folder is created. Fixtures only.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if src.is_dir() {
            copy_tree(&src, &dst);
        } else {
            std::fs::copy(&src, &dst).unwrap();
        }
    }
}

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

/// A home with the fixture week in its default log folders and the instruction files a review may propose edits to.
fn home(tag: &str, week: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("seqd-habits-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let fx = root().join("tests/fixtures/habits").join(week);
    copy_tree(&fx.join("claude"), &d.join("home/.claude"));
    copy_tree(&fx.join("codex"), &d.join("home/.codex"));
    std::fs::write(
        d.join("home/.claude/CLAUDE.md"),
        "# Rules\r\n\r\n- Read files once.\r\n",
    )
    .unwrap();
    std::fs::write(
        d.join("home/.codex/AGENTS.md"),
        "# Agents\n- Run the tests before you say done.\n",
    )
    .unwrap();
    d
}

fn seqd(d: &Path, extra: &[&str]) -> std::process::Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut c);
    c.args([
        "usage",
        "habits",
        "--days",
        "7",
        "--now",
        "2026-10-29T12:00:00Z",
        "--data",
    ])
    .arg(d.join("data"))
    .args(extra)
    .env("HOME", d.join("home"))
    .env("USERPROFILE", d.join("home"))
    .env_remove("CLAUDE_CONFIG_DIR")
    .env_remove("CODEX_HOME")
    .env_remove("SEQUENCE_DATA");
    c.output().unwrap()
}

#[test]
fn habits_finds_the_planted_week_in_the_default_homes_and_changes_nothing() {
    let d = home("dirty", "dirty");
    let before = snapshot(&d.join("home"));
    let o = seqd(&d, &["--json"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    let ids: Vec<&str> = v["habits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        ["many_subagents", "large_outputs", "failing_retries"],
        "{v:#}"
    );
    assert_eq!(v["habits"][0]["examples"][0]["session_id"], "s-many");
    assert_eq!(
        v["habits"][2]["examples"][0]["detail"]
            .as_str()
            .unwrap()
            .split(" (")
            .next(),
        Some("cargo test")
    );
    assert_eq!(v["read"]["files"], 11);
    assert_eq!(v["read"]["nova_db"], "none");
    assert_eq!(v["totals"]["requests"], 34);
    // Read-only: every file of the home (logs, CLAUDE.md, AGENTS.md) is byte-identical, and no data folder was made.
    assert_eq!(before, snapshot(&d.join("home")));
    assert!(!d.join("data").exists());

    // The same in words for a person at a terminal.
    let o = seqd(&d, &[]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let text = String::from_utf8_lossy(&o.stdout);
    assert!(
        text.contains("1. Starts 4 or more sub-agents for one session: $"),
        "{text}"
    );
    assert!(
        text.contains("3. Retries a failing command 3 or more times"),
        "{text}"
    );
    assert_eq!(before, snapshot(&d.join("home")));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_clean_week_says_so() {
    let d = home("clean", "clean");
    let o = seqd(&d, &[]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let text = String::from_utf8_lossy(&o.stdout);
    assert!(text.contains("No habit crossed its threshold."), "{text}");
    let v: Value = serde_json::from_slice(&seqd(&d, &["--json"]).stdout).unwrap();
    assert_eq!(v["habits"], serde_json::json!([]));
    let _ = std::fs::remove_dir_all(&d);
}
