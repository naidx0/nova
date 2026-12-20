//! The Pilot journey a person takes in one chat, through the public `Api`: a lead turn
//! delegates a sub-task and gets its result back, the chat's Stop ends the lead and its
//! running child together, and a provider's usage limit hands the same turn to the next
//! agent in the failover order.
//!
//! Every turn runs on the fake CLIs (fake-claude leads, fake-codex answers). `delegate` and
//! `await` reach a real `seq_mcp::HarnessServer` on `AppHarness`: the test's `seqd` shim
//! stands in for `seqd mcp --socket` — it tells the app's socket which run it was started
//! for, then pipes the CLI's stdio through. Fake binaries only; no network, no real account.
#![cfg(unix)]
use seq_mcp::HarnessServer;
use seq_shell::live::{AppHarness, Live};
use seq_shell::{Api, Emit};
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::detect::DetectedCli;
use sequence_core::store::Message;
use sequence_core::sync::Mutex;
use sequence_core::threadstatus::ThreadStatus;
use sequence_core::Store;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

fn bin(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(name)
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A launcher for fake `name` with `env` exported (same shape as the other shell tests').
fn fake(dir: &Path, name: &str, env: &[(&str, String)]) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    let mut body = String::from("#!/bin/sh\n");
    for (k, v) in env {
        // Single-quoted for sh, a quote in the value closed and reopened ("You've hit your weekly limit").
        body.push_str(&format!("export {k}='{}'\n", v.replace('\'', "'\\''")));
    }
    body.push_str(&format!("exec python3 '{}' \"$@\"\n", bin(name).display()));
    std::fs::write(&path, body).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// `seqd mcp --socket` for tests: the fake CLIs spawn it as their `seq` MCP server from
/// `--mcp-config`. It names the run it was started for (`--run`/`--depth`, the caller
/// `seqd mcp` reports), then pipes the CLI's stdio to the app's harness socket.
fn seqd(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join("seqd");
    std::fs::write(
        &path,
        r#"#!/usr/bin/env python3
import json, os, socket, sys, threading
a = sys.argv[1:]
s = socket.socket(socket.AF_UNIX)
s.connect(a[a.index("--socket") + 1])
caller = {"run_id": a[a.index("--run") + 1], "depth": int(a[a.index("--depth") + 1])}
s.sendall((json.dumps(caller) + "\n").encode())
def feed():
    try:
        while True:
            b = os.read(0, 65536)
            if not b:
                break
            s.sendall(b)
    except OSError:
        pass
    try:
        s.shutdown(socket.SHUT_WR)
    except OSError:
        pass
threading.Thread(target=feed, daemon=True).start()
try:
    while True:
        b = s.recv(65536)
        if not b:
            break
        sys.stdout.buffer.write(b)
        sys.stdout.buffer.flush()
except OSError:
    pass
"#,
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// The app side of the harness socket, as `seq_mcp::serve_socket` is in the app: one server
/// per connection. The shim's first line names the run it stands in for; plain MCP follows.
fn serve_seq(live: &Arc<Live>, socket: PathBuf) {
    let listener = sequence_core::ipc::bind(&socket).expect("harness socket binds");
    let live = live.clone();
    tokio::spawn(async move {
        while let Ok(conn) = listener.accept().await {
            let live = live.clone();
            tokio::spawn(async move {
                let Ok((r, w)) = conn.authenticate().await else {
                    return;
                };
                use rmcp::ServiceExt;
                let mut br = tokio::io::BufReader::new(r);
                let Some(line) =
                    sequence_core::ipc::bounded_line(&mut br, sequence_core::ipc::REQUEST_LINE_MAX)
                        .await
                else {
                    return;
                };
                let v: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
                let caller = seq_mcp::Caller {
                    run_id: v["run_id"].as_str().unwrap_or_default().to_string(),
                    depth: v["depth"].as_u64().unwrap_or_default() as u32,
                };
                let h: Arc<dyn seq_mcp::Harness> = Arc::new(AppHarness(live));
                let server = HarnessServer::new(h, caller, seq_mcp::DEFAULT_MAX_DEPTH);
                if let Ok(running) = server.serve((br, w)).await {
                    let _ = running.waiting().await;
                }
            });
        }
    });
}

fn detected(dir: &Path, claude_env: &[(&str, String)]) -> Vec<DetectedCli> {
    vec![
        DetectedCli {
            kind: "claude".into(),
            name: "claude".into(),
            path: fake(dir, "fake-claude", claude_env),
        },
        DetectedCli {
            kind: "codex".into(),
            name: "codex".into(),
            path: fake(dir, "fake-codex", &[]),
        },
    ]
}

fn connect(dir: &Path, provider: &str) {
    let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
    let account = accounts.add(provider, "Test", None, false).unwrap();
    accounts.set_signed_in(&account.id).unwrap();
}

fn boot(
    dir: &Path,
    detected: Vec<DetectedCli>,
    events: Arc<dyn seq_shell::Events>,
) -> (Arc<Live>, Arc<Api>) {
    let (hub, _questions) = ApprovalHub::new(Mode::Skip);
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let runs = Arc::new(sequence_core::runs::RunRegistry::default());
    let socket = dir.join("harness.sock");
    let live = Live::new_in(
        store.clone(),
        hub,
        runs.clone(),
        socket.clone(),
        seqd(dir),
        events.clone(),
        dir.join("data"),
        dir.join("home"),
        Box::new(move || detected.clone()),
    );
    serve_seq(&live, socket.clone());
    let api = Arc::new(Api {
        store,
        trace_db_path: None,
        hub: live.hub.clone(),
        socket,
        runs,
        events,
        live: Default::default(),
    });
    api.live.set(live.clone()).ok();
    live.api.set(Arc::downgrade(&api)).ok();
    (live, api)
}

/// `boot` plus the signed-in accounts a delegation-capable app has (no credential is written).
fn boot_connected(
    dir: &Path,
    detected: Vec<DetectedCli>,
    events: Arc<dyn seq_shell::Events>,
) -> (Arc<Live>, Arc<Api>) {
    for provider in ["claude", "codex"] {
        connect(dir, provider);
    }
    boot(dir, detected, events)
}

/// A chat lead in `project` (the canonical path, as the app stores it).
fn lead(api: &Api, project: &Path) -> i64 {
    api.store
        .lock()
        .unwrap()
        .create_thread_as(
            "lead",
            "claude",
            None,
            "chat",
            Some(&project.to_string_lossy()),
        )
        .unwrap()
}

/// `dir` as the turn resolves it: settings are keyed by the canonical project folder.
fn canonical(dir: &Path) -> PathBuf {
    std::fs::canonicalize(dir).unwrap()
}

/// Nobody reads this turn's events; they are stored either way.
fn quiet() -> Emit {
    Arc::new(|_| false)
}

fn messages(api: &Api, thread: i64) -> Vec<Message> {
    api.store
        .lock()
        .unwrap()
        .messages(thread, 0, 10_000)
        .unwrap()
}

/// What run `run` said: the deltas of the text events the store tied to that run, joined in order. A row another task
/// writes while the run streams (a card from the harness) splits the run's text into rows without adding to it. Another
/// run's words, the person's, a row no run wrote, and a row that is no text event never make up a phrase.
fn run_text(msgs: &[Message], run: &str) -> String {
    msgs.iter()
        .filter(|m| m.role == "agent" && m.kind == "text" && m.run_id.as_deref() == Some(run))
        .filter_map(|m| serde_json::from_str::<serde_json::Value>(&m.body).ok())
        .filter(|v| v["type"] == "text")
        .filter_map(|v| v["delta"].as_str().map(String::from))
        .collect()
}

/// Whether run `run` said `said` ([`run_text`]).
pub(crate) fn turn_said(msgs: &[Message], run: &str, said: &str) -> bool {
    run_text(msgs, run).contains(said)
}

/// The run of the one prompt whose row is exactly `prompt`. Panics, listing every prompt, unless exactly one user row
/// is `prompt` and the store tied it to a run: a test names the turn it checks, never the first or a near match.
pub(crate) fn run_of<'a>(msgs: &'a [Message], prompt: &str) -> &'a str {
    let rows: Vec<&Message> = (msgs.iter())
        .filter(|m| m.role == "user" && m.body == prompt)
        .collect();
    let prompts: Vec<(&str, Option<&str>)> = (msgs.iter().filter(|m| m.role == "user"))
        .map(|m| (m.body.as_str(), m.run_id.as_deref()))
        .collect();
    match rows.as_slice() {
        [one] => one
            .run_id
            .as_deref()
            .unwrap_or_else(|| panic!("the prompt {prompt:?} is tied to no run: {prompts:?}")),
        _ => panic!(
            "{} prompts are {prompt:?}, not one: {prompts:?}",
            rows.len()
        ),
    }
}

/// The first line of the prompt the app sends a lead once the threads it started have ended
/// (`sequence_core::runs::continuation`); the lines after it list the settled tasks, which a test does not know.
const WAKE: &str = "The tasks you delegated have ended:";

/// The runs of the wake turns in `msgs`, in order: the user rows whose first line is [`WAKE`]. Panics on a wake prompt
/// the store tied to no run.
fn wake_runs(msgs: &[Message]) -> Vec<&str> {
    (msgs.iter())
        .filter(|m| m.role == "user" && m.body.lines().next() == Some(WAKE))
        .map(|m| {
            (m.run_id.as_deref()).unwrap_or_else(|| panic!("a wake prompt tied to no run: {m:?}"))
        })
        .collect()
}

/// Whether `thread`'s one wake turn said `said`: false until it starts, and a second wake turn panics.
fn wake_said(api: &Api, thread: i64, said: &str) -> bool {
    let msgs = messages(api, thread);
    let wakes = wake_runs(&msgs);
    assert!(wakes.len() <= 1, "more than one wake turn: {wakes:?}");
    wakes.first().is_some_and(|run| turn_said(&msgs, run, said))
}

/// main's thread-wide reading, kept for the friend tests' negatives, where reading every row is the strict form.
/// Whether one turn's agent text says `said`: its text rows joined in order. A row another task writes while the turn
/// streams (a card from the harness) splits the turn's text into rows, so no single row need hold the phrase. Two
/// turns' text, or the person's words, never make it up.
fn any_turn_said(msgs: &[Message], said: &str) -> bool {
    let mut turns: Vec<(Option<&str>, String)> = vec![];
    for m in msgs
        .iter()
        .filter(|m| m.role == "agent" && m.kind == "text")
    {
        // A streamed reply is stored as one JSON text event per delta, and the delta is what it says, as
        // `sequence_core::context`'s prompt_text reads it.
        let text = serde_json::from_str::<serde_json::Value>(&m.body)
            .ok()
            .filter(|v| v["type"] == "text")
            .and_then(|v| v["delta"].as_str().map(String::from))
            .unwrap_or_else(|| m.body.clone());
        match turns
            .iter_mut()
            .find(|(run, _)| *run == m.run_id.as_deref())
        {
            Some((_, kept)) => kept.push_str(&text),
            None => turns.push((m.run_id.as_deref(), text)),
        }
    }
    turns.iter().any(|(_, text)| text.contains(said))
}

fn row(role: &str, kind: &str, body: String, run: Option<&str>) -> Message {
    Message {
        id: 0,
        thread_id: 1,
        role: role.into(),
        kind: kind.into(),
        body,
        created_at: 0,
        run_id: run.map(String::from),
    }
}

/// A streamed piece as the pump stores it, and as a folded reply keeps it (`fold_rows`): one JSON text event.
fn delta(d: &str) -> String {
    json!({"type": "text", "delta": d}).to_string()
}

#[test]
fn a_turns_phrase_split_by_a_card_is_still_found_and_never_made_of_two_turns() {
    // As a loaded run stored it: the harness's model card landed between the turn's two text events.
    let r1 = Some("r1");
    let split = [
        row("agent", "text", delta("\n\nwake "), r1),
        row("assistant", "card", "{\"card\":\"question\"}".into(), r1),
        row(
            "agent",
            "text",
            delta("tool deny\n\n Starting a Codex thread."),
            r1,
        ),
    ];
    assert!(turn_said(&split, "r1", "wake tool deny"));
    assert!(
        !split
            .iter()
            .any(|m| m.kind == "text" && m.body.contains("wake tool deny")),
        "a one-row match misses it"
    );
    let two_turns = [
        row("agent", "text", delta("wake "), r1),
        row("agent", "text", delta("tool deny"), Some("r2")),
    ];
    assert!(!turn_said(&two_turns, "r1", "wake tool deny"));
    assert!(!turn_said(&two_turns, "r2", "wake tool deny"));
    let persons = [
        row("user", "text", delta("wake "), r1),
        row("agent", "text", delta("tool deny"), r1),
    ];
    assert!(!turn_said(&persons, "r1", "wake tool deny"));
    let other = [row("agent", "text", delta("wake tool allow"), r1)];
    assert!(!turn_said(&other, "r1", "wake tool deny"));
}

#[test]
fn the_await_reply_streamed_a_word_at_a_time_is_read_whole() {
    // As fake-claude streams " Codex reported back: " + the result with partial messages on: one delta per word.
    let rows: Vec<Message> = [" ", "Codex ", "reported ", "back: ", "done: ", "ok"]
        .iter()
        .map(|d| row("agent", "text", delta(d), Some("r1")))
        .collect();
    assert!(turn_said(&rows, "r1", "Codex reported back: done:"));
    let joined: String = rows.iter().map(|m| m.body.as_str()).collect();
    assert!(
        !joined.contains("Codex reported back: done:"),
        "the raw bodies joined miss it"
    );
}

#[test]
fn an_earlier_run_is_not_read_through_a_later_one() {
    let said = "Codex reported back: done:";
    let two_runs = [
        row(
            "agent",
            "text",
            delta("Codex is still working."),
            Some("r1"),
        ),
        row(
            "agent",
            "text",
            delta("Codex reported back: done: ok"),
            Some("r2"),
        ),
    ];
    assert!(!turn_said(&two_runs, "r1", said), "r1 never said it");
    assert!(turn_said(&two_runs, "r2", said));
}

#[test]
fn rows_no_run_wrote_never_make_up_a_runs_words() {
    let said = "Codex reported back: done:";
    let untagged = [
        row("agent", "text", delta("Codex reported "), None),
        row("agent", "text", delta("back: done: ok"), None),
    ];
    assert!(
        !turn_said(&untagged, "r1", said),
        "two untagged rows combined"
    );
    let mixed = [
        row("agent", "text", delta("Codex reported "), Some("r1")),
        row("agent", "text", delta("back: done: ok"), None),
    ];
    assert!(
        !turn_said(&mixed, "r1", said),
        "an untagged row finished r1's words"
    );
}

#[test]
fn run_of_reads_the_one_prompt_that_is_exactly_it() {
    // The longer prompt comes first: a first match on its words would take it.
    let prompts = [
        row(
            "user",
            "text",
            "please delegate the CLI detection task with a patch".into(),
            Some("r2"),
        ),
        row(
            "user",
            "text",
            "please delegate the CLI detection task".into(),
            Some("r1"),
        ),
    ];
    assert_eq!(
        run_of(&prompts, "please delegate the CLI detection task"),
        "r1"
    );
}

#[test]
#[should_panic(expected = "not one")]
fn run_of_refuses_two_equal_prompts() {
    let prompts = [
        row("user", "text", "check the build".into(), Some("r1")),
        row("user", "text", "check the build".into(), Some("r2")),
    ];
    run_of(&prompts, "check the build");
}

#[test]
#[should_panic(expected = "not one")]
fn run_of_refuses_a_prompt_that_only_holds_the_words() {
    let prompts = [row(
        "user",
        "text",
        "please delegate the CLI detection task with a patch".into(),
        Some("r1"),
    )];
    run_of(&prompts, "please delegate the CLI detection task");
}

#[test]
#[should_panic(expected = "tied to no run")]
fn run_of_refuses_a_prompt_no_run_wrote() {
    let prompts = [row("user", "text", "later".into(), None)];
    run_of(&prompts, "later");
}

#[test]
fn every_wake_is_found_by_its_first_line_alone() {
    let rows = [
        row(
            "user",
            "text",
            format!("{WAKE}\n- t1 (done): ok"),
            Some("r1"),
        ),
        row(
            "user",
            "text",
            "Did the tasks you delegated have ended: yet?".into(),
            Some("r2"),
        ),
        row("agent", "text", delta(WAKE), Some("r2")),
        row("user", "text", format!("{WAKE}\n- t2 (failed)"), Some("r3")),
    ];
    assert_eq!(wake_runs(&rows), ["r1", "r3"]);
}

#[test]
fn a_row_that_is_no_text_delta_says_nothing() {
    let said = "Codex reported back: done:";
    let not_deltas = [
        row(
            "agent",
            "text",
            "Codex reported back: done: ok".into(),
            Some("r1"),
        ),
        row(
            "agent",
            "text",
            json!({"type": "text", "text": said}).to_string(),
            Some("r1"),
        ),
    ];
    assert!(!turn_said(&not_deltas, "r1", said), "a raw body was read");
}

#[test]
fn a_streamed_phrase_split_by_a_card_is_read_from_its_deltas() {
    // As the pump stores a streamed reply: one JSON text event per delta, with the harness's question card between two.
    let r1 = Some("r1");
    let split = [
        row("agent", "text", delta("\n\nwake "), r1),
        row("assistant", "card", "{\"card\":\"question\"}".into(), r1),
        row(
            "agent",
            "text",
            delta("tool deny\n\n Starting a Codex thread."),
            r1,
        ),
    ];
    assert!(turn_said(&split, "r1", "wake tool deny"));
    let other = [row("agent", "text", delta("wake tool allow"), r1)];
    assert!(!turn_said(&other, "r1", "wake tool deny"));
    // Streamed a word at a time, with no card between, the reply still lies in no one row.
    let words = [
        row("agent", "text", delta("wake"), r1),
        row("agent", "text", delta(" tool"), r1),
        row("agent", "text", delta(" allow"), r1),
    ];
    assert!(turn_said(&words, "r1", "wake tool allow"));
    assert!(
        !words
            .iter()
            .any(|m| m.kind == "text" && m.body.contains("wake tool allow")),
        "a one-row match misses it"
    );
}

fn working(api: &Api, thread: i64) -> bool {
    api.store
        .lock()
        .unwrap()
        .thread(thread)
        .unwrap()
        .is_some_and(|t| ThreadStatus::parse(&t.status).is_some_and(ThreadStatus::is_working))
}

/// `want` becomes true inside a generous bound (fake CLIs answer in ms; never a fixed sleep).
async fn wait_for(what: &str, want: impl FnMut() -> bool) {
    wait_for_saying(what, want, String::new).await
}

/// [`wait_for`], saying `seen()` when it times out.
async fn wait_for_saying(
    what: &str,
    mut want: impl FnMut() -> bool,
    seen: impl FnOnce() -> String,
) {
    for _ in 0..600 {
        if want() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("timed out waiting for {what}{}", seen());
}

/// Each thread's status and kind, and `thread`'s last messages: what a wake that never came left behind.
fn seen_by(api: &Api, thread: i64) -> String {
    let threads: Vec<String> = (api.store.lock().unwrap().threads().unwrap().iter())
        .map(|t| format!("{} {} {}", t.id, t.status, t.title))
        .collect();
    let said = messages(api, thread);
    let last: Vec<String> = (said.iter().rev().take(8).rev())
        .map(|m| {
            format!(
                "{} {}: {}",
                m.role,
                m.kind,
                m.body.chars().take(80).collect::<String>()
            )
        })
        .collect();
    format!(
        "; threads {threads:?}; thread {thread}'s last messages {last:#?}; approvals pending {}",
        api.approvals_pending().len()
    )
}

async fn wait_idle(api: &Api, thread: i64) {
    wait_for("the turn to end", || !working(api, thread)).await;
}

async fn wait_outcome(api: &Api, thread: i64, result: &str) {
    wait_for("the turn's outcome", || {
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

/// The first session under `lead` once it exists.
async fn wait_child(api: &Api, lead: i64) -> sequence_core::sessions::SessionRow {
    let mut row = None;
    wait_for("the delegated session", || {
        row = api
            .thread_sessions(lead)
            .unwrap()
            .into_iter()
            .find(|r| r.agent == "codex");
        row.is_some()
    })
    .await;
    row.unwrap()
}

/// After a stop the recorded `exit` is terminal: no step, text, error or ask was written
/// behind it (a run that kept going after Stop would land one).
fn assert_nothing_after_exit(api: &Api, thread: i64) {
    let msgs = messages(api, thread);
    let Some(exit) = msgs.iter().rfind(|m| m.kind == "exit") else {
        panic!("thread {thread} recorded no exit");
    };
    for m in msgs
        .iter()
        .filter(|m| ["step", "text", "error", "approval"].contains(&m.kind.as_str()))
    {
        assert!(
            m.id <= exit.id,
            "thread {thread}: {} landed after its exit: {}",
            m.kind,
            m.body
        );
    }
}

/// Step 1: a lead's `delegate` opens a child run under the parent thread; the child finishes
/// and its result returns into the lead's turn (the `await` text and the report row).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_leads_delegate_is_a_child_run_whose_result_returns_to_the_turn() {
    let dir = scratch("seq-journey-delegate");
    std::fs::create_dir_all(dir.join("project")).unwrap();
    let project = canonical(&dir.join("project"));
    let (events, rx) = seq_shell::channel_events();
    let (_live, api) = boot_connected(&dir, detected(&dir, &[]), events);
    let lead = lead(&api, &project);
    api.run_agent(
        lead,
        "please delegate the CLI detection task".into(),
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

    let child = wait_child(&api, lead).await;
    assert_eq!(child.agent, "codex");
    let child_id = child.id;
    wait_idle(&api, lead).await;
    wait_idle(&api, child_id).await;
    wait_outcome(&api, lead, "finished").await;
    wait_outcome(&api, child_id, "finished").await;
    let row = api
        .thread_sessions(lead)
        .unwrap()
        .into_iter()
        .find(|r| r.id == child_id)
        .unwrap();
    assert_eq!(row.status, "done");

    // The child's result came back inside the lead's own turn: the await text says so, and the
    // run's report is recorded under the parent thread.
    let msgs = messages(&api, lead);
    let turn = run_of(&msgs, "please delegate the CLI detection task");
    assert!(
        turn_said(&msgs, turn, "Codex reported back: done:"),
        "the child's result returns to the lead's turn: {msgs:?}"
    );
    let reports: Vec<&Message> = msgs.iter().filter(|m| m.kind == "report").collect();
    assert_eq!(reports.len(), 1, "one child report under the parent");

    // What the person saw while it ran: the child thread spawned under this lead and reported.
    let mut spawned = false;
    let mut reported = false;
    while let Ok((topic, v)) = rx.try_recv() {
        if topic == "thread://spawned" && v["parent"] == json!(lead) {
            spawned = true;
        }
        if topic == "thread://report" && v["thread_id"] == json!(child_id) {
            reported = true;
        }
    }
    assert!(spawned, "thread://spawned for the child");
    assert!(reported, "thread://report for the child");

    // One user turn on each thread; the child's belongs to its own run, not the lead's.
    assert_eq!(
        api.store.lock().unwrap().turn_outcomes(lead).unwrap().len(),
        1,
        "one turn on the lead"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// "Start a coding thread under a Sonnet 5.5 subagent, call it tree drawing": the fake lead's
/// `delegate` carries title, provider, model and effort; the child really starts with them and its result returns.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_leads_delegate_starts_a_titled_child_on_the_asked_model_and_effort() {
    let dir = scratch("seq-journey-titled-delegate");
    std::fs::create_dir_all(dir.join("project")).unwrap();
    let project = canonical(&dir.join("project"));
    let spawn_log = dir.join("claude-spawns.jsonl");
    let (events, _rx) = seq_shell::channel_events();
    let (_live, api) = boot_connected(
        &dir,
        detected(
            &dir,
            &[("FAKE_SPAWN_LOG", spawn_log.to_string_lossy().into_owned())],
        ),
        events,
    );
    let lead = lead(&api, &project);
    api.run_agent(
        lead,
        "please delegate a coding thread called tree drawing".into(),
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

    let mut child = None;
    wait_for("the titled delegated thread", || {
        child = api
            .store
            .lock()
            .unwrap()
            .threads()
            .unwrap()
            .into_iter()
            .find(|t| t.parent_id == Some(lead) && t.title == "tree drawing");
        child.is_some()
    })
    .await;
    let child = child.unwrap();
    assert_eq!(child.agent, "claude");
    wait_idle(&api, lead).await;
    wait_idle(&api, child.id).await;
    wait_outcome(&api, lead, "finished").await;
    wait_outcome(&api, child.id, "finished").await;

    let marks: Vec<String> = messages(&api, child.id)
        .into_iter()
        .filter(|m| m.kind == "model")
        .map(|m| m.body)
        .collect();
    assert!(
        marks.iter().any(|m| m.contains("claude-sonnet-5-5")
            && m.contains("high")
            && m.contains("Sonnet 5.5")),
        "the asked model marker is stored: {marks:?}"
    );
    let spawns: Vec<serde_json::Value> = std::fs::read_to_string(&spawn_log)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert!(
        spawns.iter().any(|v| {
            let args: Vec<&str> = v["argv"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|a| a.as_str())
                .collect();
            args.windows(2)
                .any(|w| w == ["--model", "claude-sonnet-5-5"])
                && args.windows(2).any(|w| w == ["--effort", "high"])
        }),
        "the child CLI got the asked flags: {spawns:?}"
    );
    let msgs = messages(&api, lead);
    let turn = run_of(&msgs, "please delegate a coding thread called tree drawing");
    assert!(
        turn_said(&msgs, turn, "done:"),
        "the child result returned to the lead: {msgs:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// After "Opened a sub-thread" the person must see what the child is doing. A lead's view hears
/// `thread://child` as the delegated child works: its state and its last step, before the report that ends it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_leads_view_hears_what_its_delegate_is_doing_before_it_reports() {
    let dir = scratch("seq-journey-child-pulse");
    std::fs::create_dir_all(dir.join("project")).unwrap();
    let project = canonical(&dir.join("project"));
    let (events, rx) = seq_shell::channel_events();
    let (_live, api) = boot_connected(&dir, detected(&dir, &[]), events);
    let lead = lead(&api, &project);
    api.run_agent(
        lead,
        "please delegate the CLI detection task with a patch".into(),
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
    let child = wait_child(&api, lead).await;
    wait_idle(&api, lead).await;
    wait_idle(&api, child.id).await;
    let mut pulses = vec![];
    let mut order = vec![];
    while let Ok((topic, v)) = rx.try_recv() {
        if topic == "thread://child" && v["thread_id"] == json!(child.id) {
            assert_eq!(v["parent"], json!(lead), "{v}");
            pulses.push(v.clone());
            order.push("child");
        }
        if topic == "thread://report" && v["thread_id"] == json!(child.id) {
            order.push("report");
        }
    }
    let step = pulses
        .iter()
        .find_map(|p| {
            p["step"]["target"]
                .as_str()
                .filter(|t| t.contains("src/a.rs"))
        })
        .unwrap_or_else(|| panic!("a step naming the file the child edits: {pulses:?}"));
    assert!(!step.is_empty());
    assert!(
        pulses
            .iter()
            .all(|p| p["state"] == "running" || p["state"] == "waiting"),
        "{pulses:?}"
    );
    let first_report = order
        .iter()
        .position(|o| *o == "report")
        .expect("the child reported");
    assert!(
        order[..first_report].contains(&"child"),
        "the pulses come before the report: {order:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Step 2: Stop mid-turn (the call the chat's Stop button makes) ends the lead and the child
/// it delegated — the child's question is still on screen — and nothing lands after.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stopping_a_turn_mid_delegation_ends_the_lead_and_its_running_child() {
    let dir = scratch("seq-journey-stop");
    std::fs::create_dir_all(dir.join("project")).unwrap();
    let project = canonical(&dir.join("project"));
    let (_live, api) = boot_connected(&dir, detected(&dir, &[]), Arc::new(seq_shell::NoEvents));
    let lead = lead(&api, &project);
    // The child asks the person its own question (full auto, Dec 4: its commands no longer wait), so both turns are
    // genuinely mid-flight when Stop lands.
    api.run_agent(
        lead,
        "please delegate the CLI detection task and ask user".into(),
        "claude".into(),
        Mode::Ask,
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

    let child = wait_child(&api, lead).await;
    wait_for("the child's question", || {
        !api.approvals_pending().is_empty()
    })
    .await;

    api.stop_agent(lead, None);

    wait_outcome(&api, lead, "stopped").await;
    wait_outcome(&api, child.id, "stopped").await;
    wait_for("the session row to read stopped", || {
        api.thread_sessions(lead)
            .unwrap()
            .into_iter()
            .find(|r| r.id == child.id)
            .is_some_and(|r| r.status == "stopped")
    })
    .await;
    assert!(!working(&api, lead), "the lead is not still running");
    assert!(!working(&api, child.id), "the child is not still running");
    assert_nothing_after_exit(&api, lead);
    assert_nothing_after_exit(&api, child.id);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Step 3: the first provider's usage limit fails the same turn over to the next provider in
/// the order — one logical turn for the person, the answer recorded from the second provider.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_limited_turn_fails_over_to_the_next_provider_inside_one_turn() {
    let dir = scratch("seq-journey-failover");
    std::fs::create_dir_all(dir.join("project")).unwrap();
    let project = canonical(&dir.join("project"));
    // Codex can take over once the person has added it: its CLI is detected and its added default home has a
    // sign-in marker. The same marker without the added account would stay off.
    std::fs::create_dir_all(dir.join("home/.codex")).unwrap();
    std::fs::write(dir.join("home/.codex/auth.json"), "{}").unwrap();
    std::fs::write(dir.join("home/.codex/.signed-in"), "").unwrap();
    let (_live, api) = boot(
        &dir,
        detected(&dir, &[("FAKE_LIMIT", "1".into())]),
        Arc::new(seq_shell::NoEvents),
    );
    api.accounts_use_default("codex", "Work", "default")
        .expect("the person added Codex");
    api.project_failover_set(true, Some(project.to_string_lossy().into_owned()))
        .unwrap();
    api.agent_failover_set("claude".into(), vec!["codex".into()])
        .unwrap();
    let lead = lead(&api, &project);
    api.run_agent(
        lead,
        "say hi".into(),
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

    wait_idle(&api, lead).await;
    wait_outcome(&api, lead, "finished").await;

    // One turn on screen, closed cleanly — not a limited turn plus a retry.
    let outcomes = api.store.lock().unwrap().turn_outcomes(lead).unwrap();
    assert_eq!(outcomes.len(), 1, "the person sees a single turn");
    let user_turns = messages(&api, lead)
        .iter()
        .filter(|m| m.role == "user" && m.kind == "text")
        .count();
    assert_eq!(user_turns, 1, "one prompt, not two");

    // The recorded switch went claude -> codex exactly once (one failover loop).
    let msgs = messages(&api, lead);
    let switches: Vec<&Message> = msgs
        .iter()
        .filter(|m| m.kind == "provider_switch")
        .collect();
    assert_eq!(switches.len(), 1, "one provider switch");
    assert!(
        switches[0].body.contains("\"from\":\"claude\"")
            && switches[0].body.contains("\"to\":\"codex\""),
        "the switch is claude -> codex: {}",
        switches[0].body
    );

    // The final recorded answer is the second provider's (fake-codex echoes its home + prompt).
    let last_text = msgs
        .iter()
        .rfind(|m| m.kind == "text")
        .expect("an answer was recorded");
    assert!(
        last_text.body.contains("codex_home="),
        "the final answer is codex's: {}",
        last_text.body
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A chat's agent fails over like a one-to-one turn. A coding thread New made is a chat whose one agent is Claude Code, and its turns run as that member's (`group_chat_turn`).
/// Claude ends on the weekly limit in the CLI's own words; with failover on and Codex next, the same reply goes on with
/// Codex, and the thread keeps a line saying so. Control: the limit text is one `is_limit_message` reads.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_chat_agents_limit_fails_over_to_the_next_agent_and_says_so_in_the_thread() {
    const WEEKLY: &str =
        "You've hit your weekly limit \u{00b7} resets Dec 3, 7am (America/Toronto)";
    assert!(
        sequence_core::failover::is_limit_message(WEEKLY),
        "control: a limit"
    );
    let dir = scratch("seq-chat-failover");
    std::fs::create_dir_all(dir.join("project")).unwrap();
    let project = canonical(&dir.join("project"));
    std::fs::create_dir_all(dir.join("home/.codex")).unwrap();
    std::fs::write(dir.join("home/.codex/auth.json"), "{}").unwrap();
    std::fs::write(dir.join("home/.codex/.signed-in"), "").unwrap();
    let (_live, api) = boot(
        &dir,
        detected(
            &dir,
            &[
                ("FAKE_LIMIT_V2", "1".into()),
                ("FAKE_LIMIT_TEXT", WEEKLY.into()),
            ],
        ),
        Arc::new(seq_shell::NoEvents),
    );
    api.accounts_use_default("codex", "Work", "default")
        .expect("the person added Codex");
    api.project_failover_set(true, Some(project.to_string_lossy().into_owned()))
        .unwrap();
    api.agent_failover_set("claude".into(), vec!["codex".into()])
        .unwrap();
    let (thread, chat) = {
        let s = api.store.lock().unwrap();
        let t = s
            .create_thread_as(
                "hi",
                "claude",
                None,
                "chat",
                Some(&project.to_string_lossy()),
            )
            .unwrap();
        let chat = s.ensure_thread_chat(t).unwrap();
        s.add_chat_member(
            &chat,
            &sequence_core::group::ChatMember::person("me", "Ana Ruiz"),
        )
        .unwrap();
        s.add_chat_member(
            &chat,
            &sequence_core::group::ChatMember::agent(
                "claude",
                "Claude Code",
                "claude",
                sequence_core::group::AgentOrigin::AddedBy { by: "me".into() },
            ),
        )
        .unwrap();
        (t, chat)
    };
    let emit: seq_shell::team::MemberEmit = Arc::new(|_, _| {});
    let replies = tokio::time::timeout(
        Duration::from_secs(90),
        api.group_chat_turn(
            chat,
            thread,
            "me".into(),
            "hi".into(),
            vec!["claude".into()],
            emit,
            || None,
        ),
    )
    .await
    .expect("the turn ends")
    .unwrap();
    let said: Vec<String> = replies.iter().map(|r| r.body.clone()).collect();
    assert!(
        said.iter().any(|b| b.contains("codex_home=")),
        "Codex carried the reply on: {said:?}"
    );
    let lines: Vec<String> = messages(&api, thread)
        .into_iter()
        .filter(|m| m.role == "system")
        .map(|m| m.body)
        .collect();
    assert!(
        lines.iter().any(|l| l.contains("Codex")),
        "the thread says the work moved to Codex: {lines:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// What Claude Code's own `mcp list` says when Gmail is connected through claude.ai.
const CLAUDE_HAS_GMAIL: &str = "Checking MCP server health…\n\nclaude.ai Gmail: https://gmailmcp.googleapis.com/mcp/v1 - ✔ Connected";
/// Codex's own config.toml with the person's Gmail server, and one without it.
const CODEX_HAS_GMAIL: &str =
    "[mcp_servers.gmail]\nurl = \"https://gmailmcp.googleapis.com/mcp/v1\"\n";
const CODEX_NO_GMAIL: &str = "[mcp_servers.figma]\nurl = \"https://mcp.figma.com/mcp\"\n";

/// One Pilot turn on Codex in a test-owned home: Codex signed in with `codex_config` as its own config.toml, Claude
/// Code's `mcp list` answering `claude_list`. The failover opt-in stays off: a service moves the turn without it.
/// Returns the thread's messages once the turn has finished.
async fn service_turn(tag: &str, codex_config: &str, claude_list: &str, ask: &str) -> Vec<Message> {
    let dir = scratch(tag);
    std::fs::create_dir_all(dir.join("project")).unwrap();
    let project = canonical(&dir.join("project"));
    std::fs::create_dir_all(dir.join("home/.codex")).unwrap();
    std::fs::write(dir.join("home/.codex/auth.json"), "{}").unwrap();
    std::fs::write(dir.join("home/.codex/.signed-in"), "").unwrap();
    std::fs::write(dir.join("home/.codex/config.toml"), codex_config).unwrap();
    let (_live, api) = boot(
        &dir,
        detected(&dir, &[("FAKE_MCP_LIST", claude_list.into())]),
        Arc::new(seq_shell::NoEvents),
    );
    api.accounts_use_default("codex", "Work", "default")
        .expect("the person added Codex");
    let thread = api
        .store
        .lock()
        .unwrap()
        .create_thread_as(
            "lead",
            "codex",
            None,
            "chat",
            Some(&project.to_string_lossy()),
        )
        .unwrap();
    api.run_agent(
        thread,
        ask.into(),
        "codex".into(),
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
    wait_idle(&api, thread).await;
    wait_outcome(&api, thread, "finished").await;
    let msgs = messages(&api, thread);
    let _ = std::fs::remove_dir_all(&dir);
    msgs
}

/// The stored steps as (label, status).
fn steps(msgs: &[Message]) -> Vec<(String, String)> {
    msgs.iter()
        .filter(|m| m.kind == "step")
        .filter_map(|m| serde_json::from_str::<serde_json::Value>(&m.body).ok())
        .map(|v| {
            let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
            (s("label"), s("status"))
        })
        .collect()
}

fn of_kind<'a>(msgs: &'a [Message], kind: &str) -> Vec<&'a Message> {
    msgs.iter().filter(|m| m.kind == kind).collect()
}

/// One connector may fail, so people can set up several connectors for one service to be ready and robust, and
/// this checks that it works. Gmail comes through Codex and Claude. The Pilot runs on Codex, whose Gmail
/// call fails: the step stays failed and says it went through Codex, the same turn carries on on Claude (the next
/// agent in the order for Gmail), whose Gmail step says it went through Claude, and the answer is Claude's. Then a
/// Pilot on Codex, which does not have Gmail, starts on Claude and Codex never gets the prompt. The rows share one
/// grammar and a failure says so in words ("Gmail search through Codex failed",
/// "Searched Gmail for "March invoice" through Claude").
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_service_that_fails_through_one_agent_runs_through_the_next_that_has_it() {
    let ask = "read my Gmail for the invoice, gmail fails\nTOOL mcp__claude_ai_Gmail__search_threads {\"query\": \"invoice\"}";
    let msgs = service_turn(
        "seq-journey-service-fails",
        CODEX_HAS_GMAIL,
        CLAUDE_HAS_GMAIL,
        ask,
    )
    .await;
    let switches = of_kind(&msgs, "provider_switch");
    assert_eq!(switches.len(), 1, "one move: {switches:?}");
    for want in [
        "\"from\":\"codex\"",
        "\"to\":\"claude\"",
        "\"reason\":\"service\"",
    ] {
        assert!(
            switches[0].body.contains(want),
            "{want} in {}",
            switches[0].body
        );
    }
    let notes = of_kind(&msgs, "failover");
    assert!(
        notes.iter().any(|m| m
            .body
            .contains("Gmail failed through Codex. Continuing on Claude.")),
        "the thread says why it moved: {notes:?}"
    );
    let steps = steps(&msgs);
    assert!(
        steps.contains(&("Gmail search through Codex failed".into(), "failed".into())),
        "Codex's failed call says which agent it went through: {steps:?}"
    );
    assert!(
        steps.contains(&(
            "Searched Gmail for \"invoice\" through Claude".into(),
            "done".into()
        )),
        "the call that worked says it went through Claude: {steps:?}"
    );
    let answer = msgs.iter().rfind(|m| m.kind == "text").expect("an answer");
    assert!(
        answer.body.contains("config_dir="),
        "the answer is Claude's: {}",
        answer.body
    );

    // Codex does not have Gmail at all: the turn starts on Claude.
    let msgs = service_turn(
        "seq-journey-service-start",
        CODEX_NO_GMAIL,
        CLAUDE_HAS_GMAIL,
        "read my Gmail for the invoice",
    )
    .await;
    let switches = of_kind(&msgs, "provider_switch");
    assert_eq!(switches.len(), 1, "one move: {switches:?}");
    for want in [
        "\"from\":\"codex\"",
        "\"to\":\"claude\"",
        "\"reason\":\"service\"",
    ] {
        assert!(
            switches[0].body.contains(want),
            "{want} in {}",
            switches[0].body
        );
    }
    assert!(
        of_kind(&msgs, "failover").iter().any(|m| m
            .body
            .contains("Codex does not have Gmail. Starting on Claude.")),
        "the thread says why it started on Claude"
    );
    let texts = of_kind(&msgs, "text");
    assert!(
        texts.iter().all(|m| !m.body.contains("codex_home=")),
        "Codex never got the prompt: {texts:?}"
    );
    assert!(
        texts.iter().any(|m| m.body.contains("config_dir=")),
        "Claude answered: {texts:?}"
    );
}

/// The controls: an agent whose Gmail call works keeps the turn (its step still says it went through Codex), and a
/// failed call with no other agent for Gmail stays a failed step on the same agent. Neither moves the turn.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_service_that_works_or_has_no_other_agent_keeps_the_turn() {
    let msgs = service_turn(
        "seq-journey-service-works",
        CODEX_HAS_GMAIL,
        CLAUDE_HAS_GMAIL,
        "read my Gmail for the invoice, gmail works",
    )
    .await;
    assert!(of_kind(&msgs, "provider_switch").is_empty(), "no move");
    assert!(
        steps(&msgs).contains(&("Searched Gmail through Codex".into(), "done".into())),
        "{:?}",
        steps(&msgs)
    );
    let answer = msgs.iter().rfind(|m| m.kind == "text").expect("an answer");
    assert!(
        answer.body.contains("codex_home="),
        "Codex answered: {}",
        answer.body
    );

    let msgs = service_turn(
        "seq-journey-service-alone",
        CODEX_HAS_GMAIL,
        "Checking MCP server health…\n\nNo MCP servers configured.",
        "read my Gmail for the invoice, gmail fails",
    )
    .await;
    assert!(
        of_kind(&msgs, "provider_switch").is_empty(),
        "nowhere to move"
    );
    assert!(
        steps(&msgs).contains(&("Gmail search through Codex failed".into(), "failed".into())),
        "{:?}",
        steps(&msgs)
    );
    let answer = msgs.iter().rfind(|m| m.kind == "text").expect("an answer");
    assert!(
        answer.body.contains("codex_home="),
        "Codex carried on: {}",
        answer.body
    );
}

/// The shared DM delegation proof: the provider's own echoed harness tool list has `delegate` and `await`, the named
/// child really starts and finishes, and its result returns to the DM.
async fn assert_pilot_dm_delegate(api: &Api, provider: &str, project: &Path) -> i64 {
    let mate: sequence_core::teammates::Teammate = serde_json::from_value(json!({
        "id": "lead", "name": "Lead", "agent": provider, "permission": "full_autonomy"
    }))
    .unwrap();
    api.store.lock().unwrap().put_teammate(&mate).unwrap();
    let dm = api
        .teammate_dm("lead".into(), Some(project.to_string_lossy().into_owned()))
        .unwrap()["thread_id"]
        .as_i64()
        .unwrap();
    api.run_agent(
        dm,
        "start a coding thread for me under a Sonnet 5.5 subagent, call it tree drawing".into(),
        provider.into(),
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
    wait_idle(api, dm).await;
    wait_outcome(api, dm, "finished").await;
    let msgs = messages(api, dm);
    let turn = run_of(
        &msgs,
        "start a coding thread for me under a Sonnet 5.5 subagent, call it tree drawing",
    );
    // A local DM can also propose a routine. Only delegate starts a coding thread.
    assert!(
        turn_said(
            &msgs,
            turn,
            "tools=[\"await\", \"delegate\", \"routine_set\", \"teammate_memory\", \"workspace\"]"
        ),
        "the {provider} DM's actual harness tools: {msgs:?}"
    );
    wait_for("the child thread", || {
        api.store
            .lock()
            .unwrap()
            .threads()
            .unwrap()
            .into_iter()
            .any(|t| t.parent_id == Some(dm) && t.title == "tree drawing")
    })
    .await;
    let child = api
        .store
        .lock()
        .unwrap()
        .threads()
        .unwrap()
        .into_iter()
        .find(|t| t.parent_id == Some(dm) && t.title == "tree drawing")
        .unwrap();
    wait_outcome(api, child.id, "finished").await;
    assert!(
        turn_said(&msgs, turn, "\"status\": \"done\"")
            || turn_said(&msgs, turn, "\"status\":\"done\""),
        "the child's result returns to the {provider} DM: {msgs:?}"
    );
    assert!(
        api.approvals_pending().is_empty(),
        "a full-autonomy Pilot starts it without an approval card"
    );
    dm
}

/// A Pilot's direct message on ACP can start the coding sub-thread the person names. Red before:
/// the DM harness listed only `workspace` and `teammate_memory`, so the fake ACP turn could never call `delegate`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pilot_dm_starts_the_named_child_thread_and_gets_its_result() {
    let dir = scratch("seq-journey-pilot-dm-delegate");
    std::fs::create_dir_all(dir.join("project")).unwrap();
    let project = canonical(&dir.join("project"));
    let spawn_log = dir.join("claude-spawn.jsonl");
    let mut clis = detected(
        &dir,
        &[("FAKE_SPAWN_LOG", spawn_log.to_string_lossy().into_owned())],
    );
    clis.push(DetectedCli {
        kind: "gemini".into(),
        name: "gemini".into(),
        path: fake(&dir, "fake-acp", &[]),
    });
    connect(&dir, "claude");
    connect(&dir, "gemini");
    let (_live, api) = boot(&dir, clis, Arc::new(seq_shell::NoEvents));
    let mate: sequence_core::teammates::Teammate = serde_json::from_value(json!({
        "id": "lead", "name": "Lead", "agent": "gemini", "permission": "full_autonomy"
    }))
    .unwrap();
    api.store.lock().unwrap().put_teammate(&mate).unwrap();
    let dm = api
        .teammate_dm("lead".into(), Some(project.to_string_lossy().into_owned()))
        .unwrap()["thread_id"]
        .as_i64()
        .unwrap();

    api.run_agent(
        dm,
        "start a coding thread for me under a Sonnet 5.5 subagent, call it tree drawing".into(),
        "gemini".into(),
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

    wait_idle(&api, dm).await;
    wait_outcome(&api, dm, "finished").await;
    let msgs = messages(&api, dm);
    let turn = run_of(
        &msgs,
        "start a coding thread for me under a Sonnet 5.5 subagent, call it tree drawing",
    );
    assert!(
        turn_said(&msgs, turn, "\"delegate\""),
        "the ACP run's own tool list includes delegate: {msgs:?}"
    );
    assert!(
        turn_said(&msgs, turn, "\"await\""),
        "the ACP run's own tool list includes await: {msgs:?}"
    );

    wait_for("the child thread", || {
        api.store
            .lock()
            .unwrap()
            .threads()
            .unwrap()
            .into_iter()
            .any(|t| t.parent_id == Some(dm) && t.title == "tree drawing")
    })
    .await;
    let child = api
        .store
        .lock()
        .unwrap()
        .threads()
        .unwrap()
        .into_iter()
        .find(|t| t.parent_id == Some(dm) && t.title == "tree drawing")
        .unwrap();
    wait_outcome(&api, child.id, "finished").await;
    // A local DM can also propose a routine. Only delegate starts a coding thread.
    assert!(
        turn_said(
            &msgs,
            turn,
            "tools=[\"await\", \"delegate\", \"routine_set\", \"teammate_memory\", \"workspace\"]"
        ),
        "the DM lists the one work-start path: {msgs:?}"
    );
    assert!(
        turn_said(&msgs, turn, "\"status\": \"done\""),
        "the child's result returns to the DM: {msgs:?}"
    );
    assert!(
        api.approvals_pending().is_empty(),
        "a full-autonomy Pilot starts it without an approval card"
    );

    let spawns = std::fs::read_to_string(&spawn_log).unwrap_or_default();
    assert!(
        spawns.contains("--model")
            && spawns.contains("claude-sonnet-5-5")
            && spawns.contains("--effort")
            && spawns.contains("high"),
        "the child starts on the asked model and effort: {spawns}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A real setup: Lead runs on Antigravity (an ACP provider). The fake ACP session itself lists `delegate` and
/// `await`, starts the named Claude child on Sonnet 5.5/high, and receives its result.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_antigravity_pilot_dm_lists_delegate_and_starts_the_named_child() {
    let dir = scratch("seq-journey-antigravity-dm-delegate");
    std::fs::create_dir_all(dir.join("project")).unwrap();
    let project = canonical(&dir.join("project"));
    let spawn_log = dir.join("claude-spawn.jsonl");
    let mut clis = detected(
        &dir,
        &[("FAKE_SPAWN_LOG", spawn_log.to_string_lossy().into_owned())],
    );
    clis.push(DetectedCli {
        kind: "antigravity".into(),
        name: "antigravity".into(),
        path: fake(&dir, "fake-acp", &[]),
    });
    connect(&dir, "claude");
    connect(&dir, "antigravity");
    let (_live, api) = boot(&dir, clis, Arc::new(seq_shell::NoEvents));
    assert_pilot_dm_delegate(&api, "antigravity", &project).await;
    let spawns = std::fs::read_to_string(&spawn_log).unwrap_or_default();
    assert!(
        spawns.contains("--model")
            && spawns.contains("claude-sonnet-5-5")
            && spawns.contains("--effort")
            && spawns.contains("high"),
        "the child starts on the asked model and effort: {spawns}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// D9 end to end on the fake ACP provider: a Pilot's `show` setting item for a missing connector posts the app's
/// Connect widget in the same DM, beside the setting card itself.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pilot_setting_card_for_a_connector_posts_its_connect_card() {
    let dir = scratch("seq-journey-connect-setting");
    std::fs::create_dir_all(dir.join("project")).unwrap();
    let project = canonical(&dir.join("project"));
    let mut clis = detected(&dir, &[]);
    clis.push(DetectedCli {
        kind: "antigravity".into(),
        name: "antigravity".into(),
        path: fake(&dir, "fake-acp", &[]),
    });
    connect(&dir, "antigravity");
    let (_live, api) = boot(&dir, clis, Arc::new(seq_shell::NoEvents));
    let dm = lead(&api, &project);
    api.run_agent(
        dm,
        "connect gmail".into(),
        "antigravity".into(),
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
    wait_idle(&api, dm).await;
    wait_outcome(&api, dm, "finished").await;
    let rows = messages(&api, dm);
    let widgets: Vec<_> = rows.iter().filter(|m| m.kind == "widget").collect();
    assert!(
        widgets
            .iter()
            .any(|m| m.body.contains("\"connector\":\"gmail\"")
                || m.body.contains("\"connector\": \"gmail\"")),
        "the Connect widget names the catalogue id its click resolves: {:?}",
        widgets.iter().map(|m| &m.body).collect::<Vec<_>>()
    );
    assert!(
        widgets
            .iter()
            .any(|m| m.body.contains("\"kind\":\"setting\"")
                || m.body.contains("\"kind\": \"setting\"")
                || m.body.contains("tool.gmail")),
        "the setting card landed too: {:?}",
        widgets.iter().map(|m| &m.body).collect::<Vec<_>>()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The same direct-message surface on the Codex fake: Codex's MCP server config carries the same DM tool list, and the
/// delegate/await journey completes after Codex's MCP approval is automatically accepted in Skip.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_codex_pilot_dm_lists_delegate_and_starts_the_named_child() {
    let dir = scratch("seq-journey-codex-dm-delegate");
    std::fs::create_dir_all(dir.join("project")).unwrap();
    let project = canonical(&dir.join("project"));
    let spawn_log = dir.join("claude-spawn.jsonl");
    let clis = detected(
        &dir,
        &[("FAKE_SPAWN_LOG", spawn_log.to_string_lossy().into_owned())],
    );
    connect(&dir, "claude");
    connect(&dir, "codex");
    let (_live, api) = boot(&dir, clis, Arc::new(seq_shell::NoEvents));
    assert_pilot_dm_delegate(&api, "codex", &project).await;
    let spawns = std::fs::read_to_string(&spawn_log).unwrap_or_default();
    assert!(
        spawns.contains("--model")
            && spawns.contains("claude-sonnet-5-5")
            && spawns.contains("--effort")
            && spawns.contains("high"),
        "the child starts on the asked model and effort: {spawns}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The same fake-ACP DM surface returns the provider's clear refusal for a model it cannot start.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pilot_dm_reports_an_unknown_model_without_starting_a_child() {
    let dir = scratch("seq-journey-pilot-dm-refusal");
    std::fs::create_dir_all(dir.join("project")).unwrap();
    let project = canonical(&dir.join("project"));
    let mut clis = detected(&dir, &[]);
    clis.push(DetectedCli {
        kind: "gemini".into(),
        name: "gemini".into(),
        path: fake(
            &dir,
            "fake-acp",
            &[("FAKE_ACP_DELEGATE_MODEL", "not-a-model".into())],
        ),
    });
    connect(&dir, "claude");
    connect(&dir, "gemini");
    let (_live, api) = boot(&dir, clis, Arc::new(seq_shell::NoEvents));
    let mate: sequence_core::teammates::Teammate = serde_json::from_value(json!({
        "id": "lead", "name": "Lead", "agent": "gemini", "permission": "full_autonomy"
    }))
    .unwrap();
    api.store.lock().unwrap().put_teammate(&mate).unwrap();
    let dm = api
        .teammate_dm("lead".into(), Some(project.to_string_lossy().into_owned()))
        .unwrap()["thread_id"]
        .as_i64()
        .unwrap();
    api.run_agent(
        dm,
        "start a coding thread for me under a Sonnet 5.5 subagent, call it tree drawing".into(),
        "gemini".into(),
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
    wait_idle(&api, dm).await;
    let msgs = messages(&api, dm);
    let turn = run_of(
        &msgs,
        "start a coding thread for me under a Sonnet 5.5 subagent, call it tree drawing",
    );
    assert!(
        turn_said(&msgs, turn, "has no model") && turn_said(&msgs, turn, "Use one of:"),
        "{msgs:?}"
    );
    assert!(!api
        .store
        .lock()
        .unwrap()
        .threads()
        .unwrap()
        .into_iter()
        .any(|t| t.parent_id == Some(dm)));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A lead whose reply ends while a thread it started still runs is idle, not one open turn held for
/// the thread, so the person's next message runs at once; the thread's result comes back as a turn of its own once it
/// settles.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_lead_whose_reply_ends_waits_idle_and_its_threads_result_comes_back_as_its_own_turn() {
    let dir = scratch("seq-journey-lead-waits-idle");
    std::fs::create_dir_all(dir.join("project")).unwrap();
    let project = canonical(&dir.join("project"));
    let (_live, api) = boot_connected(&dir, detected(&dir, &[]), Arc::new(seq_shell::NoEvents));
    let lead = lead(&api, &project);
    let run = |prompt: &str| {
        api.run_agent(
            lead,
            prompt.into(),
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
    };
    // The thread streams until the test is done with it running (60 s at most).
    let release = dir.join("release");
    run(&format!("LEAVE STREAM 120 500 UNTIL {}", release.display()))
        .await
        .unwrap();
    let mut child = None;
    wait_for("the thread the lead started", || {
        child = api
            .thread_sessions(lead)
            .unwrap()
            .into_iter()
            .next()
            .map(|r| r.id);
        child.is_some()
    })
    .await;
    let child = child.unwrap();
    wait_idle(&api, lead).await;
    assert!(
        working(&api, child),
        "the lead's reply ended while its thread still runs: it is idle, not waiting the thread out"
    );

    // The person's next message is a turn now, not after the thread.
    run("which one is oldest").await.unwrap();
    wait_for("the person's next turn", || {
        api.store.lock().unwrap().turn_outcomes(lead).unwrap().len() == 2
    })
    .await;
    assert!(working(&api, child), "it ran while the thread still worked");
    std::fs::write(&release, "").unwrap();

    // The thread settles: its result is the lead's next turn.
    wait_idle(&api, child).await;
    wait_for("the thread's result as the lead's own turn", || {
        api.store.lock().unwrap().turn_outcomes(lead).unwrap().len() == 3
    })
    .await;
    // The app writes the wake prompt as one row; nothing streams it.
    let msgs = messages(&api, lead);
    assert!(
        msgs.iter()
            .any(|m| m.body.contains("The tasks you delegated have ended")),
        "{msgs:?}"
    );
    // The owner's own lead's thread holds the owner's words: Retry there still works.
    assert!(
        api.turn_retry(child).is_ok(),
        "the owner's child thread retries"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The turn that brings a lead its threads' results runs in the mode its own turn ran in, so a
/// Full access lead (a Pilot on full autonomy, or a chat the person ran in Full access) is never asked again there:
/// the same "Full access inherited" contract as its typed turns.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_full_access_leads_wake_turn_is_never_asked() {
    let dir = scratch("seq-journey-wake-full-access");
    std::fs::create_dir_all(dir.join("project")).unwrap();
    let project = canonical(&dir.join("project"));
    let (_live, api) = boot_connected(
        &dir,
        detected(&dir, &[("FAKE_WAKE_ASKS", "1".into())]),
        Arc::new(seq_shell::NoEvents),
    );
    let mate: sequence_core::teammates::Teammate = serde_json::from_value(json!({
        "id": "lead", "name": "Lead", "agent": "claude", "permission": "full_autonomy"
    }))
    .unwrap();
    api.store.lock().unwrap().put_teammate(&mate).unwrap();
    let dm = api
        .teammate_dm("lead".into(), Some(project.to_string_lossy().into_owned()))
        .unwrap()["thread_id"]
        .as_i64()
        .unwrap();
    let chat = lead(&api, &project);
    // The Pilot's DM is asked in the chat's Ask (full autonomy makes it Skip); the chat runs in Full access (Skip).
    // Changed contract (Dec 4, full auto): neither is asked. The DM is not a coding thread, so it only reads: its agent
    // CLI starts without its shell (claude::tests::a_run_outside_a_coding_thread_lists_no_shell_or_edit_tool), and the
    // hub refuses the shell ask this fake sends anyway, with no question
    // (approval::tests::a_run_that_only_reads_is_refused_every_write_ask_and_a_plan_turns_child_too).
    for (thread, mode, said) in [
        (dm, Mode::Ask, "wake tool deny"),
        (chat, Mode::Skip, "wake tool allow"),
    ] {
        let release = dir.join(format!("release-{thread}"));
        let never_asked = || {
            assert!(
                api.approvals_pending().is_empty(),
                "thread {thread}: a Full access lead's wake turn asked: {:?}",
                api.approvals_pending().first().map(|q| q.label())
            )
        };
        // The thread streams until the lead's reply has ended (60 s at most), so its result wakes the lead.
        api.run_agent(
            thread,
            format!("LEAVE STREAM 40 1500 UNTIL {}", release.display()),
            "claude".into(),
            mode,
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
        wait_for_saying(
            "the lead's reply to end while its thread runs",
            || {
                never_asked();
                !working(&api, thread)
            },
            || seen_by(&api, thread),
        )
        .await;
        std::fs::write(&release, "").unwrap();
        wait_for_saying(
            "the wake turn's tool, answered without asking",
            || {
                never_asked();
                wake_said(&api, thread, said)
            },
            || seen_by(&api, thread),
        )
        .await;
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A lead busy with the person's next turn when its threads settle gets their results queued; the
/// queued turn still runs in the mode the lead's delegating turn ran in, not the mode the queue is sent with.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_queued_wake_turn_keeps_the_leads_mode() {
    let dir = scratch("seq-journey-queued-wake-mode");
    std::fs::create_dir_all(dir.join("project")).unwrap();
    let project = canonical(&dir.join("project"));
    let (_live, api) = boot_connected(
        &dir,
        detected(&dir, &[("FAKE_WAKE_ASKS", "1".into())]),
        Arc::new(seq_shell::NoEvents),
    );
    let chat = lead(&api, &project);
    let run = |prompt: &str, mode: Mode| {
        api.run_agent(
            chat,
            prompt.into(),
            "claude".into(),
            mode,
            None,
            None,
            Some(project.to_string_lossy().into_owned()),
            None,
            None,
            None,
            quiet(),
        )
    };
    // Full access delegates; the person's next turn, sent in Ask, is still running when the thread settles.
    // Each stream runs until the test releases it (60 s at most): the thread once the person's turn runs, that turn
    // once the wake is queued behind it and its sender stands.
    let (thread_done, turn_done) = (dir.join("release-thread"), dir.join("release-turn"));
    let leave = format!("LEAVE STREAM 120 500 UNTIL {}", thread_done.display());
    run(&leave, Mode::Skip).await.unwrap();
    wait_idle(&api, chat).await;
    let turn = format!("STREAM 160 375 UNTIL {}", turn_done.display());
    run(&turn, Mode::Ask).await.unwrap();
    std::fs::write(&thread_done, "").unwrap();
    wait_for("the wake queued behind the person's turn", || {
        api.queue_list(chat).is_ok_and(|q| q.len() == 1)
    })
    .await;
    // The chat is closed: its queue goes from the back end, sent with the chat's Ask.
    let (sender, folder) = (api.clone(), project.to_string_lossy().into_owned());
    tokio::spawn(async move {
        let _ = sender
            .queue_send_unattended(
                chat,
                "claude".into(),
                Mode::Ask,
                None,
                None,
                Some(folder),
                None,
                || false,
            )
            .await;
    });
    std::fs::write(&turn_done, "").unwrap();
    wait_for(
        "the queued wake turn's tool, answered without asking",
        || {
            assert!(
                api.approvals_pending().is_empty(),
                "the queued wake turn asked: {:?}",
                api.approvals_pending().first().map(|q| q.label())
            );
            wake_said(&api, chat, "wake tool allow")
        },
    )
    .await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// A friend's prompt (a peer's run, every call of which asks the owner) that delegates keeps its seat when the
/// threads it started settle: the turn that brings it their results is still a friend's, so its tool call asks the
/// owner, never runs as the owner's own unattended turn on full auto.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_friends_wake_turn_still_asks_the_owner() {
    let dir = scratch("seq-journey-friend-wake");
    std::fs::create_dir_all(dir.join("project")).unwrap();
    let project = canonical(&dir.join("project"));
    let (_live, api) = boot_connected(
        &dir,
        detected(&dir, &[("FAKE_WAKE_ASKS", "1".into())]),
        Arc::new(seq_shell::NoEvents),
    );
    let chat = lead(&api, &project);
    let release = dir.join("release");
    // The friend's chat runs in Full access: a peer's seat asks the owner about every call all the same.
    let turn = seq_shell::Turn {
        thread_id: chat,
        prompt: format!("LEAVE STREAM 40 1500 UNTIL {}", release.display()),
        agent: "claude".into(),
        mode: Mode::Skip,
        model: None,
        effort: None,
        project: Some(project.to_string_lossy().into_owned()),
        unattended: false,
        role: None,
        peer: true,
        device: false,
        teammate: None,
        class: seq_usage::RunClass::ChatTurn,
    };
    seq_shell::start_turn(&api, turn, quiet(), None)
        .await
        .unwrap();
    // The owner lets the friend's delegation and its thread through; nothing has woken the lead yet.
    let allow_all = || {
        for q in api.hub.pending_requests() {
            api.hub
                .respond(&q.id, sequence_core::approval::Decision::Allow);
        }
    };
    wait_for_saying(
        "the friend's reply to end while its thread runs",
        || {
            allow_all();
            !working(&api, chat) && !api.thread_sessions(chat).unwrap().is_empty()
        },
        || seen_by(&api, chat),
    )
    .await;
    std::fs::write(&release, "").unwrap();
    let mut asked = None;
    wait_for_saying(
        "the friend's wake turn to ask the owner",
        || {
            assert!(
                !any_turn_said(&messages(&api, chat), "wake tool allow"),
                "a friend's wake turn ran its tool without asking the owner"
            );
            asked = api
                .hub
                .pending_requests()
                .into_iter()
                .find(|q| q.input["command"] == "git push");
            if asked.is_none() {
                allow_all();
            }
            asked.is_some()
        },
        || seen_by(&api, chat),
    )
    .await;
    let q = asked.unwrap();
    assert_eq!(
        wake_runs(&messages(&api, chat)),
        [q.run_id.as_str()],
        "one wake turn, the one asking the owner"
    );
    assert_eq!(
        api.hub.whose_run(&q.run_id),
        Some(sequence_core::approval::Whose::Friend),
        "the wake turn is a friend's run"
    );
    api.hub
        .respond(&q.id, sequence_core::approval::Decision::Deny);
    wait_for_saying(
        "the owner's no to reach the wake turn",
        || wake_said(&api, chat, "wake tool deny"),
        || seen_by(&api, chat),
    )
    .await;
    // The thread the friend's lead started holds the friend's words: Retry there never sends them as the owner's.
    let child = api.thread_sessions(chat).unwrap()[0].id;
    wait_idle(&api, child).await;
    assert!(
        api.turn_retry(child).is_err(),
        "a friend's child thread is retried as the owner's"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A friend's lead whose threads settle while the owner's own turn runs gets their results queued; the queued wake,
/// sent from the back end once the chat is closed, is still a friend's run and asks the owner.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_friends_queued_wake_turn_still_asks_the_owner() {
    let dir = scratch("seq-journey-friend-queued-wake");
    std::fs::create_dir_all(dir.join("project")).unwrap();
    let project = canonical(&dir.join("project"));
    let (_live, api) = boot_connected(
        &dir,
        detected(&dir, &[("FAKE_WAKE_ASKS", "1".into())]),
        Arc::new(seq_shell::NoEvents),
    );
    let chat = lead(&api, &project);
    let (thread_done, turn_done) = (dir.join("release-thread"), dir.join("release-turn"));
    let turn = seq_shell::Turn {
        thread_id: chat,
        prompt: format!("LEAVE STREAM 120 500 UNTIL {}", thread_done.display()),
        agent: "claude".into(),
        mode: Mode::Skip,
        model: None,
        effort: None,
        project: Some(project.to_string_lossy().into_owned()),
        unattended: false,
        role: None,
        peer: true,
        device: false,
        teammate: None,
        class: seq_usage::RunClass::ChatTurn,
    };
    seq_shell::start_turn(&api, turn, quiet(), None)
        .await
        .unwrap();
    let allow_all = || {
        for q in api.hub.pending_requests() {
            api.hub
                .respond(&q.id, sequence_core::approval::Decision::Allow);
        }
    };
    wait_for_saying(
        "the friend's reply to end while its thread runs",
        || {
            allow_all();
            !working(&api, chat) && !api.thread_sessions(chat).unwrap().is_empty()
        },
        || seen_by(&api, chat),
    )
    .await;
    // The owner's own turn runs when the thread settles, so the friend's wake queues behind it.
    api.run_agent(
        chat,
        format!("STREAM 160 375 UNTIL {}", turn_done.display()),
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
    std::fs::write(&thread_done, "").unwrap();
    wait_for_saying(
        "the friend's wake queued behind the owner's turn",
        || {
            allow_all();
            api.queue_list(chat).is_ok_and(|q| q.len() == 1)
        },
        || seen_by(&api, chat),
    )
    .await;
    let (sender, folder) = (api.clone(), project.to_string_lossy().into_owned());
    tokio::spawn(async move {
        let _ = sender
            .queue_send_unattended(
                chat,
                "claude".into(),
                Mode::Skip,
                None,
                None,
                Some(folder),
                None,
                || false,
            )
            .await;
    });
    std::fs::write(&turn_done, "").unwrap();
    let mut asked = None;
    wait_for_saying(
        "the friend's queued wake turn to ask the owner",
        || {
            assert!(
                !any_turn_said(&messages(&api, chat), "wake tool allow"),
                "a friend's queued wake turn ran its tool without asking the owner"
            );
            asked = api
                .hub
                .pending_requests()
                .into_iter()
                .find(|q| q.input["command"] == "git push");
            asked.is_some()
        },
        || seen_by(&api, chat),
    )
    .await;
    let q = asked.unwrap();
    assert_eq!(
        wake_runs(&messages(&api, chat)),
        [q.run_id.as_str()],
        "one queued wake turn, the one asking the owner"
    );
    assert_eq!(
        api.hub.whose_run(&q.run_id),
        Some(sequence_core::approval::Whose::Friend)
    );
    api.hub
        .respond(&q.id, sequence_core::approval::Decision::Deny);
    let _ = std::fs::remove_dir_all(&dir);
}
