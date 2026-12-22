//! Drives each transport against a fake binary in tests/fixtures/fake-bins. No real CLI, no account.
use seq_providers::{
    acp, claude, codex, pi, AccountEnv, AgentEvent, Decision, LimitSink, LoginFlow, McpServerSpec,
    Session, SessionSpec,
};
use std::path::PathBuf;
use std::time::Duration;

fn bin(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(format!("{name}{}", if cfg!(windows) { ".cmd" } else { "" }))
}

fn account(provider: &str, var: &str) -> (AccountEnv, tempdir::Dir) {
    let d = tempdir::Dir::new(provider);
    let a = AccountEnv {
        account_id: format!("acc_{provider}"),
        provider: provider.into(),
        config_dir: d.0.clone(),
        env: vec![(var.into(), d.0.to_string_lossy().into())].into(),
    };
    (a, d)
}

mod tempdir {
    pub struct Dir(pub std::path::PathBuf);
    impl Dir {
        pub fn new(tag: &str) -> Self {
            let p =
                std::env::temp_dir().join(format!("seqp-{tag}-{}-{}", std::process::id(), rand()));
            std::fs::create_dir_all(&p).unwrap();
            Dir(p)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    /// The time, then a count that makes the name this test's own: the clock ticks in microseconds on macOS, two tests
    /// starting in one tick took the same directory, and the first to finish removed it under the other's fake CLI.
    fn rand() -> u128 {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        (now << 32) | u128::from(n)
    }
}

/// Read events until `stop` matches; returns everything seen.
async fn until(s: &mut dyn Session, stop: impl Fn(&AgentEvent) -> bool) -> Vec<AgentEvent> {
    let mut seen = vec![];
    loop {
        // wait: each event ends the wait the moment it arrives; the bound only catches a hung fake CLI. 10 s was hit by a
        // cold Python fake on a machine running several cargo builds (ticket 857).
        let ev = tokio::time::timeout(Duration::from_secs(60), s.events().recv())
            .await
            .expect("timed out waiting for event")
            .expect("event stream closed");
        let done = stop(&ev);
        seen.push(ev);
        if done {
            return seen;
        }
    }
}

fn text(evs: &[AgentEvent]) -> String {
    evs.iter()
        .filter_map(|e| match e {
            AgentEvent::Text { delta, .. } => Some(delta.as_str()),
            _ => None,
        })
        .collect()
}

fn captured_args(path: PathBuf) -> Vec<String> {
    // Only a bound for a CLI that never starts: a cold Python on a loaded machine takes seconds, and the wait ends the moment the file is there.
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while !path.is_file() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    std::fs::read_to_string(path)
        .expect("fake CLI records the exact spawned argv")
        .lines()
        .map(str::to_owned)
        .collect()
}

#[tokio::test]
async fn selected_model_and_effort_reach_claude_and_codex_process_args() {
    let cases = [
        (
            "claude",
            "CLAUDE_CONFIG_DIR",
            "claude-sonnet-4-6",
            "high",
            "fake-claude",
        ),
        (
            "codex",
            "CODEX_HOME",
            "gpt-5.5-codex",
            "xhigh",
            "fake-codex",
        ),
    ];
    for (provider, home_var, model, effort, executable) in cases {
        let (mut acct, d) = account(provider, home_var);
        let capture = d.0.join("spawn-args.txt");
        acct.env.push((
            "FAKE_ARG_CAPTURE".into(),
            capture.to_string_lossy().into_owned(),
        ));
        let registry = sequence_core::providers::registry();
        let mut spec = SessionSpec::new(bin(executable), acct);
        spec.args = registry
            .provider(provider)
            .unwrap()
            .args(model, Some(effort));
        match provider {
            "claude" => {
                let mut session = claude::ClaudeSession::start(spec).await.unwrap();
                let args = captured_args(capture);
                assert!(
                    args.windows(2).any(|w| w == ["--model", model]),
                    "Claude model args: {args:?}"
                );
                assert!(
                    args.windows(2).any(|w| w == ["--effort", effort]),
                    "Claude effort args: {args:?}"
                );
                session.close().await;
            }
            _ => {
                let mut session = codex::CodexSession::start(spec).await.unwrap();
                let args = captured_args(capture);
                assert!(args.iter().any(|a| a == "-c"));
                let model_arg = format!("model={model}");
                let effort_arg = format!("model_reasoning_effort={effort}");
                assert!(args.contains(&model_arg), "Codex model args: {args:?}");
                assert!(args.contains(&effort_arg), "Codex effort args: {args:?}");
                session.close().await;
            }
        }
    }
}

#[tokio::test]
async fn a_model_named_like_a_speed_is_passed_intact_without_enabling_fast_mode() {
    let model = "seq-speed:fast";
    assert!(sequence_core::providers::safe_model_id(model));
    let (mut acct, d) = account("claude", "CLAUDE_CONFIG_DIR");
    let capture = d.0.join("model-args.txt");
    acct.env
        .push(("FAKE_ARG_CAPTURE".into(), capture.to_string_lossy().into()));
    let mut spec = SessionSpec::new(bin("fake-claude"), acct);
    spec.args = vec!["--model".into(), model.into()];
    let mut session = claude::ClaudeSession::start(spec).await.unwrap();
    let args = captured_args(capture);
    session.close().await;
    assert!(args.windows(2).any(|pair| pair == ["--model", model]));
    assert!(!args.iter().any(|arg| arg == "--settings"));
    assert!(!sequence_core::providers::safe_model_id(
        &seq_providers::speed_arg("fast")
    ));
}

/// A picked speed reaches each CLI the way it takes one: Claude Code as `fastMode` in its one `--settings`, Codex as
/// `serviceTier` on `thread/start`. The `seq-speed=` ask is never an argument either CLI sees. Control: with no ask,
/// neither carries a speed, so the CLI keeps its own default and nothing costs more.
#[tokio::test]
async fn a_picked_speed_reaches_claude_as_fast_mode_and_codex_as_its_service_tier() {
    for asked in [true, false] {
        let (mut acct, d) = account("claude", "CLAUDE_CONFIG_DIR");
        let capture = d.0.join("claude-args.txt");
        acct.env
            .push(("FAKE_ARG_CAPTURE".into(), capture.to_string_lossy().into()));
        let mut spec = SessionSpec::new(bin("fake-claude"), acct);
        spec.args = vec!["--model".into(), "opus".into()];
        if asked {
            spec.args.push(seq_providers::speed_arg("fast"));
        }
        let mut session = claude::ClaudeSession::start(spec).await.unwrap();
        let args = captured_args(capture);
        session.close().await;
        assert!(
            !args
                .iter()
                .any(|a| a.starts_with(seq_providers::SPEED_MARK)),
            "never an argument: {args:?}"
        );
        assert_eq!(
            args.iter().filter(|a| *a == "--settings").count(),
            usize::from(asked),
            "{args:?}"
        );
        let fast = args
            .windows(2)
            .find(|w| w[0] == "--settings")
            .map(|w| serde_json::from_str::<serde_json::Value>(&w[1]).unwrap()["fastMode"].clone());
        assert_eq!(fast, asked.then(|| serde_json::json!(true)), "{args:?}");

        let (mut acct, d) = account("codex", "CODEX_HOME");
        let (capture, start) = (d.0.join("codex-args.txt"), d.0.join("start.json"));
        acct.env
            .push(("FAKE_ARG_CAPTURE".into(), capture.to_string_lossy().into()));
        acct.env
            .push(("FAKE_CODEX_START".into(), start.to_string_lossy().into()));
        let mut spec = SessionSpec::new(bin("fake-codex"), acct);
        spec.args = vec!["-c".into(), "model=gpt-6.1-sol".into()];
        if asked {
            spec.args.push(seq_providers::speed_arg("priority"));
        }
        let resume = codex::thread_resume_params(&spec, "previous");
        let mut session = codex::CodexSession::start(spec).await.unwrap();
        let args = captured_args(capture);
        let params: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&start).unwrap()).unwrap();
        session.close().await;
        assert!(
            !args
                .iter()
                .any(|a| a.starts_with(seq_providers::SPEED_MARK)),
            "never an argument: {args:?}"
        );
        assert_eq!(resume.get("serviceTier"), params.get("serviceTier"));
        assert_eq!(
            params.get("serviceTier"),
            asked.then(|| serde_json::json!("priority")).as_ref(),
            "{params}"
        );
    }
}

#[tokio::test]
async fn grok_home_is_cleared_unless_selected_for_the_account() {
    if std::env::var_os("SEQ_GROK_HOME_TEST").is_none() {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        sequence_core::process::hide_console(&mut child);
        let status = child
            .args([
                "--exact",
                "grok_home_is_cleared_unless_selected_for_the_account",
            ])
            .env("SEQ_GROK_HOME_TEST", "1")
            .env("GROK_HOME", "inherited-sentinel")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }

    for selected in [None, Some("selected-grok-home")] {
        let (mut acct, dir) = account("claude", "CLAUDE_CONFIG_DIR");
        let capture = dir.0.join("homes.json");
        acct.env
            .push(("FAKE_HOME_CAPTURE".into(), capture.to_string_lossy().into()));
        if let Some(home) = selected {
            acct.env.push(("GROK_HOME".into(), home.into()));
        }
        let mut session = claude::ClaudeSession::start(SessionSpec::new(bin("fake-claude"), acct))
            .await
            .unwrap();
        session.prompt("hello").await.unwrap();
        until(&mut session, is_done).await;
        let captured: serde_json::Value =
            serde_json::from_slice(&std::fs::read(capture).unwrap()).unwrap();
        assert_eq!(captured["GROK_HOME"].as_str(), selected);
        assert_eq!(captured["CLAUDE_CONFIG_DIR"].as_str(), dir.0.to_str());
        session.close().await;
    }
}

#[tokio::test]
async fn run_token_never_reaches_provider_process_for_any_transport() {
    for (provider, executable) in [
        ("claude", "fake-claude"),
        ("codex", "fake-codex"),
        ("gemini", "fake-acp"),
        ("opencode", "fake-acp"),
        ("pi", "fake-pi"),
    ] {
        let (mut acct, dir) = account(provider, "HOME");
        let probe = dir.0.join("run-token-probe.txt");
        let args = dir.0.join("provider-args.txt");
        acct.env
            .push(("seq_run_token".into(), "scoped-child-only".into()));
        acct.env
            .push(("FAKE_TOKEN_PROBE".into(), probe.to_string_lossy().into()));
        acct.env
            .push(("FAKE_ARG_CAPTURE".into(), args.to_string_lossy().into()));
        let spec = SessionSpec::new(bin(executable), acct);
        let mut session: Box<dyn Session> = match provider {
            "claude" => Box::new(claude::ClaudeSession::start(spec).await.unwrap()),
            "codex" => Box::new(codex::CodexSession::start(spec).await.unwrap()),
            "pi" => Box::new(pi::PiSession::start(spec).await.unwrap()),
            _ => Box::new(acp::AcpSession::start(spec).await.unwrap()),
        };
        // A bound for a CLI that never starts, not a pace: the wait ends when the probe is there (the fake writes it whole).
        tokio::time::timeout(Duration::from_secs(30), async {
            while !probe.exists() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("fake provider recorded its environment");
        assert_eq!(
            std::fs::read_to_string(&probe)
                .unwrap_or_else(|e| panic!("{provider} probe {} missing: {e}", probe.display())),
            "False",
            "{provider}"
        );
        assert!(
            !std::fs::read_to_string(args)
                .unwrap()
                .contains("scoped-child-only"),
            "{provider} arguments must not contain the run token"
        );
        session.close().await;
    }
}
fn is_done(e: &AgentEvent) -> bool {
    matches!(e, AgentEvent::Done { .. })
}
fn approval_id(evs: &[AgentEvent]) -> String {
    evs.iter()
        .find_map(|e| match e {
            AgentEvent::Approval { id, .. } => Some(id.clone()),
            _ => None,
        })
        .expect("approval event")
}

#[tokio::test]
async fn pi_handled_settles_once_and_started_and_queued_wait_for_text() {
    let (acct, _d) = account("pi", "PI_CODING_AGENT_DIR");
    let mut s = pi::PiSession::start(SessionSpec::new(bin("fake-pi"), acct))
        .await
        .unwrap();
    for message in ["/handled", "started", "/handled-settled", "queued"] {
        s.prompt(message).await.unwrap();
        let events = tokio::time::timeout(Duration::from_secs(3), until(&mut s, is_done))
            .await
            .expect("Pi command did not settle");
        if message.starts_with("/handled") {
            assert!(text(&events).is_empty());
        } else {
            assert_eq!(text(&events), format!("pi got: {message}"));
        }
    }
    s.close().await;
}

#[tokio::test]
async fn pi_cancels_unsupported_blocking_dialogs() {
    let (acct, _d) = account("pi", "PI_CODING_AGENT_DIR");
    let mut s = pi::PiSession::start(SessionSpec::new(bin("fake-pi"), acct))
        .await
        .unwrap();
    for method in ["select", "input", "editor"] {
        s.prompt(method).await.unwrap();
        let events = tokio::time::timeout(Duration::from_secs(3), until(&mut s, is_done))
            .await
            .expect("Pi dialog was not answered");
        assert_eq!(text(&events), format!("pi got: cancelled {method}"));
    }
    s.close().await;
}

/// Pi's RPC transport: the launch owns `--mode rpc` and the session switch, a prompt streams text and
/// usage to Done, Stop aborts a held turn, command failures surface, and a mid-turn process exit closes as Exit.
#[tokio::test]
async fn pi_rpc_session_streams_completes_cancels_and_fails() {
    let (mut acct, d) = account("pi", "PI_CODING_AGENT_DIR");
    let capture = d.0.join("pi-args.txt");
    let rpc_capture = d.0.join("pi-rpc.jsonl");
    acct.env
        .push(("FAKE_ARG_CAPTURE".into(), capture.to_string_lossy().into()));
    acct.env.push((
        "FAKE_PI_CAPTURE_RPC".into(),
        rpc_capture.to_string_lossy().into(),
    ));
    let registry = sequence_core::providers::registry();
    let mut spec = SessionSpec::new(bin("fake-pi"), acct);
    spec.args = registry
        .provider("pi")
        .unwrap()
        .args("other/small", Some("high"));
    assert_eq!(
        spec.args,
        ["seq-pi:model=other/small", "seq-pi:effort=high"]
    );
    let mut s = pi::PiSession::start(spec).await.unwrap();
    assert_eq!(s.id().as_deref(), Some("/tmp/pi-session-1.jsonl"));
    assert_eq!(captured_args(capture), ["--mode", "rpc"]);
    let rpc: Vec<serde_json::Value> = std::fs::read_to_string(&rpc_capture)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert!(
        rpc.iter().any(|r| r["type"] == "set_model"
            && r["provider"] == "other"
            && r["modelId"] == "small"),
        "{rpc:?}"
    );
    assert!(
        rpc.iter()
            .any(|r| r["type"] == "set_thinking_level" && r["level"] == "high"),
        "{rpc:?}"
    );

    s.prompt("think and use a tool").await.unwrap();
    let evs = until(&mut s, is_done).await;
    assert!(
        text(&evs).contains("pi got: think and use a tool"),
        "{evs:?}"
    );
    assert!(evs.iter().any(|e| matches!(e, AgentEvent::Thinking { .. })));
    assert!(evs.iter().any(|e| matches!(
        e,
        AgentEvent::Step {
            status: sequence_core::StepStatus::Done,
            exit_code: Some(0),
            ..
        }
    )));
    assert!(evs.iter().any(|e| matches!(
        e,
        AgentEvent::Usage {
            input_tokens: 11,
            output_tokens: 7,
            reasoning_tokens: 3,
            ..
        }
    )));

    s.prompt("hold").await.unwrap();
    s.interrupt().await.unwrap();
    let evs = until(&mut s, is_done).await;
    assert!(evs.iter().all(|e| !matches!(e, AgentEvent::Text { .. })));

    s.prompt("approve").await.unwrap();
    let evs = until(&mut s, |e| matches!(e, AgentEvent::Approval { .. })).await;
    let approval = approval_id(&evs);
    assert_eq!(approval, "ui-1");
    s.respond(&approval, Decision::Allow).await.unwrap();
    let evs = until(&mut s, is_done).await;
    assert!(text(&evs).contains("pi got: approved action"), "{evs:?}");

    s.prompt("fail").await.unwrap();
    let evs = until(&mut s, is_done).await;
    assert!(
        evs.iter().any(|e| matches!(
            e,
            AgentEvent::Error { message } if message == "fake pi turn failed"
        )),
        "{evs:?}"
    );

    let err = s.prompt("rpc-error").await.unwrap_err().to_string();
    assert!(err.contains("fake pi command failure"), "{err}");

    let forked = s.fork().await.unwrap();
    assert_eq!(forked, "/tmp/pi-session-1-fork-1.jsonl");
    assert_eq!(s.id().as_deref(), Some(forked.as_str()));
    s.close().await;

    let (acct2, _) = account("pi", "PI_CODING_AGENT_DIR");
    let mut crashed = pi::PiSession::start(SessionSpec::new(bin("fake-pi"), acct2))
        .await
        .unwrap();
    crashed.prompt("crash").await.unwrap();
    let evs = until(&mut crashed, |e| matches!(e, AgentEvent::Exit { .. })).await;
    assert!(text(&evs).contains("partial"));
    assert!(evs.iter().all(|e| !matches!(e, AgentEvent::Done { .. })));
}

#[tokio::test]
async fn claude_prompt_approval_interrupt_fork() {
    let (acct, d) = account("claude", "CLAUDE_CONFIG_DIR");
    let mut s = claude::ClaudeSession::start(SessionSpec::new(bin("fake-claude"), acct))
        .await
        .unwrap();
    s.prompt("hello").await.unwrap();
    let evs = until(&mut s, is_done).await;
    assert_eq!(s.id().as_deref(), Some("claude-s1"));
    assert!(
        text(&evs).contains(&format!("config_dir={}", d.0.display())),
        "account env reaches the CLI"
    );
    assert!(
        evs.iter().any(|e| matches!(
            e,
            AgentEvent::Usage {
                input_tokens: 10,
                output_tokens: 5,
                reasoning_tokens: 2,
                ..
            }
        )),
        "Claude's thinking break-out reaches the usage event: {evs:?}"
    );

    s.prompt("please approve").await.unwrap();
    let evs = until(&mut s, |e| matches!(e, AgentEvent::Approval { .. })).await;
    let id = approval_id(&evs);
    s.respond(&id, Decision::Deny).await.unwrap();
    let evs = until(&mut s, is_done).await;
    assert!(evs.iter().any(|e| matches!(
        e,
        AgentEvent::ApprovalResolved {
            decision: Decision::Deny,
            ..
        }
    )));
    assert!(text(&evs).contains("tool deny"));
    assert!(
        s.respond(&id, Decision::Allow).await.is_err(),
        "an answered approval cannot be answered twice"
    );

    s.interrupt().await.unwrap();
    until(&mut s, is_done).await;

    let fork = s.fork().await.unwrap();
    assert_eq!(fork, "claude-s1-fork");
    s.close().await;
}

/// ui-wave2 slice 6: a skill the agent loads reaches the chat as one "Used skill" step with the skill's name, running then
/// done, in both shapes the CLI's Skill tool has sent (`{"skill": name}`, and the older `{"command": name}`).
/// docs/genui-plan.md slice 5b: an allowed `AskUserQuestion` hands the CLI its questions back with the person's
/// answers; any other message on an Allow changes nothing.
#[tokio::test]
async fn claude_takes_a_vendor_asks_answers_as_its_updated_input() {
    let (mut acct, d) = account("claude", "CLAUDE_CONFIG_DIR");
    let input = serde_json::json!({"questions": [{"question": "Which plan?", "options": [{"label": "Pro"}, {"label": "Team"}]}]});
    let asks = d.0.join("asks.json");
    let calls = serde_json::json!([["AskUserQuestion", input], ["AskUserQuestion", input]]);
    std::fs::write(&asks, calls.to_string()).unwrap();
    acct.env
        .push(("FAKE_ASKS_FILE".into(), asks.to_string_lossy().into()));
    let mut s = claude::ClaudeSession::start(SessionSpec::new(bin("fake-claude"), acct))
        .await
        .unwrap();
    let mut updated = input.clone();
    updated["answers"] = serde_json::json!({"Which plan?": "Team"});
    s.prompt("hello").await.unwrap();
    let evs = until(&mut s, |e| matches!(e, AgentEvent::Approval { .. })).await;
    s.respond_with(
        &approval_id(&evs),
        Decision::Allow,
        Some(&updated.to_string()),
    )
    .await
    .unwrap();
    let first = until(&mut s, |e| matches!(e, AgentEvent::Approval { .. })).await;
    s.respond_with(
        &approval_id(&first),
        Decision::Allow,
        Some("{\"answers\":{},\"questions\":[]}"),
    )
    .await
    .unwrap();
    let (first, second) = (text(&first), text(&until(&mut s, is_done).await));
    let got = first.split(" answers 0: ").nth(1).expect(&first);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(got.trim()).unwrap(),
        updated
    );
    assert!(
        second.contains(" call 1 AskUserQuestion: allow"),
        "{second}"
    );
    assert!(
        !second.contains(" answers 1:"),
        "other questions are never taken as the input: {second}"
    );
    s.close().await;
}

#[tokio::test]
async fn claude_skill_use_is_a_used_skill_step_with_its_name() {
    let (acct, _d) = account("claude", "CLAUDE_CONFIG_DIR");
    let mut s = claude::ClaudeSession::start(SessionSpec::new(bin("fake-claude"), acct))
        .await
        .unwrap();
    s.prompt(
        "SKILL impeccable
SKILLCMD review",
    )
    .await
    .unwrap();
    let evs = until(&mut s, is_done).await;
    let skills: Vec<(String, String, String)> = evs
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Step {
                label,
                target,
                status,
                ..
            } if label == "Used skill" => {
                Some((label.clone(), target.clone(), format!("{status:?}")))
            }
            _ => None,
        })
        .collect();
    let want = |t: &str, st: &str| ("Used skill".to_string(), t.to_string(), st.to_string());
    assert_eq!(
        skills,
        vec![
            want("impeccable", "Running"),
            want("impeccable", "Done"),
            want("review", "Running"),
            want("review", "Done"),
        ]
    );
    s.close().await;
}

#[tokio::test]
async fn claude_lazy_init_fork_errors_before_a_turn_and_works_after() {
    let (acct, _d) = account("claude", "CLAUDE_CONFIG_DIR");
    let mut spec = SessionSpec::new(bin("fake-claude"), acct);
    spec.args.push("--lazy-init".into());
    let mut s = claude::ClaudeSession::start(spec).await.unwrap();
    assert_eq!(s.id(), None, "lazy init: no id before the first line");

    let t = std::time::Instant::now();
    let err = s.fork().await.expect_err("fork before any prompt");
    assert!(
        t.elapsed() < Duration::from_secs(3),
        "must fail fast, took {:?}",
        t.elapsed()
    );
    assert!(err.to_string().contains("before the first prompt"), "{err}");

    s.prompt("hello").await.unwrap();
    until(&mut s, is_done).await;
    assert_eq!(s.id().as_deref(), Some("claude-s1"));
    assert_eq!(s.fork().await.unwrap(), "claude-s1-fork");
    assert_eq!(s.id().as_deref(), Some("claude-s1-fork"));
    s.close().await;
}

/// A Claude that dies mid-turn ends with the end of its stderr on the Exit, as Codex and ACP do: the reason it died
/// (a sign-in it lost, a flag it refuses) is what the turn reports, not a bare "stopped".
#[tokio::test]
async fn a_claude_that_dies_mid_session_ends_with_its_stderr_tail() {
    let (mut acct, _d) = account("claude", "CLAUDE_CONFIG_DIR");
    acct.env.push(("FAKE_CRASH".into(), "1".into()));
    acct.env.push((
        "FAKE_CRASH_STDERR".into(),
        "Invalid API key - Please run /login".into(),
    ));
    let mut s = claude::ClaudeSession::start(SessionSpec::new(bin("fake-claude"), acct))
        .await
        .unwrap();
    s.prompt("hello").await.unwrap();
    let evs = until(&mut s, |e| matches!(e, AgentEvent::Exit { .. })).await;
    let tail = evs
        .iter()
        .find_map(|e| match e {
            AgentEvent::Exit { stderr_tail, .. } => Some(stderr_tail.clone()),
            _ => None,
        })
        .expect("the dead session ends with an Exit");
    assert!(
        tail.contains("Invalid API key"),
        "the Exit carries why the CLI died: {tail:?}"
    );
    s.close().await;
}

#[tokio::test]
async fn codex_failed_approval_write_does_not_consume_the_request() {
    let (acct, _d) = account("codex", "CODEX_HOME");
    let mut s = codex::CodexSession::start(SessionSpec::new(bin("fake-codex"), acct))
        .await
        .unwrap();
    s.prompt("approve").await.unwrap();
    let id = approval_id(&until(&mut s, |ev| matches!(ev, AgentEvent::Approval { .. })).await);
    s.close().await;
    until(&mut s, |ev| matches!(ev, AgentEvent::Exit { .. })).await;
    for _ in 0..2 {
        let err = s.respond(&id, Decision::Deny).await.unwrap_err();
        assert!(matches!(err, seq_providers::Error::Closed), "{err:?}");
    }
}

#[tokio::test]
async fn codex_completion_appends_only_a_proven_suffix() {
    let (acct, _d) = account("codex", "CODEX_HOME");
    let mut s = codex::CodexSession::start(SessionSpec::new(bin("fake-codex"), acct))
        .await
        .unwrap();
    s.prompt("complete streamed items").await.unwrap();
    let events = until(&mut s, is_done).await;
    s.close().await;
    assert_eq!(text(&events), "same\n\nhello\n\nwhole\n\nshown");
    assert!(events
        .iter()
        .any(|ev| matches!(ev, AgentEvent::Text { delta, phase: Some(_) } if delta == "lo")));
}

#[tokio::test]
async fn codex_app_server_turns_steer_interrupt_fork() {
    let (acct, d) = account("codex", "CODEX_HOME");
    let mut s = codex::CodexSession::start(SessionSpec::new(bin("fake-codex"), acct))
        .await
        .unwrap();
    assert_eq!(s.id().as_deref(), Some("thr_1"));
    s.prompt("hello").await.unwrap();
    let evs = until(&mut s, is_done).await;
    assert!(text(&evs).contains(&format!("codex_home={}", d.0.display())));

    s.prompt("approve then hold").await.unwrap();
    let evs = until(&mut s, |e| matches!(e, AgentEvent::Approval { .. })).await;
    s.respond(&approval_id(&evs), Decision::AllowAlways)
        .await
        .unwrap();
    s.steer("use rebase").await.unwrap();
    s.interrupt().await.unwrap();
    let evs = until(&mut s, is_done).await;
    let t = text(&evs);
    assert!(t.contains("decision=acceptForSession"), "{t}");
    assert!(t.contains("steered: use rebase"), "{t}");

    assert_eq!(s.fork().await.unwrap(), "thr_2");
    assert_eq!(s.id().as_deref(), Some("thr_2"));
    s.close().await;
}

/// "hold" keeps a chat's own turn open in fake-codex, and the prompt that names the chat quotes that request. The naming
/// turn must still answer: held, it kept its agent slot for the whole naming wait, and two such chats on a 4-slot
/// machine (the macOS runner) left neither chat's own turn a slot.
#[tokio::test]
async fn a_codex_naming_turn_answers_though_the_chat_it_names_holds() {
    let (acct, _d) = account("codex", "CODEX_HOME");
    let mut s = codex::CodexSession::start(SessionSpec::new(bin("fake-codex"), acct))
        .await
        .unwrap();
    let naming = sequence_core::naming::title_prompt("first thread hold", "");
    s.prompt(&naming).await.unwrap();
    let evs = until(&mut s, is_done).await;
    assert_eq!(text(&evs), "First Thread Hold", "{evs:?}");
    s.close().await;
}

/// Codex asks to run a tool of the `seq` server with an MCP elicitation. It reaches the host as the approval of
/// `mcp__seq__<tool>`, as Claude names it, and the host's answer goes back as an elicitation result: before, every such
/// request was declined at once as a failed step, so a Codex agent could not read the workspace or take a screenshot.
#[tokio::test]
async fn a_codex_seq_tool_call_is_asked_as_the_tool_and_answered_as_an_elicitation() {
    let (acct, _d) = account("codex", "CODEX_HOME");
    let mut s = codex::CodexSession::start(with_seq(SessionSpec::new(bin("fake-codex"), acct)))
        .await
        .unwrap();
    s.prompt("can you see which chats are open").await.unwrap();
    let evs = until(&mut s, |e| matches!(e, AgentEvent::Approval { .. })).await;
    let (tool, input) = evs
        .iter()
        .find_map(|e| match e {
            AgentEvent::Approval { tool, input, .. } => Some((tool.clone(), input.clone())),
            _ => None,
        })
        .unwrap();
    assert_eq!(tool, "mcp__seq__chats");
    assert_eq!(input["action"], "list");
    assert!(
        !evs.iter().any(|e| matches!(e, AgentEvent::Step { .. })),
        "no failed step: {evs:?}"
    );
    s.respond(&approval_id(&evs), Decision::Allow)
        .await
        .unwrap();
    let t = text(&until(&mut s, is_done).await);
    assert!(t.contains("chats=accept"), "{t}");
    s.prompt("can you see which chats are open").await.unwrap();
    let evs = until(&mut s, |e| matches!(e, AgentEvent::Approval { .. })).await;
    s.respond(&approval_id(&evs), Decision::Deny).await.unwrap();
    assert!(text(&until(&mut s, is_done).await).contains("chats=decline"));
    s.close().await;
}

#[tokio::test]
async fn a_codex_seq_refusal_shows_its_reason_in_the_tool_row() {
    let (acct, _d) = account("codex", "CODEX_HOME");
    let mut s = codex::CodexSession::start(with_seq(SessionSpec::new(bin("fake-codex"), acct)))
        .await
        .unwrap();
    s.prompt("can you see which chats are open").await.unwrap();
    let evs = until(&mut s, |e| matches!(e, AgentEvent::Approval { .. })).await;
    s.respond_with(
        &approval_id(&evs),
        Decision::Deny,
        Some("Blocked by approval: unattended run"),
    )
    .await
    .unwrap();
    let evs = until(&mut s, is_done).await;
    assert!(
        evs.iter()
            .any(|e| matches!(e, AgentEvent::Step { label, target, .. }
            if label == "Blocked by approval" && target == "Blocked by approval: unattended run")),
        "{evs:?}"
    );
    s.close().await;
}

/// The harness `computer` tool is asked of the hub like every other `seq` tool (which denies it in a bot, unattended or
/// peer run): Codex's question reaches the host as the approval of `mcp__seq__computer`, with its action, and is not
/// accepted below it. (Before, it was answered yes at once with no event.)
#[tokio::test]
async fn a_codex_screenshot_call_is_asked_of_the_host_and_answered_by_it() {
    let (acct, _d) = account("codex", "CODEX_HOME");
    let mut s = codex::CodexSession::start(with_seq(SessionSpec::new(bin("fake-codex"), acct)))
        .await
        .unwrap();
    s.prompt("take a screenshot").await.unwrap();
    let evs = until(&mut s, |e| matches!(e, AgentEvent::Approval { .. })).await;
    let (tool, input) = evs
        .iter()
        .find_map(|e| match e {
            AgentEvent::Approval { tool, input, .. } => Some((tool.clone(), input.clone())),
            _ => None,
        })
        .expect("computer use reaches the host");
    assert_eq!(tool, "mcp__seq__computer");
    assert_eq!(input["action"], "screenshot");
    s.respond(&approval_id(&evs), Decision::Deny).await.unwrap();
    assert!(text(&until(&mut s, is_done).await).contains("computer=decline"));
    s.prompt("take a screenshot").await.unwrap();
    let evs = until(&mut s, |e| matches!(e, AgentEvent::Approval { .. })).await;
    s.respond(&approval_id(&evs), Decision::Allow)
        .await
        .unwrap();
    assert!(text(&until(&mut s, is_done).await).contains("computer=accept"));
    s.close().await;
}

/// A `seq` question without `_meta.tool_params` is not judged as an empty input: it is declined as a failed step and never
/// reaches the host. Neither is a question from a server that is not the harness this session injected.
#[tokio::test]
async fn a_codex_seq_question_that_cannot_be_judged_is_declined_not_asked() {
    for (prompt, injected) in [
        ("no params", true),
        ("other server", true),
        ("which chats", false),
    ] {
        let (acct, _d) = account("codex", "CODEX_HOME");
        let base = SessionSpec::new(bin("fake-codex"), acct);
        let mut s = codex::CodexSession::start(if injected { with_seq(base) } else { base })
            .await
            .unwrap();
        s.prompt(prompt).await.unwrap();
        let evs = until(&mut s, is_done).await;
        assert!(text(&evs).contains("chats=declined"), "{prompt}: {evs:?}");
        assert!(
            !evs.iter().any(|e| matches!(e, AgentEvent::Approval { .. })),
            "{prompt}: {evs:?}"
        );
        assert!(
            evs.iter().any(|e| matches!(e, AgentEvent::Step { .. })),
            "{prompt}: declined as a visible step"
        );
        s.close().await;
    }
}

/// Codex asks about a connector's tool the way it asks about a `seq` tool, naming the connector's server. For a server
/// this session injected under Nova's connector prefix, the ask reaches the host as `mcp__<server>__<tool>`, the name
/// Claude gives it (the hub lets that through, because the connector's own wrapper asks the person), and the call then
/// runs. Before, every such ask was declined as a failed step, so no connector tool Codex asked about ever ran. Another
/// server's ask is still declined (the test above).
#[tokio::test]
async fn a_codex_connector_tool_call_is_asked_as_the_connectors_tool_and_runs() {
    let (acct, _d) = account("codex", "CODEX_HOME");
    let mut spec = with_seq(SessionSpec::new(bin("fake-codex"), acct));
    let server = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-mcp/server.mjs")
        .to_string_lossy()
        .into_owned();
    spec.mcp_servers.push(McpServerSpec {
        name: "seqc_fake".into(),
        command: "node".into(),
        args: vec![server, "--tools".into(), "2".into()],
        env: vec![],
    });
    let mut s = codex::CodexSession::start(spec).await.unwrap();
    s.prompt("MCPX seqc_fake tool_0 {\"q\": \"codex\"}")
        .await
        .unwrap();
    let evs = until(&mut s, |e| {
        matches!(e, AgentEvent::Approval { .. }) || is_done(e)
    })
    .await;
    let (tool, input) = evs
        .iter()
        .find_map(|e| match e {
            AgentEvent::Approval { tool, input, .. } => Some((tool.clone(), input.clone())),
            _ => None,
        })
        .unwrap_or_else(|| panic!("the ask never reached the host: {evs:?}"));
    assert_eq!(tool, "mcp__seqc_fake__tool_0");
    assert_eq!(input["q"], "codex");
    s.respond(&approval_id(&evs), Decision::Allow)
        .await
        .unwrap();
    let t = text(&until(&mut s, is_done).await);
    assert!(t.contains("call seqc_fake.tool_0: allow"), "{t}");
    assert!(
        t.contains("result: called tool_0 with {\"q\":\"codex\"}"),
        "{t}"
    );
    s.close().await;
}

/// A spec that injects the harness server `seq`, as a run in the app does.
fn with_seq(mut spec: SessionSpec) -> SessionSpec {
    spec.mcp_servers.push(McpServerSpec {
        name: "seq".into(),
        command: "seqd-not-built".into(),
        args: vec!["mcp".into()],
        env: vec![],
    });
    spec
}

#[tokio::test]
async fn acp_permission_answers_never_expand_the_decision() {
    use Decision::{Allow, AllowAlways, Deny};
    let d = tempdir::Dir::new("acp-options");
    let mixed = [("reject", "allow_always"), ("allow", "reject_once")];
    let inverse = [("no", "reject_always"), ("yes", "allow_once")];
    let mut outcomes = Vec::new();
    for (options, decision) in [
        (mixed.as_slice(), Deny),
        (&mixed, AllowAlways),
        (&inverse, Allow),
        (&inverse, AllowAlways),
        (&mixed, Allow),
        (&inverse, Deny),
        (&[("same", "allow_always"), ("same", "allow_once")], Allow),
        (&[("same", "allow_once"), ("same", "reject_once")], Deny),
        (&[(" ", "allow_once")], Allow),
        (&[], Deny),
    ] {
        let raw = serde_json::to_string(options).unwrap();
        let account = acp_account(&d, &[("FAKE_ACP_OPTIONS", &raw)]);
        let mut s = acp::AcpSession::start(SessionSpec::new(bin("fake-acp"), account))
            .await
            .unwrap();
        s.prompt("approve").await.unwrap();
        let events = until(&mut s, |e| matches!(e, AgentEvent::Approval { .. })).await;
        s.respond(&approval_id(&events), decision).await.unwrap();
        let reply = text(&until(&mut s, is_done).await);
        outcomes.push(reply.split_once(" outcome=").unwrap().1.to_owned());
        s.close().await;
    }
    assert_eq!(
        outcomes,
        [
            "allow",
            "reject",
            "yes",
            "yes",
            "cancelled",
            "cancelled",
            "cancelled",
            "cancelled",
            "cancelled",
            "cancelled"
        ]
    );
}

#[tokio::test]
async fn acp_prompt_permission_cancel_fork() {
    let d = tempdir::Dir::new("acp");
    let acct = AccountEnv {
        account_id: "acc_gemini".into(),
        provider: "gemini".into(),
        config_dir: d.0.clone(),
        env: vec![("HOME".into(), d.0.to_string_lossy().into())].into(),
    };
    let mut s = acp::AcpSession::start(SessionSpec::new(bin("fake-acp"), acct))
        .await
        .unwrap();
    assert_eq!(s.id().as_deref(), Some("acp-1"));
    s.prompt("hi").await.unwrap();
    let evs = until(&mut s, is_done).await;
    assert!(text(&evs).contains(&format!("home={}", d.0.display())));

    s.prompt("approve it").await.unwrap();
    let evs = until(&mut s, |e| matches!(e, AgentEvent::Approval { .. })).await;
    s.respond(&approval_id(&evs), Decision::Allow)
        .await
        .unwrap();
    let evs = until(&mut s, is_done).await;
    assert!(text(&evs).contains("outcome=allow"), "{}", text(&evs));
    assert!(
        !text(&evs).contains("reason="),
        "an allow carries no reason: {}",
        text(&evs)
    );

    // #1243: a deny with the person's typed text tells the agent that text (ACP's `_meta.reason`); still a reject.
    s.prompt("approve it").await.unwrap();
    let evs = until(&mut s, |e| matches!(e, AgentEvent::Approval { .. })).await;
    s.respond_with(
        &approval_id(&evs),
        Decision::Deny,
        Some("use the staging db"),
    )
    .await
    .unwrap();
    let evs = until(&mut s, is_done).await;
    assert!(text(&evs).contains("outcome=reject"), "{}", text(&evs));
    assert!(
        text(&evs).contains("reason=use the staging db"),
        "{}",
        text(&evs)
    );

    s.prompt("hold").await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    s.interrupt().await.unwrap();
    let evs = until(&mut s, is_done).await;
    assert!(
        evs.iter()
            .any(|e| matches!(e, AgentEvent::Done { summary } if summary == "cancelled")),
        "{evs:?}"
    );

    assert_eq!(s.fork().await.unwrap(), "acp-2");
    s.close().await;
}

/// The title a person reads on an ask is built from what the call is for, never a raw input field passed
/// through: a call whose raw input carries its own "title" (a document's title, say) is not named by it.
#[tokio::test]
async fn an_acp_ask_title_is_never_a_raw_input_field() {
    let d = tempdir::Dir::new("acp-titled");
    let acct = AccountEnv {
        account_id: "acc_gemini".into(),
        provider: "gemini".into(),
        config_dir: d.0.clone(),
        env: vec![("HOME".into(), d.0.to_string_lossy().into())].into(),
    };
    let mut s = acp::AcpSession::start(SessionSpec::new(bin("fake-acp"), acct))
        .await
        .unwrap();
    s.prompt("perm-titled").await.unwrap();
    let evs = until(&mut s, |e| matches!(e, AgentEvent::Approval { .. })).await;
    let input = evs
        .iter()
        .find_map(|e| match e {
            AgentEvent::Approval { input, .. } => Some(input.clone()),
            _ => None,
        })
        .expect("an approval with its input");
    assert_ne!(
        input.get("title").and_then(|t| t.as_str()),
        Some("Q3 plan"),
        "the ask is never named by a raw input field: {input}"
    );
    assert_eq!(
        input.get("title").and_then(|t| t.as_str()),
        Some("edit"),
        "the call's own title names it: {input}"
    );
    s.close().await;
}

/// ACP has no steer: it cancels the running turn and prompts again. The cancelled turn's end must not surface as the turn's
/// end (a stale `Done`): the first `Done` the caller sees is the steered turn's.
/// docs/genui-plan.md slice 5c: an ACP agent's form elicitation is asked as our card (tool `elicitation`) and an Allow
/// with the card's answers goes back as the form's content, each in its own type; a Deny declines.
#[tokio::test]
async fn an_acp_form_is_asked_as_our_card_and_takes_its_answers() {
    use sequence_core::asks::{vendor_answer, vendor_fields};
    let d = tempdir::Dir::new("acp-elicit");
    let acct = AccountEnv {
        account_id: "acc_gemini".into(),
        provider: "gemini".into(),
        config_dir: d.0.clone(),
        env: vec![("HOME".into(), d.0.to_string_lossy().into())].into(),
    };
    let mut s = acp::AcpSession::start(SessionSpec::new(bin("fake-acp"), acct))
        .await
        .unwrap();
    let ask = |evs: &[AgentEvent]| {
        evs.iter()
            .find_map(|e| match e {
                AgentEvent::Approval {
                    id, tool, input, ..
                } => Some((id.clone(), tool.clone(), input.clone())),
                _ => None,
            })
            .expect("asked")
    };
    s.prompt("elicit").await.unwrap();
    let (id, tool, input) = ask(&until(&mut s, |e| matches!(e, AgentEvent::Approval { .. })).await);
    assert_eq!(tool, "elicitation");
    let fields = vendor_fields(&tool, &input).expect("our card");
    let kinds: Vec<&str> = fields
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["type"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["pick", "picks", "pick", "text", "text"], "{fields}");
    let said = serde_json::json!({"q0": "Team", "q1": ["Home", "Docs"], "q2": "Yes", "q3": "Harbor", "q4": "3"});
    let answers = vendor_answer(&tool, &input, &said).unwrap();
    s.respond_with(&id, Decision::Allow, Some(&answers.to_string()))
        .await
        .unwrap();
    let got = text(&until(&mut s, is_done).await);
    assert!(
        got.contains(r#"elicited={"action": "accept", "content": {"count": 3, "name": "Harbor", "now": true, "pages": ["Home", "Docs"], "plan": "team"}}"#),
        "{got}"
    );
    s.prompt("elicit").await.unwrap();
    let (id, ..) = ask(&until(&mut s, |e| matches!(e, AgentEvent::Approval { .. })).await);
    s.respond_with(&id, Decision::Deny, None).await.unwrap();
    let got = text(&until(&mut s, is_done).await);
    assert!(got.contains(r#"elicited={"action": "decline"}"#), "{got}");
    s.close().await;
}

#[tokio::test]
async fn acp_steer_waits_for_the_cancelled_turn_and_shows_only_the_new_turns_end() {
    let d = tempdir::Dir::new("acp-steer");
    let acct = AccountEnv {
        account_id: "acc_gemini".into(),
        provider: "gemini".into(),
        config_dir: d.0.clone(),
        env: vec![("HOME".into(), d.0.to_string_lossy().into())].into(),
    };
    let mut s = acp::AcpSession::start(SessionSpec::new(bin("fake-acp"), acct))
        .await
        .unwrap();
    s.prompt("hold").await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    s.steer("use rebase").await.unwrap();
    let evs = until(&mut s, is_done).await;
    assert!(
        evs.iter()
            .any(|e| matches!(e, AgentEvent::Done { summary } if summary == "endturn")),
        "the first Done is the steered turn's: {evs:?}"
    );
    assert!(
        !evs.iter()
            .any(|e| matches!(e, AgentEvent::Done { summary } if summary == "cancelled")),
        "{evs:?}"
    );
    assert!(text(&evs).contains("got: use rebase"), "{}", text(&evs));
    s.close().await;
}

/// An agent that does not advertise `session.fork` in `initialize` is never sent a fork request: `fork()` says why.
#[tokio::test]
async fn acp_fork_is_refused_when_the_agent_does_not_advertise_it() {
    let d = tempdir::Dir::new("acp-nofork");
    let mut acct = AccountEnv {
        account_id: "acc_gemini".into(),
        provider: "gemini".into(),
        config_dir: d.0.clone(),
        env: vec![("HOME".into(), d.0.to_string_lossy().into())].into(),
    };
    acct.env.push(("FAKE_ACP_NO_FORK".into(), "1".into()));
    let mut s = acp::AcpSession::start(SessionSpec::new(bin("fake-acp"), acct))
        .await
        .unwrap();
    let err = s.fork().await.unwrap_err().to_string();
    assert!(err.contains("does not advertise session fork"), "{err}");
    s.prompt("still works").await.unwrap();
    let evs = until(&mut s, is_done).await;
    assert!(text(&evs).contains("got: still works"));
    s.close().await;
}

/// Grok Build's ACP launch is `grok agent stdio`, and its model flag is an option of `grok agent`: `stdio` takes none,
/// and the real parser (grok 2.0.15) exits 2 on `grok agent stdio -m grok-4`, "unexpected argument '-m' found". Every
/// Grok run that named a model, a handoff among them, failed as "Grok Build could not start." The run's flags and the
/// person's own launch arguments go before `stdio`; a run that names no model starts as before.
#[tokio::test]
async fn grok_build_starts_with_its_flags_before_stdio() {
    let grok = sequence_core::providers::registry()
        .provider("grok")
        .unwrap()
        .clone();
    for (model, want) in [
        (
            "grok-4",
            vec!["agent", "-m", "grok-4", "--always-approve", "stdio"],
        ),
        ("default", vec!["agent", "--always-approve", "stdio"]),
    ] {
        let d = tempdir::Dir::new("acp-grok");
        let argv = d.0.join("argv");
        let mut acct = acp_account(
            &d,
            &[
                ("FAKE_ACP_SUBCOMMAND", "stdio"),
                ("FAKE_ARG_CAPTURE", argv.to_str().unwrap()),
            ],
        );
        acct.provider = "grok".into();
        let mut spec = SessionSpec::new(bin("fake-acp"), acct);
        spec.args = seq_providers::start_args("grok", grok.args(model, Some("medium")));
        spec.launch_args = vec!["--always-approve".into()];
        let mut s = acp::AcpSession::start(spec)
            .await
            .unwrap_or_else(|e| panic!("{model}: {e}"));
        let got = std::fs::read_to_string(&argv).unwrap();
        assert_eq!(got.lines().collect::<Vec<_>>(), want, "{model}");
        s.close().await;
    }
}

/// A CLI that exits before it starts says why: its own last words reach the error, not only "could not start".
#[tokio::test]
async fn an_acp_agent_that_exits_at_start_says_why() {
    let d = tempdir::Dir::new("acp-exit");
    let acct = acp_account(&d, &[("FAKE_ACP_SUBCOMMAND", "stdio")]);
    let mut spec = SessionSpec::new(bin("fake-acp"), acct);
    spec.args = vec!["stdio".into(), "-m".into(), "x".into()];
    let e = acp::AcpSession::start(spec).await.err().expect("it exits");
    assert!(
        e.to_string().contains("unexpected argument '-m' found"),
        "{e}"
    );
}

#[tokio::test]
async fn acp_refused_config_model_stops_the_session() {
    let d = tempdir::Dir::new("acp-refuse");
    let acct = acp_account(
        &d,
        &[("FAKE_ACP_CONFIG", "1"), ("FAKE_ACP_REJECT_MODEL", "1")],
    );
    let mut spec = SessionSpec::new(bin("fake-acp"), acct);
    spec.args = vec!["seq-acp:model=swe-max".into()];
    assert!(acp::AcpSession::start(spec).await.is_err());
}

#[tokio::test]
async fn acp_legacy_model_is_confirmed_before_prompting() {
    for (id, reject, ok) in [
        ("deep-2", false, true),
        ("fast-1", false, true),
        ("missing", false, false),
        ("deep-2", true, false),
    ] {
        let d = tempdir::Dir::new("acp-model");
        let set = d.0.join("selected");
        let mut env = vec![
            ("FAKE_ACP_MODELS", "1"),
            ("FAKE_ACP_SET", set.to_str().unwrap()),
        ];
        if reject {
            env.push(("FAKE_ACP_REJECT_MODEL", "1"));
        }
        let mut spec = SessionSpec::new(bin("fake-acp"), acp_account(&d, &env));
        spec.args = vec![format!("seq-acp:model={id}")];
        let started = acp::AcpSession::start(spec).await;
        assert_eq!(started.is_ok(), ok, "{id} reject={reject}");
        if let Ok(mut session) = started {
            let events = until(&mut session, |e| matches!(e, AgentEvent::Session { .. })).await;
            let expected = if id == "deep-2" { "Deep 2" } else { "Fast 1" };
            assert!(
                events
                    .iter()
                    .any(|e| matches!(e, AgentEvent::Session {model, ..} if model == expected)),
                "{events:?}"
            );
            session.close().await;
        }
        if id == "deep-2" {
            assert_eq!(
                std::fs::read_to_string(set).unwrap().trim(),
                r#"{"modelId": "deep-2"}"#
            );
        } else {
            assert!(!set.exists());
        }
    }
}

/// A provider's `modelArgs`/`effortArgs` may name an ACP config option (`seq-acp:model=` /
/// `seq-acp:effort=`): the run's model and effort asks go over the wire as `session/set_config_option`
/// where the agent advertised a select listing them, the applied model names the session, and the
/// markers never reach the child's argv.
#[tokio::test]
async fn acp_marker_args_set_config_options_and_stay_out_of_argv() {
    let d = tempdir::Dir::new("acp-cfg");
    let set = d.0.join("set.jsonl");
    let argv = d.0.join("argv");
    let acct = acp_account(
        &d,
        &[
            ("FAKE_ACP_CONFIG", "1"),
            ("FAKE_ACP_SET", set.to_str().unwrap()),
            ("FAKE_ARG_CAPTURE", argv.to_str().unwrap()),
        ],
    );
    let mut spec = SessionSpec::new(bin("fake-acp"), acct);
    spec.args = vec![
        "acp".into(),
        "seq-acp:model=swe-max".into(),
        "seq-acp:effort=high".into(),
    ];
    let mut s = acp::AcpSession::start(spec).await.unwrap();
    let evs = until(&mut s, |e| matches!(e, AgentEvent::Session { .. })).await;
    let model = evs.iter().find_map(|e| match e {
        AgentEvent::Session { model, .. } => Some(model.clone()),
        _ => None,
    });
    assert_eq!(model.as_deref(), Some("SWE Max"), "{evs:?}");
    let set = std::fs::read_to_string(&set).unwrap();
    assert!(
        set.contains("\"configId\": \"model\"") && set.contains("swe-max"),
        "{set}"
    );
    assert!(
        set.contains("\"configId\": \"reasoning\"") && set.contains("high"),
        "{set}"
    );
    let argv = std::fs::read_to_string(&argv).unwrap();
    assert_eq!(
        argv, "acp",
        "only the real launch arg reaches the child: {argv}"
    );
    s.prompt("hi").await.unwrap();
    let evs = until(&mut s, is_done).await;
    assert!(text(&evs).contains("got: hi"), "{}", text(&evs));
    s.close().await;
}

/// An ACP agent's `usage_update` reaches the session as a usage event with the context it reports, so the thread's
/// context reads for Gemini, Devin and the other ACP agents as it does for Claude and Codex. Control: an agent that
/// sends none gives no usage event.
#[tokio::test]
async fn an_acp_agents_usage_update_is_the_threads_context() {
    let usage = |evs: &[AgentEvent]| {
        evs.iter()
            .filter_map(|e| match e {
                AgentEvent::Usage {
                    context_tokens,
                    context_window,
                    ..
                } => Some((*context_tokens, *context_window)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    for (knob, want) in [
        (Some("41000/200000"), vec![(41_000, 200_000)]),
        (None, vec![]),
    ] {
        let d = tempdir::Dir::new("acp-usage");
        let env: Vec<(&str, &str)> = knob.map(|k| ("FAKE_ACP_USAGE", k)).into_iter().collect();
        let mut s =
            acp::AcpSession::start(SessionSpec::new(bin("fake-acp"), acp_account(&d, &env)))
                .await
                .unwrap();
        s.prompt("hi").await.unwrap();
        let evs = until(&mut s, is_done).await;
        assert_eq!(usage(&evs), want, "{knob:?}: {evs:?}");
        s.close().await;
    }
}

/// Antigravity names a model with its thinking level in one id (`agy models`: `gemini-3.8-flash-low`) while its model
/// select lists the base (`gemini-3.8-flash`) and the level is a select of its own. An asked id the model select does
/// not list, ending in a level the thinking select lists, sets both; it used to be skipped, so the turn ran on the
/// agent's default model. An explicit effort ask still decides the level.
#[tokio::test]
async fn an_acp_model_id_with_a_level_suffix_sets_the_model_and_its_level() {
    for (asks, want_level) in [
        (vec!["seq-acp:model=swe-max-low"], "low"),
        (
            vec!["seq-acp:model=swe-max-low", "seq-acp:effort=high"],
            "high",
        ),
    ] {
        let d = tempdir::Dir::new("acp-cfg-suffix");
        let set = d.0.join("set.jsonl");
        let acct = acp_account(
            &d,
            &[
                ("FAKE_ACP_CONFIG", "1"),
                ("FAKE_ACP_SET", set.to_str().unwrap()),
            ],
        );
        let mut spec = SessionSpec::new(bin("fake-acp"), acct);
        spec.args = std::iter::once("acp".to_string())
            .chain(asks.iter().map(|a| a.to_string()))
            .collect();
        let mut s = acp::AcpSession::start(spec).await.unwrap();
        let evs = until(&mut s, |e| matches!(e, AgentEvent::Session { .. })).await;
        let model = evs.iter().find_map(|e| match e {
            AgentEvent::Session { model, .. } => Some(model.clone()),
            _ => None,
        });
        assert_eq!(model.as_deref(), Some("SWE Max"), "{asks:?}: {evs:?}");
        let set: Vec<serde_json::Value> = std::fs::read_to_string(&set)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        let of = |id: &str| {
            set.iter()
                .filter(|v| v["configId"] == id)
                .map(|v| v["value"].as_str().unwrap_or_default().to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(of("model"), ["swe-max"], "{asks:?}");
        assert_eq!(of("reasoning"), [want_level], "{asks:?}");
        s.close().await;
    }
}

fn acp_account(d: &tempdir::Dir, extra: &[(&str, &str)]) -> AccountEnv {
    let mut env = vec![("HOME".to_string(), d.0.to_string_lossy().to_string())];
    env.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    AccountEnv {
        account_id: "acc_gemini".into(),
        provider: "gemini".into(),
        config_dir: d.0.clone(),
        env: env.into(),
    }
}

#[tokio::test]
async fn acp_tool_call_updates_change_step_status() {
    use sequence_core::StepStatus::{Done, Failed, Running};
    let d = tempdir::Dir::new("acp-tools");
    let mut s = acp::AcpSession::start(SessionSpec::new(bin("fake-acp"), acp_account(&d, &[])))
        .await
        .unwrap();
    s.prompt("tools").await.unwrap();
    let evs = until(&mut s, is_done).await;
    let steps: Vec<(Option<String>, String, String, sequence_core::StepStatus)> = evs
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Step {
                id,
                label,
                target,
                status,
                ..
            } => Some((id.clone(), label.clone(), target.clone(), *status)),
            _ => None,
        })
        .collect();
    let want = |i: &str, l: &str, st| (Some(i.to_string()), l.to_string(), String::new(), st);
    assert_eq!(
        steps,
        vec![
            // Changed contract (Nov 27, Antigravity's run log): updates coalesce by `id`; the internal call id is
            // never the visible target.
            want("t1", "ls", Running),
            want("t1", "ls", Running),
            want("t1", "ls done", Done),
            want("t2", "rm", Running),
            want("t2", "rm", Failed),
            // A statusless update that first carries the call's title still opens a running row; dropping it was the
            // empty/late-title gap in Antigravity's run log.
            want("t2", "no status", Running),
        ]
    );
    s.close().await;
}

async fn check_load_replay(count: &str) {
    let d = tempdir::Dir::new("acp-replay");
    let account = acp_account(&d, &[("FAKE_ACP_LOAD", "1"), ("FAKE_ACP_REPLAY", count)]);
    let mut spec = SessionSpec::new(bin("fake-acp"), account);
    spec.resume = Some("acp-old".into());
    let mut s = tokio::time::timeout(Duration::from_secs(10), acp::AcpSession::start(spec))
        .await
        .expect("history must not block startup")
        .unwrap();
    s.prompt("fresh").await.unwrap();
    let events = until(&mut s, is_done).await;
    s.close().await;
    assert_eq!(
        events
            .iter()
            .filter(|ev| matches!(ev, AgentEvent::Text { .. }))
            .count(),
        1
    );
    assert!(text(&events).ends_with("got: fresh"));
    assert!(!events
        .iter()
        .any(|ev| matches!(ev, AgentEvent::Usage { .. })));
    assert!(events
        .iter()
        .any(|ev| matches!(ev, AgentEvent::Commands { .. })));
}

#[tokio::test]
async fn acp_load_keeps_commands_without_replaying_history() {
    check_load_replay("0").await;
    check_load_replay("2").await;
}

#[tokio::test]
async fn acp_load_larger_than_the_event_queue_starts() {
    check_load_replay("300").await;
}

/// An ACP session's answer that lists its modes: the run hears the current one by name right after the session event,
/// before any prompt. Control: an answer without modes sends no mode at all.
#[tokio::test]
async fn a_new_session_reports_its_mode_by_name_at_start() {
    // A new session, and one loaded again (`session/load` answers with its modes too); no modes listed, no mode.
    for (modes, loaded, want) in [
        (true, false, Some(("code", Some("Code")))),
        (true, true, Some(("code", Some("Code")))),
        (false, false, None),
    ] {
        let d = tempdir::Dir::new("acp-modes");
        let env: &[(&str, &str)] = match (modes, loaded) {
            (true, true) => &[("FAKE_ACP_MODES", "1"), ("FAKE_ACP_LOAD", "1")],
            (true, false) => &[("FAKE_ACP_MODES", "1")],
            _ => &[],
        };
        let mut spec = SessionSpec::new(bin("fake-acp"), acp_account(&d, env));
        if loaded {
            spec.resume = Some("acp-old".into());
        }
        let mut s = acp::AcpSession::start(spec).await.unwrap();
        s.prompt("hi").await.unwrap();
        let evs = until(&mut s, is_done).await;
        let first_mode = evs
            .iter()
            .position(|e| matches!(e, AgentEvent::Mode { .. }));
        let session = evs
            .iter()
            .position(|e| matches!(e, AgentEvent::Session { .. }));
        match want {
            Some((id, name)) => {
                let at = first_mode.unwrap_or_else(|| panic!("a mode: {evs:?}"));
                assert_eq!(
                    evs[at],
                    AgentEvent::Mode {
                        mode: id.into(),
                        name: name.map(String::from),
                    }
                );
                assert!(
                    session.is_some_and(|s| s < at),
                    "after the session event: {evs:?}"
                );
            }
            None => assert_eq!(first_mode, None, "no modes listed, no mode: {evs:?}"),
        }
        s.close().await;
    }
}

/// A full ACP agent's turn over the wire: its slash commands, its mode, a model switch, its plan, an edit with its diff
/// and a failed command with its output all reach the run as events. Before, all of it but the bare steps was dropped.
#[tokio::test]
async fn an_acp_agents_plan_diff_output_commands_and_mode_reach_the_run() {
    let d = tempdir::Dir::new("acp-fidelity");
    let spec = SessionSpec::new(
        bin("fake-acp"),
        acp_account(&d, &[("FAKE_ACP_FIDELITY", "1")]),
    );
    let mut s = acp::AcpSession::start(spec).await.unwrap();
    s.prompt("work").await.unwrap();
    let evs = until(&mut s, is_done).await;
    let has = |f: &dyn Fn(&AgentEvent) -> bool| evs.iter().any(f);
    assert!(
        has(
            &|e| matches!(e, AgentEvent::Commands { commands } if commands.iter().map(|c| c.name.as_str()).collect::<Vec<_>>() == ["review", "search"])
        ),
        "{evs:?}"
    );
    assert!(
        has(&|e| matches!(e, AgentEvent::Mode { mode, .. } if mode == "architect")),
        "{evs:?}"
    );
    assert!(
        has(
            &|e| matches!(e, AgentEvent::Session { session_id, model } if session_id == "acp-1" && model == "SWE-2.1")
        ),
        "{evs:?}"
    );
    assert!(
        has(&|e| matches!(e, AgentEvent::Plan { items } if items.len() == 2)),
        "{evs:?}"
    );
    assert!(
        has(
            &|e| matches!(e, AgentEvent::Step { kind: sequence_core::StepKind::Edit, label, target, added: Some(1), removed: Some(0), patch: Some(p), .. }
            if label == "Wrote" && target.ends_with("fidelity.txt") && p == "+added by the agent\n")
        ),
        "{evs:?}"
    );
    assert!(
        has(
            &|e| matches!(e, AgentEvent::Step { kind: sequence_core::StepKind::Term, status: sequence_core::StepStatus::Failed, detail: Some(why), output_hash: Some(_), .. }
            if why == "error: test failed")
        ),
        "{evs:?}"
    );
    s.close().await;
}

/// An agent that is not signed in answers `session/new` with ACP's auth-required error (-32000; Antigravity:
/// "Authentication required"). The start says so as its own kind of error, so the app offers the agent's sign-in only
/// then, as T3 Code does, and never for an agent that is signed in or that failed for another reason.
#[tokio::test]
async fn an_acp_start_that_needs_a_sign_in_says_so_and_no_other_failure_does() {
    let d = tempdir::Dir::new("acp-auth-required");
    let start = |extra: &[(&str, &str)]| {
        let spec = SessionSpec::new(bin("fake-acp"), acp_account(&d, extra));
        async move { acp::AcpSession::start(spec).await }
    };
    let e = start(&[("FAKE_ACP_AUTH_REQUIRED", "1")])
        .await
        .err()
        .unwrap();
    assert!(e.is_auth_required(), "{e:?}");
    assert!(matches!(e, seq_providers::Error::AuthRequired(_)), "{e:?}");
    let init = start(&[("FAKE_ACP_INIT_ERROR", "1")]).await.err().unwrap();
    assert!(
        !init.is_auth_required(),
        "an initialize failure is not a sign-in: {init:?}"
    );
    let mut ok = start(&[]).await.unwrap();
    ok.close().await;
}

/// A status shows the sign-in pill only for an agent that really is signed out, without spawning it: the flag
/// is set by a real start or model listing that gets "auth required", and cleared by one that succeeds or by a
/// finished sign-in. Other failures leave it as it was.
#[tokio::test]
async fn a_signed_out_acp_agent_is_remembered_until_a_start_a_listing_or_a_sign_in_succeeds() {
    let d = tempdir::Dir::new("acp-auth-flag");
    let program = bin("fake-acp");
    let account = |extra: &[(&str, &str)]| AccountEnv {
        account_id: "acc_auth_flag".into(),
        ..acp_account(&d, extra)
    };
    let spec = |extra: &[(&str, &str)]| SessionSpec::new(&program, account(extra));
    let signed_out = || acp::auth_required(&program, "acc_auth_flag");
    assert!(
        !signed_out(),
        "nothing is known before the agent has answered"
    );

    assert!(
        acp::AcpSession::start(spec(&[("FAKE_ACP_AUTH_REQUIRED", "1")]))
            .await
            .is_err()
    );
    assert!(signed_out(), "a start that needs a sign-in marks it");
    assert!(!acp::auth_required(&program, "acc_other"), "per account");
    assert!(
        acp::AcpSession::start(spec(&[("FAKE_ACP_INIT_ERROR", "1")]))
            .await
            .is_err()
    );
    assert!(
        signed_out(),
        "another failure says nothing about the sign-in"
    );
    let mut ok = acp::AcpSession::start(spec(&[])).await.unwrap();
    ok.close().await;
    assert!(!signed_out(), "a start that opens a session clears it");

    let models = |extra: &[(&str, &str)]| {
        let a = account(extra);
        let p = program.clone();
        let cwd = d.0.clone();
        async move { seq_providers::models::discover_acp(&p, &[], &a, &cwd).await }
    };
    let _ = models(&[("FAKE_ACP_AUTH_REQUIRED", "1")]).await;
    assert!(
        signed_out(),
        "a model listing that needs a sign-in marks it"
    );
    let _ = models(&[]).await;
    assert!(!signed_out(), "a listing that opens a session clears it");

    let _ = models(&[("FAKE_ACP_AUTH_REQUIRED", "1")]).await;
    assert!(signed_out());
    acp::authenticate(spec(&[("FAKE_ACP_AUTH", "1")]), "agent-login")
        .await
        .unwrap();
    assert!(!signed_out(), "a finished sign-in clears it");
}

#[tokio::test]
async fn acp_auth_discovery_before_session_creation() {
    let d = tempdir::Dir::new("acp-discovery");
    let acct = acp_account(&d, &[("FAKE_ACP_AUTH_REQUIRED", "1")]);
    let program = bin("fake-acp");
    let spec = SessionSpec::new(&program, acct.clone());
    assert!(acp::AcpSession::start(spec.clone()).await.is_err());
    let methods = acp::discover_auth_methods(spec).await.unwrap();
    assert_eq!(methods.len(), 1);
    assert_eq!(methods[0].id, "term-login");
    let mut env = acct.env.clone();
    env.push(("FAKE_ACP_TERM".into(), "1".into()));
    assert_eq!(
        methods[0].flow,
        LoginFlow::Pty {
            argv: vec![program.to_string_lossy().into(), "--login".into()],
            env,
        }
    );
    let empty = SessionSpec::new(&program, acp_account(&d, &[]));
    assert!(acp::discover_auth_methods(empty).await.unwrap().is_empty());
    let failed = SessionSpec::new(&program, acp_account(&d, &[("FAKE_ACP_INIT_ERROR", "1")]));
    assert!(acp::discover_auth_methods(failed).await.is_err());
}

#[tokio::test]
async fn acp_auth_discovery_initializes_without_a_session() {
    let d = tempdir::Dir::new("acp-auth-discovery");
    let account = acp_account(
        &d,
        &[("FAKE_ACP_AUTH", "1"), ("FAKE_ACP_REJECT_SESSION", "1")],
    );
    let program = bin("fake-acp");
    let methods = seq_providers::models::discover_acp_auth(&program, &[], &account, &d.0)
        .await
        .unwrap();
    assert_eq!(methods.len(), 2);
    assert_eq!(methods[0].id, "agent-login");
    assert_eq!(methods[1].id, "term-login");
    assert_eq!(
        methods.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
        ["agent-login", "term-login"]
    );
    let mut env = account.env.clone();
    env.push(("FAKE_ACP_TERM".into(), "1".into()));
    assert_eq!(
        methods[1].flow,
        LoginFlow::Pty {
            argv: vec![program.to_string_lossy().into(), "--login".into()],
            env,
        }
    );
    assert_eq!(
        methods[0].flow,
        LoginFlow::Pty {
            argv: vec![program.to_string_lossy().into()],
            env: account.env.clone()
        }
    );
    assert!(acp::AcpSession::start(SessionSpec::new(&program, account))
        .await
        .is_err());
}

/// The handshake the Providers probe runs: `initialize` alone, its capabilities and methods read, no session.
#[tokio::test]
async fn acp_handshake_reads_capabilities_and_methods_without_a_session() {
    let d = tempdir::Dir::new("acp-handshake");
    let program = bin("fake-acp");
    let account = acp_account(
        &d,
        &[
            ("FAKE_ACP_AUTH", "1"),
            ("FAKE_ACP_LOAD", "1"),
            ("FAKE_ACP_REJECT_SESSION", "1"),
        ],
    );
    let h = seq_providers::models::acp_handshake(&program, &[], &account, &d.0)
        .await
        .unwrap();
    assert_eq!(h.protocol_version, 1);
    assert_eq!(h.agent.as_deref(), Some("fake-acp 0.0.1"));
    assert!(h.load_session, "agentCapabilities.loadSession read");
    assert_eq!(
        h.auth_methods
            .iter()
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>(),
        ["agent-login", "term-login"]
    );
    let plain = seq_providers::models::acp_handshake(&program, &[], &acp_account(&d, &[]), &d.0)
        .await
        .unwrap();
    assert!(
        !plain.load_session && plain.auth_methods.is_empty(),
        "control: without them, none read"
    );
    let failed = acp_account(&d, &[("FAKE_ACP_INIT_ERROR", "1")]);
    assert!(
        seq_providers::models::acp_handshake(&program, &[], &failed, &d.0)
            .await
            .is_err(),
        "an initialize error is not ready"
    );
}

#[tokio::test]
async fn acp_auth_discovery_empty_and_failure() {
    let d = tempdir::Dir::new("acp-auth-empty");
    let program = bin("fake-acp");
    let empty = acp_account(&d, &[]);
    assert!(
        seq_providers::models::discover_acp_auth(&program, &[], &empty, &d.0)
            .await
            .unwrap()
            .is_empty()
    );
    let failed = acp_account(&d, &[("FAKE_ACP_INIT_ERROR", "1")]);
    assert!(
        seq_providers::models::discover_acp_auth(&program, &[], &failed, &d.0)
            .await
            .is_err()
    );
    assert!(
        seq_providers::models::discover_acp_auth(&d.0.join("missing"), &[], &empty, &d.0)
            .await
            .is_err()
    );
}

/// What `accounts_login` launches for an ACP account: the agent's advertised method when it names
/// one (a `terminal` method's own argv and env; an `agent` method is the provider's default login),
/// else the provider default — and the agent's `initialize` error when it cannot even answer.
#[tokio::test]
async fn preferred_login_flow_prefers_the_advertised_method() {
    let d = tempdir::Dir::new("acp-preferred-flow");
    let program = bin("fake-acp");
    let acct = |extra: &[(&str, &str)]| {
        let mut a = acp_account(&d, extra);
        a.provider = "opencode".into();
        a
    };
    let prog = program.to_string_lossy().to_string();
    // A `terminal` method names its own argv and env: they win over the provider default.
    let flow = seq_providers::preferred_login_flow(
        &program,
        &acct(&[("FAKE_ACP_AUTH_REQUIRED", "1")]),
        &d.0,
    )
    .await
    .unwrap();
    let LoginFlow::Pty { argv, env } = &flow;
    assert_eq!(argv.as_slice(), [prog.clone(), "--login".to_string()]);
    assert!(
        env.contains(&("FAKE_ACP_TERM".to_string(), "1".to_string())),
        "{env:?}"
    );
    // The first method wins: with `agent-login` first, the provider's default login command.
    let acct2 = acct(&[("FAKE_ACP_AUTH", "1")]);
    assert_eq!(
        seq_providers::preferred_login_flow(&program, &acct2, &d.0)
            .await
            .unwrap(),
        LoginFlow::Pty {
            argv: vec![prog.clone(), "auth".into(), "login".into()],
            env: acct2.env.clone(),
        }
    );
    // Nothing advertised: the provider default. A provider that is not ACP spawns nothing.
    let acct3 = acct(&[]);
    assert_eq!(
        seq_providers::preferred_login_flow(&program, &acct3, &d.0)
            .await
            .unwrap(),
        LoginFlow::Pty {
            argv: vec![prog.clone(), "auth".into(), "login".into()],
            env: acct3.env.clone(),
        }
    );
    let claude = AccountEnv {
        provider: "claude".into(),
        ..AccountEnv::default()
    };
    assert_eq!(
        seq_providers::preferred_login_flow(&program, &claude, &d.0)
            .await
            .unwrap(),
        LoginFlow::Pty {
            argv: vec![prog.clone(), "auth".into(), "login".into()],
            env: vec![].into(),
        }
    );
    // An agent that cannot answer `initialize` fails like the sign-in it would have led to.
    assert!(seq_providers::preferred_login_flow(
        &program,
        &acct(&[("FAKE_ACP_INIT_ERROR", "1")]),
        &d.0
    )
    .await
    .is_err());
}

#[tokio::test]
async fn acp_auth_methods_surface_as_login_flows() {
    let d = tempdir::Dir::new("acp-auth");
    let acct = acp_account(&d, &[("FAKE_ACP_AUTH", "1")]);
    let program = bin("fake-acp");
    let mut s = acp::AcpSession::start(SessionSpec::new(&program, acct.clone()))
        .await
        .unwrap();
    let m = s.auth_methods();
    assert_eq!(m.len(), 2, "{m:?}");
    assert_eq!(
        (m[0].id.as_str(), m[0].name.as_str()),
        ("agent-login", "Sign in with the agent")
    );
    assert_eq!(m[0].description.as_deref(), Some("Opens the vendor login"));
    let prog = program.to_string_lossy().to_string();
    // an `agent` method is the provider's default CLI login
    assert_eq!(
        m[0].flow,
        LoginFlow::Pty {
            argv: vec![prog.clone()],
            env: acct.env.clone()
        }
    );
    // a `terminal` method names its own args and env
    let LoginFlow::Pty { argv, env } = &m[1].flow;
    assert_eq!(argv, &vec![prog, "--login".to_string()]);
    assert!(env.contains(&("FAKE_ACP_TERM".to_string(), "1".to_string())));
    assert!(env.contains(&acct.env[0]));
    assert_eq!(s.login_flow(), Some(m[0].flow.clone()));
    s.close().await;

    let d2 = tempdir::Dir::new("acp-noauth");
    let mut s = acp::AcpSession::start(SessionSpec::new(bin("fake-acp"), acp_account(&d2, &[])))
        .await
        .unwrap();
    assert!(s.auth_methods().is_empty());
    assert_eq!(s.login_flow(), None);
    s.close().await;
}

#[tokio::test]
async fn acp_new_session_passes_the_mcp_servers() {
    let d = tempdir::Dir::new("acp-mcp");
    let mut spec = SessionSpec::new(bin("fake-acp"), acp_account(&d, &[]));
    spec.mcp_servers.push(McpServerSpec {
        name: "seq".into(),
        command: "seqd".into(),
        args: vec!["mcp".into(), "--socket".into(), "S".into()],
        env: vec![("K".into(), "V".into())],
    });
    let mut s = acp::AcpSession::start(spec).await.unwrap();
    s.prompt("mcp").await.unwrap();
    let t = text(&until(&mut s, is_done).await);
    let got: serde_json::Value = serde_json::from_str(t.rsplit(" mcp=").next().unwrap()).expect(&t);
    assert_eq!(
        got,
        serde_json::json!([{"name":"seq","command":"seqd","args":["mcp","--socket","S"],
            "env":[{"name":"K","value":"V"}]}])
    );
    s.close().await;

    // none configured: the agent is told so explicitly
    let mut s = acp::AcpSession::start(SessionSpec::new(bin("fake-acp"), acp_account(&d, &[])))
        .await
        .unwrap();
    s.prompt("mcp").await.unwrap();
    let t = text(&until(&mut s, is_done).await);
    assert!(t.ends_with(" mcp=[]"), "{t}");
    s.close().await;
}

#[test]
fn login_is_the_cli_flow_and_carries_no_secret() {
    let a = AccountEnv {
        account_id: "a".into(),
        provider: "claude".into(),
        config_dir: "/x".into(),
        env: vec![("CLAUDE_CONFIG_DIR".into(), "/x".into())].into(),
    };
    let f = seq_providers::login_flow("claude", &a);
    // Expectation fixed: `claude /login` only starts an interactive session with "/login" as the first
    // prompt. claude 2.1.296 `claude auth --help` lists `login  Sign in to your Anthropic account`.
    assert_eq!(
        serde_json::to_value(&f).unwrap(),
        serde_json::json!({"kind":"pty","argv":["claude","auth","login"],"env":[["CLAUDE_CONFIG_DIR","/x"]]})
    );
}

/// Codex `account/rateLimits/read` (at start) and `account/rateLimits/updated` (during a turn) end up in
/// `limit_snapshots` as `source: server`, through the same sink the Claude feed uses.
#[tokio::test]
async fn codex_rate_limit_rpc_and_notification_write_server_snapshots() {
    use seq_usage::{Source, Usage, WindowKind};
    use sequence_core::sync::Mutex;
    use std::sync::Arc;
    let usage = Arc::new(Mutex::new(Usage::memory(jiff::tz::TimeZone::UTC).unwrap()));
    let now = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64
    };
    let pct = |w: WindowKind| {
        usage
            .lock()
            .unwrap()
            .limits(Some("acc_codex"), now())
            .unwrap()
            .into_iter()
            .find(|l| l.window == w)
            .map(|l| (l.used_pct, l.source))
    };
    // Negative control: without a sink nothing is written and the session still works.
    let (acct, _d0) = account("codex", "CODEX_HOME");
    let mut plain = codex::CodexSession::start(SessionSpec::new(bin("fake-codex"), acct))
        .await
        .unwrap();
    assert!(plain.read_rate_limits().await.is_ok());
    plain.close().await;
    assert_eq!(pct(WindowKind::FiveHour), None);

    let (acct, _d) = account("codex", "CODEX_HOME");
    let mut spec = SessionSpec::new(bin("fake-codex"), acct);
    let shared = usage.clone();
    spec.limit_sink = Some(LimitSink(seq_usage::live_sink(
        move |f| f(&shared.lock().unwrap()),
        "acc_codex",
    )));
    let mut s = codex::CodexSession::start(spec).await.unwrap();
    // Changed contract: start sends the read and does not wait for it, so its answer lands a moment later.
    eventually(|| pct(WindowKind::FiveHour).is_some()).await;
    assert_eq!(
        pct(WindowKind::FiveHour),
        Some((15.0, Source::Server)),
        "account/rateLimits/read at start"
    );
    assert_eq!(
        pct(WindowKind::Weekly),
        Some((41.0, Source::Server)),
        "secondary window is the weekly one"
    );
    s.prompt("show limits").await.unwrap();
    until(&mut s, is_done).await;
    // The reader task forwards the notification before it reports turn/completed.
    assert_eq!(
        pct(WindowKind::FiveHour),
        Some((62.0, Source::Server)),
        "account/rateLimits/updated"
    );
    let r = s.read_rate_limits().await.unwrap();
    assert_eq!(r["rateLimits"]["primary"]["usedPercent"], 15);
    s.close().await;
}

/// The first turn never waits on `account/rateLimits/read`: the fake answers it only once a turn starts, and the
/// limits still reach the sink when that answer comes.
#[tokio::test]
async fn codex_first_turn_does_not_wait_for_the_rate_limit_read() {
    use sequence_core::sync::Mutex;
    use std::sync::Arc;
    let (mut acct, _d) = account("codex", "CODEX_HOME");
    acct.env.push(("FAKE_LIMITS_AFTER_TURN".into(), "1".into()));
    let mut spec = SessionSpec::new(bin("fake-codex"), acct);
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let w = seen.clone();
    spec.limit_sink = Some(LimitSink(Arc::new(move |l| {
        w.lock().unwrap().push(l.to_string())
    })));
    let mut s = codex::CodexSession::start(spec).await.unwrap();
    s.prompt("hello").await.unwrap();
    until(&mut s, is_done).await;
    // A start that waited on the read gave up on it before this turn, and its late answer reached nobody.
    eventually(|| !seen.lock().unwrap().is_empty()).await;
    let v: serde_json::Value = serde_json::from_str(&seen.lock().unwrap()[0]).unwrap();
    assert_eq!(v["rateLimits"]["primary"]["usedPercent"], 15);
    s.close().await;
}

/// The startup read answers late in the first turn, after that turn's own `account/rateLimits/updated`: the stale
/// snapshot must not overwrite the newer one, and `start` still returns while the read is pending.
#[tokio::test]
async fn codex_late_startup_limits_read_loses_to_a_newer_update() {
    use sequence_core::sync::Mutex;
    use std::sync::Arc;
    let (mut acct, _d) = account("codex", "CODEX_HOME");
    acct.env.push(("FAKE_LIMITS_AFTER_TURN".into(), "1".into()));
    let mut spec = SessionSpec::new(bin("fake-codex"), acct);
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let w = seen.clone();
    spec.limit_sink = Some(LimitSink(Arc::new(move |l| {
        w.lock().unwrap().push(l.to_string())
    })));
    let t0 = std::time::Instant::now();
    let mut s = codex::CodexSession::start(spec).await.unwrap();
    assert!(
        t0.elapsed() < Duration::from_secs(1),
        "start waited on the rate-limit read"
    );
    s.prompt("show limits").await.unwrap();
    until(&mut s, is_done).await;
    // Wire order was updated (62%) then the held read's answer (15%); the read's forward is the only work still in
    // flight once the turn ends, so a short settle sees it land.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let seen = seen.lock().unwrap().clone();
    let last: serde_json::Value =
        serde_json::from_str(seen.last().expect("the turn's update reached the sink")).unwrap();
    assert_eq!(
        last["rateLimits"]["primary"]["usedPercent"], 62,
        "a late startup read overwrote a newer update: {seen:?}"
    );
    assert_eq!(
        seen.len(),
        1,
        "the stale answer was still forwarded: {seen:?}"
    );
    s.close().await;
}

/// Poll `cond` until it holds; the bound only catches an answer that never comes.
async fn eventually(cond: impl Fn() -> bool) {
    for _ in 0..1000 {
        if cond() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("condition never held within 10 s");
}

/// Real liveness: opens the pid, reads the exit code, closes the handle (a dead process can stay
/// openable while someone holds a handle, so "openable" is not "alive").
fn alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
        use windows_sys::Win32::System::Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        // SAFETY: plain Win32 calls; the handle is closed before returning.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return false;
            }
            let mut code = 0u32;
            let ok = GetExitCodeProcess(h, &mut code);
            CloseHandle(h);
            ok != 0 && code == STILL_ACTIVE as u32
        }
    }
    // Changed contract: a zombie (killed, not yet reaped by its parent: close() kills without waiting) counts as
    // gone on Linux, as an exited process does on Windows (exit code no longer STILL_ACTIVE).
    #[cfg(target_os = "linux")]
    if let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        if stat
            .rsplit(')')
            .next()
            .map(|r| r.trim_start().starts_with('Z'))
            == Some(true)
        {
            return false;
        }
    }
    #[cfg(unix)]
    // SAFETY: signal 0 only checks existence.
    unsafe {
        libc::kill(pid as i32, 0) == 0
    }
}

async fn pid_file(dir: &std::path::Path, name: &str) -> u32 {
    for _ in 0..100 {
        if let Ok(s) = std::fs::read_to_string(dir.join(name)) {
            if let Ok(p) = s.trim().parse() {
                return p;
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{name} never appeared");
}

async fn gone(pids: &[u32]) {
    for _ in 0..100 {
        if pids.iter().all(|p| !alive(*p)) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!(
        "still alive after 5 s: {:?}",
        pids.iter().filter(|p| alive(**p)).collect::<Vec<_>>()
    );
}

async fn tree_session() -> (claude::ClaudeSession, u32, u32, tempdir::Dir) {
    let (mut acct, d) = account("claude", "CLAUDE_CONFIG_DIR");
    let pids = tempdir::Dir::new("pids");
    acct.env.push((
        "FAKE_CLAUDE_GRANDCHILD".into(),
        pids.0.to_string_lossy().into(),
    ));
    let s = claude::ClaudeSession::start(SessionSpec::new(bin("fake-claude"), acct))
        .await
        .unwrap();
    let cli = pid_file(&pids.0, "cli.pid").await;
    let grand = pid_file(&pids.0, "grandchild.pid").await;
    // Positive control: both are really running before we kill anything.
    assert!(
        alive(cli) && alive(grand),
        "liveness check must see live processes"
    );
    drop(d);
    (s, cli, grand, pids)
}

#[tokio::test]
async fn closing_a_session_kills_the_cli_and_its_grandchild() {
    let (mut s, cli, grand, _pids) = tree_session().await;
    s.close().await;
    gone(&[cli, grand]).await;
}

#[tokio::test]
async fn dropping_a_session_kills_the_cli_and_its_grandchild() {
    let (s, cli, grand, _pids) = tree_session().await;
    drop(s);
    gone(&[cli, grand]).await;
}

#[tokio::test]
async fn codex_file_changes_become_two_edit_steps_and_a_card_that_names_them() {
    let (acct, _d) = account("codex", "CODEX_HOME");
    // The test owns its folder: an approved patch is written for real, so it must not be the crate's.
    let work = tempdir::Dir::new("codex-work");
    let mut spec = SessionSpec::new(bin("fake-codex"), acct);
    spec.cwd = work.0.clone();
    let mut s = codex::CodexSession::start(spec).await.unwrap();
    s.prompt("change files").await.unwrap();
    let evs = until(&mut s, |e| matches!(e, AgentEvent::Approval { .. })).await;
    let (label, input) = evs
        .iter()
        .find_map(|e| match e {
            AgentEvent::Approval { label, input, .. } => Some((label.clone(), input.clone())),
            _ => None,
        })
        .unwrap();
    assert_eq!(label, "Edit 2 files", "the card names what it is about");
    assert_eq!(input["paths"], serde_json::json!(["src/a.rs", "src/b.rs"]));
    s.respond(&approval_id(&evs), Decision::Allow)
        .await
        .unwrap();
    let evs = until(&mut s, is_done).await;
    let edits: Vec<(String, Option<u32>, Option<u32>, bool)> = evs
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Step {
                kind: sequence_core::event::StepKind::Edit,
                target,
                added,
                removed,
                patch,
                ..
            } => Some((
                target.clone(),
                *added,
                *removed,
                patch.as_deref().is_some_and(|p| !p.is_empty()),
            )),
            _ => None,
        })
        .collect();
    assert_eq!(edits.len(), 2, "{edits:?}");
    assert_eq!(edits[0], ("src/a.rs".to_string(), Some(1), Some(1), true));
    assert_eq!(edits[1], ("src/b.rs".to_string(), Some(2), Some(0), true));
    s.close().await;
    assert!(
        work.0.join("src/b.rs").is_file(),
        "the approved patch lands in the session's folder"
    );
    let leaked = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/b.rs");
    assert!(
        !leaked.exists(),
        "the approved patch was written into {}",
        leaked.display()
    );
}

/// #568: the session's own server list on the init line reaches the spec's brought sink once per
/// session start, names and states only, without the servers Nova puts in the session's config.
#[tokio::test]
async fn claude_init_server_list_reaches_the_brought_sink() {
    use sequence_core::connectors::BroughtServer;
    use sequence_core::sync::Mutex;
    use std::sync::Arc;
    let (mut acct, _d) = account("claude", "CLAUDE_CONFIG_DIR");
    acct.env.push((
        "FAKE_CLAUDE_MCP".into(),
        r#"[{"name":"seq","status":"connected"},{"name":"seqc_github","status":"connected"},{"name":"claude_ai_Gmail","status":"connected"},{"name":"claude_ai_Slack","status":"needs-auth","url":"https://x"}]"#.into(),
    ));
    let got: Arc<Mutex<Vec<Vec<BroughtServer>>>> = Default::default();
    let g = got.clone();
    let mut spec = SessionSpec::new(bin("fake-claude"), acct);
    spec.brought_sink = Some(seq_providers::BroughtSink(Arc::new(move |servers| {
        g.lock().unwrap().push(servers);
    })));
    let mut session = claude::ClaudeSession::start(spec).await.unwrap();
    until(&mut session, |e| matches!(e, AgentEvent::Session { .. })).await;
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while got.lock().unwrap().is_empty() && std::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    session.close().await;
    assert_eq!(
        *got.lock().unwrap(),
        vec![vec![
            BroughtServer {
                name: "claude_ai_Gmail".into(),
                status: "connected".into()
            },
            BroughtServer {
                name: "claude_ai_Slack".into(),
                status: "needs-auth".into()
            },
        ]]
    );
}

/// Every test gets a config directory of its own, also when many start in the same clock tick: a shared one was removed
/// by the first test to finish while the other's fake CLI still wrote its rollout there (PR 968's hung elicitation test).
#[test]
fn test_dirs_made_at_the_same_moment_are_distinct() {
    let made: Vec<_> = (0..8)
        .map(|_| {
            std::thread::spawn(|| {
                (0..200)
                    .map(|_| tempdir::Dir::new("same"))
                    .collect::<Vec<_>>()
            })
        })
        .collect();
    let dirs: Vec<tempdir::Dir> = made.into_iter().flat_map(|t| t.join().unwrap()).collect();
    let paths: std::collections::HashSet<_> = dirs.iter().map(|d| d.0.clone()).collect();
    assert_eq!(
        paths.len(),
        dirs.len(),
        "two tests were given the same directory"
    );
}

/// An agent-handled sign-in method is answered over ACP `authenticate` (a browser the agent opens itself), a terminal one is not.
#[tokio::test]
async fn acp_authenticate_runs_an_agent_handled_method() {
    let d = tempdir::Dir::new("acp-authenticate");
    let seen = d.0.join("auth-seen");
    let seen_s = seen.to_string_lossy().to_string();
    let program = bin("fake-acp");
    let spec = |extra: &[(&str, &str)]| {
        let mut env = vec![
            ("FAKE_ACP_AUTH", "1"),
            ("FAKE_ACP_AUTHFILE", seen_s.as_str()),
        ];
        env.extend_from_slice(extra);
        SessionSpec::new(&program, acp_account(&d, &env))
    };
    let methods = acp::discover_auth_methods(spec(&[])).await.unwrap();
    let flags: Vec<(&str, bool)> = methods.iter().map(|m| (m.id.as_str(), m.via_acp)).collect();
    assert_eq!(flags, [("agent-login", true), ("term-login", false)]);
    acp::authenticate(spec(&[]), "agent-login").await.unwrap();
    assert_eq!(
        std::fs::read_to_string(&seen).unwrap().trim(),
        "agent-login"
    );
    // The agent refusing the sign-in is an error, not a silent success.
    let e = acp::authenticate(spec(&[("FAKE_ACP_AUTH_FAIL", "1")]), "agent-login")
        .await
        .unwrap_err();
    assert!(e.to_string().contains("sign-in refused"), "{e}");
    // A method the agent did not list is never sent.
    assert!(acp::authenticate(spec(&[]), "nope").await.is_err());
    assert_eq!(
        std::fs::read_to_string(&seen).unwrap().lines().count(),
        1,
        "nothing was sent for the unlisted method"
    );
    // A terminal method is the CLI's own login in a pane, never an ACP call.
    assert!(acp::authenticate(spec(&[]), "term-login").await.is_err());
}

/// An ACP agent that crashes mid-turn emits exactly one Exit carrying the end of its stderr,
/// matching Claude and Codex (no empty stderr_tail and no duplicate Exit from the connection task).
#[tokio::test]
async fn an_acp_agent_that_crashes_mid_stream_emits_one_exit_with_its_stderr_tail() {
    let d = tempdir::Dir::new("acp-crash-stderr");
    let acct = acp_account(
        &d,
        &[
            ("FAKE_ACP_CRASH", "1"),
            (
                "FAKE_ACP_CRASH_STDERR",
                "Invalid API key - Please run /login",
            ),
        ],
    );
    let mut s = acp::AcpSession::start(SessionSpec::new(bin("fake-acp"), acct))
        .await
        .unwrap();
    s.prompt("hello").await.unwrap();
    let mut evs = until(&mut s, |e| matches!(e, AgentEvent::Exit { .. })).await;
    while let Ok(Some(ev)) =
        tokio::time::timeout(Duration::from_millis(400), s.events().recv()).await
    {
        evs.push(ev);
    }
    let exits: Vec<&String> = evs
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Exit { stderr_tail, .. } => Some(stderr_tail),
            _ => None,
        })
        .collect();
    assert_eq!(exits.len(), 1, "one crash is one Exit: {evs:?}");
    assert!(
        exits[0].contains("Invalid API key"),
        "the Exit carries why the agent died: {:?}",
        exits[0]
    );
    s.close().await;
}

/// When steer's cancel-drain times out, an orphaned cancelled prompt must not surface (or apply) a
/// late tool approval. fake-acp's `hold-ignore` ignores cancel, waits past the drain, then asks.
#[tokio::test]
async fn acp_steer_drain_timeout_does_not_surface_late_approvals_from_cancelled_prompt() {
    // Short drain so this hits the timeout path without waiting the production 10 s.
    std::env::set_var("SEQ_ACP_CANCEL_DRAIN_MS", "200");
    let d = tempdir::Dir::new("acp-drain-timeout");
    let mut s = acp::AcpSession::start(SessionSpec::new(
        bin("fake-acp"),
        acp_account(&d, &[("FAKE_ACP_HOLD_IGNORE", "0.5")]),
    ))
    .await
    .unwrap();

    s.prompt("hold-ignore").await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    s.steer("use rebase").await.unwrap();

    let mut evs = Vec::new();
    let mut saw_late = false;
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        let ev = match tokio::time::timeout(left, s.events().recv()).await {
            Ok(Some(ev)) => ev,
            _ => break,
        };
        if let AgentEvent::Approval { id, label, .. } = &ev {
            if label.contains("late-orphan") {
                saw_late = true;
                // Unblock the stuck fake so the steered prompt can run; the assertion still fails.
                let id = id.clone();
                let _ = s.respond(&id, Decision::Deny).await;
            }
        }
        let done = is_done(&ev);
        evs.push(ev);
        if done {
            break;
        }
    }

    assert!(
        !saw_late,
        "cancelled prompt must not surface a late approval after drain timeout: {evs:?}"
    );
    assert!(
        evs.iter().any(is_done),
        "steered turn should finish: {evs:?}"
    );
    assert!(
        text(&evs).contains("got: use rebase"),
        "steered prompt should run: {}",
        text(&evs)
    );
    s.close().await;
}

/// Interrupting or steering an ACP session while a permission request is pending must cancel the
/// pending permission (ACP `RequestPermissionOutcome::Cancelled`) so the turn settles at once
/// instead of waiting out the 10 s steer timeout or deadlocking.
#[tokio::test]
async fn acp_interrupt_and_steer_during_a_pending_tool_cancel_it_at_once() {
    let d = tempdir::Dir::new("acp-mid-tool");
    let mut s = acp::AcpSession::start(SessionSpec::new(bin("fake-acp"), acp_account(&d, &[])))
        .await
        .unwrap();

    // Interrupt mid-tool: pending permission is cancelled and the turn finishes promptly.
    s.prompt("approve").await.unwrap();
    until(&mut s, |e| matches!(e, AgentEvent::Approval { .. })).await;
    let t0 = std::time::Instant::now();
    s.interrupt().await.unwrap();
    let evs = tokio::time::timeout(Duration::from_secs(3), until(&mut s, is_done))
        .await
        .expect("interrupt mid-tool settled without hanging");
    assert!(t0.elapsed() < Duration::from_secs(3), "{:?}", t0.elapsed());
    assert!(
        text(&evs).contains("outcome=cancelled"),
        "permission was cancelled per ACP spec: {}",
        text(&evs)
    );
    assert!(
        evs.iter().any(|e| matches!(
            e,
            AgentEvent::ApprovalResolved {
                decision: Decision::Deny,
                ..
            }
        )),
        "pending approval resolved: {evs:?}"
    );

    // Steer during a tool: cancels pending permission, settles old turn quickly (< 3 s, not 10 s),
    // and completes the steered prompt.
    s.prompt("approve").await.unwrap();
    until(&mut s, |e| matches!(e, AgentEvent::Approval { .. })).await;
    let t1 = std::time::Instant::now();
    s.steer("use rebase").await.unwrap();
    let evs = tokio::time::timeout(Duration::from_secs(3), until(&mut s, is_done))
        .await
        .expect("steer during tool settled without hitting the 10 s timeout");
    assert!(t1.elapsed() < Duration::from_secs(3), "{:?}", t1.elapsed());
    assert!(text(&evs).contains("got: use rebase"), "{}", text(&evs));
    s.close().await;
}

/// On Windows `std::fs::canonicalize` returns a `\\?\` verbatim path (which `live.rs` stores in
/// `spec.cwd`). Passing it verbatim to `.cmd` shims makes `cmd.exe` reject it and fall back to
/// `C:\Windows`, and `claude::project_slug` turned `\\?\C:\...` into `----C--...`, breaking
/// `has_transcript` (native resume after an app restart) and `scratch_root`.
#[tokio::test]
async fn canonicalized_cwd_resumes_claude_after_restart_and_keeps_working_dir_for_all_drivers() {
    // 1. Claude: start with canonicalized cwd, finish a turn (fake-claude writes the real transcript
    // under CLAUDE_CONFIG_DIR/projects/<slug(os.getcwd())>/claude-s1.jsonl), close (restart), resume.
    let work = tempdir::Dir::new("canon-claude-work");
    let canon = std::fs::canonicalize(&work.0).unwrap();
    let (acct, _home) = account("claude", "CLAUDE_CONFIG_DIR");
    let mut spec = SessionSpec::new(bin("fake-claude"), acct.clone());
    spec.cwd = canon.clone();
    let mut s1 = claude::ClaudeSession::start(spec).await.unwrap();
    s1.prompt("WRITE hello.txt\nfrom-claude\nEND")
        .await
        .unwrap();
    until(&mut s1, is_done).await;
    let sid = s1.id().expect("turn 1 reported session id");
    s1.close().await;
    assert!(
        work.0.join("hello.txt").is_file(),
        "fake-claude ran in the project folder, not C:\\Windows"
    );

    let mut resume_spec = SessionSpec::new(bin("fake-claude"), acct);
    resume_spec.cwd = canon.clone();
    resume_spec.resume = Some(sid.clone());
    let mut s2 = claude::ClaudeSession::start(resume_spec)
        .await
        .expect("Claude native resume finds its transcript for a canonicalized cwd");
    s2.prompt("after restart").await.unwrap();
    until(&mut s2, is_done).await;
    assert_eq!(s2.id().as_deref(), Some(sid.as_str()));
    s2.close().await;

    // 2. Codex: thread/start gets a plain cwd (no \\?\ prefix) and writes inside the project folder.
    let cwork = tempdir::Dir::new("canon-codex-work");
    let ccanon = std::fs::canonicalize(&cwork.0).unwrap();
    let (mut cacct, chome) = account("codex", "CODEX_HOME");
    let start_log = chome.0.join("start.json");
    cacct.env.push((
        "FAKE_CODEX_START".into(),
        start_log.to_string_lossy().into_owned(),
    ));
    let mut cspec = SessionSpec::new(bin("fake-codex"), cacct);
    cspec.cwd = ccanon;
    let mut cs = codex::CodexSession::start(cspec).await.unwrap();
    cs.prompt("save notes").await.unwrap();
    until(&mut cs, is_done).await;
    cs.close().await;
    assert!(cwork.0.join("notes.md").is_file(), "codex wrote in project");
    let started: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&start_log).unwrap()).unwrap();
    let sent_cwd = started["cwd"].as_str().unwrap_or_default();
    assert!(
        !sent_cwd.starts_with(r"\\?\"),
        "codex thread/start must not send a verbatim \\\\?\\ cwd: {sent_cwd}"
    );

    // 3. ACP: session/new and .cmd shim keep the project folder without \\?\ prefix.
    let awork = tempdir::Dir::new("canon-acp-work");
    let acanon = std::fs::canonicalize(&awork.0).unwrap();
    let ahome = tempdir::Dir::new("canon-acp-home");
    let mut aspec = SessionSpec::new(bin("fake-acp"), acp_account(&ahome, &[]));
    aspec.cwd = acanon;
    let mut asess = acp::AcpSession::start(aspec).await.unwrap();
    asess.prompt("perm-edit").await.unwrap();
    let evs = until(&mut asess, |e| matches!(e, AgentEvent::Approval { .. })).await;
    asess
        .respond(&approval_id(&evs), Decision::Allow)
        .await
        .unwrap();
    until(&mut asess, is_done).await;
    asess.close().await;
    assert!(awork.0.join("made.txt").is_file(), "acp wrote in project");
}
