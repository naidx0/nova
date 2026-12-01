//! `seqd import setup` end to end (ticket 143): each call is its own process on a temp data folder (`--data`) and a fake
//! home (`--home`), so the person's own `~/.claude`, `~/.codex` and Sequence data are never opened.
use serde_json::Value;
use std::path::PathBuf;
use std::process::{Command, Output};

struct Tmp(PathBuf);
impl Tmp {
    fn new(tag: &str) -> Tmp {
        let p = std::env::temp_dir().join(format!("seqd-import-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Tmp(p)
    }
    fn put(&self, rel: &str, text: &str) {
        let p = self.0.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn seqd(t: &Tmp, args: &[&str]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut c);
    c.env_remove("SEQUENCE_DATA")
        .env_remove("SEQUENCE_DB")
        .env_remove("CODEX_HOME")
        .args(args)
        .arg("--data")
        .arg(t.0.join("data"))
        .arg("--home")
        .arg(t.0.join("home"))
        .output()
        .unwrap()
}

fn json(o: &Output) -> Value {
    assert!(
        o.status.success(),
        "exit {:?}: {}{}",
        o.status.code(),
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    serde_json::from_slice(&o.stdout).unwrap()
}

/// A fake `~/.claude` whose one project folder is `repo`, and a workspace linking `repo`. Returns the workspace id.
fn fixture(t: &Tmp) -> String {
    let repo = t.0.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let cwd = serde_json::json!({"type": "user", "cwd": repo.to_string_lossy()}).to_string();
    let token = format!("ghp_{}", "Z9".repeat(18));
    t.put(
        "home/.claude/CLAUDE.md",
        &format!("Always run the tests.\nGITHUB_TOKEN={token}\n"),
    );
    t.put(
        "home/.claude/projects/C--work-app/s1.jsonl",
        &format!("{cwd}\n"),
    );
    t.put(
        "home/.claude/projects/C--work-app/memory/feedback_a.md",
        "---\ntype: feedback\n---\nPrefer small diffs.\n",
    );
    t.put(
        "home/.claude/skills/review/SKILL.md",
        "---\nname: review\n---\nBody\n",
    );
    let w = json(&seqd(t, &["workspaces", "create", "Work", "--by", "me"]));
    let id = w["id"].as_str().unwrap().to_string();
    json(&seqd(
        t,
        &[
            "workspaces",
            "link",
            &id,
            "project",
            &repo.to_string_lossy(),
            "--by",
            "me",
        ],
    ));
    id
}

#[test]
fn import_setup_scans_imports_the_default_sections_and_undoes() {
    let t = Tmp::new("flow");
    let ws = fixture(&t);

    // No subcommand, no source and no workspace are refused: there is no default workspace.
    assert!(!seqd(&t, &["import"]).status.success());
    assert!(!seqd(&t, &["import", "setup", "--from", "claude"])
        .status
        .success());
    assert!(!seqd(
        &t,
        &["import", "setup", "--from", "claude", "--workspace", "Nope"]
    )
    .status
    .success());

    let scan = json(&seqd(
        &t,
        &[
            "import",
            "setup",
            "--scan",
            "--from",
            "claude",
            "--workspace",
            &ws,
        ],
    ));
    let text = scan.to_string();
    assert!(
        text.contains("CLAUDE.md") && text.contains("[redacted]"),
        "{text}"
    );
    assert!(!text.contains("ghp_"), "{text}");

    let dry = json(&seqd(
        &t,
        &[
            "import",
            "setup",
            "--from",
            "claude",
            "--workspace",
            "work",
            "--dry-run",
        ],
    ));
    assert_eq!(dry["dry_run"], true);
    assert!(dry["ledger"].is_null());

    let out = json(&seqd(
        &t,
        &["import", "setup", "--from", "claude", "--workspace", "Work"],
    ));
    assert_eq!(
        out["sections"],
        serde_json::json!(["memory", "instructions"])
    );
    assert_eq!(out["memory"]["added"], 1, "{out}");
    assert_eq!(out["instructions"]["added"], 1, "{out}");
    assert!(out["skills"].is_null(), "skills are opt-in: {out}");
    assert!(!t.0.join("repo/.claude").exists());
    let id = out["ledger"].as_str().unwrap().to_string();

    let hist = json(&seqd(&t, &["import", "setup", "--history"]));
    assert_eq!(hist[0]["id"], id.as_str());

    assert!(!seqd(&t, &["import", "setup", "--undo", "../x"])
        .status
        .success());
    let undone = json(&seqd(&t, &["import", "setup", "--undo", &id]));
    assert_eq!(undone["notes"], 2, "{undone}");
    assert!(!seqd(&t, &["import", "setup", "--undo", &id])
        .status
        .success());
}
