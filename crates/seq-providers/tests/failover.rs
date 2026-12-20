//! Cross-agent failover against the fake CLIs: fake-claude (and fake-codex) simulate an exhausted
//! plan. No real CLI, account or network. Failover happens only to a different provider's agent.
use async_trait::async_trait;
use seq_providers::failover::{drive, Failover, Host};
use seq_providers::test_support::isolated;
use seq_providers::{AccountEnv, AgentEvent, Decision, Session, SessionSpec};
use sequence_core::context::pack_handoff;
use sequence_core::failover::{agent_label, Candidate};
use sequence_core::sync::Mutex;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{broadcast, mpsc, oneshot};

fn bin(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(format!("{name}{}", if cfg!(windows) { ".cmd" } else { "" }))
}

type Env = Vec<(String, String)>;

fn env(pairs: &[(&str, &str)]) -> Env {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

struct TestHost {
    others: Vec<Candidate>,
    /// How many times the driver asked for candidates (it runs CLI status commands in the app).
    asked: std::sync::atomic::AtomicUsize,
    opened: Mutex<Vec<String>>,
    /// Env for the codex session a failover opens.
    codex_env: Env,
    dirs: Mutex<Vec<PathBuf>>,
}

impl TestHost {
    fn new(others: Vec<Candidate>, codex_env: &[(&str, &str)]) -> Arc<Self> {
        Arc::new(TestHost {
            others,
            asked: Default::default(),
            opened: Mutex::default(),
            codex_env: env(codex_env),
            dirs: Mutex::default(),
        })
    }
    fn opened(&self) -> Vec<String> {
        self.opened.lock().unwrap().clone()
    }
    async fn session(&self, agent: &str, extra: &Env) -> Box<dyn Session> {
        // One directory per session in the process: tests run in parallel, and a host that is dropped
        // removes its directories, so a name derived from the host would be shared with another test's.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "seqp-failover-{agent}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        self.dirs.lock().unwrap().push(dir.clone());
        let var = if agent == "codex" {
            "CODEX_HOME"
        } else {
            "CLAUDE_CONFIG_DIR"
        };
        let mut vars = vec![(var.to_string(), dir.to_string_lossy().into_owned())];
        vars.extend(extra.iter().cloned());
        let account = AccountEnv {
            account_id: format!("acc_{agent}"),
            provider: agent.into(),
            config_dir: dir,
            env: vars.into(),
        };
        seq_providers::open(isolated(SessionSpec::new(
            bin(&format!("fake-{agent}")),
            account,
        )))
        .await
        .unwrap()
    }
}

impl Drop for TestHost {
    fn drop(&mut self) {
        for d in self.dirs.lock().unwrap().iter() {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}

#[async_trait]
impl Host for TestHost {
    async fn open(&self, agent: &str, _program: &Path) -> Result<Box<dyn Session>, String> {
        self.opened.lock().unwrap().push(agent.into());
        if agent == "nope" {
            return Err("cannot start".into());
        }
        Ok(self.session(agent, &self.codex_env).await)
    }
    async fn approve(&self, _tool: &str, _input: serde_json::Value) -> Decision {
        Decision::Allow
    }
    fn account_id(&self, agent: &str) -> String {
        format!("acc_{agent}")
    }
    async fn candidates(&self, _current: &str) -> Vec<Candidate> {
        self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.others.clone()
    }
}

fn cand(agent: &str) -> Candidate {
    Candidate {
        agent: agent.into(),
        program: bin(&format!("fake-{agent}")),
    }
}

const PROMPT: &str = "refactor the parser";

fn failover() -> (Failover, broadcast::Sender<String>) {
    let (tx, rx) = broadcast::channel(8);
    let f = Failover {
        limits: rx,
        handoff: Box::new(|from, partial| {
            pack_handoff(&[], &[], PROMPT, &agent_label(from), partial, 24_000).prompt
        }),
        on_switch: None,
    };
    (f, tx)
}

type Run = (Vec<AgentEvent>, String);

async fn run(host: &TestHost, first_env: &[(&str, &str)], fo: Option<Failover>) -> Run {
    let first = host.session("claude", &env(first_env)).await;
    let (tx, mut rx) = mpsc::channel(256);
    let (_keep, mut stop) = oneshot::channel::<()>();
    let text = tokio::time::timeout(
        Duration::from_secs(20),
        drive(host, first, "claude", PROMPT, fo, &tx, &mut stop),
    )
    .await
    .expect("turn ended");
    drop(tx);
    let mut evs = vec![];
    while let Some(e) = rx.recv().await {
        evs.push(e);
    }
    (evs, text)
}

fn failovers(evs: &[AgentEvent]) -> Vec<(String, String, String)> {
    evs.iter()
        .filter_map(|e| match e {
            AgentEvent::Failover { from, to, note } => {
                Some((from.clone(), to.clone(), note.clone()))
            }
            _ => None,
        })
        .collect()
}

fn errors(evs: &[AgentEvent]) -> Vec<&str> {
    evs.iter()
        .filter_map(|e| match e {
            AgentEvent::Error { message } => Some(message.as_str()),
            _ => None,
        })
        .collect()
}

fn texts(evs: &[AgentEvent]) -> String {
    evs.iter()
        .filter_map(|e| match e {
            AgentEvent::Text { delta, .. } => Some(delta.as_str()),
            _ => None,
        })
        .collect()
}

fn ends_with_exit(evs: &[AgentEvent]) -> bool {
    matches!(evs.last(), Some(AgentEvent::Exit { code: Some(0), .. }))
}

#[tokio::test]
async fn a_limit_error_continues_on_the_next_agent_with_the_packed_context() {
    let host = TestHost::new(vec![cand("codex")], &[]);
    let (fo, _tx) = failover();
    let (evs, text) = run(&host, &[("FAKE_LIMIT", "1")], Some(fo)).await;
    assert_eq!(
        failovers(&evs),
        [(
            "claude".to_string(),
            "codex".to_string(),
            "Claude hit its limit. Continuing on Codex.".to_string()
        )]
    );
    assert!(
        errors(&evs).is_empty(),
        "the limit error is replaced by the note: {evs:?}"
    );
    assert_eq!(host.opened(), ["codex"]);
    let said = texts(&evs);
    assert!(said.contains("codex_home="), "codex answered: {said}");
    // The handoff prompt reached codex: the request, claude's partial reply, the continue note.
    assert!(said.contains("user: refactor the parser"), "{said}");
    assert!(
        said.contains("agent: config_dir="),
        "partial reply carried: {said}"
    );
    assert!(said.contains("Claude reached its usage limit"), "{said}");
    assert!(text.contains("codex_home="));
    let at = |p: fn(&AgentEvent) -> bool| evs.iter().position(p).unwrap();
    assert!(
        at(|e| matches!(e, AgentEvent::Failover { .. }))
            < at(|e| matches!(e, AgentEvent::Done { .. }))
    );
    assert!(ends_with_exit(&evs));
    assert_eq!(
        evs.iter()
            .filter(|e| matches!(e, AgentEvent::Exit { .. }))
            .count(),
        1
    );
}

#[tokio::test]
async fn without_failover_the_limit_is_shown_and_nothing_else_is_opened() {
    let host = TestHost::new(vec![cand("codex")], &[]);
    let (evs, _) = run(&host, &[("FAKE_LIMIT", "1")], None).await;
    assert!(failovers(&evs).is_empty());
    let errs = errors(&evs);
    assert_eq!(errs.len(), 1, "{evs:?}");
    assert!(errs[0].contains("usage limit reached"));
    assert!(host.opened().is_empty());
    assert_eq!(
        host.asked.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "a project without failover never looks for another agent"
    );
    assert!(ends_with_exit(&evs));
    // Positive control for the harness: no limit means a normal turn with no failover either.
    let host = TestHost::new(vec![cand("codex")], &[]);
    let (fo, _tx) = failover();
    let (evs, _) = run(&host, &[], Some(fo)).await;
    assert!(
        failovers(&evs).is_empty() && errors(&evs).is_empty(),
        "{evs:?}"
    );
    assert!(evs.iter().any(|e| matches!(e, AgentEvent::Done { .. })));
    assert!(host.opened().is_empty());
}

#[tokio::test]
async fn a_candidate_of_the_same_provider_is_never_used() {
    // The only "other" agent is another claude: that is account switching, so it must not happen.
    let host = TestHost::new(vec![cand("claude")], &[]);
    let (fo, _tx) = failover();
    let (evs, _) = run(&host, &[("FAKE_LIMIT", "1")], Some(fo)).await;
    assert!(failovers(&evs).is_empty());
    assert_eq!(errors(&evs).len(), 1);
    assert!(host.opened().is_empty());
    // No candidates at all: same outcome.
    let host = TestHost::new(vec![], &[]);
    let (fo, _tx) = failover();
    let (evs, _) = run(&host, &[("FAKE_LIMIT", "1")], Some(fo)).await;
    assert!(failovers(&evs).is_empty());
    assert_eq!(errors(&evs).len(), 1);
    assert!(host.opened().is_empty());
}

#[tokio::test]
async fn a_candidate_that_cannot_start_is_skipped_for_the_next() {
    let host = TestHost::new(vec![cand("nope"), cand("codex")], &[]);
    let (fo, _tx) = failover();
    let (evs, _) = run(&host, &[("FAKE_LIMIT", "1")], Some(fo)).await;
    assert_eq!(failovers(&evs).len(), 1);
    assert_eq!(failovers(&evs)[0].1, "codex");
    assert_eq!(host.opened(), ["nope", "codex"]);
    assert!(errors(&evs).is_empty(), "{evs:?}");
    // When nothing can start, the original limit is shown.
    let host = TestHost::new(vec![cand("nope")], &[]);
    let (fo, _tx) = failover();
    let (evs, _) = run(&host, &[("FAKE_LIMIT", "1")], Some(fo)).await;
    assert!(failovers(&evs).is_empty());
    assert!(errors(&evs)[0].contains("usage limit reached"));
}

#[tokio::test]
async fn a_second_limit_with_no_agent_left_shows_the_error_after_one_failover() {
    let host = TestHost::new(vec![cand("codex")], &[("FAKE_LIMIT", "1")]);
    let (fo, _tx) = failover();
    let (evs, _) = run(&host, &[("FAKE_LIMIT", "1")], Some(fo)).await;
    assert_eq!(failovers(&evs).len(), 1, "no ping-pong");
    assert_eq!(host.opened(), ["codex"]);
    let errs = errors(&evs);
    assert_eq!(errs.len(), 1, "{evs:?}");
    assert!(errs[0].contains("usage limit"));
    assert!(ends_with_exit(&evs));
}

#[tokio::test]
async fn a_hundred_percent_threshold_for_the_running_account_keeps_the_turn_running() {
    let host = TestHost::new(vec![cand("codex")], &[]);
    let (fo, limit_tx) = failover();
    let first = host.session("claude", &env(&[("FAKE_HOLD", "1")])).await;
    let (tx, mut rx) = mpsc::channel(256);
    let (stop_tx, mut stop) = oneshot::channel::<()>();
    let h = host.clone();
    let task =
        tokio::spawn(
            async move { drive(&*h, first, "claude", PROMPT, Some(fo), &tx, &mut stop).await },
        );
    let mut evs = vec![];
    // The turn is running: claude has written its partial reply and then holds.
    loop {
        let e = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .unwrap()
            .unwrap();
        let is_text = matches!(e, AgentEvent::Text { .. });
        evs.push(e);
        if is_text {
            break;
        }
    }
    // Negative control: another account reaching 100 % does not move this thread.
    limit_tx.send("acc_codex".into()).unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(700), rx.recv())
            .await
            .is_err(),
        "no event for another account's limit"
    );
    assert!(host.opened().is_empty());
    limit_tx.send("acc_claude".into()).unwrap();
    assert!(tokio::time::timeout(Duration::from_millis(700), rx.recv())
        .await
        .is_err());
    assert!(host.opened().is_empty());
    assert_eq!(host.asked.load(std::sync::atomic::Ordering::SeqCst), 0);
    stop_tx.send(()).unwrap();
    while let Ok(Some(e)) = tokio::time::timeout(Duration::from_secs(10), rx.recv()).await {
        evs.push(e);
    }
    let text = task.await.unwrap();
    assert!(failovers(&evs).is_empty());
    assert!(host.opened().is_empty());
    assert!(!text.is_empty());
    assert_eq!(text, texts(&evs));
    assert!(errors(&evs).is_empty());
    assert!(ends_with_exit(&evs));
}

#[tokio::test]
async fn a_crash_mid_run_continues_on_the_next_agent_with_the_partial_reply() {
    // fake-claude answers, then dies with exit code 7 and no result line.
    let host = TestHost::new(vec![cand("codex")], &[]);
    let (fo, _tx) = failover();
    let (evs, text) = run(&host, &[("FAKE_CRASH", "1")], Some(fo)).await;
    assert_eq!(
        failovers(&evs),
        [(
            "claude".to_string(),
            "codex".to_string(),
            "Claude stopped. Continuing on Codex.".to_string()
        )]
    );
    assert!(errors(&evs).is_empty(), "{evs:?}");
    assert_eq!(host.opened(), ["codex"]);
    let said = texts(&evs);
    assert!(
        said.contains("agent: config_dir="),
        "partial reply carried: {said}"
    );
    assert!(
        text.contains("codex_home="),
        "codex finished the turn: {text}"
    );
    assert!(evs.iter().any(|e| matches!(e, AgentEvent::Done { .. })));
    assert!(ends_with_exit(&evs));
}

#[tokio::test]
async fn a_rate_limit_message_continues_on_the_next_agent() {
    let host = TestHost::new(vec![cand("codex")], &[]);
    let (fo, _tx) = failover();
    let (evs, text) = run(&host, &[("FAKE_RATE_LIMIT", "1")], Some(fo)).await;
    assert_eq!(
        failovers(&evs),
        [(
            "claude".to_string(),
            "codex".to_string(),
            "Claude was rate limited. Continuing on Codex.".to_string()
        )]
    );
    assert!(errors(&evs).is_empty(), "{evs:?}");
    assert_eq!(host.opened(), ["codex"]);
    assert!(text.contains("codex_home="));
    assert!(ends_with_exit(&evs));
}

fn switches(evs: &[AgentEvent]) -> Vec<(String, String, String)> {
    evs.iter()
        .filter_map(|e| match e {
            AgentEvent::ProviderSwitch { from, to, reason } => {
                Some((from.clone(), to.clone(), reason.clone()))
            }
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn each_hop_emits_one_provider_switch_with_its_reason() {
    for (var, reason) in [("FAKE_LIMIT", "limit"), ("FAKE_RATE_LIMIT", "rate_limit")] {
        let host = TestHost::new(vec![cand("codex")], &[]);
        let (fo, _tx) = failover();
        let (evs, _) = run(&host, &[(var, "1")], Some(fo)).await;
        assert_eq!(
            switches(&evs),
            [(
                "claude".to_string(),
                "codex".to_string(),
                reason.to_string()
            )]
        );
    }
    let host = TestHost::new(vec![cand("codex")], &[]);
    let (evs, _) = run(&host, &[("FAKE_LIMIT", "1")], None).await;
    assert!(switches(&evs).is_empty(), "no hop, no switch: {evs:?}");
}

#[tokio::test]
async fn a_crash_or_rate_limit_never_rotates_accounts_and_without_failover_nothing_moves() {
    // The only other agent is another claude account: never used, the first failure stays what it was.
    for var in ["FAKE_CRASH", "FAKE_RATE_LIMIT"] {
        let host = TestHost::new(vec![cand("claude")], &[]);
        let (fo, _tx) = failover();
        let (evs, _) = run(&host, &[(var, "1")], Some(fo)).await;
        assert!(failovers(&evs).is_empty(), "{var}");
        assert!(host.opened().is_empty(), "{var}");
        // No failover for the project: nothing is looked up or opened.
        let host = TestHost::new(vec![cand("codex")], &[]);
        let (evs, _) = run(&host, &[(var, "1")], None).await;
        assert!(
            failovers(&evs).is_empty() && host.opened().is_empty(),
            "{var}"
        );
        assert_eq!(
            host.asked.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "{var}"
        );
    }
    // A crash with nowhere to go says so (a spinner that never ends is worse); a rate limit with nowhere to go is shown as sent.
    let host = TestHost::new(vec![], &[]);
    let (fo, _tx) = failover();
    let (evs, _) = run(&host, &[("FAKE_CRASH", "1")], Some(fo)).await;
    assert_eq!(errors(&evs), ["Claude stopped unexpectedly."], "{evs:?}");
    assert!(failovers(&evs).is_empty() && ends_with_exit(&evs));
    let host = TestHost::new(vec![], &[]);
    let (fo, _tx) = failover();
    let (evs, _) = run(&host, &[("FAKE_RATE_LIMIT", "1")], Some(fo)).await;
    assert!(errors(&evs)[0].contains("429"), "{evs:?}");
    assert!(ends_with_exit(&evs));
}

#[tokio::test]
async fn a_second_crash_does_not_ping_pong() {
    // Both agents die: one failover, then the turn ends.
    let host = TestHost::new(vec![cand("codex")], &[("FAKE_CRASH", "1")]);
    let (fo, _tx) = failover();
    let (evs, _) = run(&host, &[("FAKE_CRASH", "1")], Some(fo)).await;
    assert_eq!(failovers(&evs).len(), 1, "{evs:?}");
    assert_eq!(errors(&evs), ["Codex stopped unexpectedly."], "{evs:?}");
    assert_eq!(host.opened(), ["codex"]);
    assert!(ends_with_exit(&evs));
}

/// A dead CLI's last stderr words are the turn's error, not a bare "stopped": what a real CLI leaves there
/// (a sign-in it lost, a flag it refuses) is the reason the user reads.
#[tokio::test]
async fn a_crash_reports_the_reason_the_cli_left_on_stderr() {
    let host = TestHost::new(vec![], &[]);
    let (fo, _tx) = failover();
    let (evs, _) = run(
        &host,
        &[
            ("FAKE_CRASH", "1"),
            ("FAKE_CRASH_STDERR", "Invalid API key - Please run /login"),
        ],
        Some(fo),
    )
    .await;
    assert_eq!(
        errors(&evs),
        ["Claude stopped unexpectedly: Invalid API key - Please run /login."],
        "{evs:?}"
    );
    assert!(failovers(&evs).is_empty() && ends_with_exit(&evs));
}

fn runlog_root(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("seqp-continue-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    root
}

/// A failover that, like the app's, writes the switch (with the error that caused it) to the thread's run log.
fn failover_logging(root: &Path, thread: i64) -> (Failover, broadcast::Sender<String>) {
    let (mut f, tx) = failover();
    let root = root.to_path_buf();
    f.on_switch = Some(Box::new(move |from, to, message| {
        sequence_core::runlog::sink_switch(&root, thread, from, to, message)
    }));
    (f, tx)
}

#[tokio::test]
async fn the_error_that_ended_the_turn_is_searchable_in_the_run_log_after_the_switch() {
    use sequence_core::runlog::{user_record, Kind, RunLog};
    const E: &str = "API Error: 429 Rate limit reached for requests";
    let root = runlog_root("probe");
    let log = RunLog::at(&root);
    // Turns 1 and 2 are in the log; turn 3 is the one agent A fails.
    log.append(7, user_record("claude", "turn one")).unwrap();
    log.append(7, user_record("claude", "turn two")).unwrap();
    let host = TestHost::new(vec![cand("codex")], &[]);
    let (fo, _tx) = failover_logging(&root, 7);
    let (evs, _) = run(&host, &[("FAKE_RATE_LIMIT", "1")], Some(fo)).await;
    assert_eq!(failovers(&evs).len(), 1, "{evs:?}");
    // What B's session_search("error") (run_search) runs: scoped to this thread, nothing re-pasted.
    let hits = log.search("error", Some(7), &[], 10).unwrap();
    let hit = hits
        .iter()
        .find(|h| h.snippet.contains(E))
        .unwrap_or_else(|| panic!("E not found verbatim: {hits:?}"));
    assert_eq!(hit.kind, Kind::ProviderSwitch);
    assert!(log.search("error", Some(8), &[], 10).unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn without_the_hook_the_switch_leaves_the_error_out_of_the_log() {
    let root = runlog_root("off");
    let host = TestHost::new(vec![cand("codex")], &[]);
    let (fo, _tx) = failover();
    let (evs, _) = run(&host, &[("FAKE_RATE_LIMIT", "1")], Some(fo)).await;
    assert_eq!(failovers(&evs).len(), 1);
    assert!(!root.exists());
}

struct Scripted {
    rx: mpsc::Receiver<AgentEvent>,
    prompts: Arc<Mutex<Vec<String>>>,
}

#[async_trait]
impl Session for Scripted {
    fn id(&self) -> Option<String> {
        Some("scripted".into())
    }
    fn events(&mut self) -> &mut mpsc::Receiver<AgentEvent> {
        &mut self.rx
    }
    async fn prompt(&mut self, text: &str) -> seq_providers::Result<()> {
        self.prompts.lock().unwrap().push(text.into());
        Ok(())
    }
    async fn steer(&mut self, _text: &str) -> seq_providers::Result<()> {
        Ok(())
    }
    async fn interrupt(&mut self) -> seq_providers::Result<()> {
        Ok(())
    }
    async fn respond(&mut self, _id: &str, _d: Decision) -> seq_providers::Result<()> {
        Ok(())
    }
    async fn fork(&mut self) -> seq_providers::Result<String> {
        Err(seq_providers::Error::Protocol("unsupported".into()))
    }
    async fn close(&mut self) {}
}

struct Takeover {
    next: Mutex<Option<Box<dyn Session>>>,
}

#[async_trait]
impl Host for Takeover {
    async fn open(&self, _agent: &str, _program: &Path) -> Result<Box<dyn Session>, String> {
        self.next.lock().unwrap().take().ok_or("none".into())
    }
    async fn approve(&self, _tool: &str, _input: serde_json::Value) -> Decision {
        Decision::Allow
    }
    fn account_id(&self, agent: &str) -> String {
        format!("acc_{agent}")
    }
    async fn candidates(&self, _current: &str) -> Vec<Candidate> {
        vec![cand("codex")]
    }
}

fn scripted(turns: Vec<AgentEvent>) -> (Box<dyn Session>, Arc<Mutex<Vec<String>>>) {
    let (tx, rx) = mpsc::channel(32);
    for e in turns {
        tx.try_send(e).unwrap();
    }
    std::mem::forget(tx);
    let prompts = Arc::new(Mutex::new(vec![]));
    (
        Box::new(Scripted {
            rx,
            prompts: prompts.clone(),
        }),
        prompts,
    )
}

/// Hidden reasoning (thinking text, encrypted blobs) is never replayed to the agent that takes over.
#[tokio::test]
async fn reasoning_never_reaches_the_prompt_of_the_agent_that_takes_over() {
    let root = runlog_root("hidden");
    let (a, _) = scripted(vec![
        AgentEvent::Thinking {
            text: "SECRET-THOUGHT encrypted_content=gAAAAAB".into(),
        },
        AgentEvent::Text {
            delta: "visible partial".into(),
            phase: None,
        },
        AgentEvent::Error {
            message: "API Error: 429 Rate limit reached for requests".into(),
        },
    ]);
    let (b, b_prompts) = scripted(vec![
        AgentEvent::Text {
            delta: "ok".into(),
            phase: None,
        },
        AgentEvent::Done {
            summary: String::new(),
        },
    ]);
    let host = Takeover {
        next: Mutex::new(Some(b)),
    };
    let (fo, _tx) = failover_logging(&root, 3);
    let (tx, mut rx) = mpsc::channel(256);
    let (_keep, mut stop) = oneshot::channel::<()>();
    tokio::time::timeout(
        Duration::from_secs(20),
        drive(&host, a, "claude", PROMPT, Some(fo), &tx, &mut stop),
    )
    .await
    .expect("turn ended");
    drop(tx);
    while rx.recv().await.is_some() {}
    let prompts = b_prompts.lock().unwrap().clone();
    assert_eq!(prompts.len(), 1, "{prompts:?}");
    assert!(prompts[0].contains("visible partial"), "{}", prompts[0]);
    for hidden in ["SECRET-THOUGHT", "encrypted_content", "gAAAAAB"] {
        assert!(!prompts[0].contains(hidden), "{hidden} replayed");
    }
    let logged = std::fs::read_to_string(root.join("3.jsonl")).unwrap();
    assert!(!logged.contains("SECRET-THOUGHT"), "{logged}");
    let _ = std::fs::remove_dir_all(&root);
}
