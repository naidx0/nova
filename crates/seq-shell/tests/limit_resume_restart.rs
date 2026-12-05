//! 114 end to end: a turn a usage limit ended is retried by a LATER app run, not only by the same
//! process's tick. The store holds the reset across a close; a fresh Api and Live on the same data
//! folder (the restart) starts nothing a moment before it, exactly one turn at it, and that turn
//! spawns a new CLI process, sends it the original prompt and records its answer. The banner's
//! Cancel (`turn_resume_at(id, None)`) before the reset means nothing ever starts. Fake CLIs only.
#![cfg(unix)]
use seq_shell::live::Live;
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::detect::DetectedCli;
use sequence_core::sync::Mutex;
use sequence_core::threadstatus::ThreadStatus;
use sequence_core::Store;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The reset `fake-claude` reports with `FAKE_LIMIT` (epoch seconds), in the epoch ms `turn_next` keeps.
const RESET_MS: i64 = 1_893_456_000_000;
const PROMPT: &str = "say resume-e2e-7xq back to me";

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// fake-claude, limited only while `limited` exists (the plan's window is over once the test drops
/// the flag) and logging every prompt it gets to `prompts.jsonl`, pid included.
fn claude(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-claude");
    let path = dir.join("fake-claude");
    std::fs::write(
        &path,
        format!(
            "#!/bin/sh\nexport FAKE_PROMPT_LOG='{}'\n[ -f '{}' ] && export FAKE_LIMIT=1\nexec python3 '{}' \"$@\"\n",
            dir.join("prompts.jsonl").display(),
            dir.join("limited").display(),
            script.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// One app run on `dir`: a store on `data/sequence.db`, a hub, a run engine on the fake CLI. A
/// second call after the first pair dropped is the restart the ticket asks about.
fn boot(dir: &Path, claude: PathBuf) -> (Arc<Live>, Arc<seq_shell::Api>) {
    let (hub, _questions) = ApprovalHub::new(Mode::Skip);
    let detected = DetectedCli {
        kind: "claude".into(),
        name: "claude".into(),
        path: claude,
    };
    std::fs::create_dir_all(dir.join("data")).unwrap();
    let store = Arc::new(Mutex::new(
        Store::open(dir.join("data").join("sequence.db")).unwrap(),
    ));
    let runs = Arc::new(sequence_core::runs::RunRegistry::default());
    let live = Live::new_in(
        store.clone(),
        hub,
        runs.clone(),
        dir.join("approvals.sock"),
        dir.join("seqd-not-built"),
        Arc::new(seq_shell::NoEvents),
        dir.join("data"),
        dir.join("home"),
        Box::new(move || vec![detected.clone()]),
    );
    let api = Arc::new(seq_shell::Api {
        store,
        trace_db_path: None,
        hub: live.hub.clone(),
        socket: dir.join("approvals.sock"),
        runs,
        events: Arc::new(seq_shell::NoEvents),
        live: Default::default(),
    });
    api.live.set(live.clone()).ok();
    live.api.set(Arc::downgrade(&api)).ok();
    (live, api)
}

/// Nobody reads this turn's events; they are stored either way.
fn quiet() -> seq_shell::Emit {
    Arc::new(|_| false)
}

/// `want` becomes true inside a generous bound (a fake CLI answers in ms; never a fixed sleep).
async fn wait_for(what: &str, mut want: impl FnMut() -> bool) {
    for _ in 0..600 {
        if want() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("timed out waiting for {what}");
}

async fn wait_idle(api: &seq_shell::Api, thread: i64) {
    wait_for("the turn to end", || {
        !api.store
            .lock()
            .unwrap()
            .thread(thread)
            .unwrap()
            .is_some_and(|t| ThreadStatus::parse(&t.status).is_some_and(ThreadStatus::is_working))
    })
    .await;
}

async fn wait_resume_at(api: &seq_shell::Api, thread: i64, want: Option<i64>) {
    wait_for("resume_at", || {
        api.turn_next_get(thread).unwrap().resume_at == want
    })
    .await;
}

/// The last turn of `thread` closes with `result` ("finished", "failed", "stopped").
async fn wait_outcome(api: &seq_shell::Api, thread: i64, result: &str) {
    let result = result.to_string();
    wait_for("the turn's outcome", move || {
        api.store
            .lock()
            .unwrap()
            .turn_outcomes(thread)
            .unwrap()
            .last()
            .is_some_and(|o| o.result == result)
    })
    .await;
}

fn user_turns(api: &seq_shell::Api, thread: i64) -> usize {
    api.store
        .lock()
        .unwrap()
        .messages(thread, 0, 1_000)
        .unwrap()
        .iter()
        .filter(|m| m.role == "user")
        .count()
}

/// Every prompt a fake CLI received, as logged by FAKE_PROMPT_LOG (`{"pid", "text"}` per line).
fn prompts(dir: &Path) -> Vec<Value> {
    std::fs::read_to_string(dir.join("prompts.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

/// The thread's `kind="text"` bodies, in order, event JSON decoded to its text.
fn texts(api: &seq_shell::Api, thread: i64) -> Vec<String> {
    api.store
        .lock()
        .unwrap()
        .messages(thread, 0, 1_000)
        .unwrap()
        .into_iter()
        .filter(|m| m.kind == "text")
        .map(|m| {
            serde_json::from_str::<Value>(&m.body)
                .ok()
                .and_then(|v| {
                    v["delta"]
                        .as_str()
                        .or_else(|| v["text"].as_str())
                        .map(String::from)
                })
                .unwrap_or(m.body)
        })
        .collect()
}

/// One limited turn on a file-backed store, then the app closes. Returns the thread.
async fn limited_turn(dir: &Path, claude: &Path, project: &Path) -> i64 {
    let (_live, api) = boot(dir, claude.to_path_buf());
    let t = api
        .store
        .lock()
        .unwrap()
        .create_thread_as(
            "t",
            "claude",
            None,
            "chat",
            Some(&project.to_string_lossy()),
        )
        .unwrap();
    api.run_agent(
        t,
        PROMPT.into(),
        "claude".into(),
        Mode::Skip,
        None,
        None,
        Some(project.to_string_lossy().into_owned()),
        None,
        None,
        None,
        quiet(),
    )
    .await
    .unwrap();
    wait_idle(&api, t).await;
    wait_resume_at(&api, t, Some(RESET_MS)).await;
    assert_eq!(prompts(dir).len(), 1, "one CLI turn so far");
    t
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_limited_turn_resumes_itself_across_a_restart() {
    let dir = scratch("seq-resume-restart");
    let project = dir.join("project");
    std::fs::create_dir_all(dir.join("home")).unwrap();
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(dir.join("limited"), "").unwrap(); // the plan's window is on
    let claude = claude(&dir);
    let t = limited_turn(&dir, &claude, &project).await; // the app then closed

    std::fs::remove_file(dir.join("limited")).unwrap(); // the reset has come
    let (_live, api) = boot(&dir, claude); // a new Api and Live on the same data folder

    // A pass a moment before the reset starts nothing.
    assert_eq!(api.resume_due(RESET_MS - 1).await.unwrap(), 0);
    assert_eq!(prompts(&dir).len(), 1, "not yet: no new CLI turn");

    // At the reset exactly one turn runs, once; a repeat pass takes nothing again.
    assert_eq!(api.resume_due(RESET_MS).await.unwrap(), 1);
    assert_eq!(api.resume_due(RESET_MS).await.unwrap(), 0);
    wait_outcome(&api, t, "finished").await;
    wait_idle(&api, t).await;

    // A new CLI process ran the retry and got the original prompt: a fresh session may carry a
    // <history> block first, but the request itself is the last thing sent, verbatim.
    let got = prompts(&dir);
    assert_eq!(got.len(), 2, "the resume ran exactly one CLI turn: {got:?}");
    assert_ne!(
        got[0]["pid"], got[1]["pid"],
        "a CLI spawned after the restart ran it: {got:?}"
    );
    let sent = got[1]["text"].as_str().unwrap_or_default();
    assert!(
        sent.ends_with(PROMPT),
        "the resumed turn's prompt is the original one: {sent:?}"
    );
    assert_eq!(user_turns(&api, t), 2);

    // And it finished: the fake's exact answer is recorded on the thread, no limit note.
    let last = texts(&api, t)
        .into_iter()
        .last()
        .expect("the resumed turn's answer");
    assert!(
        last.contains("got: ") && last.trim_end().ends_with(PROMPT),
        "the fake's answer is on the thread: {last:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_resume_the_person_cancelled_never_starts() {
    let dir = scratch("seq-resume-cancel");
    let project = dir.join("project");
    std::fs::create_dir_all(dir.join("home")).unwrap();
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(dir.join("limited"), "").unwrap();
    let claude = claude(&dir);
    let t = {
        let (_live, api) = boot(&dir, claude.clone());
        let t = api
            .store
            .lock()
            .unwrap()
            .create_thread_as(
                "t",
                "claude",
                None,
                "chat",
                Some(&project.to_string_lossy()),
            )
            .unwrap();
        api.run_agent(
            t,
            PROMPT.into(),
            "claude".into(),
            Mode::Skip,
            None,
            None,
            Some(project.to_string_lossy().into_owned()),
            None,
            None,
            None,
            quiet(),
        )
        .await
        .unwrap();
        wait_idle(&api, t).await;
        wait_resume_at(&api, t, Some(RESET_MS)).await;
        api.turn_resume_at(t, None).unwrap(); // the banner's Cancel, before the reset
        t
    };
    std::fs::remove_file(dir.join("limited")).unwrap();
    let (_live, api) = boot(&dir, claude);

    // At the reset and ever after, the cancelled resume starts nothing.
    assert_eq!(api.resume_due(RESET_MS).await.unwrap(), 0);
    assert_eq!(api.resume_due(RESET_MS + 86_400_000).await.unwrap(), 0);
    assert_eq!(prompts(&dir).len(), 1, "no CLI turn ever ran again");
    assert_eq!(user_turns(&api, t), 1);
    let _ = std::fs::remove_dir_all(&dir);
}
