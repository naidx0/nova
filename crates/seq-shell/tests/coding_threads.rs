//! Coding goes to coding threads wherever it starts. A
//! Pilot's own chat lists no shell or edit tool and a coding thread lists them all; the coding thread's Plan switch
//! reaches the run's arguments; a Pilot asked in a channel to fix a bug in a repository hands it to a coding thread in
//! a worktree of that repository, and the channel keeps only the Pilot's answer with that coding thread under it.
//! Every turn runs on fake Claude; `delegate` and `await` reach a real `seq_mcp::HarnessServer` through the test's
//! `seqd` shim (as in pilot_approvals.rs). Fake binaries only; no network, no real account.
#![cfg(unix)]
use seq_mcp::HarnessServer;
use seq_shell::live::{AppHarness, Live};
use seq_shell::{Api, Emit};
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::detect::DetectedCli;
use sequence_core::sync::Mutex;
use sequence_core::teammates::Teammate;
use sequence_core::threadstatus::ThreadStatus;
use sequence_core::Store;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

fn bin(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(name)
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::canonicalize(&dir).unwrap()
}

fn fake(dir: &Path, name: &str, env: &[(&str, String)]) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    let mut body = String::from("#!/bin/sh\n");
    for (k, v) in env {
        body.push_str(&format!("export {k}='{v}'\n"));
    }
    body.push_str(&format!("exec python3 '{}' \"$@\"\n", bin(name).display()));
    std::fs::write(&path, body).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// `seqd mcp --socket` for tests: names the run it was started for, then pipes the CLI's stdio to the app's socket.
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
                let v: Value = serde_json::from_str(&line).unwrap_or_default();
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

/// A Live and Api on fake Claude, its spawns logged to `<dir>/spawns.jsonl`.
fn boot(dir: &Path) -> (Arc<Live>, Arc<Api>) {
    let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
    // The person says yes to each card as it comes (the delegate's own ask among them).
    let yes = hub.clone();
    tokio::spawn(async move {
        while let Some(q) = asks.recv().await {
            yes.respond(&q.id, sequence_core::approval::Decision::Allow);
        }
    });
    let claude = fake(
        dir,
        "fake-claude",
        &[
            (
                "FAKE_SPAWN_LOG",
                dir.join("spawns.jsonl").to_string_lossy().into_owned(),
            ),
            (
                "FAKE_PROMPT_LOG",
                dir.join("prompts.jsonl").to_string_lossy().into_owned(),
            ),
        ],
    );
    let detected = vec![DetectedCli {
        kind: "claude".into(),
        name: "claude".into(),
        path: claude,
    }];
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let runs = Arc::new(sequence_core::runs::RunRegistry::default());
    let socket = dir.join("harness.sock");
    let live = Live::new_in(
        store.clone(),
        hub,
        runs.clone(),
        socket.clone(),
        seqd(dir),
        Arc::new(seq_shell::NoEvents),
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
        events: Arc::new(seq_shell::NoEvents),
        live: Default::default(),
    });
    api.live.set(live.clone()).ok();
    live.api.set(Arc::downgrade(&api)).ok();
    (live, api)
}

fn quiet() -> Emit {
    Arc::new(|_| false)
}

fn pilot(api: &Api, id: &str, name: &str) -> Teammate {
    let t: Teammate =
        serde_json::from_value(serde_json::json!({ "id": id, "name": name, "agent": "claude" }))
            .unwrap();
    api.store.lock().unwrap().put_teammate(&t).unwrap();
    t
}

/// The argv of every session spawn of fake Claude so far (one-shot calls left out).
fn sessions(dir: &Path) -> Vec<Vec<String>> {
    std::fs::read_to_string(dir.join("spawns.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .map(|v| {
            v["argv"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| a.as_str().unwrap().to_string())
                .collect::<Vec<_>>()
        })
        .filter(|a| a.iter().any(|x| x == "--permission-prompt-tool"))
        .collect()
}

fn denied(argv: &[String]) -> Vec<String> {
    argv.iter()
        .position(|a| a == "--disallowedTools")
        .map(|i| argv[i + 1].split(',').map(String::from).collect())
        .unwrap_or_default()
}

async fn wait_for(what: &str, mut want: impl FnMut() -> bool) {
    for _ in 0..1200 {
        if want() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("timed out waiting for {what}");
}

async fn turn(api: &Api, thread: i64, prompt: &str, folder: &Path, teammate: Option<&str>) {
    api.run_agent(
        thread,
        prompt.into(),
        "claude".into(),
        Mode::Skip,
        None,
        None,
        Some(folder.to_string_lossy().into_owned()),
        None,
        None,
        teammate.map(String::from),
        quiet(),
    )
    .await
    .unwrap();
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

const WRITES: [&str; 6] = [
    "Bash",
    "Edit",
    "MultiEdit",
    "Write",
    "NotebookEdit",
    "PowerShell",
];

/// A Pilot's own chat run lists no shell or edit tool; a coding thread's run lists every one. Rewritten (a plan
/// mode the person never set up must not appear): a coding thread's runs carry no
/// plan mode, turn after turn, even where an earlier build kept its Plan switch on. Was
/// a_pilots_own_chat_lists_no_write_tools_and_a_coding_thread_does_with_plan_in_its_args.
#[tokio::test]
async fn a_pilots_own_chat_lists_no_write_tools_and_a_coding_threads_runs_carry_no_plan_mode() {
    let dir = scratch("seq-coding-tools");
    let work = dir.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let (_live, api) = boot(&dir);
    let lead = pilot(&api, "lead", "Lead");
    let own = seq_shell::dm::open(
        &api.store.lock().unwrap(),
        &lead,
        Some(&work.to_string_lossy()),
    )
    .unwrap();
    turn(&api, own, "What does this project do?", &work, Some("lead")).await;
    let pilot_run = sessions(&dir).pop().expect("the Pilot's run spawned");
    for t in WRITES {
        assert!(
            denied(&pilot_run).iter().any(|d| d == t),
            "{t}: {pilot_run:?}"
        );
    }
    assert!(
        !denied(&pilot_run).iter().any(|d| d == "Read"),
        "{pilot_run:?}"
    );

    let coding = api
        .store
        .lock()
        .unwrap()
        .create_thread_as(
            "Fix login",
            "claude",
            None,
            "chat",
            Some(&work.to_string_lossy()),
        )
        .unwrap();
    turn(&api, coding, "Fix the login bug.", &work, None).await;
    let coding_run = sessions(&dir).pop().unwrap();
    for t in WRITES {
        assert!(
            !denied(&coding_run).iter().any(|d| d == t),
            "{t}: {coding_run:?}"
        );
    }
    let plan_mode = |argv: &[String]| {
        argv.windows(2)
            .any(|w| w[0] == "--permission-mode" && w[1] == "plan")
    };
    assert!(!plan_mode(&coding_run), "{coding_run:?}");

    // The key RT's switch kept, on: nothing reads it any more.
    api.store
        .lock()
        .unwrap()
        .set_kv(&format!("thread.plan.{coding}"), "1")
        .unwrap();
    turn(&api, coding, "Now the signup page.", &work, None).await;
    turn(&api, coding, "And the footer.", &work, None).await;
    let all = sessions(&dir);
    assert!(all.len() >= 2, "control: the runs spawned: {all:?}");
    for argv in &all {
        assert!(!plan_mode(argv), "no run in plan mode: {argv:?}");
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// Every user message fake Claude read on its stdin so far, in order.
fn prompts(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join("prompts.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| v["text"].as_str().map(String::from))
        .collect()
}

/// Context sits under the right heading (DECISIONS "One Details panel"): Context's
/// Compact context runs the CLI's own compaction. A coding thread's `/compact` reaches Claude Code as its slash command,
/// bare, with no preamble, history or memory packed around it, so the CLI compacts the session it holds. Control: the
/// turn before it is packed as ever.
#[tokio::test]
async fn a_coding_threads_compact_reaches_claude_code_bare() {
    let dir = scratch("seq-coding-compact");
    let work = dir.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let (_live, api) = boot(&dir);
    let coding = api
        .store
        .lock()
        .unwrap()
        .create_thread_as(
            "Fix login",
            "claude",
            None,
            "chat",
            Some(&work.to_string_lossy()),
        )
        .unwrap();
    turn(&api, coding, "Fix the login bug.", &work, None).await;
    let first = prompts(&dir);
    assert!(
        first
            .last()
            .is_some_and(|p| p != "Fix the login bug." && p.contains("Fix the login bug.")),
        "control: a turn is packed: {first:?}"
    );
    turn(&api, coding, seq_providers::COMPACT, &work, None).await;
    let all = prompts(&dir);
    assert_eq!(
        all.last().map(String::as_str),
        Some("/compact"),
        "the CLI reads its own command, bare: {all:?}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

fn git(dir: &Path, args: &[&str]) {
    let mut c = std::process::Command::new("git");
    sequence_core::process::hide_console(&mut c);
    let ok = c
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

/// Asked in a channel with no folder to fix a bug in a repository, a Pilot hands it to a coding thread: the thread is
/// made under the Pilot's own chat in a worktree of that repository and runs, the Pilot's own chat keeps the handoff,
/// and the channel keeps only the person's line and the Pilot's answer, with the coding thread as that answer's card.
#[tokio::test]
async fn a_pilot_asked_in_a_channel_hands_the_fix_to_a_coding_thread_in_that_repo() {
    let dir = scratch("seq-coding-handoff");
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::write(repo.join("login.js"), "export const login = () => fasle;\n").unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let (_live, api) = boot(&dir);
    pilot(&api, "lead", "Lead");
    let channel = {
        let s = api.store.lock().unwrap();
        let t = s
            .create_thread_as("site", "claude", None, "project", None)
            .unwrap();
        s.add_thread_person(t, "me", "Rae").unwrap();
        s.add_thread_teammate(t, "lead", "me").unwrap();
        t
    };
    let ask = format!(
        "@Lead fix the login bug in {repo}.\nHANDOFF Lead: {repo} | Fix the login bug in login.js.\nSAY Lead: Fixed in a coding thread: login returns false no more.",
        repo = repo.display()
    );
    let chat = sequence_core::groupchat::chat_id_of(channel);
    let emit: seq_shell::team::MemberEmit = Arc::new(|_, _| {});
    let replies = api
        .group_chat_turn(
            chat,
            channel,
            "me".into(),
            ask.clone(),
            vec![],
            emit,
            || None,
        )
        .await
        .unwrap();
    assert!(replies.iter().all(|r| r.kind != "error"), "{replies:?}");

    let s = api.store.lock().unwrap();
    let own = seq_shell::dm::dm_thread(&s, "lead").expect("Lead's own chat");
    let pilot_run = sessions(&dir)
        .into_iter()
        .next()
        .expect("Lead's run spawned first");
    assert!(
        denied(&pilot_run).iter().any(|d| d == "Write"),
        "Lead's run lists no edit tool: {pilot_run:?}"
    );
    let coding: Vec<_> = s
        .threads()
        .unwrap()
        .into_iter()
        .filter(|t| t.parent_id == Some(own) && t.kind == "chat")
        .collect();
    assert_eq!(
        coding.len(),
        1,
        "one coding thread under Lead's own chat: {coding:?}"
    );
    let coding = &coding[0];
    assert_eq!(
        coding.project.as_deref(),
        Some(repo.to_string_lossy().as_ref()),
        "it works in the repository the person named"
    );
    // Made from the repository; its folder is let go once a run that changed nothing ends.
    let (wt, from) = s
        .thread_worktree(coding.id)
        .unwrap()
        .expect("the coding thread had its own worktree");
    assert_eq!(from, repo.to_string_lossy(), "{wt}");
    assert!(
        s.messages(coding.id, 0, 100)
            .unwrap()
            .iter()
            .any(|m| m.role == "agent" && m.kind == "text"),
        "the coding thread ran"
    );
    assert!(
        s.messages(own, 0, 500)
            .unwrap()
            .iter()
            .any(|m| m.kind == "step" && m.body.contains("Started a thread")),
        "Lead's own chat keeps the handoff"
    );

    let rows = s.messages(channel, 0, 500).unwrap();
    let authors: std::collections::HashMap<i64, String> =
        s.message_authors(channel).unwrap().into_iter().collect();
    let work: Vec<_> = rows
        .iter()
        .filter(|r| r.role == "agent" || matches!(r.kind.as_str(), "step" | "event" | "handoff"))
        .collect();
    assert!(
        work.is_empty(),
        "no run step or thinking in the channel: {work:?}"
    );
    let answers: Vec<_> = rows
        .iter()
        .filter(|r| authors.get(&r.id).map(String::as_str) == Some("mate:lead"))
        .collect();
    assert_eq!(answers.len(), 1, "{rows:?}");
    assert_eq!(
        answers[0].body,
        "Fixed in a coding thread: login returns false no more."
    );
    assert_eq!(
        sequence_core::groupchat::room_coding(&s, answers[0].id),
        vec![coding.id],
        "the answer's card is the coding thread"
    );
    let card = sequence_core::sessions::row(&s, None, coding.id).expect("its card");
    assert_eq!(
        (card.title.as_str(), card.agent.as_str()),
        (coding.title.as_str(), "claude")
    );
    let person = rows.iter().find(|r| r.role == "user").unwrap();
    assert!(sequence_core::groupchat::room_coding(&s, person.id).is_empty());
    drop(s);
    std::fs::remove_dir_all(&dir).ok();
}
