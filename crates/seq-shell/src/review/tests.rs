//! The review of a coding thread end to end, with fake CLIs and real git folders.
use super::*;
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::detect::DetectedCli;
use sequence_core::sync::Mutex;
use sequence_core::Store;
use serde_json::Value;
use std::path::PathBuf;

const OLD: &str = "pub fn total() -> u32 {\n    1\n}\n";
const NEW: &str = "pub fn total() -> u32 {\n    2\n}\n";

/// The events the app sent, by topic.
#[derive(Default)]
struct Seen(Mutex<Vec<(String, Value)>>);
impl crate::Events for Seen {
    fn emit(&self, topic: &str, payload: Value) {
        self.0.lock().unwrap().push((topic.into(), payload));
    }
}

struct App {
    dir: PathBuf,
    folder: PathBuf,
    store: Arc<Mutex<Store>>,
    live: Arc<Live>,
    api: Arc<Api>,
    seen: Arc<Seen>,
    _asked: tokio::sync::mpsc::UnboundedReceiver<sequence_core::asks::ApprovalRequest>,
}

impl Drop for App {
    fn drop(&mut self) {
        // The agents' processes may hold the folder for a moment on Windows.
        for _ in 0..40 {
            if std::fs::remove_dir_all(&self.dir).is_ok() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let mut c = std::process::Command::new("git");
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
        .expect("git must be installed to run these tests");
    assert!(
        o.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

/// The fake Claude, with `env` set for it (each a file path).
fn fake_claude(dir: &Path, env: &[(&str, &Path)]) -> PathBuf {
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-claude");
    let (path, body) = if cfg!(windows) {
        let sets: String = env
            .iter()
            .map(|(k, v)| format!("set {k}={}\r\n", v.display()))
            .collect();
        (
            dir.join("fake-claude.cmd"),
            format!("@echo off\r\n{sets}python \"{}\" %*\r\n", script.display()),
        )
    } else {
        let sets: String = env
            .iter()
            .map(|(k, v)| format!("export {k}='{}'\n", v.display()))
            .collect();
        (
            dir.join("fake-claude"),
            format!(
                "#!/bin/sh\n{sets}exec python3 '{}' \"$@\"\n",
                script.display()
            ),
        )
    };
    std::fs::write(&path, body).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    path
}

/// A running app with the fake Claude as its only CLI and a git folder with one commit on main. `asks`: the calls each
/// of the fake's turns asks permission for (`FAKE_ASKS_FILE`); `reply`: the reviewer's whole reply
/// (`FAKE_REVIEW_FILE`).
fn boot(tag: &str, asks: Option<Value>, reply: Option<&str>) -> App {
    boot_with(tag, asks, reply, vec![])
}

/// [`boot`], with `more` CLIs found beside the fake Claude.
fn boot_with(tag: &str, asks: Option<Value>, reply: Option<&str>, more: Vec<DetectedCli>) -> App {
    let dir = std::env::temp_dir().join(format!("seq-review-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let folder = dir.join("work");
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::write(folder.join("README.md"), "A small crate.\n").unwrap();
    std::fs::write(folder.join("src").join("lib.rs"), OLD).unwrap();
    git(&folder, &["init", "-q", "-b", "main"]);
    for (k, v) in [
        ("user.name", "Test Person"),
        ("user.email", "t@example.com"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(&folder, &["config", k, v]);
    }
    git(&folder, &["add", "."]);
    git(&folder, &["commit", "-q", "-m", "init"]);
    let mut env: Vec<(&str, PathBuf)> = vec![
        ("FAKE_REVIEW_PROBE", dir.join("probe")),
        ("FAKE_ARG_CAPTURE", dir.join("argv")),
        ("FAKE_HOME_CAPTURE", dir.join("account.json")),
    ];
    if let Some(asks) = asks {
        let p = dir.join("asks.json");
        std::fs::write(&p, asks.to_string()).unwrap();
        env.push(("FAKE_ASKS_FILE", p));
    }
    if let Some(reply) = reply {
        let p = dir.join("reply.txt");
        std::fs::write(&p, reply).unwrap();
        env.push(("FAKE_REVIEW_FILE", p));
    }
    let env: Vec<(&str, &Path)> = env.iter().map(|(k, v)| (*k, v.as_path())).collect();
    let mut found = vec![DetectedCli {
        kind: "claude".into(),
        name: "claude".into(),
        path: fake_claude(&dir, &env),
    }];
    found.extend(more);
    let (hub, asked) = ApprovalHub::new(Mode::Auto);
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let runs = Arc::new(sequence_core::runs::RunRegistry::default());
    let seen = Arc::new(Seen::default());
    let live = Live::new_in(
        store.clone(),
        hub.clone(),
        runs.clone(),
        dir.join("approvals.sock"),
        dir.join("seqd-not-built.exe"),
        seen.clone(),
        dir.join("data"),
        dir.join("home"),
        Box::new(move || found.clone()),
    );
    let api = Arc::new(crate::Api {
        store: store.clone(),
        trace_db_path: None,
        hub,
        socket: dir.join("approvals.sock"),
        runs,
        events: seen.clone(),
        live: std::sync::OnceLock::new(),
    });
    api.live.set(live.clone()).ok();
    live.api.set(Arc::downgrade(&api)).ok();
    App {
        dir,
        folder,
        store,
        live,
        api,
        seen,
        _asked: asked,
    }
}

impl App {
    /// A coding thread on Claude in the folder.
    fn thread(&self) -> i64 {
        let s = self.store.lock().unwrap();
        s.create_thread_as(
            "Make total 2",
            "claude",
            None,
            "chat",
            Some(&self.folder.to_string_lossy()),
        )
        .unwrap()
    }
    /// The thread's review once it is not running any more.
    async fn reviewed(&self, thread: i64) -> View {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
        loop {
            let v = self.api.code_review(thread).unwrap();
            if v.review.state != State::Running {
                return v;
            }
            assert!(std::time::Instant::now() < end, "the review never ended");
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    }
    async fn settled(&self, thread: i64) {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
        while self.working(thread) {
            assert!(std::time::Instant::now() < end, "the turn never ended");
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    }
    fn working(&self, thread: i64) -> bool {
        let status = self
            .store
            .lock()
            .unwrap()
            .thread(thread)
            .unwrap()
            .unwrap()
            .status;
        ThreadStatus::parse(&status).is_some_and(ThreadStatus::is_working)
    }
    /// Everything thread `t` holds, one message a line.
    fn said(&self, t: i64) -> String {
        self.store
            .lock()
            .unwrap()
            .messages(t, 0, 500)
            .unwrap()
            .into_iter()
            .map(|m| format!("{} {}: {}", m.role, m.kind, m.body))
            .collect::<Vec<_>>()
            .join("\n")
    }
    // Only the fake records its synthetic input. Nova must never save the prompt to recover it.
    fn probe(&self) -> String {
        std::fs::read_to_string(self.dir.join("probe")).unwrap()
    }
    fn changed(&self, thread: i64) -> usize {
        let want = json!({ "thread": thread.to_string() });
        let seen = self.seen.0.lock().unwrap();
        seen.iter()
            .filter(|(t, p)| t == CHANGED && *p == want)
            .count()
    }
}

/// No agent named: the suggested reviewer.
fn unnamed() -> Reviewer {
    Reviewer {
        provider: String::new(),
        model: None,
        effort: None,
    }
}

fn ids(v: &View) -> Vec<(&str, review::Severity, Status)> {
    v.review
        .findings
        .iter()
        .map(|f| (f.id.as_str(), f.severity, f.status))
        .collect()
}

/// A review reads the worktree's branch against main, uncommitted files too, in an ephemeral session.
/// Its CLI refuses edits and shell calls. A second turn is impossible after cleanup.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_review_reads_the_worktrees_changes_only_reads_and_keeps_its_findings() {
    let a = boot(
        "read-only",
        Some(json!([
            ["Edit", { "file_path": "{ROOT}/src/lib.rs", "content": "broken\n" }],
            ["Bash", { "command": "rm {ROOT}/README.md" }],
            ["EnterWorktree", {}],
        ])),
        None,
    );
    let t = a.thread();
    let wt = worktree::create(&a.live.data, &a.folder, &t.to_string(), None).unwrap();
    a.store
        .lock()
        .unwrap()
        .set_thread_worktree(
            t,
            Some((&wt.path.to_string_lossy(), &a.folder.to_string_lossy())),
        )
        .unwrap();
    std::fs::write(wt.path.join("src").join("lib.rs"), NEW).unwrap();
    git(&wt.path, &["commit", "-qam", "total is 2"]);
    std::fs::write(wt.path.join("README.md"), "A small crate, reviewed.\n").unwrap();

    let before = a.api.code_review(t).unwrap();
    assert_eq!(before.review, Review::default(), "never reviewed");
    let suggested = before.suggested.clone().expect("Claude can review");
    assert_eq!(suggested.provider, "claude", "the only agent here");
    assert!(
        suggested.model.as_deref().is_some_and(|m| m != "default"),
        "another of its models: {suggested:?}"
    );

    let started = a.api.code_review_start(t, unnamed()).await.unwrap();
    assert_eq!(started.review.state, State::Running);
    assert_eq!(started.review.reviewer, Some(suggested));
    assert_eq!(
        started.review.scope.as_deref(),
        Some("2 files changed, +2 -2, 1 uncommitted against main")
    );
    assert_eq!(
        a.api.code_review_start(t, unnamed()).await.unwrap_err(),
        RUNNING
    );
    assert!(a.store.lock().unwrap().child_threads(t).unwrap().is_empty());
    assert!(json!(started.review).get("run_thread").is_none());
    let v = a.reviewed(t).await;
    assert_eq!(v.review.state, State::Done, "{:?}", v.review.error);
    assert_eq!(
        ids(&v),
        [
            ("f1", review::Severity::P1, Status::Open),
            ("f2", review::Severity::P2, Status::Open),
            ("f3", review::Severity::P3, Status::Open),
        ]
    );
    assert_eq!(
        v.review.findings[0].file, "README.md",
        "the first file the diff names"
    );
    let said = a.probe();
    assert!(said.contains(review::ASK), "the review prompt: {said}");
    for want in ["+++ b/README.md", "+++ b/src/lib.rs", "-    1", "+    2"] {
        assert!(said.contains(want), "{want} in the prompt: {said}");
    }
    assert!(said.contains("call 0 Edit: deny"), "{said}");
    assert!(said.contains("call 1 Bash: deny"), "{said}");
    assert!(said.contains("call 2 EnterWorktree: deny"), "{said}");
    assert_eq!(
        std::fs::read_to_string(wt.path.join("src").join("lib.rs")).unwrap(),
        NEW
    );
    assert!(wt.path.join("README.md").is_file(), "nothing was removed");
    assert!(a.changed(t) >= 2, "started and ended were both sent");

    // There is no chat to resume, even in Auto.
    assert!(a.store.lock().unwrap().child_threads(t).unwrap().is_empty());
    assert!(a.said(t).is_empty());
    assert_eq!(
        std::fs::read_to_string(wt.path.join("src").join("lib.rs")).unwrap(),
        NEW
    );
    assert!(wt.path.join("README.md").is_file());
}

/// A reply that is not findings fails the review whole, says why, and keeps the earlier findings as they were.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_malformed_reply_fails_the_review_and_keeps_what_was_found_before() {
    let a = boot(
        "malformed",
        None,
        Some("Looks fine to me.\n```json\n{\"findings\":[{\"severity\":\"P1\",\"title\":\"x\"}]}\n```"),
    );
    let t = a.thread();
    std::fs::write(a.folder.join("src").join("lib.rs"), NEW).unwrap();
    let mut kept = Review::default();
    kept.finish(
        review::parse_reply(
            r#"{"findings":[{"severity":"P2","title":"Kept","why":"From before","file":"src/lib.rs","start":1,"end":1}]}"#,
            &[],
        )
        .unwrap(),
        1,
    );
    review::save(&a.store.lock().unwrap(), t, &kept).unwrap();
    a.api.code_review_start(t, unnamed()).await.unwrap();
    let v = a.reviewed(t).await;
    assert_eq!(v.review.state, State::Failed);
    let error = v.review.error.clone().unwrap();
    assert!(error.starts_with(review::BAD_REPLY), "{error}");
    assert!(error.contains("missing field"), "{error}");
    assert_eq!(
        v.review.findings, kept.findings,
        "nothing kept, nothing lost"
    );
    assert_eq!(v.review.round, 1);
    // A validation error can quote arbitrary text from a malformed reply.
    std::fs::write(
        a.dir.join("reply.txt"),
        r#"{"findings":[],"resolved":["private-patch-marker"]}"#,
    )
    .unwrap();
    a.api.code_review_start(t, unnamed()).await.unwrap();
    let failed = a.reviewed(t).await;
    assert_eq!(failed.review.state, State::Failed);
    let saved = review::load(&a.store.lock().unwrap(), t).unwrap();
    assert!(saved
        .error
        .as_deref()
        .unwrap()
        .starts_with(review::BAD_REPLY));
    assert!(!serde_json::to_string(&saved)
        .unwrap()
        .contains("private-patch-marker"));
    assert_eq!(saved.findings, kept.findings);
}

/// Fix selected sends the chosen findings, P1 first, as one message the thread's own agent answers, and marks them; a
/// review again is told them by id and resolves the two the fake fixes, leaving the P3. Dismiss sets one aside. The
/// thread works in its own folder (no worktree): its uncommitted change is what is reviewed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn fix_selected_messages_the_threads_agent_and_a_review_again_shows_what_is_left() {
    let a = boot("fix", None, None);
    let t = a.thread();
    std::fs::write(a.folder.join("src").join("lib.rs"), NEW).unwrap();
    let first = a.api.code_review_start(t, unnamed()).await.unwrap();
    assert_eq!(
        first.review.scope.as_deref(),
        Some("1 file changed, +1 -1, 1 uncommitted on main")
    );
    let v = a.reviewed(t).await;
    assert_eq!(v.review.findings.len(), 3, "{:?}", v.review.error);

    let fixed = a
        .api
        .code_review_fix(t, vec!["f2".into(), "f1".into()])
        .unwrap();
    let status: Vec<Status> = fixed.review.findings.iter().map(|f| f.status).collect();
    assert_eq!(status, [Status::Fixing, Status::Fixing, Status::Open]);
    let want = review::fix_prompt(&[&v.review.findings[0], &v.review.findings[1]]);
    assert!(want.contains("1. [P1] Discount is applied twice"), "{want}");
    assert!(want.contains("\n>    src/lib.rs:2-3\n"), "{want}");
    assert!(
        want.contains("2. [P2] An empty cart divides by zero"),
        "{want}"
    );
    // The message is stored as its turn starts.
    let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while !a.said(t).contains("Fix these findings") {
        assert!(std::time::Instant::now() < end, "the fixes were never sent");
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    a.settled(t).await;
    let said = a.said(t);
    let sent: Vec<&str> = said.lines().filter(|l| l.starts_with("user ")).collect();
    assert_eq!(sent.len(), 1, "one message: {said}");
    assert!(
        said.contains("Fix these findings from a code review"),
        "{said}"
    );
    assert!(
        said.contains("Suggested fix: Apply the discount in total() only"),
        "{said}"
    );

    assert_eq!(
        a.api.code_review_fix(t, vec![]).unwrap_err(),
        "Choose a finding first."
    );
    let again = a.api.code_review_start(t, unnamed()).await.unwrap();
    assert_eq!(again.review.state, State::Running);
    assert_eq!(again.review.round, first.review.round + 1);
    assert!(a.store.lock().unwrap().child_threads(t).unwrap().is_empty());
    let v = a.reviewed(t).await;
    let said = a.probe();
    assert!(
        said.contains("- f1 [P1] Discount is applied twice"),
        "{said}"
    );
    assert!(
        said.contains("- f3 [P3] No test covers the rounding"),
        "{said}"
    );
    assert_eq!(
        ids(&v),
        [
            ("f1", review::Severity::P1, Status::Fixed),
            ("f2", review::Severity::P2, Status::Fixed),
            ("f3", review::Severity::P3, Status::Open),
        ]
    );
    assert_eq!(v.review.round, 2);
    assert_eq!(
        a.api.code_review_fix(t, vec!["f1".into()]).unwrap_err(),
        "Finding f1 is fixed already."
    );
    let dismissed = a.api.code_review_dismiss(t, vec!["f3".into()]).unwrap();
    assert_eq!(dismissed.review.findings[2].status, Status::Dismissed);
    assert_eq!(
        review::load(&a.store.lock().unwrap(), t).unwrap(),
        dismissed.review
    );
}

/// A review is refused before anything is made when there is nothing to read, no git, or no such agent; one kept as
/// running from an app that stopped reads as stopped.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_review_is_refused_without_changes_git_or_the_agent_and_a_stale_run_reads_stopped() {
    let a = boot("refused", None, None);
    let t = a.thread();
    assert_eq!(
        a.api.code_review_start(t, unnamed()).await.unwrap_err(),
        NO_CHANGES
    );
    std::fs::write(a.folder.join("src").join("lib.rs"), NEW).unwrap();
    assert_eq!(
        a.api
            .code_review_start(
                t,
                Reviewer {
                    provider: "codex".into(),
                    model: None,
                    effort: None,
                }
            )
            .await
            .unwrap_err(),
        "codex is not set up on this computer."
    );
    let plain = a.dir.join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let other = a
        .store
        .lock()
        .unwrap()
        .create_thread_as(
            "Notes",
            "claude",
            None,
            "chat",
            Some(&plain.to_string_lossy()),
        )
        .unwrap();
    assert_eq!(
        a.api.code_review_start(other, unnamed()).await.unwrap_err(),
        NO_GIT
    );
    let threads = a.store.lock().unwrap().child_threads(t).unwrap();
    assert!(threads.is_empty(), "no side thread was made");
    assert_eq!(a.api.code_review(t).unwrap().review.state, State::Idle);

    let mut stale = Review::default();
    stale.begin(
        Reviewer {
            provider: "claude".into(),
            model: None,
            effort: None,
        },
        "x".into(),
        5,
    );
    review::save(&a.store.lock().unwrap(), t, &stale).unwrap();
    a.store
        .lock()
        .unwrap()
        .settle_orphans("interrupted")
        .unwrap();
    let v = a.api.code_review(t).unwrap();
    assert_eq!(
        (v.review.state, v.review.error.as_deref()),
        (State::Failed, Some(review::STOPPED))
    );
}

#[test]
fn the_suggested_reviewer_is_another_agent_else_another_model_of_the_writers() {
    let reg = sequence_core::providers::builtin_registry();
    let found = |k: &[&str]| k.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        pick_reviewer("claude", "opus", &found(&["claude", "codex"]), &reg),
        Some(Reviewer {
            provider: "codex".into(),
            model: None,
            effort: None
        })
    );
    let own = pick_reviewer("claude", "opus", &found(&["claude"]), &reg).unwrap();
    assert_eq!(own.provider, "claude");
    let m = own.model.unwrap();
    assert!(m != "opus" && m != "default", "{m}");
    assert_eq!(pick_reviewer("claude", "", &found(&[]), &reg), None);
    assert!(!can_review("pi"), "Pi cannot keep a run to reads");
    // An ACP agent keeps its own settings and MCP servers, which may grant a write Nova never sees asked.
    for acp in ["gemini", "antigravity", "cursor", "opencode"] {
        assert!(!can_review(acp), "{acp}");
    }
    assert!(can_review("claude") && can_review("codex"));
}

/// A turn of `agent` in `thread`, started as the app starts one, run to its end.
async fn turn_on(a: &App, thread: i64, agent: &str) -> Result<(), String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let t = crate::Turn {
        thread_id: thread,
        prompt: "Write the fix now.".into(),
        agent: agent.into(),
        mode: Mode::Auto,
        model: None,
        effort: None,
        project: Some(a.folder.to_string_lossy().into_owned()),
        unattended: true,
        role: None,
        peer: false,
        device: false,
        teammate: None,
        class: seq_usage::RunClass::ChatTurn,
    };
    let start = crate::start_turn(
        &a.api,
        t,
        Arc::new(|_| true),
        Some(Box::new(move |o| {
            let _ = tx.send(o);
        })),
    )
    .await;
    if start.is_ok() {
        let _ = tokio::time::timeout(std::time::Duration::from_secs(60), rx).await;
    }
    start
}

/// An unsupported provider cannot start a review or create a child.
#[tokio::test]
async fn an_agent_nova_cannot_hold_to_reads_never_runs_in_a_review() {
    let acp = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-acp")
        .with_extension(if cfg!(windows) { "cmd" } else { "" });
    let a = boot_with(
        "acp",
        None,
        None,
        vec![DetectedCli {
            kind: "gemini".into(),
            name: "gemini".into(),
            path: acp,
        }],
    );
    let t = a.thread();
    std::fs::write(a.folder.join("src").join("lib.rs"), NEW).unwrap();
    assert_eq!(a.api.code_review(t).unwrap().reviewers, ["claude"]);
    let pick = Reviewer {
        provider: "gemini".into(),
        model: None,
        effort: None,
    };
    let why = a.api.code_review_start(t, pick).await.unwrap_err();
    assert!(why.contains("cannot keep a run to reads"), "{why}");
    assert_eq!(a.api.code_review(t).unwrap().review.state, State::Idle);
    assert!(a.store.lock().unwrap().child_threads(t).unwrap().is_empty());
    assert!(!a.dir.join("account.json").exists());
    assert_eq!(
        std::fs::read_to_string(a.folder.join("src").join("lib.rs")).unwrap(),
        NEW,
        "nothing wrote"
    );
}

/// A fake CLI by name, as the app finds it (the `.cmd` wrapper on Windows).
fn fake_bin(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(name)
        .with_extension(if cfg!(windows) { "cmd" } else { "" })
}

/// Fix selected goes to the agent the thread runs on now, with its model, not the one it started on: a thread moved
/// from Claude to Codex gets its fixes from Codex (whose saved permission mode then applies, keyed by that agent).
#[tokio::test]
async fn fix_selected_goes_to_the_agent_the_thread_runs_on_now() {
    let a = boot_with(
        "switched",
        None,
        None,
        vec![DetectedCli {
            kind: "codex".into(),
            name: "codex".into(),
            path: fake_bin("fake-codex"),
        }],
    );
    let t = a.thread();
    turn_on(&a, t, "codex").await.unwrap();
    let before = a.store.lock().unwrap().thread_side(t).unwrap().unwrap();
    assert_eq!(before.agent, "codex", "the thread moved to Codex");
    std::fs::write(a.folder.join("src").join("lib.rs"), NEW).unwrap();
    a.api.code_review_start(t, unnamed()).await.unwrap();
    let v = a.reviewed(t).await;
    assert_eq!(
        v.review.reviewer.map(|r| r.provider).as_deref(),
        Some("claude"),
        "another agent than the writer reviews"
    );
    assert!(!v.review.findings.is_empty(), "{:?}", v.review.error);
    a.api.code_review_fix(t, vec!["f1".into()]).unwrap();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while !a.said(t).contains("Fix these findings") {
        assert!(std::time::Instant::now() < end, "the fixes were never sent");
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    a.settled(t).await;
    let after = a.store.lock().unwrap().thread_side(t).unwrap().unwrap();
    assert_eq!(
        (after.agent.as_str(), after.model.as_str()),
        (before.agent.as_str(), before.model.as_str()),
        "the fix ran on the thread's own agent and model"
    );
}

/// A copy of another computer's thread is never reviewed here, even when its folder's path is one on this computer:
/// what changed there is not in this disk's folder, and this folder's own changes are not that thread's to send.
#[tokio::test]
async fn another_computers_thread_is_not_reviewed_from_this_disk() {
    let a = boot("remote", None, None);
    std::fs::write(a.folder.join("src").join("lib.rs"), NEW).unwrap();
    let folder = a.folder.to_string_lossy().into_owned();
    let ops = {
        let mut other = Store::memory_db().unwrap();
        other.set_auto_thread_backfill(true);
        let t = other
            .create_thread_as("Their work", "claude", None, "chat", Some(&folder))
            .unwrap();
        other.add_message(t, "user", "text", "fix it").unwrap();
        let device = other.mem_device().unwrap();
        other.mem_ops_since(&device, 0).unwrap()
    };
    let copy = {
        let s = a.store.lock().unwrap();
        assert!(s.mem_apply(&ops).unwrap() > 0);
        let copy = (s.threads().unwrap().into_iter())
            .find(|t| t.title == "Their work")
            .expect("the copy");
        assert!(
            s.thread_owner(copy.id).unwrap().is_some(),
            "another computer's"
        );
        // Its folder's path is one this computer has too.
        s.set_thread_project(copy.id, Some(&folder)).unwrap();
        copy.id
    };
    let why = a.api.code_review_start(copy, unnamed()).await.unwrap_err();
    assert_eq!(why, crate::peers::thread_files::NOT_LOCAL);
    let v = a.api.code_review(copy).unwrap();
    assert_eq!(v.review.state, State::Idle);
    assert!(
        a.store
            .lock()
            .unwrap()
            .child_threads(copy)
            .unwrap()
            .is_empty(),
        "no side thread was made"
    );
}

/// A thread working in a folder inside its repository: the reviewer runs at the repository's top, where the diff's
/// paths resolve, and the review keeps the folder's place in it (`within`), so the app opens each finding from the
/// thread's own folder.
#[tokio::test]
async fn a_nested_projects_review_reads_from_the_top_and_keeps_its_folders_place() {
    let a = boot("nested", None, None);
    let pkg = a.folder.join("pkg");
    std::fs::create_dir_all(&pkg).unwrap();
    std::fs::write(pkg.join("app.rs"), OLD).unwrap();
    git(&a.folder, &["add", "."]);
    git(&a.folder, &["commit", "-q", "-m", "pkg"]);
    std::fs::write(a.folder.join("README.md"), "sibling change").unwrap();
    std::fs::write(a.folder.join("src/.env"), "outside marker").unwrap();
    std::fs::write(pkg.join("app.rs"), NEW).unwrap();
    check_nested(&a, &pkg).await;
    #[cfg(unix)]
    {
        let link = a.dir.join("linked-pkg");
        std::os::unix::fs::symlink(&pkg, &link).unwrap();
        check_nested(&a, &link).await;
    }
}

async fn check_nested(a: &App, folder: &Path) {
    let t = {
        let s = a.store.lock().unwrap();
        s.create_thread_as(
            "Make app 2",
            "claude",
            None,
            "chat",
            Some(&folder.to_string_lossy()),
        )
        .unwrap()
    };
    let started = a.api.code_review_start(t, unnamed()).await.unwrap();
    assert_eq!(started.review.within, "pkg");
    assert_eq!(
        started.review.scope.as_deref(),
        Some("1 file changed, +1 -1, 1 uncommitted on main")
    );
    let v = a.reviewed(t).await;
    assert_eq!(v.review.state, State::Done, "{:?}", v.review.error);
    assert_eq!(
        v.review.findings[0].file, "pkg/app.rs",
        "from the repository root"
    );
    assert!(a.store.lock().unwrap().child_threads(t).unwrap().is_empty());
    let said = a.probe();
    assert!(said.contains("+++ b/pkg/app.rs"), "{said}");
    for outside in ["README.md", "src/.env", "sibling change", "outside marker"] {
        assert!(!said.contains(outside), "{said}");
    }
    assert!(v.review.findings.iter().all(|f| f.file == "pkg/app.rs"));
    assert_eq!(
        std::fs::canonicalize(said.lines().next().unwrap()).unwrap(),
        a.folder.canonicalize().unwrap(),
        "the reviewer reads from the repository's top"
    );
}

/// A thread that runs on a linked computer is never reviewed here, though its folder's path is this computer's: a side
/// thread sent there (its receipt, or only the destination kept after the receipt is pruned) and a thread pinned to
/// run there. Nothing of this disk is read in its name.
#[tokio::test]
async fn a_thread_that_runs_on_a_linked_computer_is_never_reviewed_here() {
    let a = boot("elsewhere", None, None);
    std::fs::write(a.folder.join("src").join("lib.rs"), NEW).unwrap();
    let folder = a.folder.to_string_lossy().into_owned();
    let lead = a.thread();
    let (sent, kept, pinned) = {
        let s = a.store.lock().unwrap();
        let (sent, _) = s
            .create_remote_task_on(
                "Their part",
                "claude",
                lead,
                Some(&folder),
                "do it there",
                "",
                Some("Studio"),
                None,
            )
            .unwrap();
        let kept = s
            .create_thread_as("Older part", "claude", Some(lead), "chat", Some(&folder))
            .unwrap();
        sequence_core::sessions::set_runs_on(&s, kept, "Studio").unwrap();
        let pinned = s
            .create_thread_as("Over there", "claude", None, "chat", Some(&folder))
            .unwrap();
        s.set_kv(&crate::peers::devices::run_on_key(pinned), "studio-key")
            .unwrap();
        (sent, kept, pinned)
    };
    for t in [sent, kept, pinned] {
        let why = a.api.code_review_start(t, unnamed()).await.unwrap_err();
        assert!(
            why.contains("Studio") || why == crate::peers::thread_files::NOT_LOCAL,
            "{t}: {why}"
        );
        let v = a.api.code_review(t).unwrap();
        assert_eq!(v.review.state, State::Idle, "{t}");
        assert!(
            a.store.lock().unwrap().child_threads(t).unwrap().is_empty(),
            "{t}: no side thread was made"
        );
    }
}

#[tokio::test]
async fn fix_selected_refuses_a_finding_outside_the_threads_folder() {
    let a = boot("outside", None, None);
    let pkg = a.folder.join("src");
    let t = a
        .store
        .lock()
        .unwrap()
        .create_thread_as(
            "Nested",
            "claude",
            None,
            "chat",
            Some(&pkg.to_string_lossy()),
        )
        .unwrap();
    std::fs::write(pkg.join("lib.rs"), NEW).unwrap();
    a.api.code_review_start(t, unnamed()).await.unwrap();
    let mut v = a.reviewed(t).await.review;
    assert_eq!(v.findings[0].file, "src/lib.rs");
    v.findings[1].file = "README.md".into();
    review::save(&a.store.lock().unwrap(), t, &v).unwrap();
    let err = a
        .api
        .code_review_fix(t, vec!["f1".into(), "f2".into()])
        .unwrap_err();
    assert!(err.contains("outside"), "{err}");
    assert_eq!(a.api.code_review(t).unwrap().review, v);
    assert!(!a.said(t).contains("Fix these findings"));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(a.folder.join("README.md"), pkg.join("outside")).unwrap();
        v.findings[1].file = "src/outside".into();
        review::save(&a.store.lock().unwrap(), t, &v).unwrap();
        assert!(a
            .api
            .code_review_fix(t, vec!["f2".into()])
            .unwrap_err()
            .contains("outside"));
    }
}

#[tokio::test]
async fn a_review_waits_for_the_fix_turn_to_finish() {
    let a = boot("busy", None, None);
    let t = a.thread();
    std::fs::write(a.folder.join("src/lib.rs"), NEW).unwrap();
    a.api.code_review_start(t, unnamed()).await.unwrap();
    a.reviewed(t).await;
    let fixed = a.api.code_review_fix(t, vec!["f1".into()]).unwrap();
    assert_eq!(fixed.review.findings[0].status, Status::Fixing);
    assert_eq!(
        a.api.code_review_start(t, unnamed()).await.unwrap_err(),
        WORKING
    );
    assert_eq!(a.api.code_review(t).unwrap().review, fixed.review);
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        while !a.said(t).contains("Fix these findings") {
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    a.settled(t).await;
    a.store.lock().unwrap().set_status(t, "running").unwrap();
    assert_eq!(
        a.api.code_review_start(t, unnamed()).await.unwrap_err(),
        WORKING
    );
    assert_eq!(a.api.code_review(t).unwrap().review, fixed.review);
}

#[tokio::test]
async fn fix_selected_waits_for_a_review_to_finish() {
    let a = boot("busy-review", None, None);
    let t = a.thread();
    std::fs::write(a.folder.join("src/lib.rs"), NEW).unwrap();
    a.api.code_review_start(t, unnamed()).await.unwrap();
    let first = a.reviewed(t).await;
    a.api.code_review_start(t, unnamed()).await.unwrap();
    assert_eq!(
        a.api.code_review_fix(t, vec!["f1".into()]).unwrap_err(),
        RUNNING
    );
    assert_eq!(
        a.api.code_review(t).unwrap().review.findings,
        first.review.findings
    );
    a.reviewed(t).await;
}

#[tokio::test]
async fn a_finished_review_keeps_only_its_findings() {
    let a = boot("ephemeral", None, None);
    let t = a.thread();
    std::fs::write(a.folder.join("src/lib.rs"), NEW).unwrap();
    a.api.code_review_start(t, unnamed()).await.unwrap();
    let done = a.reviewed(t).await;
    assert_eq!(done.review.findings.len(), 3);
    let s = a.store.lock().unwrap();
    assert_eq!(review::load(&s, t).unwrap(), done.review);
    assert_eq!(s.threads().unwrap().len(), 1);
    assert!(s.child_threads(t).unwrap().is_empty());
    assert!(s.messages(t, 0, 500).unwrap().is_empty());
    assert!(json!(done.review).get("run_thread").is_none());
    assert!(!s
        .mem_ops_since(&s.mem_device().unwrap(), 0)
        .unwrap()
        .iter()
        .any(|op| op.body.contains(review::ASK)));
}

#[tokio::test]
async fn a_review_transcript_is_private_even_to_an_attended_guest_in_the_parent() {
    use seq_mcp::{Caller, Harness};
    let a = boot("private-review", None, None);
    let t = a.thread();
    std::fs::write(a.folder.join("src/lib.rs"), NEW).unwrap();
    let hold = a.dir.join("probe.hold");
    std::fs::write(&hold, "").unwrap();
    let view = a.api.code_review_start(t, unnamed()).await.unwrap();
    assert!(json!(view.review).get("run_thread").is_none());
    let side = a
        .store
        .lock()
        .unwrap()
        .create_thread("Writer", "claude", Some(t))
        .unwrap();
    let run = side + 1; // No review thread ID is allocated. Probe the next unused ID.
    let h = crate::live::AppHarness(a.live.clone());
    for id in ["friend", "guest", "owner"] {
        a.live.runs.lock().unwrap().insert(id.into(), t);
        if id == "friend" {
            a.live.hub.set_run_peer(id, Mode::Ask);
        } else {
            // A live coding guest with Send runs on the same attended policy as the owner.
            a.live.hub.set_run_mode(id, Mode::Auto);
        }
        let caller = Caller {
            run_id: id.into(),
            depth: 0,
        };
        assert!(h.thread_read(&caller, side, 20).await.is_ok());
        assert!(
            h.thread_read(&caller, run, 20).await.is_err(),
            "{id} read the review"
        );
        assert!(h.thread_read_page(&caller, run, 20, 1).await.is_err());
        let listed = h.threads(&caller).await.unwrap();
        assert!(listed.iter().any(|r| r.thread_id == side));
        assert!(!listed.iter().any(|r| r.thread_id == run));
    }
    assert_eq!(a.store.lock().unwrap().child_threads(t).unwrap().len(), 1);
    assert!(a.said(t).is_empty());
    let detail = a.api.v2_thread_detail(t.to_string()).unwrap();
    assert!(detail.subagents.iter().all(|r| r.id == side.to_string()));
    assert!(a.api.v2_thread_detail(run.to_string()).is_err());
    std::fs::remove_file(hold).unwrap();
    assert_eq!(a.reviewed(t).await.review.findings.len(), 3);
    assert!(a.api.v2_thread_detail(run.to_string()).is_err());
    assert!(a.probe().contains("src/lib.rs"));
}

#[cfg(unix)]
#[tokio::test]
async fn a_concurrent_review_cannot_start_while_fix_selected_validates_paths() {
    use std::os::unix::fs::PermissionsExt;
    use std::time::Duration;
    // Block only the fix's prefix lookup, in a child process with its own PATH.
    let Some(dir) = std::env::var_os("SEQ_FIX_BARRIER").map(PathBuf::from) else {
        let bin = tempfile::tempdir().unwrap();
        let git = bin.path().join("git");
        std::fs::write(
            &git,
            r#"#!/bin/sh
case " $* " in
  *" rev-parse --show-prefix "*)
    if mv "$SEQ_FIX_BARRIER/arm" "$SEQ_FIX_BARRIER/blocked" 2>/dev/null; then
      while test -e "$SEQ_FIX_BARRIER/blocked"; do sleep 0.02; done
    fi ;;
esac
PATH="$SEQ_FIX_PATH" exec git "$@"
"#,
        )
        .unwrap();
        std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = std::env::var_os("PATH").unwrap();
        let paths = std::iter::once(bin.path().to_owned()).chain(std::env::split_paths(&path));
        let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
        sequence_core::process::hide_console(&mut cmd);
        let out = cmd
            .arg("a_concurrent_review_cannot_start_while_fix_selected_validates_paths")
            .env("PATH", std::env::join_paths(paths).unwrap())
            .env("SEQ_FIX_PATH", path)
            .env("SEQ_FIX_BARRIER", bin.path())
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success() && log.contains("1 passed"),
            "{log} {}",
            String::from_utf8_lossy(&out.stderr)
        );
        return;
    };
    let a = boot("fix-race", None, None);
    let t = a.thread();
    std::fs::write(a.folder.join("src/lib.rs"), NEW).unwrap();
    a.api.code_review_start(t, unnamed()).await.unwrap();
    a.reviewed(t).await;
    std::fs::write(dir.join("arm"), "").unwrap();
    let api = a.api.clone();
    let fix = tokio::task::spawn_blocking(move || api.code_review_fix(t, vec!["f1".into()]));
    let blocked = dir.join("blocked");
    tokio::time::timeout(Duration::from_secs(10), async {
        while !blocked.exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let concurrent = a.api.code_review_start(t, unnamed()).await;
    std::fs::remove_file(blocked).unwrap();
    assert_eq!(concurrent.unwrap_err(), WORKING);
    assert_eq!(
        fix.await.unwrap().unwrap().review.findings[0].status,
        Status::Fixing
    );
    tokio::time::timeout(Duration::from_secs(30), async {
        while !a.said(t).contains("Fix these findings") {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    a.settled(t).await;
}

fn changed_app(tag: &str) -> (App, i64) {
    let a = boot(tag, None, None);
    let t = a.thread();
    std::fs::write(a.folder.join("src/lib.rs"), NEW).unwrap();
    (a, t)
}

#[tokio::test]
async fn a_review_uses_the_parents_account_and_refuses_a_broken_pin() {
    let (a, t) = changed_app("account");
    let db = seq_accounts::Accounts::open(a.dir.join("data"), a.dir.join("home")).unwrap();
    let default = db.add("claude", "Default", None, false).unwrap();
    let pinned = db.add("claude", "Pinned", None, false).unwrap();
    db.set_default("global", "claude", &default.id).unwrap();
    db.pin_thread(t, &pinned.id).unwrap();
    let expected = a.live.try_account_for(t, "claude").unwrap();
    assert_eq!(expected.account_id, pinned.id);
    a.api.code_review_start(t, unnamed()).await.unwrap();
    assert_eq!(a.reviewed(t).await.review.state, State::Done);
    let path = a.dir.join("account.json");
    let home: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(home["CLAUDE_CONFIG_DIR"], json!(expected.config_dir));
    std::fs::remove_file(path).unwrap();
    rusqlite::Connection::open(a.dir.join("data/accounts.db"))
        .unwrap()
        .execute_batch("PRAGMA foreign_keys=OFF; UPDATE thread_pins SET account_id='gone';")
        .unwrap();
    assert!(a.live.try_account_for(t, "claude").is_err());
    a.api.code_review_start(t, unnamed()).await.unwrap();
    assert_eq!(a.reviewed(t).await.review.state, State::Failed);
    assert!(!a.dir.join("account.json").exists());
}

async fn queued_review(a: &App, t: i64) -> Vec<sequence_core::agent_slots::Slot> {
    let slots = &a.live.review_slots;
    let held =
        std::iter::from_fn(|| slots.try_acquire(sequence_core::threadtools::MAX_DEPTH as u32))
            .collect();
    a.api.code_review_start(t, unnamed()).await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while !slots.has_waiters() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(!a.dir.join("account.json").exists());
    held
}

// Fake Codex records thread/start before replying. Withdraw desktop consent at that
// boundary, after launch but before the first turn, without timing a sleep.
fn withdraw_on_start(tag: &str, bin: &Path) -> (App, crate::live::FakeLogs) {
    use crate::live::{fake_with_env, FakeLogs};
    let logs = FakeLogs::new(bin);
    let a = boot_with(
        tag,
        None,
        None,
        vec![DetectedCli {
            kind: "codex".into(),
            name: "codex".into(),
            path: fake_with_env(bin, "fake-codex", &logs.env()),
        }],
    );
    a.live
        .provider_choices
        .set(|api| {
            let live = api.live.get().unwrap();
            let cli = live
                .detected()
                .into_iter()
                .find(|d| d.kind == "codex")
                .unwrap();
            let bin = cli.path.parent().unwrap();
            if FakeLogs::new(bin).requests("thread/start") > 0 && !bin.join("added-again").exists()
            {
                if let Ok(id) = std::fs::read_to_string(bin.join("stop-thread")) {
                    assert_eq!(api.runs.stop_thread(id.parse().unwrap()), 1);
                }
                return Ok(vec![]);
            }
            Ok(vec!["codex".into()])
        })
        .unwrap();
    (a, logs)
}

#[tokio::test]
async fn stop_during_codex_startup_wins_over_removal() {
    let bin = tempfile::tempdir().unwrap();
    let (a, logs) = withdraw_on_start("chat-stop", bin.path());
    let t = a.thread();
    std::fs::write(bin.path().join("stop-thread"), t.to_string()).unwrap();
    let stopped = turn_on(&a, t, "codex").await;
    assert_eq!(logs.requests("thread/start"), 1);
    assert!(logs.prompts().is_empty());
    assert!(!a.working(t));
    stopped.unwrap();
}

#[tokio::test]
async fn removing_the_chat_provider_during_codex_startup_keeps_the_prompt_local() {
    let bin = tempfile::tempdir().unwrap();
    let (a, logs) = withdraw_on_start("chat-start", bin.path());
    let t = a.thread();
    let denied = turn_on(&a, t, "codex").await;
    let sent = logs.prompts();
    let started = logs.requests("thread/start");
    let working = a.working(t);
    std::fs::write(bin.path().join("added-again"), "").unwrap();
    let retry = turn_on(&a, t, "codex").await;
    a.live.close_sessions();
    assert_eq!(started, 1);
    assert!(sent.is_empty(), "removed provider received {sent:?}");
    assert!(denied.unwrap_err().contains("Add codex"));
    assert!(!working);
    retry.unwrap();
    assert_eq!(logs.requests("thread/start"), 2);
    assert_eq!(logs.prompts().len(), 1);
}

#[tokio::test]
async fn removing_the_namer_during_codex_startup_keeps_the_request_local() {
    let bin = tempfile::tempdir().unwrap();
    let (a, logs) = withdraw_on_start("namer-start", bin.path());
    let t = a
        .store
        .lock()
        .unwrap()
        .create_thread("Task", "codex", None)
        .unwrap();
    let name = |text: &str| a.api.name_thread(t, text.into(), "Done".into());
    let denied = name("Fix toolbar spacing").await;
    assert_eq!(logs.requests("thread/start"), 1);
    let sent = logs.prompts();
    std::fs::write(bin.path().join("added-again"), "").unwrap();
    assert!(name("Check window size").await.title.is_some());
    assert_eq!(logs.requests("thread/start"), 2);
    assert!(sent.is_empty(), "{sent:?}");
    assert!(denied.title.is_none());
    assert_eq!(logs.prompts().len(), 1);
}

#[tokio::test]
async fn removing_the_reviewer_during_codex_startup_keeps_the_diff_local() {
    let bin = tempfile::tempdir().unwrap();
    let (a, logs) = withdraw_on_start("review-start", bin.path());
    // The fake emits a review reply only with an isolated CODEX_HOME.
    seq_accounts::Accounts::open(&a.live.data, &a.live.home)
        .unwrap()
        .add("codex", "Reviewer", None, false)
        .unwrap();
    let t = a.thread();
    std::fs::write(a.folder.join("src/lib.rs"), NEW).unwrap();
    let review = || {
        a.api.code_review_start(
            t,
            Reviewer {
                provider: "codex".into(),
                ..unnamed()
            },
        )
    };
    review().await.unwrap();
    let denied = a.reviewed(t).await;
    assert_eq!(logs.requests("thread/start"), 1);
    let sent = logs.prompts();
    std::fs::write(bin.path().join("added-again"), "").unwrap();
    review().await.unwrap();
    assert_eq!(a.reviewed(t).await.review.state, State::Done);
    assert_eq!(logs.requests("thread/start"), 2);
    assert!(sent.is_empty(), "removed reviewer received the diff");
    assert_eq!(denied.review.state, State::Failed);
    assert_eq!(logs.prompts().len(), 1);
}

#[tokio::test]
async fn a_review_rechecks_its_provider_after_resolving_the_account() {
    let (a, t) = changed_app("provider-removed");
    let held = queued_review(&a, t).await;
    // The reviewer is still selected at program lookup, then removed during setup.
    a.live
        .provider_choices
        .set(|api| {
            let mark = api.live.get().unwrap().data.join("review-lookup");
            if mark.exists() {
                return Ok(vec![]);
            }
            std::fs::create_dir_all(mark).unwrap();
            Ok(vec!["claude".into()])
        })
        .unwrap();
    drop(held);
    let end = a.reviewed(t).await;
    assert!(
        !a.dir.join("account.json").exists(),
        "removed reviewer started"
    );
    assert_eq!(end.review.state, State::Failed);
}

#[tokio::test]
async fn a_review_cancelled_while_queued_never_launches() {
    let (a, t) = changed_app("cancel");
    let held = queued_review(&a, t).await;
    a.api.code_review_cancel(t).unwrap();
    let end = tokio::time::timeout(std::time::Duration::from_secs(2), a.reviewed(t))
        .await
        .expect("cancel while queued");
    assert_eq!(json!(end.review.state), "cancelled");
    drop(held);
    assert!(!a.dir.join("account.json").exists());
}

#[tokio::test]
async fn a_review_whose_parent_was_deleted_in_the_queue_never_launches() {
    let (a, t) = changed_app("gone");
    let held = queued_review(&a, t).await;
    assert!(a.store.lock().unwrap().discard_thread(t).unwrap());
    drop(held);
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while a.changed(t) < 2 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(!a.dir.join("account.json").exists());
}

#[tokio::test]
async fn a_queued_review_does_not_break_chat_recovery() {
    let (a, t) = changed_app("recover");
    let held = queued_review(&a, t).await;
    {
        let s = a.store.lock().unwrap();
        let other = s.create_thread("Interrupted", "claude", None).unwrap();
        s.set_status(other, "running").unwrap();
        assert_eq!(s.settle_orphans("Interrupted").unwrap(), 1);
        assert_eq!(s.messages(other, 0, 10).unwrap().len(), 2);
        assert_eq!(review::load(&s, t).unwrap().state, State::Failed);
    }
    drop(held);
    assert_eq!(a.reviewed(t).await.review.state, State::Failed);
}

#[tokio::test]
async fn a_live_review_is_absent_from_every_thread_channel() {
    let (a, t) = changed_app("channels");
    let hold = a.dir.join("probe.hold");
    std::fs::write(&hold, "").unwrap();
    {
        let s = a.store.lock().unwrap();
        let pilot: sequence_core::teammates::Teammate =
            serde_json::from_value(json!({"id":"test","name":"Guide","agent":"claude"})).unwrap();
        s.put_teammate(&pilot).unwrap();
        let run = s.begin_routine_run("test", "at", "running", "").unwrap();
        s.set_routine_thread(run, t).unwrap();
        s.add_message(t, "user", "text", "ordinary prompt").unwrap();
        s.add_text_events(t, &["ordinary reply".to_string()])
            .unwrap();
        s.add_message(t, "agent", "exit", "{}").unwrap();
        s.end_routine_run(run, "done", "").unwrap();
        s.create_thread("Control", "claude", Some(t)).unwrap();
    }
    let check = || {
        let s = a.store.lock().unwrap();
        assert_eq!(s.threads().unwrap().len(), 2);
        assert_eq!(s.child_threads(t).unwrap().len(), 1);
        assert_eq!(s.messages(t, 0, 10).unwrap().len(), 3);
        let path = a.dir.join("export.zip");
        s.export_all(&path).unwrap();
        let zip = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
        std::fs::remove_file(path).unwrap();
        assert!(zip.contains("ordinary prompt"));
        assert!(!zip.contains("Code review") && !zip.contains(review::ASK));
        let ops = s.mem_ops_since(&s.mem_device().unwrap(), 0).unwrap();
        assert!(ops.iter().any(|op| op.body.contains("ordinary prompt")));
        assert!(!ops
            .iter()
            .any(|op| op.body.contains("Code review") || op.body.contains(review::ASK)));
        let morning = s.pilot_morning("test").unwrap().unwrap();
        assert_eq!(morning.results.len(), 1);
        assert_eq!(morning.results[0].title, "Control");
    };
    check();
    a.api.code_review_start(t, unnamed()).await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while !a.dir.join("probe").exists() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    check();
    std::fs::remove_file(hold).unwrap();
    assert_eq!(a.reviewed(t).await.review.state, State::Done);
    check();
}

#[tokio::test]
async fn review_claude_exposes_only_the_three_read_tools() {
    let (a, t) = changed_app("tool-list");
    a.api.code_review_start(t, unnamed()).await.unwrap();
    let result = a.reviewed(t).await;
    let args = std::fs::read_to_string(a.dir.join("argv")).unwrap();
    let tokens = args.lines().collect::<Vec<_>>();
    let tools = tokens
        .windows(2)
        .filter(|w| w[0] == "--tools")
        .map(|w| w[1])
        .collect::<Vec<_>>();
    assert_eq!(tools, ["Read,Glob,Grep"]);
    assert_eq!(result.review.state, State::Done);
}

#[tokio::test]
async fn review_selected_model_wins_over_the_account_default() {
    let (a, t) = changed_app("model");
    let db = seq_accounts::Accounts::open(a.dir.join("data"), a.dir.join("home")).unwrap();
    let acc = db.add("claude", "One", None, false).unwrap();
    db.set_model(&acc.id, "haiku").unwrap();
    db.pin_thread(t, &acc.id).unwrap();
    for (model, expected) in [(Some("sonnet"), "sonnet"), (None, "haiku")] {
        a.api
            .code_review_start(
                t,
                Reviewer {
                    provider: "claude".into(),
                    model: model.map(String::from),
                    effort: None,
                },
            )
            .await
            .unwrap();
        a.reviewed(t).await;
        let args = std::fs::read_to_string(a.dir.join("argv")).unwrap();
        let tokens = args.lines().collect::<Vec<_>>();
        let models = tokens
            .windows(2)
            .filter(|w| w[0] == "--model")
            .map(|w| w[1])
            .collect::<Vec<_>>();
        assert_eq!(models, [expected]);
    }
}

fn locked_claude(a: &App, t: i64) -> (PathBuf, Arc<std::sync::atomic::AtomicUsize>) {
    struct Locked(Arc<std::sync::atomic::AtomicUsize>);
    impl seq_vault::Store for Locked {
        fn get(&self, _: &seq_vault::Name) -> Result<Option<Vec<u8>>, seq_vault::VaultError> {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Err(seq_vault::VaultError::Locked("locked".into()))
        }
        fn put(&self, _: &seq_vault::Name, _: &[u8]) -> Result<(), seq_vault::VaultError> {
            unreachable!()
        }
        fn delete(&self, _: &seq_vault::Name) -> Result<(), seq_vault::VaultError> {
            unreachable!()
        }
    }
    let db = seq_accounts::Accounts::open(a.dir.join("data"), a.dir.join("home"))
        .unwrap()
        .with_store(Box::new(seq_vault::MemStore::default()));
    let acc = db
        .add_key("claude", "Pinned", "placeholder".into())
        .unwrap();
    db.pin_thread(t, &acc.id).unwrap();
    assert!(db.run_env(&acc.id).is_ok());
    let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    a.live
        .use_test_accounts(db.with_store(Box::new(Locked(reads.clone()))));
    (acc.home, reads)
}

#[tokio::test]
async fn a_home_launch_keeps_the_locked_accounts_profile_outside_review() {
    let a = boot("home-locked", None, None);
    // Home uses thread 0. On main an unavailable key leaves the chosen profile in place.
    let (home, reads) = locked_claude(&a, 0);
    a.api
        .board_ask("Which tickets are open?".into(), "No tickets".into())
        .await
        .unwrap();
    assert!(reads.load(std::sync::atomic::Ordering::SeqCst) > 0);
    let capture: Value =
        serde_json::from_slice(&std::fs::read(a.dir.join("account.json")).unwrap()).unwrap();
    assert_eq!(capture["CLAUDE_CONFIG_DIR"], json!(home));
}

#[tokio::test]
async fn a_codex_review_skips_a_locked_claude_pin_without_opening_its_key() {
    let a = boot_with(
        "other-pin",
        None,
        None,
        vec![DetectedCli {
            kind: "codex".into(),
            name: "codex".into(),
            path: fake_bin("fake-codex"),
        }],
    );
    let t = a.thread();
    std::fs::write(a.folder.join("src/lib.rs"), NEW).unwrap();
    let db = seq_accounts::Accounts::open(a.dir.join("data"), a.dir.join("home")).unwrap();
    db.add("codex", "Reviewer", None, false).unwrap();
    let (_, reads) = locked_claude(&a, t);
    a.api
        .code_review_start(
            t,
            Reviewer {
                provider: "codex".into(),
                model: None,
                effort: None,
            },
        )
        .await
        .unwrap();
    let result = a.reviewed(t).await;
    assert_eq!(reads.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert_eq!(result.review.state, State::Done);
}

#[test]
fn review_requires_a_key_only_for_endpoints_that_have_one() {
    let a = boot("endpoint-keys", None, None);
    for provider in ["claude", "codex"] {
        let t = a.thread();
        let db = seq_accounts::Accounts::open(a.dir.join("data"), a.dir.join("home"))
            .unwrap()
            .with_store(Box::new(seq_vault::MemStore::default()));
        let base = "https://review.example";
        let open = db.add_endpoint(provider, "Open", base, None).unwrap();
        let keyed = db
            .add_endpoint(provider, "Keyed", base, Some("placeholder".into()))
            .unwrap();
        db.pin_thread(t, &keyed.id).unwrap();
        a.live.use_test_accounts(db);
        let selected = || {
            a.live
                .review_account(t, provider, false)
                .map(|(env, _)| env.account_id)
        };
        assert_eq!(selected().unwrap(), keyed.id);
        let db = seq_accounts::Accounts::open(a.dir.join("data"), a.dir.join("home"))
            .unwrap()
            .with_store(Box::new(seq_vault::MemStore::default()));
        a.live.use_test_accounts(db);
        assert!(selected().is_err());
        let db = seq_accounts::Accounts::open(a.dir.join("data"), a.dir.join("home")).unwrap();
        db.switch_thread(t, &open.id).unwrap();
        assert_eq!(selected().unwrap(), open.id);
    }
}

#[tokio::test]
async fn review_locked_key_account_cannot_spawn() {
    let (a, t) = changed_app("locked");
    let (_, reads) = locked_claude(&a, t);
    a.api.code_review_start(t, unnamed()).await.unwrap();
    let result = a.reviewed(t).await;
    assert!(
        !a.dir.join("argv").exists(),
        "the CLI launched without the required key"
    );
    assert_eq!(result.review.state, State::Failed);
    assert!(reads.load(std::sync::atomic::Ordering::SeqCst) > 0);
}

async fn hook_check(agent: &str) {
    let a = boot_with(
        &format!("hooks-{agent}"),
        None,
        None,
        vec![DetectedCli {
            kind: "codex".into(),
            name: "codex".into(),
            path: fake_bin("fake-codex"),
        }],
    );
    let t = a.thread();
    std::fs::write(a.folder.join("src/lib.rs"), NEW).unwrap();
    let db = seq_accounts::Accounts::open(a.dir.join("data"), a.dir.join("home")).unwrap();
    let acc = db.add(agent, "Hooks", None, false).unwrap();
    db.pin_thread(t, &acc.id).unwrap();
    let home = acc.home;
    std::fs::create_dir_all(&home).unwrap();
    let hooks = r#"{"hooks":{"UserPromptSubmit":[{"hooks":[{"type":"command","command":"fake-review-hook"}]}]}}"#;
    let file = home.join(if agent == "claude" {
        "settings.json"
    } else {
        "hooks.json"
    });
    std::fs::write(&file, hooks).unwrap();
    if agent == "codex" {
        std::fs::write(
            home.join("config.toml"),
            "notify = [\"fake-review-notify\"]\n[features]\nhooks = true\n",
        )
        .unwrap();
    }
    // Without the review overrides the same fake home must trigger each configured callback.
    let control = home.join("unprotected-control");
    std::fs::write(&control, "").unwrap();
    let mut spec = seq_providers::SessionSpec::new(
        a.live.program_for(agent).unwrap(),
        a.live.try_account_for(t, agent).unwrap(),
    );
    spec.cwd = a.folder.clone();
    spec.args = seq_providers::start_args(agent, vec![]);
    spec.ephemeral = true;
    spec.codes_elsewhere = true;
    if agent == "claude" {
        spec.args
            .extend(["--tools", "Read,Glob,Grep"].map(String::from));
    }
    let mut session = seq_providers::test_support::open_isolated(spec)
        .await
        .unwrap();
    session.prompt(review::ASK).await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while let Some(event) = session.events().recv().await {
            if matches!(event, seq_providers::AgentEvent::Done { .. }) {
                break;
            }
        }
    })
    .await
    .unwrap();
    session.close().await;
    std::fs::remove_file(control).unwrap();
    std::fs::remove_file(home.join("review-received")).unwrap();
    std::fs::remove_file(home.join("hook-fired")).unwrap();
    if agent == "codex" {
        std::fs::remove_file(home.join("notify-fired")).unwrap();
        std::fs::remove_file(home.join("legacy-hook-fired")).unwrap();
    }
    a.api
        .code_review_start(
            t,
            Reviewer {
                provider: agent.into(),
                model: None,
                effort: None,
            },
        )
        .await
        .unwrap();
    let result = a.reviewed(t).await;
    assert_eq!(std::fs::read_to_string(&file).unwrap(), hooks);
    assert!(home.join("review-received").is_file());
    assert!(
        !home.join("hook-fired").exists(),
        "a prompt hook was given the patch"
    );
    assert!(
        !home.join("legacy-hook-fired").exists(),
        "the legacy hook received the patch"
    );
    assert!(
        !home.join("notify-fired").exists(),
        "notify received review data"
    );
    assert_eq!(result.review.state, State::Done);
}
#[tokio::test]
async fn review_claude_disables_user_hooks() {
    hook_check("claude").await;
}
#[tokio::test]
async fn review_codex_disables_user_hooks_and_notify() {
    hook_check("codex").await;
}

#[cfg(unix)]
#[tokio::test]
async fn review_cancel_stops_snapshot_git_and_releases_the_writer() {
    use std::os::unix::fs::PermissionsExt;
    use std::time::Duration;
    let Some(dir) = std::env::var_os("SEQ_SNAPSHOT_BARRIER").map(PathBuf::from) else {
        let bin = tempfile::tempdir().unwrap();
        let git = bin.path().join("git");
        std::fs::write(
            &git,
            r#"#!/bin/sh
case " $* " in
  *" diff -M --no-relative "*)
    echo $$ > "$SEQ_SNAPSHOT_BARRIER/pid"
    exec sleep 15 ;;
esac
PATH="$SEQ_SNAPSHOT_PATH" exec git "$@"
"#,
        )
        .unwrap();
        std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = std::env::var_os("PATH").unwrap();
        let paths = std::iter::once(bin.path().to_owned()).chain(std::env::split_paths(&path));
        let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
        sequence_core::process::hide_console(&mut cmd);
        let out = cmd
            .arg("review_cancel_stops_snapshot_git_and_releases_the_writer")
            .env("PATH", std::env::join_paths(paths).unwrap())
            .env("SEQ_SNAPSHOT_PATH", path)
            .env("SEQ_SNAPSHOT_BARRIER", bin.path())
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success() && log.contains("1 passed"),
            "{log} {}",
            String::from_utf8_lossy(&out.stderr)
        );
        return;
    };
    let (a, t) = changed_app("snapshot");
    let api = a.api.clone();
    let start = tokio::spawn(async move { api.code_review_start(t, unnamed()).await });
    let pid = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(pid) = std::fs::read_to_string(dir.join("pid")) {
                if let Ok(pid) = pid.trim().parse::<u32>() {
                    break pid;
                }
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert!(a.api.runs.reserve_start(t).is_err());
    assert!(sequence_core::process::pid_running(pid));
    let before = a.api.code_review(t).unwrap().review.state;
    a.api.code_review_cancel(t).unwrap();
    let end = tokio::time::timeout(Duration::from_secs(3), start)
        .await
        .expect("snapshot git still running")
        .unwrap()
        .unwrap();
    assert_eq!(before, State::Running);
    assert_eq!(end.review.state, State::Cancelled);
    assert!(a.api.runs.reserve_start(t).is_ok());
    assert!(!sequence_core::process::pid_running(pid));
    assert!(!a.dir.join("argv").exists());
}
