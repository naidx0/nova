//! Changing the agent mid-thread hands the conversation to the new one (docs/CORE-API.md "Context handoff"), end to end
//! through the public `Api`: fake-claude, and fake-acp as Gemini and as Antigravity, in shot mode (they answer like an
//! agent instead of echoing), each logging every prompt it gets. Fake binaries only; no network, no real account.
#![cfg(unix)]
use seq_shell::live::Live;
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::context_handoff::{Plan, Side, State};
use sequence_core::detect::DetectedCli;
use sequence_core::store::Message;
use sequence_core::sync::Mutex;
use sequence_core::threadstatus::ThreadStatus;
use sequence_core::{AgentEvent, Store};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const KEY: &str = "sk-ant-api03-Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7";

pub(crate) fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // Claude's home exists before its first run, as it does once the CLI is set up: a session's fingerprint names it.
    std::fs::create_dir_all(dir.join("home").join(".claude")).unwrap();
    std::fs::create_dir_all(dir.join("project")).unwrap();
    dir
}

/// A launcher for fake `script` as `kind`: shot mode, its prompts in `<kind>-prompts.jsonl` and its spawns in
/// `<kind>-spawns.jsonl`, plus whatever `<kind>.env` exports when a test writes one. Claude keeps its transcripts in the
/// account's default home, where a resume looks for them. A shot command prints a few lines, one of them a key.
fn fake(dir: &Path, kind: &str, script: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let bin = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(script);
    let path = dir.join(format!("fake-{kind}"));
    std::fs::write(
        &path,
        format!(
            "#!/bin/sh\nexport FAKE_SHOT=1\nexport FAKE_RUN_OUTPUT='suite: 17 passed\nANTHROPIC_API_KEY={KEY}\nfinished in 3.1s'\nexport CLAUDE_CONFIG_DIR='{}'\nexport FAKE_PROMPT_LOG='{}'\nexport FAKE_SPAWN_LOG='{}'\n[ -f '{}' ] && . '{}'\nexec python3 '{}' \"$@\"\n",
            dir.join("home").join(".claude").display(),
            dir.join(format!("{kind}-prompts.jsonl")).display(),
            dir.join(format!("{kind}-spawns.jsonl")).display(),
            dir.join(format!("{kind}.env")).display(),
            dir.join(format!("{kind}.env")).display(),
            bin.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn clis(dir: &Path) -> Vec<DetectedCli> {
    [
        ("claude", "fake-claude"),
        ("gemini", "fake-acp"),
        ("antigravity", "fake-acp"),
        ("codex", "fake-codex"),
    ]
    .into_iter()
    .map(|(kind, script)| DetectedCli {
        kind: kind.into(),
        name: kind.into(),
        path: fake(dir, kind, script),
    })
    .collect()
}

/// One app run on `dir`'s data folder; a second call after the first pair dropped is a restart.
pub(crate) fn boot(dir: &Path) -> (Arc<Live>, Arc<seq_shell::Api>) {
    boot_without(dir, &[])
}

/// [`boot`] on a computer where the agents `missing` are not installed.
fn boot_without(dir: &Path, missing: &[&str]) -> (Arc<Live>, Arc<seq_shell::Api>) {
    let (hub, _questions) = ApprovalHub::new(Mode::Skip);
    let detected: Vec<DetectedCli> = clis(dir)
        .into_iter()
        .filter(|c| !missing.contains(&c.kind.as_str()))
        .collect();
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
        Box::new(move || detected.clone()),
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

pub(crate) fn project(dir: &Path) -> String {
    std::fs::canonicalize(dir.join("project"))
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

pub(crate) fn thread(api: &seq_shell::Api, dir: &Path) -> i64 {
    api.store
        .lock()
        .unwrap()
        .create_thread_as("t", "claude", None, "chat", Some(&project(dir)))
        .unwrap()
}

pub(crate) async fn wait_for(what: &str, mut want: impl FnMut() -> bool) {
    for _ in 0..600 {
        if want() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("timed out waiting for {what}");
}

/// One send from the composer with `agent` and `model` picked, then its turn to the end.
pub(crate) async fn send(
    api: &seq_shell::Api,
    dir: &Path,
    t: i64,
    agent: &str,
    model: Option<&str>,
    text: &str,
) -> Result<(), String> {
    let sent = start(api, dir, t, agent, model, text, Arc::new(|_| false)).await;
    ended(api, t).await;
    sent
}

/// One send from the composer, its run's events shown to `emit`.
async fn start(
    api: &seq_shell::Api,
    dir: &Path,
    t: i64,
    agent: &str,
    model: Option<&str>,
    text: &str,
    emit: seq_shell::Emit,
) -> Result<(), String> {
    api.run_agent(
        t,
        text.into(),
        agent.into(),
        Mode::Skip,
        model.map(String::from),
        None,
        Some(project(dir)),
        None,
        None,
        None,
        emit,
    )
    .await
}

async fn ended(api: &seq_shell::Api, t: i64) {
    wait_for("the turn to end", || {
        !api.store
            .lock()
            .unwrap()
            .thread(t)
            .unwrap()
            .is_some_and(|t| ThreadStatus::parse(&t.status).is_some_and(ThreadStatus::is_working))
    })
    .await;
}

/// A barrier the test owns over one run: its emit stops at the first event [`Hold::at`] picks until
/// [`Hold::release`], and the run's task waits behind it. Held at the run's exit, which the pump stores before showing
/// it, the thread reads as ended while the turn has not yet written what it does after its exit.
#[derive(Default)]
struct Hold {
    /// (reached, released)
    state: Mutex<(bool, bool)>,
    open: sequence_core::sync::Condvar,
}

impl Hold {
    fn at(self: &Arc<Self>, stop: fn(&AgentEvent) -> bool) -> seq_shell::Emit {
        let hold = self.clone();
        Arc::new(move |ev| {
            if stop(&ev) {
                // The pump's own worker waits; the runtime's other tasks move to another thread meanwhile.
                tokio::task::block_in_place(|| {
                    let mut s = hold.state.lock().unwrap();
                    s.0 = true;
                    while !s.1 {
                        s = hold.open.wait(s).unwrap();
                    }
                });
            }
            true
        })
    }

    fn reached(&self) -> bool {
        self.state.lock().unwrap().0
    }

    fn release(&self) {
        self.state.lock().unwrap().1 = true;
        self.open.notify_all();
    }
}

fn is_exit(ev: &AgentEvent) -> bool {
    matches!(ev, AgentEvent::Exit { .. })
}

/// Give a send held behind [`Hold`] up to a second to show `seen`, which it does only when it went on without waiting.
async fn unless_seen_within_a_second(mut seen: impl FnMut() -> bool) {
    for _ in 0..20 {
        if seen() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

fn prompts(dir: &Path, kind: &str) -> Vec<String> {
    std::fs::read_to_string(dir.join(format!("{kind}-prompts.jsonl")))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .map(|v| v["text"].as_str().unwrap_or_default().to_string())
        .collect()
}

pub(crate) fn spawns(dir: &Path, kind: &str) -> Vec<Value> {
    std::fs::read_to_string(dir.join(format!("{kind}-spawns.jsonl")))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

fn rows(api: &seq_shell::Api, t: i64) -> Vec<Message> {
    api.store.lock().unwrap().messages(t, 0, 10_000).unwrap()
}

fn records(api: &seq_shell::Api, t: i64) -> Vec<sequence_core::context_handoff::Record> {
    api.store.lock().unwrap().context_handoffs(t).unwrap()
}

fn alive(pid: i64) -> bool {
    let mut c = std::process::Command::new("kill");
    sequence_core::process::hide_console(&mut c);
    c.args(["-0", &pid.to_string()])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Turn 1 on Claude (it runs a command whose output holds a key), turn 2 on Gemini.
async fn claude_then_gemini(dir: &Path) -> (Arc<Live>, Arc<seq_shell::Api>, i64) {
    let (live, api) = boot(dir);
    let t = thread(&api, dir);
    send(
        &api,
        dir,
        t,
        "claude",
        Some("opus"),
        "fix the failing alpha test",
    )
    .await
    .unwrap();
    send(&api, dir, t, "gemini", None, "explain bravo settings?")
        .await
        .unwrap();
    (live, api, t)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn claude_to_acp_hands_the_earlier_turns_to_the_new_agent_before_the_message() {
    let dir = scratch("seq-handoff-claude-acp");
    let (_live, api, t) = claude_then_gemini(&dir).await;

    let handed = records(&api, t);
    assert_eq!(handed.len(), 1, "one handoff: {handed:?}");
    let h = &handed[0];
    assert_eq!(h.state, State::Delivered, "{h:?}");
    assert_eq!(h.from[0].agent, "claude");
    assert_eq!(h.from[0].model, "opus");
    assert_eq!(h.to.agent, "gemini");

    let all = rows(&api, t);
    let at = |id: i64| all.iter().position(|m| m.id == id).unwrap();
    let typed = all
        .iter()
        .find(|m| m.role == "user" && m.body == "explain bravo settings?")
        .expect("the person's message is stored exactly as typed");
    assert_eq!(
        at(h.msg_id) + 1,
        at(typed.id),
        "the divider sits right before the person's message"
    );

    let got = prompts(&dir, "gemini");
    assert_eq!(got.len(), 1, "{got:?}");
    let first = &got[0];
    assert!(first.contains("<handoff>"), "{first}");
    assert!(
        first.contains("fix the failing alpha test"),
        "the earlier ask: {first}"
    );
    assert!(
        first.contains("All 42 tests pass now."),
        "the earlier answer: {first}"
    );
    assert!(first.contains("npm test"), "the earlier command: {first}");
    assert!(
        first.contains("<message>\nexplain bravo settings?\n</message>"),
        "the person's message, marked: {first}"
    );
    assert!(
        first.find("</handoff>").unwrap() < first.find("<message>").unwrap(),
        "context first, then the message: {first}"
    );
    let delivered = h
        .delivered
        .as_ref()
        .expect("the handed text is on the record");
    assert!(
        first.contains(&delivered.text),
        "the record holds what was sent"
    );
    assert_eq!(delivered.sent, vec![1]);

    // The key a command printed never crossed to the other vendor; the rest of that output did, with the mark.
    assert!(!first.contains(KEY), "{first}");
    assert!(
        first.contains("suite: 17 passed") && first.contains("finished in 3.1s"),
        "the output's other lines: {first}"
    );
    assert!(
        first.contains("[redacted]"),
        "the mark where the key was: {first}"
    );

    // The old agent's warm CLI closed when the new one opened: its own background work ends with it.
    let claude = spawns(&dir, "claude");
    assert_eq!(claude.len(), 1, "{claude:?}");
    let pid = claude[0]["pid"].as_i64().unwrap();
    wait_for("the old agent's CLI to close", || !alive(pid)).await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn back_to_claude_resumes_its_own_session_and_gets_only_the_turns_it_missed() {
    let dir = scratch("seq-handoff-back");
    let (_live, api, t) = claude_then_gemini(&dir).await;
    send(
        &api,
        &dir,
        t,
        "claude",
        Some("opus"),
        "review charlie changes",
    )
    .await
    .unwrap();

    let claude = spawns(&dir, "claude");
    assert_eq!(claude.len(), 2, "{claude:?}");
    let argv: Vec<String> = serde_json::from_value(claude[1]["argv"].clone()).unwrap();
    assert!(
        argv.iter().any(|a| a == "--resume"),
        "its own session resumes: {argv:?}"
    );

    let got = prompts(&dir, "claude");
    assert_eq!(got.len(), 2, "{got:?}");
    let back = &got[1];
    assert_eq!(back.matches("<handoff>").count(), 1, "once: {back}");
    assert!(
        back.contains("explain bravo settings?"),
        "the turn it missed: {back}"
    );
    assert!(
        !back.contains("fix the failing alpha test"),
        "not what its session already holds: {back}"
    );
    assert!(
        back.contains("<message>\nreview charlie changes\n</message>"),
        "{back}"
    );

    let handed = records(&api, t);
    assert_eq!(handed.len(), 2, "{handed:?}");
    assert_eq!(handed[1].to.agent, "claude");
    assert_eq!(handed[1].state, State::Delivered);
    assert_eq!(handed[1].delivered.as_ref().unwrap().sent, vec![2]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_same_agent_on_another_model_is_a_model_change_and_no_handoff() {
    let dir = scratch("seq-handoff-model");
    let (_live, api) = boot(&dir);
    let t = thread(&api, &dir);
    send(
        &api,
        &dir,
        t,
        "claude",
        Some("opus"),
        "fix the failing alpha test",
    )
    .await
    .unwrap();
    send(
        &api,
        &dir,
        t,
        "claude",
        Some("sonnet"),
        "explain bravo settings?",
    )
    .await
    .unwrap();

    assert!(records(&api, t).is_empty());
    let changes: Vec<Value> = rows(&api, t)
        .into_iter()
        .filter(|m| m.kind == sequence_core::context_handoff::MODEL_KIND)
        .map(|m| serde_json::from_str(&m.body).unwrap())
        .collect();
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!(changes[0]["from"]["model"], "opus");
    assert_eq!(changes[0]["to"]["model"], "sonnet");
    let got = prompts(&dir, "claude");
    assert!(got.iter().all(|p| !p.contains("<handoff>")), "{got:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_handoff_the_app_closed_on_is_settled_failed_and_the_next_send_delivers_once() {
    let dir = scratch("seq-handoff-restart");
    let t = {
        let (_live, api) = boot(&dir);
        let t = thread(&api, &dir);
        send(
            &api,
            &dir,
            t,
            "claude",
            Some("opus"),
            "fix the failing alpha test",
        )
        .await
        .unwrap();
        // The app closed after the record and the message were stored, before the new agent got anything.
        let s = api.store.lock().unwrap();
        let plan = Plan {
            from: vec![Side {
                agent: "claude".into(),
                model: "opus".into(),
                effort: None,
            }],
            to: Side {
                agent: "gemini".into(),
                ..Side::default()
            },
            since: 0,
        };
        s.record_context_handoff(t, &plan, "r-closed", None)
            .unwrap();
        s.add_message(t, "user", "text", "explain bravo settings?")
            .unwrap();
        t
    };
    let (_live, api) = boot(&dir);
    send(&api, &dir, t, "gemini", None, "explain delta settings?")
        .await
        .unwrap();

    let handed = records(&api, t);
    assert_eq!(handed.len(), 2, "{handed:?}");
    assert_eq!(handed[0].state, State::Failed);
    assert_eq!(
        handed[0].reason.as_deref(),
        Some("The app closed before the thread reached Gemini CLI.")
    );
    assert_eq!(handed[1].state, State::Delivered);
    let got = prompts(&dir, "gemini");
    assert_eq!(got.len(), 1, "delivered exactly once: {got:?}");
    assert_eq!(got[0].matches("<handoff>").count(), 1, "{}", got[0]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_window_too_small_for_the_frame_fails_the_send_and_keeps_the_message() {
    let dir = scratch("seq-handoff-small");
    let (_live, api) = boot(&dir);
    let t = thread(&api, &dir);
    send(
        &api,
        &dir,
        t,
        "claude",
        Some("opus"),
        "fix the failing alpha test",
    )
    .await
    .unwrap();
    // Antigravity names no window: the 128k assumed leaves no room beside a ~105k-token message.
    let long = "word ".repeat(84_000);
    let err = send(&api, &dir, t, "antigravity", None, &long)
        .await
        .unwrap_err();
    assert!(err.contains("Antigravity"), "one plain sentence: {err}");

    let handed = records(&api, t);
    assert_eq!(handed.len(), 1, "{handed:?}");
    assert_eq!(handed[0].state, State::Failed);
    assert_eq!(handed[0].reason.as_deref(), Some(err.as_str()));
    let kept = rows(&api, t)
        .into_iter()
        .rfind(|m| m.role == "user")
        .unwrap();
    assert_eq!(kept.body, long, "the message is stored whole");
    assert!(prompts(&dir, "antigravity").is_empty(), "nothing was sent");
    let _ = std::fs::remove_dir_all(&dir);
}

/// What `kind` exports on its next starts, until the test removes it.
fn env_for(dir: &Path, kind: &str, exports: &str) {
    std::fs::write(dir.join(format!("{kind}.env")), exports).unwrap();
}

fn ledger(api: &seq_shell::Api, t: i64) -> Value {
    let raw = api
        .store
        .lock()
        .unwrap()
        .kv(&format!("context_handoff.{t}"))
        .unwrap()
        .unwrap_or_default();
    serde_json::from_str(&raw).unwrap_or(Value::Null)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_error_on_the_other_agent_forgets_only_its_session_and_claude_resumes_its_own() {
    let dir = scratch("seq-handoff-error");
    let (_live, api) = boot(&dir);
    let t = thread(&api, &dir);
    // Claude's turn is held at its exit: the thread reads as ended before the turn parks its session.
    let held = Arc::new(Hold::default());
    start(
        &api,
        &dir,
        t,
        "claude",
        Some("opus"),
        "fix the failing alpha test",
        held.at(is_exit),
    )
    .await
    .unwrap();
    wait_for("Claude's exit", || held.reached()).await;
    ended(&api, t).await;
    // Gemini answers, then its API fails the turn. It is sent while Claude's turn is held, which lets go once Gemini
    // has started or a second has passed.
    env_for(&dir, "gemini", "export FAKE_ACP_ERROR=1\n");
    let (_, ()) = tokio::join!(
        send(&api, &dir, t, "gemini", None, "explain bravo settings?"),
        async {
            unless_seen_within_a_second(|| !spawns(&dir, "gemini").is_empty()).await;
            held.release();
        }
    );
    std::fs::remove_file(dir.join("gemini.env")).unwrap();
    send(
        &api,
        &dir,
        t,
        "claude",
        Some("opus"),
        "review charlie changes",
    )
    .await
    .unwrap();

    let claude = spawns(&dir, "claude");
    assert_eq!(claude.len(), 2, "{claude:?}");
    let argv: Vec<String> = serde_json::from_value(claude[1]["argv"].clone()).unwrap();
    assert!(
        argv.iter().any(|a| a == "--resume"),
        "Gemini's error did not take Claude's own session with it: {argv:?}"
    );
    let got = prompts(&dir, "claude");
    let back = got.last().unwrap();
    assert!(
        back.contains("explain bravo settings?"),
        "the turn it missed: {back}"
    );
    assert!(
        !back.contains("fix the failing alpha test"),
        "not what its session already holds: {back}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_turn_whose_agent_cannot_start_leaves_the_seats_mark_where_it_was() {
    let dir = scratch("seq-handoff-nostart");
    let t = {
        let (_live, api) = boot(&dir);
        let t = thread(&api, &dir);
        send(&api, &dir, t, "gemini", None, "fix the failing alpha test")
            .await
            .unwrap();
        t
    };
    // After a restart no warm CLI is kept, so the next turn starts one, and that one cannot start.
    let (_live, api) = boot(&dir);
    let before = ledger(&api, t);
    assert!(before["seen"].is_object(), "{before}");
    env_for(&dir, "gemini", "export FAKE_ACP_INIT_ERROR=1\n");
    let err = send(&api, &dir, t, "gemini", None, "explain bravo settings?").await;
    std::fs::remove_file(dir.join("gemini.env")).unwrap();
    assert!(err.is_err(), "{err:?}");
    assert_eq!(
        ledger(&api, t)["seen"],
        before["seen"],
        "the seat never got that message"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_handed_turn_that_fails_over_leaves_the_thread_with_the_agent_that_finished_it() {
    let dir = scratch("seq-handoff-failover");
    // Codex can take over: its CLI is detected and its added default home has a sign-in marker.
    std::fs::create_dir_all(dir.join("home/.codex")).unwrap();
    std::fs::write(dir.join("home/.codex/auth.json"), "{}").unwrap();
    std::fs::write(dir.join("home/.codex/.signed-in"), "").unwrap();
    let (_live, api) = boot(&dir);
    api.accounts_use_default("codex", "Work", "default")
        .unwrap();
    api.project_failover_set(true, Some(project(&dir))).unwrap();
    api.agent_failover_set("gemini".into(), vec!["codex".into()])
        .unwrap();
    let t = thread(&api, &dir);
    send(
        &api,
        &dir,
        t,
        "claude",
        Some("opus"),
        "fix the failing alpha test",
    )
    .await
    .unwrap();
    // Gemini takes the handed prompt, then its daily quota ends the turn there and Codex finishes it. The turn is held
    // at its exit: the thread reads as ended before the turn writes that Codex holds it now.
    env_for(&dir, "gemini", "export FAKE_ACP_LIMIT=1\n");
    let held = Arc::new(Hold::default());
    start(
        &api,
        &dir,
        t,
        "gemini",
        None,
        "explain bravo settings?",
        held.at(is_exit),
    )
    .await
    .unwrap();
    wait_for("the turn's exit", || held.reached()).await;
    ended(&api, t).await;
    std::fs::remove_file(dir.join("gemini.env")).unwrap();
    assert_eq!(prompts(&dir, "codex").len(), 1, "Codex finished the turn");
    let handed = records(&api, t);
    assert_eq!(handed.len(), 1, "{handed:?}");
    assert_eq!(
        handed[0].state,
        State::Delivered,
        "Gemini took the handed prompt"
    );

    // Sent while that turn is held, which lets go once the send has planned its handoff or a second has passed.
    let (sent, ()) = tokio::join!(
        send(
            &api,
            &dir,
            t,
            "claude",
            Some("opus"),
            "review charlie changes",
        ),
        async {
            unless_seen_within_a_second(|| records(&api, t).len() == 2).await;
            held.release();
        }
    );
    sent.unwrap();
    let handed = records(&api, t);
    assert_eq!(handed.len(), 2, "{handed:?}");
    assert_eq!(
        handed[1]
            .from
            .iter()
            .map(|s| s.agent.as_str())
            .collect::<Vec<_>>(),
        vec!["codex"],
        "the thread came back from the agent that finished the turn"
    );
    let got = prompts(&dir, "claude");
    let back = got.last().unwrap();
    assert!(back.contains("explain bravo settings?"), "{back}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_sends_at_once_each_settle_their_own_handoff() {
    let dir = scratch("seq-handoff-twice");
    let (_live, api) = boot(&dir);
    let t = thread(&api, &dir);
    send(
        &api,
        &dir,
        t,
        "claude",
        Some("opus"),
        "fix the failing alpha test",
    )
    .await
    .unwrap();
    let go = |text: &str| {
        api.run_agent(
            t,
            text.into(),
            "gemini".into(),
            Mode::Skip,
            None,
            None,
            Some(project(&dir)),
            None,
            None,
            None,
            Arc::new(|_| false),
        )
    };
    let (a, b) = tokio::join!(go("explain bravo settings?"), go("explain delta settings?"));
    assert_eq!(
        (&a, &b),
        (&Ok(()), &Ok(())),
        "both sends started their turns"
    );
    wait_for("both turns to end", || {
        let s = api.store.lock().unwrap();
        let settled = s
            .context_handoffs(t)
            .unwrap()
            .iter()
            .all(|r| r.state != State::Pending);
        settled
            && !s.thread(t).unwrap().is_some_and(|t| {
                ThreadStatus::parse(&t.status).is_some_and(ThreadStatus::is_working)
            })
    })
    .await;
    let handed = records(&api, t);
    assert_eq!(handed.len(), 2, "one handoff per send: {handed:?}");
    assert_ne!(handed[0].run, handed[1].run, "{handed:?}");
    for h in &handed {
        assert_eq!(
            h.state,
            State::Delivered,
            "each run's handoff reached Gemini, none ends as an orphan: {handed:?}"
        );
        assert_eq!(h.reason, None, "{handed:?}");
    }
    // Every handoff that says delivered holds text a prompt Gemini got carried, and no prompt got two.
    let got = prompts(&dir, "gemini");
    for h in handed.iter().filter(|h| h.state == State::Delivered) {
        let text = &h.delivered.as_ref().unwrap().text;
        assert!(
            got.iter().any(|p| p.contains(text.as_str())),
            "{handed:?}\n{got:?}"
        );
    }
    assert!(
        got.iter().all(|p| p.matches("<handoff>").count() <= 1),
        "{got:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A send waits for an ended turn of its thread to write what it reads, never for a turn beside it still streaming.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_send_does_not_wait_for_a_turn_still_streaming_beside_an_ended_one() {
    let dir = scratch("seq-handoff-beside");
    let (_live, api) = boot(&dir);
    let t = thread(&api, &dir);
    // The first turn stops at its first words until released: it streams on, its exit not stored.
    let streaming = Arc::new(Hold::default());
    start(
        &api,
        &dir,
        t,
        "claude",
        Some("opus"),
        "fix the failing alpha test",
        streaming.at(|ev| matches!(ev, AgentEvent::Text { .. })),
    )
    .await
    .unwrap();
    wait_for("the first turn to stream", || streaming.reached()).await;
    // A second turn beside it ends, so the thread reads as ended.
    send(
        &api,
        &dir,
        t,
        "claude",
        Some("opus"),
        "explain bravo settings?",
    )
    .await
    .unwrap();
    let third = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        start(
            &api,
            &dir,
            t,
            "claude",
            Some("opus"),
            "review charlie changes",
            Arc::new(|_| false),
        ),
    )
    .await;
    streaming.release();
    assert!(
        third.is_ok(),
        "the send waited for the turn still streaming"
    );
    third.unwrap().unwrap();
    wait_for("every turn to end", || {
        rows(&api, t).iter().filter(|m| m.kind == "exit").count() == 3
    })
    .await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_handoff_that_cannot_be_built_once_open_leaves_the_ledger_and_the_next_send_plans_it_again(
) {
    let dir = scratch("seq-handoff-rebuild");
    let (_live, api) = boot(&dir);
    let t = thread(&api, &dir);
    send(
        &api,
        &dir,
        t,
        "claude",
        Some("opus"),
        "fix the failing alpha test",
    )
    .await
    .unwrap();
    let before = ledger(&api, t);
    let first = rows(&api, t)
        .into_iter()
        .find(|m| m.role == "user")
        .unwrap()
        .id;
    // Gemini starts slowly; while it opens, the person's first message goes, so nothing is left to hand once it is open.
    env_for(&dir, "gemini", "sleep 1\n");
    let db = dir.join("data").join("sequence.db");
    let gone = async {
        wait_for("the planned handoff", || !records(&api, t).is_empty()).await;
        let c = rusqlite::Connection::open(&db).unwrap();
        c.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
        c.execute("DELETE FROM messages WHERE id=?1", [first])
            .unwrap();
    };
    let (sent, ()) = tokio::join!(
        send(&api, &dir, t, "gemini", None, "explain bravo settings?"),
        gone
    );
    std::fs::remove_file(dir.join("gemini.env")).unwrap();
    sent.unwrap();
    let handed = records(&api, t);
    assert_eq!(handed.len(), 1, "{handed:?}");
    assert_eq!(handed[0].state, State::Failed, "{handed:?}");
    assert_eq!(
        ledger(&api, t),
        before,
        "nothing was handed, so no seat moved"
    );

    send(&api, &dir, t, "gemini", None, "explain delta settings?")
        .await
        .unwrap();
    let handed = records(&api, t);
    assert_eq!(handed.len(), 2, "the next send plans it again: {handed:?}");
    assert_eq!(handed[1].state, State::Delivered, "{handed:?}");
    let got = prompts(&dir, "gemini");
    let last = got.last().unwrap();
    assert!(
        last.contains("<handoff>") && last.contains("explain bravo settings?"),
        "{last}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// What the composer says before a send is what the send then does, and asking writes nothing: no row, no ledger
/// change, no handoff settled.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_preview_says_what_the_next_send_does_and_writes_nothing() {
    use seq_shell::context_handoff::Preview;
    let dir = scratch("seq-handoff-preview");
    let (_live, api) = boot(&dir);
    let t = thread(&api, &dir);
    let side = |agent: &str, model: &str| Side {
        agent: agent.into(),
        model: model.into(),
        effort: None,
    };
    assert_eq!(
        api.handoff_preview(t, "gemini", None, None).unwrap(),
        Preview::Same,
        "an empty thread hands nothing over"
    );
    send(
        &api,
        &dir,
        t,
        "claude",
        Some("opus"),
        "fix the failing alpha test",
    )
    .await
    .unwrap();
    let (rows_before, ledger_before) = (rows(&api, t).len(), ledger(&api, t));
    // Contract change (one default-model order): a send to Gemini with no model runs Gemini's first listed model, the one
    // its label names, so the preview and the handoff it records name that model; they named none before.
    let gemini = sequence_core::providers::registry()
        .provider("gemini")
        .unwrap()
        .models[0]
        .id
        .clone();
    assert_eq!(
        api.handoff_preview(t, "claude", Some("opus"), None)
            .unwrap(),
        Preview::Same
    );
    assert_eq!(
        api.handoff_preview(t, "claude", Some("sonnet"), None)
            .unwrap(),
        Preview::ModelChange {
            from: side("claude", "opus"),
            to: side("claude", "sonnet"),
        }
    );
    assert_eq!(
        api.handoff_preview(t, "gemini", None, None).unwrap(),
        Preview::Handoff {
            from: vec![side("claude", "opus")],
            to: side("gemini", &gemini),
        }
    );
    assert_eq!(rows(&api, t).len(), rows_before, "asking wrote no row");
    assert_eq!(ledger(&api, t), ledger_before, "asking moved no seat");
    send(&api, &dir, t, "gemini", None, "explain bravo settings?")
        .await
        .unwrap();
    let handed = records(&api, t);
    assert_eq!(handed.len(), 1, "{handed:?}");
    assert_eq!(
        (handed[0].from.clone(), handed[0].to.clone()),
        (vec![side("claude", "opus")], side("gemini", &gemini))
    );
    assert_eq!(
        api.handoff_preview(t, "gemini", None, None).unwrap(),
        Preview::Same,
        "the seat that took it holds it now"
    );
}

/// A thread made from New, as the app makes one: a chat of the person and Claude on Opus, in the project.
fn new_thread(api: &seq_shell::Api, dir: &Path) -> i64 {
    use sequence_core::group::{AgentOrigin, ChatMember};
    let s = api.store.lock().unwrap();
    let t = s
        .create_thread_as("t", "claude", None, "chat", Some(&project(dir)))
        .unwrap();
    let chat = s.ensure_thread_chat(t).unwrap();
    s.add_chat_member(&chat, &ChatMember::person("me", "Ana Ruiz"))
        .unwrap();
    let by = AgentOrigin::AddedBy { by: "me".into() };
    s.add_chat_member(
        &chat,
        &ChatMember::agent("claude", "Claude Code", "claude", by),
    )
    .unwrap();
    s.set_member_model(&chat, "claude", &member_model("opus"))
        .unwrap();
    t
}

fn member_model(model: &str) -> sequence_core::groupchat::MemberModel {
    sequence_core::groupchat::MemberModel {
        model: model.into(),
        effort: None,
    }
}

/// The picker moves a thread from New to `agent` on `model`, as the app's model menu does: the chat's agent gives its
/// place to the new one, and the thread's own record follows.
fn move_to(api: &seq_shell::Api, t: i64, from: &str, agent: &str, model: &str) {
    use sequence_core::group::{AgentOrigin, ChatMember};
    {
        let s = api.store.lock().unwrap();
        let chat = sequence_core::groupchat::chat_id_of(t);
        s.remove_chat_member(&chat, from).unwrap();
        let by = AgentOrigin::AddedBy { by: "me".into() };
        s.add_chat_member(&chat, &ChatMember::agent(agent, agent, agent, by))
            .unwrap();
        s.set_member_model(&chat, agent, &member_model(model))
            .unwrap();
    }
    api.turn_switch_model(t, agent, model, None).unwrap();
}

/// One send in a thread from New, as the app sends it: the chat's one agent answers (a group turn), to the end.
async fn chat_send(
    api: &seq_shell::Api,
    dir: &Path,
    t: i64,
    agent: &str,
    text: &str,
) -> Result<(), String> {
    let folder = project(dir);
    api.group_chat_turn(
        sequence_core::groupchat::chat_id_of(t),
        t,
        "me".into(),
        text.into(),
        vec![agent.into()],
        Arc::new(|_, _| {}),
        move || Some(folder.clone()),
    )
    .await
    .map(|_| ())
}

/// A thread made from New is a chat of the person and one agent, and its turns are that chat's: moving its agent in the
/// picker hands the earlier turns over as a one-to-one turn does, with the divider before the message, and the preview
/// says so first.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_thread_from_new_hands_off_when_the_picker_moves_its_agent() {
    use seq_shell::context_handoff::Preview;
    let dir = scratch("seq-handoff-new");
    let (_live, api) = boot(&dir);
    let t = new_thread(&api, &dir);
    chat_send(&api, &dir, t, "claude", "fix the failing alpha test")
        .await
        .unwrap();
    move_to(&api, t, "claude", "antigravity", "gemini-3-pro");
    assert!(
        matches!(
            api.handoff_preview(t, "antigravity", Some("gemini-3-pro"), None)
                .unwrap(),
            Preview::Handoff { .. }
        ),
        "the box says the handoff before the send"
    );
    chat_send(&api, &dir, t, "antigravity", "explain bravo settings?")
        .await
        .unwrap();

    let handed = records(&api, t);
    assert_eq!(handed.len(), 1, "one handoff: {handed:?}");
    let h = &handed[0];
    assert_eq!(h.state, State::Delivered, "{h:?}");
    assert_eq!(
        (h.from[0].agent.as_str(), h.from[0].model.as_str()),
        ("claude", "opus")
    );
    assert_eq!(h.to.agent, "antigravity");
    let all = rows(&api, t);
    let at = |id: i64| all.iter().position(|m| m.id == id).unwrap();
    let typed = all
        .iter()
        .find(|m| m.role == "user" && m.body == "explain bravo settings?")
        .expect("the person's message is stored exactly as typed");
    assert_eq!(
        at(h.msg_id) + 1,
        at(typed.id),
        "the divider sits right before the person's message"
    );

    let got = prompts(&dir, "antigravity");
    assert_eq!(got.len(), 1, "{got:?}");
    let first = &got[0];
    let block = &first
        [first.find("<handoff>").expect("the handed turns")..first.find("</handoff>").unwrap()];
    assert!(
        block.contains("fix the failing alpha test"),
        "the earlier ask: {block}"
    );
    assert!(
        block.contains("All 42 tests pass now."),
        "the earlier answer: {block}"
    );
    assert!(block.contains("npm test"), "the earlier command: {block}");
    assert!(!first.contains(KEY), "{first}");
    assert!(first.contains(
        &h.delivered
            .as_ref()
            .expect("the handed text is on the record")
            .text
    ));
    assert_eq!(
        api.handoff_preview(t, "antigravity", Some("gemini-3-pro"), None)
            .unwrap(),
        Preview::Same,
        "the seat that took it holds it now"
    );

    // Back on Claude: it gets what it missed since its own turn.
    move_to(&api, t, "antigravity", "claude", "opus");
    chat_send(&api, &dir, t, "claude", "now fix the charlie test")
        .await
        .unwrap();
    let handed = records(&api, t);
    assert_eq!(handed.len(), 2, "{handed:?}");
    assert_eq!(
        (handed[1].state, handed[1].to.agent.as_str()),
        (State::Delivered, "claude")
    );
    // A chat's turns also run the memory pass on Claude, beside the turns and in any order, so the turn's prompt is
    // the one that carries handed text, not the last one.
    let handed_in: Vec<String> = prompts(&dir, "claude")
        .into_iter()
        .filter(|p| p.contains("<handoff>"))
        .collect();
    assert_eq!(handed_in.len(), 1, "{handed_in:?}");
    assert!(
        handed_in[0].contains("explain bravo settings?")
            && handed_in[0].contains("now fix the charlie test"),
        "{}",
        handed_in[0]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// In a thread from New too, a message that leaves no room for the frame fails the send in one sentence, is kept whole
/// under the divider that says why, and reaches no agent.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_thread_from_new_keeps_a_message_too_long_to_hand_off_and_sends_nothing() {
    let dir = scratch("seq-handoff-new-small");
    let (_live, api) = boot(&dir);
    let t = new_thread(&api, &dir);
    chat_send(&api, &dir, t, "claude", "fix the failing alpha test")
        .await
        .unwrap();
    // Antigravity's registry lists no models: the 128k assumed leaves no room beside a ~105k-token message.
    move_to(&api, t, "claude", "antigravity", "deep-2");
    let long = "word ".repeat(84_000);
    let err = chat_send(&api, &dir, t, "antigravity", &long)
        .await
        .unwrap_err();
    assert!(err.contains("Antigravity"), "one plain sentence: {err}");
    let handed = records(&api, t);
    assert_eq!(handed.len(), 1, "{handed:?}");
    assert_eq!(
        (handed[0].state, handed[0].reason.as_deref()),
        (State::Failed, Some(err.as_str()))
    );
    let all = rows(&api, t);
    let kept = all.iter().rfind(|m| m.role == "user").unwrap();
    assert_eq!(kept.body, long, "the message is stored whole");
    let at = |id: i64| all.iter().position(|m| m.id == id).unwrap();
    assert_eq!(at(handed[0].msg_id) + 1, at(kept.id), "under the divider");
    assert!(prompts(&dir, "antigravity").is_empty(), "nothing was sent");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A thread from New: the person stops a handed turn while its agent is still opening (the app's Stop aborts the turn's
/// task, so nothing after the open runs). The divider's record says the turn was stopped before it reached the agent,
/// never stays pending until a restart says the app closed on it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_thread_from_new_stopped_while_its_agent_opens_settles_its_handoff() {
    let dir = scratch("seq-handoff-new-stop");
    let (_live, api) = boot(&dir);
    let t = new_thread(&api, &dir);
    chat_send(&api, &dir, t, "claude", "fix the failing alpha test")
        .await
        .unwrap();
    move_to(&api, t, "claude", "antigravity", "gemini-3-pro");
    // Antigravity starts, says so, and never answers its start-up: the turn waits in the open until the test stops it.
    let opened = dir.join("antigravity-opened");
    env_for(
        &dir,
        "antigravity",
        &format!(
            "export FAKE_ACP_INIT_HANG=1\necho $$ > '{}'\n",
            opened.display()
        ),
    );
    let run = {
        let (api, dir) = (api.clone(), dir.clone());
        tokio::spawn(async move {
            chat_send(&api, &dir, t, "antigravity", "explain bravo settings?").await
        })
    };
    wait_for("Antigravity to be opening", || {
        std::fs::read_to_string(&opened).is_ok_and(|p| !p.trim().is_empty())
    })
    .await;
    let pending = records(&api, t);
    assert_eq!(
        pending.iter().map(|r| r.state).collect::<Vec<_>>(),
        vec![State::Pending],
        "control: the handoff is planned and not yet delivered"
    );
    run.abort();
    assert!(run.await.unwrap_err().is_cancelled());
    wait_for("the stopped handoff to settle", || {
        records(&api, t).iter().all(|r| r.state != State::Pending)
    })
    .await;
    let h = &records(&api, t)[0];
    assert_eq!(
        (h.state, h.reason.as_deref()),
        (
            State::Failed,
            Some("The turn was stopped before it reached Antigravity.")
        )
    );
    let pid = std::fs::read_to_string(&opened).unwrap();
    let mut kill = std::process::Command::new("kill");
    sequence_core::process::hide_console(&mut kill);
    let _ = kill.arg(pid.trim()).status();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The preview says what the send does by the send's own rule: an agent not installed on this computer takes no handoff
/// at the send, so the box says none before it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_preview_of_an_agent_not_on_this_computer_says_no_handoff() {
    use seq_shell::context_handoff::Preview;
    let dir = scratch("seq-handoff-missing");
    let (_live, api) = boot_without(&dir, &["codex"]);
    let t = thread(&api, &dir);
    send(
        &api,
        &dir,
        t,
        "claude",
        Some("opus"),
        "fix the failing alpha test",
    )
    .await
    .unwrap();
    assert!(
        matches!(
            api.handoff_preview(t, "antigravity", Some("gemini-3-pro"), None)
                .unwrap(),
            Preview::Handoff { .. }
        ),
        "control: an agent on this computer is handed the thread"
    );
    assert_eq!(
        api.handoff_preview(t, "codex", Some("gpt-6.1-sol"), None)
            .unwrap(),
        Preview::Same,
        "Codex is not on this computer: its send hands nothing over"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// How a chat's memory pass, which quotes the turn it read, opens its prompt.
const MEMORY_PASS: &str = "You keep a memory";

/// The part of a prompt between `<handoff>` and `</handoff>`.
fn handed_block(prompt: &str) -> &str {
    let open = prompt.find("<handoff>").expect("the handed turns");
    &prompt[open..prompt[open..].find("</handoff>").unwrap() + open]
}

/// Send again on a failed handoff: the person's message is stored once for the failed attempt and once for the new
/// send, and the `context_handoff_again` row names the failed run. The new send hands the turns before the message,
/// never the failed attempt's copy of it, and a later handoff lists the message once.
async fn send_again_lists_the_message_once(chat: bool) {
    let dir = scratch(if chat {
        "seq-handoff-again-chat"
    } else {
        "seq-handoff-again"
    });
    let (_live, api) = boot(&dir);
    let t = if chat {
        new_thread(&api, &dir)
    } else {
        thread(&api, &dir)
    };
    let ask = "explain bravo settings?";
    let go = |agent: &'static str, text: &'static str| {
        let (api, dir) = (api.clone(), dir.clone());
        async move {
            if chat {
                chat_send(&api, &dir, t, agent, text).await
            } else {
                send(&api, &dir, t, agent, None, text).await
            }
        }
    };
    if chat {
        go("claude", "fix the failing alpha test").await.unwrap();
        move_to(&api, t, "claude", "antigravity", "gemini-3-pro");
    } else {
        send(
            &api,
            &dir,
            t,
            "claude",
            Some("opus"),
            "fix the failing alpha test",
        )
        .await
        .unwrap();
    }
    let to = if chat { "antigravity" } else { "gemini" };
    env_for(&dir, to, "export FAKE_ACP_INIT_ERROR=1\n");
    let _ = go(to, ask).await;
    std::fs::remove_file(dir.join(format!("{to}.env"))).unwrap();
    let failed = records(&api, t);
    assert_eq!(
        failed.iter().map(|r| r.state).collect::<Vec<_>>(),
        [State::Failed],
        "control: the handoff failed: {failed:?}"
    );
    // Send again, as the app does it.
    api.store
        .lock()
        .unwrap()
        .context_handoff_again(t, &failed[0].run)
        .unwrap();
    go(to, ask).await.unwrap();
    let handed = records(&api, t);
    assert_eq!(handed[1].state, State::Delivered, "{handed:?}");
    let got: Vec<String> = prompts(&dir, to)
        .into_iter()
        .filter(|p| p.contains("<handoff>") && !p.starts_with(MEMORY_PASS))
        .collect();
    assert_eq!(got.len(), 1, "{got:?}");
    let block = handed_block(&got[0]);
    assert!(block.contains("fix the failing alpha test"), "{block}");
    assert!(
        !block.contains(ask),
        "the message is the new one, not a turn before it: {block}"
    );
    assert_eq!(got[0].matches(ask).count(), 1, "{}", got[0]);

    // Back on Claude: what it missed lists the message once, with its answer.
    if chat {
        move_to(&api, t, to, "claude", "opus");
        go("claude", "now fix the charlie test").await.unwrap();
    } else {
        send(
            &api,
            &dir,
            t,
            "claude",
            Some("opus"),
            "now fix the charlie test",
        )
        .await
        .unwrap();
    }
    let back: Vec<String> = prompts(&dir, "claude")
        .into_iter()
        .filter(|p| {
            p.contains("<handoff>")
                && p.contains("now fix the charlie test")
                && !p.starts_with(MEMORY_PASS)
        })
        .collect();
    assert_eq!(back.len(), 1, "{back:?}");
    let block = handed_block(&back[0]);
    assert_eq!(block.matches(ask).count(), 1, "{block}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn send_again_hands_the_failed_message_once() {
    send_again_lists_the_message_once(false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn send_again_in_a_thread_from_new_hands_the_failed_message_once() {
    send_again_lists_the_message_once(true).await;
}

/// Gemini reported `/review` in the project's folder (the menu lists it there from then on).
fn reported(api: &seq_shell::Api, dir: &Path) {
    let review = sequence_core::AgentCommand {
        name: "review".into(),
        description: "Review the branch".into(),
        hint: None,
    };
    api.store
        .lock()
        .unwrap()
        .agent_commands_note(None, "gemini", Some(&project(dir)), &[review])
        .unwrap();
}

/// A turn that is the agent's own command hands nothing: it goes as written, first in the new agent's fresh session,
/// and the earlier turns go to that agent with the next ordinary message.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_command_turn_hands_nothing_and_the_next_message_carries_the_handoff() {
    let dir = scratch("seq-handoff-command");
    let (_live, api) = boot(&dir);
    let t = thread(&api, &dir);
    send(
        &api,
        &dir,
        t,
        "claude",
        Some("opus"),
        "fix the failing alpha test",
    )
    .await
    .unwrap();
    reported(&api, &dir);
    send(&api, &dir, t, "gemini", None, "/review the branch")
        .await
        .unwrap();
    let got = prompts(&dir, "gemini");
    assert_eq!(got, ["/review the branch"], "as written, nothing in front");
    assert!(
        records(&api, t).iter().all(|h| h.state != State::Delivered),
        "nothing handed yet: {:?}",
        records(&api, t)
    );
    send(&api, &dir, t, "gemini", None, "explain bravo settings?")
        .await
        .unwrap();
    let got = prompts(&dir, "gemini");
    assert_eq!(got.len(), 2, "{got:?}");
    let next = &got[1];
    assert!(
        next.contains("<handoff>") && next.contains("fix the failing alpha test"),
        "the earlier turns ride on the next message: {next}"
    );
    assert!(
        next.contains("<sequence>"),
        "the notice it was owed: {next}"
    );
    let handed = records(&api, t);
    assert_eq!(
        handed
            .iter()
            .filter(|h| h.state == State::Delivered)
            .count(),
        1,
        "{handed:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Only the person's own message in a one-agent thread goes bare. Controls: a command the agent did not report, the same
/// command in a room (a role brief) and from a peer are wrapped as any message is; `//review` is not `/review`. Changed
/// contract (Dec 5, #256): an ACP agent refuses a friend's run, so the peer's command never reaches Gemini; on Claude,
/// which runs a friend's run, the peer's command is wrapped where the person's own goes bare.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_the_persons_own_command_goes_bare() {
    let dir = scratch("seq-command-who");
    let (_live, api) = boot(&dir);
    reported(&api, &dir);
    let gemini = |api: &seq_shell::Api| {
        api.store
            .lock()
            .unwrap()
            .create_thread_as("g", "gemini", None, "chat", Some(&project(&dir)))
            .unwrap()
    };
    let last = |dir: &Path| prompts(dir, "gemini").last().cloned().unwrap_or_default();
    let t = gemini(&api);
    for text in ["/unknown thing", "//review this"] {
        send(&api, &dir, t, "gemini", None, text).await.unwrap();
        let got = last(&dir);
        assert!(
            !got.starts_with('/') && got.contains(text),
            "{text}: wrapped: {got}"
        );
    }
    send(&api, &dir, t, "gemini", None, "/review now")
        .await
        .unwrap();
    assert_eq!(last(&dir), "/review now", "control: the person's own, bare");

    let room = gemini(&api);
    api.run_agent(
        room,
        "/review the room".into(),
        "gemini".into(),
        Mode::Skip,
        None,
        None,
        Some(project(&dir)),
        None,
        Some("coding".into()),
        None,
        Arc::new(|_| false),
    )
    .await
    .unwrap();
    wait_for("the room turn", || last(&dir).contains("/review the room")).await;
    assert!(
        !last(&dir).starts_with('/'),
        "a room: wrapped: {}",
        last(&dir)
    );

    let peer = gemini(&api);
    let refused = seq_shell::start_turn(
        &api,
        seq_shell::Turn {
            thread_id: peer,
            prompt: "/review the peer".into(),
            agent: "gemini".into(),
            mode: Mode::Ask,
            model: None,
            effort: None,
            project: Some(project(&dir)),
            unattended: false,
            role: None,
            peer: true,
            device: false,
            teammate: None,
            class: seq_usage::RunClass::ChatTurn,
        },
        Arc::new(|_| false),
        None,
    )
    .await
    .expect_err("an ACP agent refuses a friend's run");
    assert!(refused.contains("Pick Claude"), "{refused}");
    assert!(
        !prompts(&dir, "gemini")
            .iter()
            .any(|p| p.contains("/review the peer")),
        "a peer's command never reaches the agent"
    );

    // Claude runs a friend's run: the same reported command, the same kind of thread, only the sender differs.
    let review = sequence_core::AgentCommand {
        name: "review".into(),
        description: "Review the branch".into(),
        hint: None,
    };
    api.store
        .lock()
        .unwrap()
        .agent_commands_note(None, "claude", Some(&project(&dir)), &[review])
        .unwrap();
    let claude = |api: &seq_shell::Api| {
        api.store
            .lock()
            .unwrap()
            .create_thread_as("c", "claude", None, "chat", Some(&project(&dir)))
            .unwrap()
    };
    let last_claude = |dir: &Path| prompts(dir, "claude").last().cloned().unwrap_or_default();
    let own = claude(&api);
    send(&api, &dir, own, "claude", None, "/review mine")
        .await
        .unwrap();
    assert_eq!(
        last_claude(&dir),
        "/review mine",
        "control: the person's own, bare on Claude"
    );
    let friend = claude(&api);
    seq_shell::start_turn(
        &api,
        seq_shell::Turn {
            thread_id: friend,
            prompt: "/review the peer".into(),
            agent: "claude".into(),
            mode: Mode::Ask,
            model: None,
            effort: None,
            project: Some(project(&dir)),
            unattended: false,
            role: None,
            peer: true,
            device: false,
            teammate: None,
            class: seq_usage::RunClass::ChatTurn,
        },
        Arc::new(|_| false),
        None,
    )
    .await
    .unwrap();
    wait_for("the peer turn", || {
        last_claude(&dir).contains("/review the peer")
    })
    .await;
    assert!(
        !last_claude(&dir).starts_with('/'),
        "a peer: wrapped: {}",
        last_claude(&dir)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

async fn held_checkpoint(dir: &Path, api: &seq_shell::Api) -> (i64, i64) {
    hold_request(dir, api, "fix the failing alpha test").await
}

async fn hold_request(dir: &Path, api: &seq_shell::Api, ask: &str) -> (i64, i64) {
    std::fs::write(dir.join("claude.env"), "export FAKE_HOLD=1\n").unwrap();
    let t = thread(api, dir);
    api.run_agent(
        t,
        ask.into(),
        "claude".into(),
        Mode::Skip,
        Some("opus".into()),
        None,
        Some(project(dir)),
        None,
        None,
        None,
        Arc::new(|_| true),
    )
    .await
    .unwrap();
    wait_for("the completed command", || {
        rows(api, t)
            .iter()
            .any(|m| m.kind == "text" && m.role == "agent")
    })
    .await;
    let id = api.store.lock().unwrap().handoff_mark(t).unwrap();
    (t, id)
}

fn target() -> Side {
    let m = &sequence_core::providers::registry()
        .provider("codex")
        .unwrap()
        .models[0];
    Side {
        agent: "codex".into(),
        model: m.id.clone(),
        effort: m.recommended.clone(),
    }
}

fn connect_target(dir: &Path, api: &seq_shell::Api) {
    std::fs::create_dir_all(dir.join("home/.codex")).unwrap();
    std::fs::write(dir.join("home/.codex/auth.json"), "{}").unwrap();
    std::fs::write(dir.join("home/.codex/.signed-in"), "").unwrap();
    api.accounts_use_default("codex", "Work", "default")
        .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hotswap_stops_only_the_seen_run_and_hands_completed_work_to_codex() {
    let dir = scratch("seq-swap");
    let (_live, api) = boot(&dir);
    let (t, id) = held_checkpoint(&dir, &api).await;
    assert!(
        api.thread_hotswap(t, id, target()).await.is_err(),
        "signed out"
    );
    connect_target(&dir, &api);
    let mut bad = target();
    bad.model = "missing".into();
    assert!(api.thread_hotswap(t, id, bad).await.is_err());
    let mut bad = target();
    bad.effort = Some("missing".into());
    assert!(api.thread_hotswap(t, id, bad).await.is_err());
    api.store
        .lock()
        .unwrap()
        .set_kv(&format!("run_on:{t}"), "away")
        .unwrap();
    assert!(api.thread_hotswap(t, id, target()).await.is_err());
    api.store
        .lock()
        .unwrap()
        .set_kv(&format!("run_on:{t}"), "")
        .unwrap();
    assert_eq!(
        api.store.lock().unwrap().thread(t).unwrap().unwrap().status,
        "running"
    );
    api.thread_hotswap(t, id, target()).await.unwrap();
    wait_for("the continuation", || !prompts(&dir, "codex").is_empty()).await;
    let sent = prompts(&dir, "codex");
    assert_eq!(sent.len(), 1);
    assert!(sent[0].contains("fix the failing alpha test") && sent[0].contains("suite: 17 passed"));
    assert!(!sent[0].contains(KEY));
    assert!(sent[0].contains("Do not repeat"));
    assert!(api.thread_hotswap(t, id, target()).await.is_err());
    wait_for("the new turn to finish", || {
        api.store.lock().unwrap().thread(t).unwrap().unwrap().status == "done"
    })
    .await;
    assert_eq!(records(&api, t)[0].state, State::Delivered);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hotswap_resumes_a_stopped_checkpoint_after_restart() {
    let dir = scratch("seq-restart-swap");
    let (t, id) = {
        let (_live, api) = boot(&dir);
        let (t, id) = held_checkpoint(&dir, &api).await;
        api.v2_stop_thread(t.to_string()).unwrap();
        wait_for("stop", || {
            api.store.lock().unwrap().thread(t).unwrap().unwrap().status == "stopped"
        })
        .await;
        (t, id)
    };
    let (_live, api) = boot(&dir);
    connect_target(&dir, &api);
    api.thread_hotswap(t, id, target()).await.unwrap();
    wait_for("the resumed turn to finish", || {
        api.store.lock().unwrap().thread(t).unwrap().unwrap().status == "done"
    })
    .await;
    assert!(prompts(&dir, "codex")[0].contains("suite: 17 passed"));
    assert_eq!(prompts(&dir, "claude").len(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hotswap_recovers_the_interrupted_request_on_the_same_provider() {
    let dir = scratch("seq-interrupted");
    let (_live, api) = boot(&dir);
    let t = thread(&api, &dir);
    let model = &sequence_core::providers::registry()
        .provider("claude")
        .unwrap()
        .models[0];
    let side = Side {
        agent: "claude".into(),
        model: model.id.clone(),
        effort: model.recommended.clone(),
    };
    let prompt = {
        let s = api.store.lock().unwrap();
        let ask = s
            .add_run_message("lost", t, "user", "text", "finish the layout")
            .unwrap();
        s.mark_own_prompt(t, ask).unwrap();
        s.begin_checkpoint(t, "lost", ask, &side, &project(&dir), &project(&dir))
            .unwrap();
        s.set_status(t, "running").unwrap();
        s.record_run_event_id(
            "lost",
            t,
            "claude",
            "d1",
            &sequence_core::AgentEvent::Text {
                delta: "navigation is complete".into(),
                phase: None,
            },
        )
        .unwrap();
        s.settle_orphans("interrupted").unwrap();
        ask
    };
    std::fs::write(dir.join("home/.claude/.signed-in"), "").unwrap();
    api.accounts_use_default("claude", "Work", "default")
        .unwrap();
    api.thread_hotswap(t, prompt, side).await.unwrap();
    wait_for("resumed reply", || {
        api.store.lock().unwrap().thread(t).unwrap().unwrap().status == "done"
    })
    .await;
    let sent = prompts(&dir, "claude");
    assert_eq!(sent.len(), 1);
    assert!(sent[0].contains("finish the layout") && sent[0].contains("navigation is complete"));
    assert!(api.continuation_pick(t).unwrap().is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hotswap_refuses_unanswered_approval() {
    let dir = scratch("swap-held");
    let (_live, api) = boot(&dir);
    let (t, id) = held_checkpoint(&dir, &api).await;
    connect_target(&dir, &api);
    {
        let s = api.store.lock().unwrap();
        let c = s.run_checkpoint(t).unwrap().unwrap();
        s.put_held(
            "wait",
            &c.run,
            Some(t),
            "agent",
            "edit",
            "Review",
            &Value::Null,
            i64::MAX,
        )
        .unwrap();
    }
    assert!(api.thread_hotswap(t, id, target()).await.is_err());
    assert_eq!(
        api.store.lock().unwrap().thread(t).unwrap().unwrap().status,
        "running"
    );
    api.v2_stop_thread(t.to_string()).unwrap();
    wait_for("stop", || {
        api.store.lock().unwrap().thread(t).unwrap().unwrap().status == "stopped"
    })
    .await;
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hotswap_refuses_an_open_question() {
    let dir = scratch("swap-question");
    let (_live, api) = boot(&dir);
    let (t, id) = held_checkpoint(&dir, &api).await;
    connect_target(&dir, &api);
    let card = serde_json::json!({"card":"question","title":"Where?","options":["Here","There"]});
    api.store
        .lock()
        .unwrap()
        .add_message(t, "agent", "card", &card.to_string())
        .unwrap();
    assert!(api
        .thread_hotswap(t, id, target())
        .await
        .unwrap_err()
        .contains("question"));
    api.v2_stop_thread(t.to_string()).unwrap();
    wait_for("stop", || {
        api.store.lock().unwrap().thread(t).unwrap().unwrap().status == "stopped"
    })
    .await;
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hotswap_refuses_to_drop_plan_mode() {
    let dir = scratch("swap-plan");
    let (_live, api) = boot(&dir);
    let (t, id) = held_checkpoint(&dir, &api).await;
    connect_target(&dir, &api);
    api.store
        .lock()
        .unwrap()
        .set_thread_permission_mode(t, "claude", "plan")
        .unwrap();
    assert!(api.thread_hotswap(t, id, target()).await.is_err());
    assert_eq!(
        api.store.lock().unwrap().thread(t).unwrap().unwrap().status,
        "running"
    );
    api.v2_stop_thread(t.to_string()).unwrap();
    wait_for("stop", || {
        api.store.lock().unwrap().thread(t).unwrap().unwrap().status == "stopped"
    })
    .await;
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hotswap_oversized_plan_leaves_the_run_alive() {
    let dir = scratch("swap-large");
    let (_live, api) = boot(&dir);
    let (t, id) = held_checkpoint(&dir, &api).await;
    connect_target(&dir, &api);
    {
        let s = api.store.lock().unwrap();
        let c = s.run_checkpoint(t).unwrap().unwrap();
        let plan = serde_json::json!({"type":"plan","items":[{"text":"large ".repeat(40000),"status":"pending"}]});
        s.add_run_message(&c.run, t, "agent", "plan", &plan.to_string())
            .unwrap();
    }
    assert!(api.thread_hotswap(t, id, target()).await.is_err());
    assert_eq!(
        api.store.lock().unwrap().thread(t).unwrap().unwrap().status,
        "running"
    );
    api.v2_stop_thread(t.to_string()).unwrap();
    wait_for("stop", || {
        api.store.lock().unwrap().thread(t).unwrap().unwrap().status == "stopped"
    })
    .await;
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hotswap_checkpoint_rolls_back_a_failed_start() {
    let dir = scratch("swap-rollback");
    let (_live, api) = boot(&dir);
    let (t, id) = held_checkpoint(&dir, &api).await;
    connect_target(&dir, &api);
    api.v2_stop_thread(t.to_string()).unwrap();
    wait_for("stop", || {
        api.store.lock().unwrap().thread(t).unwrap().unwrap().status == "stopped"
    })
    .await;
    let before = api.store.lock().unwrap().turn_retry(t).unwrap();
    let db = rusqlite::Connection::open(dir.join("data/sequence.db")).unwrap();
    db.execute_batch("CREATE TRIGGER reject_start BEFORE UPDATE OF status ON threads WHEN NEW.status='running' BEGIN SELECT RAISE(ABORT,'no start'); END;").unwrap();
    assert!(api.thread_hotswap(t, id, target()).await.is_err());
    let s = api.store.lock().unwrap();
    assert_eq!(s.handoff_mark(t).unwrap(), id);
    assert_eq!(s.run_checkpoint(t).unwrap().unwrap().prompt, id);
    assert_eq!(
        s.turn_retry(t).unwrap(),
        before,
        "rollback keeps the retry identity"
    );
    assert_eq!(
        s.turn_retry(t).unwrap().prompt,
        "fix the failing alpha test"
    );
}

async fn draining_swap(
    dir: &Path,
    api: &Arc<seq_shell::Api>,
) -> (i64, String, tokio::task::JoinHandle<Result<(), String>>) {
    connect_target(dir, api);
    let t = thread(api, dir);
    let run = api.runs.run_id(t, "claude");
    let id = {
        let s = api.store.lock().unwrap();
        let id = s
            .add_run_message(&run, t, "user", "text", "finish")
            .unwrap();
        s.mark_own_prompt(t, id).unwrap();
        s.begin_checkpoint(
            t,
            &run,
            id,
            &Side {
                agent: "claude".into(),
                ..Default::default()
            },
            &project(dir),
            &project(dir),
        )
        .unwrap();
        s.set_status(t, "running").unwrap();
        id
    };
    let (tx, rx) = tokio::sync::oneshot::channel();
    api.runs.register(&run, t, tx);
    let app = api.clone();
    let swap = tokio::spawn(async move { app.thread_hotswap(t, id, target()).await });
    tokio::time::timeout(std::time::Duration::from_secs(10), rx)
        .await
        .unwrap()
        .unwrap();
    api.store.lock().unwrap().set_status(t, "stopped").unwrap();
    (t, run, swap)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hotswap_stop_during_drain_cancels_the_replacement() {
    let dir = scratch("swap-stop");
    let (_live, api) = boot(&dir);
    let (t, run, swap) = draining_swap(&dir, &api).await;
    // Codex uses app-server for the required account/read probe before the drain.
    let probes = spawns(&dir, "codex");
    let before = api.store.lock().unwrap().turn_retry(t).unwrap();
    assert_eq!(probes.len(), 1);
    assert_eq!(probes[0]["argv"], serde_json::json!(["app-server"]));
    api.v2_stop_thread(t.to_string()).unwrap();
    api.runs.finish(&run);
    assert_eq!(swap.await.unwrap().unwrap_err(), "Continuation stopped.");
    assert_eq!(spawns(&dir, "codex"), probes, "no replacement process");
    assert_eq!(
        api.store.lock().unwrap().turn_retry(t).unwrap(),
        before,
        "Stop keeps the retry identity"
    );
    assert!(prompts(&dir, "codex").is_empty());
    assert_eq!(
        api.store.lock().unwrap().thread(t).unwrap().unwrap().status,
        "stopped"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hotswap_excludes_send_during_drain() {
    let dir = scratch("swap-send");
    let (_live, api) = boot(&dir);
    let (t, run, swap) = draining_swap(&dir, &api).await;
    let req = serde_json::from_value(
        serde_json::json!({"thread_id":t.to_string(),"model":"","effort":"","text":"second"}),
    )
    .unwrap();
    let result = api.v2_send_prompt(req);
    api.runs.finish(&run);
    assert!(result.is_err());
    swap.await.unwrap().unwrap();
    wait_for("only one turn", || {
        api.store.lock().unwrap().thread(t).unwrap().unwrap().status == "done"
    })
    .await;
    assert_eq!(prompts(&dir, "codex").len(), 1);
    assert!(prompts(&dir, "claude").is_empty());
}

#[test]
fn checkpoint_keeps_redacted_tool_and_computer_completions() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("test", "claude", None).unwrap();
    s.add_message(t, "user", "text", "finish").unwrap();
    for kind in ["tool", "computer"] {
        let body = serde_json::json!({"type":"step","kind":kind,"label":format!("finished-{kind} {KEY}"),"status":"done","detail":"private-input"});
        s.add_message(t, "agent", "step", &body.to_string())
            .unwrap();
    }
    let turns = s.handoff_turns(t, 0, i64::MAX).unwrap();
    let built = sequence_core::context_handoff::build_checkpoint(&turns, &[], 24000).unwrap();
    assert!(built.text.contains("finished-tool") && built.text.contains("finished-computer"));
    assert!(!built.text.contains(KEY) && !built.text.contains("private-input"));
}

#[test]
fn checkpoint_preserves_repeated_idless_tool_calls_before_a_new_attempt() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("test", "claude", None).unwrap();
    s.add_message(t, "user", "text", "finish").unwrap();
    for status in ["running", "done", "running", "done", "running"] {
        let body = serde_json::json!({"type":"step","kind":"tool","label":"create ticket","target":"board","status":status});
        s.add_message(t, "agent", "step", &body.to_string())
            .unwrap();
    }
    let turns = s.handoff_turns(t, 0, i64::MAX).unwrap();
    let built = sequence_core::context_handoff::build_checkpoint(&turns, &[], 24000).unwrap();
    assert_eq!(built.text.matches("create ticket").count(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hotswap_reservation_prevents_a_timed_retry_from_claiming_the_prompt() {
    let dir = scratch("swap-timer");
    let (_live, api) = boot(&dir);
    let t = thread(&api, &dir);
    {
        let s = api.store.lock().unwrap();
        let id = s.add_message(t, "user", "text", "resume work").unwrap();
        s.mark_own_prompt(t, id).unwrap();
        s.set_status(t, "running").unwrap();
        s.set_status(t, "failed").unwrap();
        s.turn_resume_at(t, Some(100)).unwrap();
    }
    let pending = api.runs.reserve_start(t).unwrap();
    assert_eq!(api.resume_due(100).await.unwrap(), 0);
    assert_eq!(api.turn_next_get(t).unwrap().resume_at, Some(100));
    assert!(prompts(&dir, "claude").is_empty());
    drop(pending);
    assert_eq!(api.resume_due(100).await.unwrap(), 1);
    assert_eq!(api.resume_due(100).await.unwrap(), 0);
    wait_for("retry finished", || {
        api.store.lock().unwrap().thread(t).unwrap().unwrap().status == "done"
    })
    .await;
    assert_eq!(prompts(&dir, "claude").len(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hotswap_connector_failure_cannot_move_a_read_only_turn() {
    pinned_connector(true).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hotswap_missing_connector_cannot_move_a_read_only_turn() {
    pinned_connector(false).await;
}

async fn pinned_connector(connected: bool) {
    let dir = scratch("swap-connector");
    let (_live, api) = boot(&dir);
    let (t, id) = hold_request(&dir, &api, "read my Gmail for the invoice, gmail fails").await;
    connect_target(&dir, &api);
    // Shot mode reads only the last instruction, hiding the failed tool call in the handoff.
    std::fs::write(dir.join("codex.env"), "unset FAKE_SHOT\n").unwrap();
    if connected {
        std::fs::write(
            dir.join("home/.codex/config.toml"),
            "[mcp_servers.gmail]\nurl = \"https://gmailmcp.googleapis.com/mcp/v1\"\n",
        )
        .unwrap();
    }
    std::fs::write(
        dir.join("claude.env"),
        "export FAKE_MCP_LIST='claude.ai Gmail: https://gmailmcp.googleapis.com/mcp/v1 - ✔ Connected'\n",
    )
    .unwrap();
    api.store
        .lock()
        .unwrap()
        .set_thread_permission_mode(t, "codex", "read-only")
        .unwrap();
    let before = prompts(&dir, "claude");
    api.thread_hotswap(t, id, target()).await.unwrap();
    wait_for("connector outcome", || {
        rows(&api, t).iter().any(|m| m.kind == "error") || prompts(&dir, "claude") != before
    })
    .await;
    assert_eq!(prompts(&dir, "claude"), before, "no connector takeover");
    assert_eq!(prompts(&dir, "codex").len(), 1);
    let messages = rows(&api, t);
    assert!(
        messages
            .iter()
            .any(|m| m.kind == "error" && m.body.contains("Gmail failed through Codex.")),
        "{messages:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hotswap_read_only_target_at_99_percent_cannot_fail_over() {
    let dir = scratch("swap-preempt");
    let (live, api) = boot(&dir);
    let (t, id) = held_checkpoint(&dir, &api).await;
    connect_target(&dir, &api);
    std::fs::write(dir.join("home/.claude/.signed-in"), "").unwrap();
    api.accounts_use_default("claude", "Main", "default")
        .unwrap();
    std::fs::remove_file(dir.join("claude.env")).unwrap();
    api.project_failover_set(true, Some(project(&dir))).unwrap();
    api.agent_failover_set("codex".into(), vec!["claude".into()])
        .unwrap();
    api.store
        .lock()
        .unwrap()
        .set_thread_permission_mode(t, "codex", "read-only")
        .unwrap();
    let now = seq_accounts::now_ms();
    let usage =
        seq_usage::Usage::open(dir.join("data/usage.db"), jiff::tz::TimeZone::system()).unwrap();
    for (provider, used_pct) in [("codex", 99.0), ("claude", 10.0)] {
        usage
            .insert_limit(&seq_usage::LimitSnapshot {
                provider: provider.into(),
                account_id: live.try_account_for(t, provider).unwrap().account_id,
                window: seq_usage::WindowKind::FiveHour,
                used_pct,
                resets_at: Some(now + seq_usage::BLOCK),
                source: seq_usage::Source::Server,
                observed_at: now,
                freshness: seq_usage::Freshness::Live,
                via: None,
                note: None,
                scope: None,
            })
            .unwrap();
    }
    let before = prompts(&dir, "claude");
    api.thread_hotswap(t, id, target()).await.unwrap();
    wait_for("continuation finished", || {
        api.store.lock().unwrap().thread(t).unwrap().unwrap().status == "done"
    })
    .await;
    assert_eq!(
        prompts(&dir, "codex").len(),
        1,
        "only the authorized provider receives the continuation"
    );
    assert_eq!(prompts(&dir, "claude"), before);
    let _ = std::fs::remove_dir_all(dir);
}
