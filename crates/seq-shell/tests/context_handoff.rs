//! Changing the agent mid-thread hands the conversation to the new one (docs/CORE-API.md "Context handoff"), end to end
//! through the public `Api`: fake-claude, and fake-acp as Gemini and as Antigravity, in shot mode (they answer like an
//! agent instead of echoing), each logging every prompt it gets. Fake binaries only; no network, no real account.
#![cfg(unix)]
use seq_shell::live::Live;
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::context_handoff::{Plan, Side, State};
use sequence_core::detect::DetectedCli;
use sequence_core::store::Message;
use sequence_core::threadstatus::ThreadStatus;
use sequence_core::Store;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const KEY: &str = "sk-ant-api03-Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7Q7";

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // Claude's home exists before its first run, as it does once the CLI is set up: a session's fingerprint names it.
    std::fs::create_dir_all(dir.join("home").join(".claude")).unwrap();
    std::fs::create_dir_all(dir.join("project")).unwrap();
    dir
}

/// A launcher for fake `script` as `kind`: shot mode, its prompts in `<kind>-prompts.jsonl` and its spawns in
/// `<kind>-spawns.jsonl`. Claude keeps its transcripts in the account's default home, where a resume looks for them.
fn fake(dir: &Path, kind: &str, script: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let bin = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(script);
    let path = dir.join(format!("fake-{kind}"));
    std::fs::write(
        &path,
        format!(
            "#!/bin/sh\nexport FAKE_SHOT=1\nexport FAKE_RUN_OUTPUT='ANTHROPIC_API_KEY={KEY}'\nexport CLAUDE_CONFIG_DIR='{}'\nexport FAKE_PROMPT_LOG='{}'\nexport FAKE_SPAWN_LOG='{}'\nexec python3 '{}' \"$@\"\n",
            dir.join("home").join(".claude").display(),
            dir.join(format!("{kind}-prompts.jsonl")).display(),
            dir.join(format!("{kind}-spawns.jsonl")).display(),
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
fn boot(dir: &Path) -> (Arc<Live>, Arc<seq_shell::Api>) {
    let (hub, _questions) = ApprovalHub::new(Mode::Skip);
    let detected = clis(dir);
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

fn project(dir: &Path) -> String {
    std::fs::canonicalize(dir.join("project"))
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

fn thread(api: &seq_shell::Api, dir: &Path) -> i64 {
    api.store
        .lock()
        .unwrap()
        .create_thread_as("t", "claude", None, "chat", Some(&project(dir)))
        .unwrap()
}

async fn wait_for(what: &str, mut want: impl FnMut() -> bool) {
    for _ in 0..600 {
        if want() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("timed out waiting for {what}");
}

/// One send from the composer with `agent` and `model` picked, then its turn to the end.
async fn send(
    api: &seq_shell::Api,
    dir: &Path,
    t: i64,
    agent: &str,
    model: Option<&str>,
    text: &str,
) -> Result<(), String> {
    let sent = api
        .run_agent(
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
            Arc::new(|_| false),
        )
        .await;
    wait_for("the turn to end", || {
        !api.store
            .lock()
            .unwrap()
            .thread(t)
            .unwrap()
            .is_some_and(|t| ThreadStatus::parse(&t.status).is_some_and(ThreadStatus::is_working))
    })
    .await;
    sent
}

fn prompts(dir: &Path, kind: &str) -> Vec<String> {
    std::fs::read_to_string(dir.join(format!("{kind}-prompts.jsonl")))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .map(|v| v["text"].as_str().unwrap_or_default().to_string())
        .collect()
}

fn spawns(dir: &Path, kind: &str) -> Vec<Value> {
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

    // The key a command printed never crossed to the other vendor.
    assert!(!first.contains(KEY), "{first}");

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
        s.record_context_handoff(t, &plan, None).unwrap();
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
