//! places: what each live run touches (ticket 465, docs/design/praxos-study.md). Per run the store
//! keeps the repo root its working folder resolves to and the files its write/edit and read tools
//! touch, decayed like Praxos's places: an edit is kept about 8 h, a read about 2 h. It publishes
//! nowhere; `places_list` feeds the chat lanes.
use sequence_core::event::{AgentEvent, StepKind, StepStatus};
use sequence_core::places::{RunPlace, Touch};
use sequence_core::Store;
use std::path::{Path, PathBuf};
use std::process::Command;

const HOUR: i64 = 3_600_000;

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn step(kind: StepKind, label: &str, target: &str) -> AgentEvent {
    AgentEvent::Step {
        place: None,
        kind,
        label: label.into(),
        target: target.into(),
        status: StepStatus::Done,
        id: None,
        detail: None,
        added: None,
        removed: None,
        patch: None,
        exit_code: None,
        output_hash: None,
        duration_ms: None,
        output: None,
        output_bytes: None,
        tool: None,
        result: None,
    }
}

fn git(dir: &Path, args: &[&str]) {
    let mut c = Command::new("git");
    sequence_core::process::hide_console(&mut c);
    let out = c.arg("-C").arg(dir).args(args).output().unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A folder (under a fresh git repository when `init`) removed when the test ends.
struct Dir(PathBuf);
impl Dir {
    fn new(tag: &str, init: bool) -> Dir {
        let dir = std::env::temp_dir().join(format!(
            "seq-places-{tag}-{}-{}",
            std::process::id(),
            uniq()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        if init {
            git(&dir, &["init", "-q", "-b", "main"]);
        }
        Dir(dir)
    }
    fn name(&self) -> String {
        self.0.to_string_lossy().replace('\\', "/")
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The repo path as places stores it: canonicalized, `\\?\` and back slashes gone.
fn stored_repo(dir: &Path) -> String {
    let c = std::fs::canonicalize(dir).unwrap();
    c.to_string_lossy()
        .trim_start_matches(r"\\?\")
        .replace('\\', "/")
}

fn kinds(list: &[RunPlace]) -> Vec<(String, Touch)> {
    let mut k: Vec<(String, Touch)> = list
        .iter()
        .flat_map(|r| r.files.iter().map(|f| (f.path.clone(), f.kind)))
        .collect();
    k.sort();
    k
}

#[test]
fn a_run_records_its_repo_and_the_files_its_tools_touch() {
    let repo = Dir::new("touches", true);
    let s = Store::memory_db().unwrap();
    let t = s
        .create_thread_as("work", "claude", None, "chat", Some(repo.name().as_str()))
        .unwrap();
    s.record_run_event_id(
        "run1",
        t,
        "claude",
        "d0",
        &AgentEvent::Session {
            session_id: "s".into(),
            model: String::new(),
        },
    )
    .unwrap();
    s.record_run_event_id(
        "run1",
        t,
        "claude",
        "d0",
        &step(StepKind::Edit, "Edit", "src/app.rs"),
    )
    .unwrap();
    s.record_run_event_id(
        "run1",
        t,
        "claude",
        "d0",
        &step(StepKind::Read, "Read", "src/lib.rs"),
    )
    .unwrap();
    // A command, a search and an edit that names no file touch nothing the list records.
    s.record_run_event_id(
        "run1",
        t,
        "claude",
        "d0",
        &step(StepKind::Term, "Bash", "cargo fmt"),
    )
    .unwrap();
    s.record_run_event_id(
        "run1",
        t,
        "claude",
        "d0",
        &step(StepKind::Search, "Grep", "fn main"),
    )
    .unwrap();
    s.record_run_event_id("run1", t, "claude", "d0", &step(StepKind::Edit, "Edit", ""))
        .unwrap();

    let list = s.places_list(now_ms()).unwrap();
    assert_eq!(list.len(), 1, "{list:?}");
    let p = &list[0];
    assert_eq!((p.thread_id, p.run_id.as_str()), (t, "run1"));
    assert_eq!(p.repo, stored_repo(&repo.0));
    assert_eq!(p.cwd, repo.name());
    assert_eq!(
        kinds(&list),
        [
            ("src/app.rs".to_string(), Touch::Edit),
            ("src/lib.rs".to_string(), Touch::Read)
        ]
    );
}

#[test]
fn places_decay_like_praxos_an_edit_keeps_about_8h_a_read_about_2h() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("work", "claude", None).unwrap();
    s.record_run_event_id(
        "r",
        t,
        "claude",
        "d0",
        &step(StepKind::Edit, "Edit", "a.rs"),
    )
    .unwrap();
    s.record_run_event_id(
        "r",
        t,
        "claude",
        "d0",
        &step(StepKind::Read, "Read", "b.rs"),
    )
    .unwrap();
    let now = now_ms();
    assert_eq!(
        kinds(&s.places_list(now).unwrap()),
        [
            ("a.rs".to_string(), Touch::Edit),
            ("b.rs".to_string(), Touch::Read)
        ]
    );
    // Three hours on: the read has decayed, the edit is kept.
    assert_eq!(
        kinds(&s.places_list(now + 3 * HOUR).unwrap()),
        [("a.rs".to_string(), Touch::Edit)]
    );
    // Nine hours on: the whole run has decayed away.
    assert!(s.places_list(now + 9 * HOUR).unwrap().is_empty());
}

#[test]
fn a_worktree_thread_reports_the_checkout_its_worktree_was_made_from() {
    let repo = Dir::new("wt", true);
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("work", "claude", None).unwrap();
    s.set_thread_worktree(
        t,
        Some(("C:/data/worktrees/app-abc/42", repo.name().as_str())),
    )
    .unwrap();
    s.record_run_event_id(
        "r",
        t,
        "claude",
        "d0",
        &step(StepKind::Edit, "Edit", "src/x.rs"),
    )
    .unwrap();
    let list = s.places_list(now_ms()).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].repo, repo.name());
    assert_eq!(list[0].cwd, "C:/data/worktrees/app-abc/42");
}

#[test]
fn a_run_outside_a_repository_records_an_empty_repo() {
    let dir = Dir::new("plain", false);
    let s = Store::memory_db().unwrap();
    let t = s
        .create_thread_as("work", "claude", None, "chat", Some(dir.name().as_str()))
        .unwrap();
    s.record_run_event_id(
        "r",
        t,
        "claude",
        "d0",
        &step(StepKind::Edit, "Edit", "x.rs"),
    )
    .unwrap();
    let no_folder = s.create_thread("chat", "claude", None).unwrap();
    s.record_run_event_id(
        "r2",
        no_folder,
        "claude",
        "d0",
        &step(StepKind::Edit, "Edit", "y.rs"),
    )
    .unwrap();
    let list = s.places_list(now_ms()).unwrap();
    assert_eq!(list.len(), 2, "{list:?}");
    assert!(list.iter().all(|p| p.repo.is_empty()));
    assert_eq!(
        list.iter().find(|p| p.thread_id == t).unwrap().cwd,
        dir.name()
    );
}

#[test]
fn retouching_a_file_refreshes_its_decay_clock_without_a_second_row() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("work", "claude", None).unwrap();
    for status in [StepStatus::Running, StepStatus::Done] {
        let mut ev = step(StepKind::Edit, "Edit", "src/app.rs");
        if let AgentEvent::Step { status: st, .. } = &mut ev {
            *st = status;
        }
        s.record_run_event_id("r", t, "claude", "d0", &ev).unwrap();
    }
    let list = s.places_list(now_ms()).unwrap();
    assert_eq!(list[0].files.len(), 1);
    assert_eq!(list[0].files[0].path, "src/app.rs");
}

#[test]
fn places_list_is_a_chat_command() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("work", "claude", None).unwrap();
    s.record_run_event_id(
        "r",
        t,
        "claude",
        "d0",
        &step(StepKind::Edit, "Write", "docs/a.md"),
    )
    .unwrap();
    let v = sequence_core::chatapi::call(&s, "places_list", &serde_json::json!({})).unwrap();
    assert_eq!(v[0]["thread_id"], t);
    assert_eq!(v[0]["run_id"], "r");
    assert_eq!(
        v[0]["files"],
        serde_json::json!([{ "path": "docs/a.md", "kind": "edit", "at": v[0]["files"][0]["at"] }])
    );
    assert_eq!(
        sequence_core::chatapi::call(
            &s,
            "places_list",
            &serde_json::json!({ "now": now_ms() + 9 * HOUR })
        )
        .unwrap(),
        serde_json::json!([])
    );
}

/// The time, then a count that makes the name this test's own: the clock ticks in microseconds on macOS, so two tests
/// starting in one tick were given the same folder and the first to finish removed it under the other (ticket 985).
fn uniq() -> u128 {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    (now << 32) | u128::from(n)
}

/// Every test gets a folder of its own, also when many start in the same clock tick (ticket 985): a shared one is
/// removed by the first test to finish while the other still uses it.
#[test]
fn test_dirs_made_at_the_same_moment_are_distinct() {
    let made: Vec<_> = (0..8)
        .map(|_| {
            std::thread::spawn(|| {
                (0..200)
                    .map(|_| Dir::new("same", false))
                    .collect::<Vec<_>>()
            })
        })
        .collect();
    let dirs: Vec<Dir> = made.into_iter().flat_map(|t| t.join().unwrap()).collect();
    let paths: std::collections::HashSet<_> = dirs.iter().map(|d| d.0.clone()).collect();
    assert_eq!(
        paths.len(),
        dirs.len(),
        "two tests were given the same directory"
    );
}
