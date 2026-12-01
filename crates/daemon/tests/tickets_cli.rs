//! `seqd ticket new|list|show|move|fail` end to end on a temp database: every call is its own process, so each one
//! also proves the ticket survived reopening the store. No agent, network or real database is touched.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Tmp(PathBuf);
impl Tmp {
    fn new(tag: &str) -> Tmp {
        let p = std::env::temp_dir().join(format!("seqd-tickets-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Tmp(p)
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// seqd on the temp database through `$SEQUENCE_DB`, the variable every store command reads first, so the person's
/// own database is never opened even when their shell sets one.
fn seqd(db: &Path, args: &[&str]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut c);
    c.env("SEQUENCE_DB", db)
        .env_remove("SEQUENCE_DATA")
        .args(args);
    c.output().unwrap()
}
fn ok(db: &Path, args: &[&str]) -> String {
    let o = seqd(db, args);
    assert!(
        o.status.success(),
        "seqd {args:?}: {}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap()
}
fn json(db: &Path, args: &[&str]) -> Value {
    let mut a = args.to_vec();
    a.push("--json");
    serde_json::from_str(&ok(db, &a)).unwrap()
}
/// A refused call: exit 1, the JSON error on stdout.
fn refused(db: &Path, args: &[&str]) -> Value {
    let mut a = args.to_vec();
    a.push("--json");
    let o = seqd(db, &a);
    assert_eq!(o.status.code(), Some(1), "seqd {a:?} must be refused");
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    v["error"].clone()
}
fn kinds(t: &Value) -> Vec<String> {
    t["history"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["kind"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn a_ticket_is_filed_moved_failed_to_the_person_resumed_and_shown() {
    let tmp = Tmp::new("roundtrip");
    let db = tmp.0.join("sequence.db");
    let t = json(
        &db,
        &[
            "ticket",
            "new",
            "--type",
            "backend",
            "--title",
            "Ticket engine",
            "--spec",
            "State machine in core",
            "--check",
            "cargo test -p sequence-core tickets",
            "--check",
            "node scripts/verify.mjs touched",
            "--by",
            "orchestrator",
        ],
    );
    let id = t["id"].as_i64().unwrap();
    let ids = id.to_string();
    let id = ids.as_str();
    assert_eq!(t["status"], "queued");
    assert_eq!(t["type"], "backend");
    assert_eq!(t["role"], "rust-builder");
    assert_eq!(t["checks"].as_array().unwrap().len(), 2);
    assert_eq!(
        t["cost_usd"],
        Value::Null,
        "unpriced until something records spend"
    );
    assert_eq!(t["history"][0]["actor"], "orchestrator");

    // A child filed from it, and a parent that is not there.
    let child = json(
        &db,
        &[
            "ticket", "new", "--type", "test", "--title", "Flake", "--spec", "s", "--parent", id,
        ],
    );
    assert_eq!(child["parent"].as_i64().unwrap().to_string(), id);
    assert_eq!(
        refused(
            &db,
            &["ticket", "new", "--type", "test", "--title", "x", "--spec", "s", "--parent", "999"]
        )["code"],
        "no_such_ticket"
    );
    assert_eq!(
        refused(
            &db,
            &["ticket", "new", "--type", "frontend", "--title", "x", "--spec", "s"]
        )["code"],
        "invalid"
    );

    json(&db, &["ticket", "move", id, "planning"]);
    let b = json(
        &db,
        &[
            "ticket",
            "move",
            id,
            "building",
            "--link",
            "branch=feat/factory-engine",
            "--agent",
            "claude",
            "--model",
            "sonnet-5.5",
            "--cost",
            "0.40",
            "--by",
            "orchestrator",
        ],
    );
    assert_eq!(
        b["links"][0],
        serde_json::json!({"key": "branch", "value": "feat/factory-engine"})
    );
    assert_eq!(
        (b["agent"].as_str(), b["model"].as_str()),
        (Some("claude"), Some("sonnet-5.5"))
    );
    json(
        &db,
        &[
            "ticket",
            "move",
            id,
            "checking",
            "--link",
            "commit=abc123",
            "--note",
            "built",
        ],
    );

    // Back to building only through fail.
    let e = refused(&db, &["ticket", "move", id, "building"]);
    assert_eq!(e["code"], "return_needs_fail");
    let r = json(
        &db,
        &[
            "ticket",
            "fail",
            id,
            "--reason",
            "gate red: clippy",
            "--by",
            "gates",
        ],
    );
    assert_eq!(
        (r["status"].as_str(), r["retries"].as_i64()),
        (Some("building"), Some(1))
    );
    json(&db, &["ticket", "move", id, "checking"]);
    json(&db, &["ticket", "move", id, "gates"]);
    json(&db, &["ticket", "move", id, "review"]);
    let p = json(
        &db,
        &[
            "ticket",
            "fail",
            id,
            "--reason",
            "review: no locking test",
            "--by",
            "reviewer",
            "--cost",
            "0.10",
        ],
    );
    assert_eq!(
        (p["status"].as_str(), p["retries"].as_i64()),
        (Some("needs-person"), Some(2))
    );
    assert!((p["cost_usd"].as_f64().unwrap() - 0.5).abs() < 1e-9);

    // The person's ticket does not move on by itself, and the refusal says what it can do.
    // Changed contract (507 Merge): needs-person to done is on the line, and still needs its commit on main.
    assert_eq!(
        refused(&db, &["ticket", "move", id, "done"])["code"],
        "done_off_main"
    );
    let e = refused(&db, &["ticket", "move", id, "review"]);
    assert_eq!(e["code"], "illegal");
    assert_eq!(
        e["allowed"],
        serde_json::json!(["queued", "planning", "building", "done", "failed"])
    );
    assert!(e["message"].as_str().unwrap().contains("needs-person"));
    assert_eq!(
        refused(&db, &["ticket", "fail", id])["code"],
        "usage",
        "fail needs --reason"
    );
    assert_eq!(
        refused(&db, &["ticket", "move", "999", "planning"])["code"],
        "no_such_ticket"
    );

    let back = json(
        &db,
        &[
            "ticket",
            "move",
            id,
            "building",
            "--by",
            "person",
            "--note",
            "take it again",
        ],
    );
    assert_eq!(
        (back["status"].as_str(), back["retries"].as_i64()),
        (Some("building"), Some(0))
    );
    assert_eq!(
        kinds(&back),
        [
            "filed", "advance", "advance", "advance", "return", "advance", "advance", "advance",
            "escalate", "resume"
        ]
    );
    assert_eq!(back["history"][4]["note"], "gate red: clippy");
    assert_eq!(back["history"][4]["actor"], "gates");

    // show agrees with the last write; list filters by status.
    assert_eq!(json(&db, &["ticket", "show", id]), back);
    let all = json(&db, &["ticket", "list"]);
    assert_eq!(all.as_array().unwrap().len(), 2);
    let building = json(&db, &["ticket", "list", "--status", "building"]);
    assert_eq!(building.as_array().unwrap().len(), 1);
    assert_eq!(building[0]["id"].as_i64().unwrap().to_string(), id);
    assert_eq!(
        json(&db, &["ticket", "list", "--status", "done"]),
        serde_json::json!([])
    );
    assert_eq!(
        refused(&db, &["ticket", "list", "--status", "shipped"])["code"],
        "invalid"
    );

    // Plain text is the default.
    let text = ok(&db, &["ticket", "show", id]);
    for want in [
        "Ticket engine",
        "building",
        "backend",
        "retries 0/2",
        "cargo test -p sequence-core tickets",
        "branch = feat/factory-engine",
        "commit = abc123",
        "$0.50",
        "gate red: clippy",
        "next: checking, failed, needs-person",
    ] {
        assert!(text.contains(want), "{want:?} not in:\n{text}");
    }
    let list = ok(&db, &["ticket", "list"]);
    assert_eq!(list.lines().count(), 2, "{list}");
    assert!(list.lines().next().unwrap().contains("Ticket engine"));
    let o = seqd(&db, &["ticket", "move", id, "done"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("cannot move"),
        "text errors go to stderr"
    );
}

#[test]
fn ticket_acceptance_items_are_filed_and_shown() {
    let tmp = Tmp::new("acceptance");
    let db = tmp.0.join("sequence.db");
    let t = json(
        &db,
        &[
            "ticket",
            "new",
            "--type",
            "backend",
            "--title",
            "Acceptance",
            "--spec",
            "s",
            "--acceptance",
            "build: cargo build",
            "--acceptance",
            "test:cargo test",
        ],
    );
    assert_eq!(
        t["acceptance"],
        serde_json::json!([
            {"id": "build", "text": "cargo build", "passes": false},
            {"id": "test", "text": "cargo test", "passes": false}
        ])
    );
    let id = t["id"].as_i64().unwrap().to_string();
    let text = ok(&db, &["ticket", "show", &id]);
    assert!(text.contains("acceptance:"), "{text}");
    assert!(text.contains("build: cargo build [ ]"), "{text}");
    assert!(text.contains("test: cargo test [ ]"), "{text}");
    let error = refused(
        &db,
        &[
            "ticket",
            "new",
            "--type",
            "backend",
            "--title",
            "Bad",
            "--spec",
            "s",
            "--acceptance",
            "missing-separator",
        ],
    );
    assert_eq!(error["code"], "invalid");
}

/// Without `$SEQUENCE_DB` the store is `<data dir>/sequence.db`, the same place every other seqd command uses.
#[test]
fn without_sequence_db_the_ticket_lands_in_the_data_dir() {
    let tmp = Tmp::new("datadir");
    let data = tmp.0.join("data");
    let data_s = data.to_string_lossy().to_string();
    let run = |args: &[&str]| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_seqd"));
        sequence_core::process::hide_console(&mut c);
        c.env_remove("SEQUENCE_DB")
            .env_remove("SEQUENCE_DATA")
            .args(args);
        c.output().unwrap()
    };
    let o = run(&[
        "ticket", "new", "--type", "docs", "--title", "Readme", "--spec", "s", "--data", &data_s,
        "--json",
    ]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
    assert!(data.join("sequence.db").exists());
    let o = run(&["ticket", "list", "--json", "--data", &data_s]);
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v[0]["title"], "Readme");
    // The same database through $SEQUENCE_DB.
    assert_eq!(
        json(&data.join("sequence.db"), &["ticket", "list"])[0]["title"],
        "Readme"
    );
}

fn git(dir: &Path, args: &[&str]) -> String {
    let mut c = Command::new("git");
    sequence_core::process::hide_console(&mut c);
    let o = c
        .arg("-C")
        .arg(dir)
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(args)
        .output()
        .expect("git must be installed");
    assert!(
        o.status.success(),
        "git {args:?}: {}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn repo(tmp: &Tmp) -> PathBuf {
    let work = tmp.0.join("work");
    std::fs::create_dir_all(&work).unwrap();
    git(&work, &["init", "-q", "-b", "main"]);
    for (k, v) in [
        ("user.name", "Test Person"),
        ("user.email", "t@example.com"),
        ("commit.gpgsign", "false"),
    ] {
        git(&work, &["config", k, v]);
    }
    std::fs::write(work.join("README.md"), "hello\n").unwrap();
    git(&work, &["add", "README.md"]);
    git(&work, &["commit", "-q", "-m", "init"]);
    work
}

fn to_review(db: &Path, id: &str) {
    for s in ["building", "checking", "gates", "review"] {
        json(db, &["ticket", "move", id, s]);
    }
}

#[test]
fn move_to_done_is_refused_when_the_commit_is_not_on_main() {
    let tmp = Tmp::new("done-main");
    let db = tmp.0.join("sequence.db");
    let work = repo(&tmp);
    let work_s = work.to_string_lossy().to_string();
    let on_main = git(&work, &["rev-parse", "HEAD"]);
    let t = json(
        &db,
        &[
            "ticket", "new", "--type", "backend", "--title", "Guard", "--spec", "s",
        ],
    );
    let id = t["id"].as_i64().unwrap().to_string();
    to_review(&db, &id);
    let e = refused(&db, &["ticket", "move", &id, "done", "--repo", &work_s]);
    assert_eq!(e["code"], "done_off_main");
    assert!(e["commit"].is_null());
    let e = refused(
        &db,
        &[
            "ticket",
            "move",
            &id,
            "done",
            "--repo",
            &work_s,
            "--link",
            "commit=deadbeef",
        ],
    );
    assert_eq!(e["code"], "done_off_main");
    let done = json(
        &db,
        &[
            "ticket",
            "move",
            &id,
            "done",
            "--repo",
            &work_s,
            "--link",
            &format!("commit={on_main}"),
        ],
    );
    assert_eq!(done["status"], "done");
}

#[test]
fn hygiene_requeues_a_building_ticket_with_no_thread() {
    let tmp = Tmp::new("hygiene");
    let db = tmp.0.join("sequence.db");
    let t = json(
        &db,
        &[
            "ticket", "new", "--type", "backend", "--title", "Stale", "--spec", "s",
        ],
    );
    let id = t["id"].as_i64().unwrap().to_string();
    json(&db, &["ticket", "move", &id, "building"]);
    let dry = json(&db, &["ticket", "hygiene"]);
    assert_eq!(dry["applied"], false);
    assert_eq!(dry["steps"][0]["id"].as_i64().unwrap().to_string(), id);
    assert_eq!(dry["steps"][0]["to"], "queued");
    assert_eq!(json(&db, &["ticket", "show", &id])["status"], "building");
    let applied = json(&db, &["ticket", "hygiene", "--apply"]);
    assert_eq!(applied["applied"], true);
    assert_eq!(json(&db, &["ticket", "show", &id])["status"], "queued");
}

#[test]
fn hygiene_without_repo_refuses_and_leaves_done_ticket_unchanged() {
    let tmp = Tmp::new("hygiene-no-repo");
    let db = tmp.0.join("sequence.db");
    let work = repo(&tmp);
    let on_main = git(&work, &["rev-parse", "HEAD"]);
    let t = json(
        &db,
        &[
            "ticket", "new", "--type", "backend", "--title", "Done", "--spec", "s",
        ],
    );
    let id = t["id"].as_i64().unwrap().to_string();
    to_review(&db, &id);
    json(
        &db,
        &[
            "ticket",
            "move",
            &id,
            "done",
            "--repo",
            work.to_str().unwrap(),
            "--link",
            &format!("commit={on_main}"),
        ],
    );
    let before = json(&db, &["ticket", "show", &id]);
    let error = refused(&db, &["ticket", "hygiene", "--apply"]);
    assert!(error.to_string().contains("repo"));
    let after = json(&db, &["ticket", "show", &id]);
    assert_eq!(after["status"], "done");
    assert_eq!(after["history"], before["history"]);
}

#[test]
#[cfg(unix)]
fn hygiene_git_failure_refuses_and_leaves_done_ticket_unchanged() {
    let tmp = Tmp::new("hygiene-git-failure");
    let db = tmp.0.join("sequence.db");
    let work = repo(&tmp);
    let on_main = git(&work, &["rev-parse", "HEAD"]);
    let t = json(
        &db,
        &[
            "ticket", "new", "--type", "backend", "--title", "Done", "--spec", "s",
        ],
    );
    let id = t["id"].as_i64().unwrap().to_string();
    to_review(&db, &id);
    json(
        &db,
        &[
            "ticket",
            "move",
            &id,
            "done",
            "--repo",
            work.to_str().unwrap(),
            "--link",
            &format!("commit={on_main}"),
        ],
    );
    let before = json(&db, &["ticket", "show", &id]);
    let bin = tmp.0.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let git_path = std::env::var_os("PATH")
        .unwrap()
        .to_string_lossy()
        .split(':')
        .map(PathBuf::from)
        .map(|p| p.join("git"))
        .find(|p| p.is_file())
        .unwrap();
    let shim = bin.join("git");
    let log = tmp.0.join("git.log");
    std::fs::write(
        &shim,
        format!(
            "#!/bin/sh\necho \"$*\" >> {}\ncase \"$*\" in *merge-base*) echo simulated git failure >&2; exit 2;; esac\nexec {} \"$@\"\n",
            log.display(),
            git_path.display()
        ),
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let mut command = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut command);
    let output = command
        .env("SEQUENCE_DB", &db)
        .env_remove("SEQUENCE_DATA")
        .env("PATH", path)
        .args([
            "ticket",
            "hygiene",
            "--repo",
            work.to_str().unwrap(),
            "--apply",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(std::fs::read_to_string(&log)
        .unwrap()
        .contains("merge-base"));
    assert_eq!(
        output.status.code(),
        Some(1),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let error: Value = serde_json::from_slice(&output.stdout).unwrap();
    let error = error["error"].clone();
    assert!(error.to_string().contains("git"));
    let after = json(&db, &["ticket", "show", &id]);
    assert_eq!(after["status"], "done");
    assert_eq!(after["history"], before["history"]);
}
