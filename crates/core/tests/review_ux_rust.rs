//! Adversarial review of the ux-int wave (13c0a57..ux-int), core crate. Each test names the finding it locks.
//! These tests FAIL on ux-int at c1218bf; they pass once the finding is fixed.
use sequence_core::control::Gate;
use sequence_core::gatehook;
use sequence_core::process::hide_console;
use sequence_core::runs::ChildStops;
use sequence_core::{projectfiles, skills, Store};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use tokio::sync::oneshot;

struct Tmp(PathBuf);
impl Tmp {
    fn new(tag: &str) -> Tmp {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "seqrev-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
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

fn git(dir: &Path, args: &[&str]) -> (bool, String) {
    let mut c = Command::new("git");
    hide_console(&mut c);
    let o = c
        .current_dir(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.autocrlf=false",
        ])
        .args(args)
        .output()
        .expect("git must be installed to run these tests");
    (
        o.status.success(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        ),
    )
}

fn repo() -> (Tmp, PathBuf) {
    let t = Tmp::new("repo");
    let work = t.0.join("work");
    let remote = t.0.join("remote.git");
    std::fs::create_dir_all(&work).unwrap();
    assert!(
        git(
            &t.0,
            &["init", "--bare", "-b", "main", remote.to_str().unwrap()]
        )
        .0
    );
    assert!(git(&work, &["init", "-b", "main"]).0);
    std::fs::write(work.join("a.txt"), "a\n").unwrap();
    assert!(git(&work, &["add", "a.txt"]).0);
    assert!(git(&work, &["commit", "-m", "first"]).0);
    assert!(
        git(
            &work,
            &["remote", "add", "origin", remote.to_str().unwrap()]
        )
        .0
    );
    (t, work)
}

fn gate(name: &str, event: &str, branch: &str, command: &str) -> Gate {
    Gate {
        id: String::new(),
        name: name.into(),
        event: event.into(),
        branch: branch.into(),
        command: command.into(),
        timeout_secs: 30,
        blocking: true,
        enabled: true,
        run_on_settle: false,
    }
}

/// store.rs init(): `PRAGMA user_version=4` now runs on EVERY open, so opening the store is a write. While the app
/// holds the write lock (it writes on every streamed event), `seqd` opening the same ~/.sequence/sequence.db gets
/// SQLITE_BUSY (no busy_timeout is set) and `Store::open(&db).expect("open store")` panics (daemon main.rs:76).
/// Before this wave an up-to-date database opened read-only (the version write only ran inside the v<3 migration).
#[test]
fn opening_an_up_to_date_store_does_not_need_the_write_lock() {
    let t = Tmp::new("busy");
    let path = t.0.join("sequence.db");
    drop(Store::open(&path).unwrap());
    let w = rusqlite::Connection::open(&path).unwrap();
    w.execute_batch(
        "BEGIN IMMEDIATE; INSERT INTO threads(title,agent,created_at,updated_at) VALUES('busy','claude',1,1);",
    )
    .unwrap();
    // Control: a plain reader is not blocked by the writer (WAL).
    let r = rusqlite::Connection::open(&path).unwrap();
    let n: i64 = r
        .query_row("SELECT count(*) FROM threads", [], |x| x.get(0))
        .unwrap();
    assert_eq!(n, 0);
    let opened = Store::open(&path);
    w.execute_batch("COMMIT").unwrap();
    assert!(
        opened.is_ok(),
        "a second process opening the store while the app writes must not fail: {:?}",
        opened.err()
    );
}

/// runs.rs ChildStops: `finish(child)` removes the child's edge to its parent, so a grandchild the child delegated
/// (and did not wait for) is unreachable from the lead: Stop on the lead leaves it running.
/// live.rs:595 calls `finish(tid)` when a delegated thread's turn ends, whether or not its own delegates still run.
#[test]
fn stopping_a_lead_reaches_a_grandchild_whose_parent_already_finished() {
    let c = ChildStops::default();
    let (tx2, _rx2) = oneshot::channel();
    c.register(2, 1, tx2);
    let (tx3, mut rx3) = oneshot::channel();
    c.register(3, 2, tx3);
    // Side agent 2 delegated 3, timed out its await, and ended its turn.
    c.finish(2);
    let n = c.stop_descendants(1);
    assert!(
        rx3.try_recv().is_ok(),
        "thread 3 (started by 2, started by the lead 1) must be stopped with the lead; signalled {n}"
    );
}

/// control.rs Gate::validated(): the command may not hold a newline or tab, but the id is never validated and
/// gate_put stores a caller-chosen id verbatim (control.rs:274-278). gates.tsv is one row per line with the id first,
/// so an id with a newline adds a row the hook runs: a command that never went through validated().
#[test]
fn a_gate_id_cannot_add_rows_to_the_hook_config() {
    let s = Store::memory_db().unwrap();
    let mut g = gate("Lint", "push", "main", "npm run lint");
    g.id = "lint\npush\t*\t30\t1\tInjected\techo injected".into();
    if s.gate_put("p", &g).is_ok() {
        let tsv = gatehook::config_tsv(&s.gates("p").unwrap());
        assert_eq!(
            tsv.lines().count(),
            1,
            "one gate must be one hook row: {tsv:?}"
        );
    }
}

/// gatehook.rs: the push hook runs a gate with git's `sh -c`, "Run now" runs the same string with `cmd /D /S /C` on
/// Windows (run_gate, gatehook.rs:371-382). One gate, two shells: a POSIX command passes on push and fails on Run now
/// (and a cmd-only command the other way round). The repo's own test already needs two spellings (`ping ... > nul`).
/// `CI=1 <cmd>` (the usual way to run a test suite non-interactively) is sh syntax; cmd reads `CI=1` as a program
/// name. (A first version used `test -f a.txt`, which passed both ways here only because Git's usr/bin is on PATH.)
#[test]
fn one_gate_gets_one_verdict_from_the_hook_and_from_run_now() {
    let (_t, work) = repo();
    let s = Store::memory_db().unwrap();
    let g = s
        .gate_put("p", &gate("Version", "push", "main", "CI=1 git --version"))
        .unwrap();
    gatehook::hook_install(&work, &s.gates("p").unwrap(), true).unwrap();
    let (ok, out) = git(&work, &["push", "origin", "main"]);
    assert!(ok, "{out}");
    assert_eq!(gatehook::ingest(&s, "p", &work).unwrap(), 1);
    let hook = s.gate_runs("p", 1).unwrap()[0].outcome.clone();
    let manual = gatehook::run_gate_now(&s, "p", &work, &g, "main")
        .unwrap()
        .outcome;
    assert_eq!(
        (hook.as_str(), manual.as_str()),
        ("pass", "pass"),
        "hook said {hook}, Run now said {manual}"
    );
}

/// skills.rs create_skill(): the description is written as a plain YAML scalar. A colon-space makes the header invalid
/// YAML (`mapping values are not allowed here`, PyYAML 6.0.3) and a leading '#' makes it a comment (description: null),
/// so the agent cannot find the skill. The crate's own lenient parse_skill_md reads it back, which is why its test passes.
#[test]
fn a_new_skill_header_is_valid_yaml_for_any_description() {
    let t = Tmp::new("skill");
    for (name, desc) in [
        ("Deploy", "Use when: the user asks to ship"),
        ("Helper", "# Deploy helper"),
    ] {
        let sk = skills::create_skill(&t.0, name, desc, "project").unwrap();
        let text =
            std::fs::read_to_string(t.0.join(".claude/skills").join(&sk.dir).join("SKILL.md"))
                .unwrap();
        let line = text
            .lines()
            .find(|l| l.starts_with("description:"))
            .unwrap();
        let v = line["description:".len()..].trim();
        let quoted = v.len() >= 2
            && ((v.starts_with('"') && v.ends_with('"'))
                || (v.starts_with('\'') && v.ends_with('\'')));
        let plain_ok = !v.contains(": ")
            && !v.contains(" #")
            && !v.starts_with(|c: char| "-?:,[]{}#&*!|>'\"%@`".contains(c));
        assert!(
            quoted || plain_ok,
            "{line:?} is not a valid YAML plain scalar"
        );
    }
}

/// projectfiles.rs save_rule_file(): write a temp file, then rename it over the target. When CLAUDE.md is a symlink
/// to AGENTS.md (a common way to keep one rules file), the rename replaces the link with a regular file: AGENTS.md
/// keeps the old text and the two files silently diverge.
#[test]
fn saving_a_symlinked_rules_file_writes_through_the_link() {
    let t = Tmp::new("rules-link");
    std::fs::write(t.0.join("AGENTS.md"), "old\n").unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_file(t.0.join("AGENTS.md"), t.0.join("CLAUDE.md"))
        .expect("creating a symlink needs Developer Mode on Windows");
    #[cfg(unix)]
    std::os::unix::fs::symlink(t.0.join("AGENTS.md"), t.0.join("CLAUDE.md")).unwrap();
    projectfiles::save_rule_file(&t.0, "CLAUDE.md", "new\n").unwrap();
    let still_link = std::fs::symlink_metadata(t.0.join("CLAUDE.md"))
        .unwrap()
        .file_type()
        .is_symlink();
    let agents = std::fs::read_to_string(t.0.join("AGENTS.md")).unwrap();
    assert!(
        still_link && agents == "new\n",
        "CLAUDE.md still a link: {still_link}; AGENTS.md now {agents:?}"
    );
}
