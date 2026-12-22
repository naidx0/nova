//! Turn guard (agent-loop slice 1): a lead that ends its turn while tasks it delegated are still open is held until they
//! settle, then continued on the same session with their results, at most `MAX_CONTINUE` times; Stop wins. Against
//! fake-claude, which answers every prompt with `got: <text>`. No real CLI, account or network.
use async_trait::async_trait;
use seq_providers::failover::{drive, drive_outcome, Host, Outcome, MAX_CONTINUE};
use seq_providers::test_support::isolated;
use seq_providers::{AccountEnv, AgentEvent, Decision, Session, SessionSpec};
use sequence_core::failover::Candidate;
use sequence_core::proof::Completion;
use sequence_core::runs::CHECK_GATE;
use sequence_core::runs::{Settled, TaskStatus};
use sequence_core::sync::Mutex;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

fn bin(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(format!("{name}{}", if cfg!(windows) { ".cmd" } else { "" }))
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = uniq();
        let p = std::env::temp_dir().join(format!("seqp-guard-{tag}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A fake-claude session on its own config folder, with `extra` env.
async fn session(dir: &Path, extra: &[(&str, &Path)]) -> Box<dyn Session> {
    let mut env = vec![(
        "CLAUDE_CONFIG_DIR".to_string(),
        dir.to_string_lossy().into_owned(),
    )];
    env.extend(
        extra
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string_lossy().into_owned())),
    );
    let account = AccountEnv {
        account_id: "acc_claude".into(),
        provider: "claude".into(),
        config_dir: dir.to_path_buf(),
        env: env.into(),
    };
    seq_providers::open(isolated(SessionSpec::new(bin("fake-claude"), account)))
        .await
        .unwrap()
}

/// What the host answers when the driver asks for the run's open tasks.
#[derive(Clone, Copy)]
enum Open {
    /// Nothing open.
    Never,
    /// One task settled the first time, nothing open after.
    Once,
    /// Another task settled every time.
    Always,
    /// Tasks stay open: never resolves.
    Pending,
}

struct GuardHost {
    open: Open,
    asked: AtomicUsize,
    opened: Mutex<Vec<String>>,
    /// What the drive reported against the completion gate, once the run finished.
    record: Mutex<Option<Completion>>,
}

impl GuardHost {
    fn new(open: Open) -> Arc<Self> {
        Arc::new(GuardHost {
            open,
            asked: AtomicUsize::new(0),
            opened: Mutex::default(),
            record: Mutex::default(),
        })
    }
    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
    fn record(&self) -> Completion {
        self.record
            .lock()
            .unwrap()
            .clone()
            .expect("the finished run reported its record")
    }
}

fn settled(task_id: &str, result: &str) -> Settled {
    Settled {
        task_id: task_id.into(),
        status: TaskStatus::Done,
        result: result.into(),
        receipt: None,
    }
}

#[async_trait]
impl Host for GuardHost {
    async fn open(&self, agent: &str, _program: &Path) -> Result<Box<dyn Session>, String> {
        self.opened.lock().unwrap().push(agent.into());
        Err("these tests open no other session".into())
    }
    async fn approve(&self, _tool: &str, _input: serde_json::Value) -> Decision {
        Decision::Allow
    }
    fn account_id(&self, agent: &str) -> String {
        format!("acc_{agent}")
    }
    async fn candidates(&self, _current: &str) -> Vec<Candidate> {
        vec![]
    }
    fn settle_deadline(&self) -> Duration {
        match self.open {
            // A short deadline for the host whose tasks never settle, so the test does not wait half an hour.
            Open::Pending => Duration::from_millis(300),
            _ => Duration::from_secs(1800),
        }
    }
    fn completed(&self, record: &Completion) {
        *self.record.lock().unwrap() = Some(record.clone());
    }
    async fn settle_open_tasks(&self) -> Option<Vec<Settled>> {
        let n = self.asked.fetch_add(1, Ordering::SeqCst) + 1;
        match self.open {
            Open::Never => None,
            Open::Once if n == 1 => Some(vec![settled("task-1", "found X")]),
            Open::Once => None,
            Open::Always => Some(vec![settled(&format!("task-{n}"), &format!("found {n}"))]),
            Open::Pending => std::future::pending().await,
        }
    }
}

/// A host that does not know about delegation: the trait's default (what every host was before the guard).
struct Plain;

#[async_trait]
impl Host for Plain {
    async fn open(&self, _agent: &str, _program: &Path) -> Result<Box<dyn Session>, String> {
        Err("these tests open no other session".into())
    }
    async fn approve(&self, _tool: &str, _input: serde_json::Value) -> Decision {
        Decision::Allow
    }
    fn account_id(&self, agent: &str) -> String {
        format!("acc_{agent}")
    }
    async fn candidates(&self, _current: &str) -> Vec<Candidate> {
        vec![]
    }
}

const PROMPT: &str = "split the parser into three tasks";

/// One turn of `host` on a fresh fake-claude session; every event the driver sent, in order.
async fn run(host: &dyn Host) -> Vec<AgentEvent> {
    run_with(host, PROMPT).await
}

/// [`run`] with its own prompt.
async fn run_with(host: &dyn Host, prompt: &str) -> Vec<AgentEvent> {
    let dir = TempDir::new("cfg");
    let s = session(&dir.0, &[]).await;
    let (tx, mut rx) = mpsc::channel(256);
    let (_keep, mut stop) = oneshot::channel::<()>();
    tokio::time::timeout(
        Duration::from_secs(20),
        drive(host, s, "claude", prompt, None, &tx, &mut stop),
    )
    .await
    .expect("turn ended");
    drop(tx);
    let mut evs = vec![];
    while let Some(e) = rx.recv().await {
        evs.push(e);
    }
    evs
}

struct SilentSession {
    _tx: mpsc::Sender<AgentEvent>,
    rx: mpsc::Receiver<AgentEvent>,
    interrupted: Arc<std::sync::atomic::AtomicBool>,
}

#[async_trait]
impl Session for SilentSession {
    fn id(&self) -> Option<String> {
        Some("silent".into())
    }
    fn events(&mut self) -> &mut mpsc::Receiver<AgentEvent> {
        &mut self.rx
    }
    async fn prompt(&mut self, _text: &str) -> seq_providers::Result<()> {
        Ok(())
    }
    async fn steer(&mut self, _text: &str) -> seq_providers::Result<()> {
        Ok(())
    }
    async fn interrupt(&mut self) -> seq_providers::Result<()> {
        self.interrupted.store(true, Ordering::SeqCst);
        Ok(())
    }
    async fn respond(
        &mut self,
        _approval_id: &str,
        _decision: Decision,
    ) -> seq_providers::Result<()> {
        Ok(())
    }
    async fn fork(&mut self) -> seq_providers::Result<String> {
        Err(seq_providers::Error::Protocol("unsupported".into()))
    }
    async fn close(&mut self) {}
}

/// It says a question waits this many more times.
#[derive(Default)]
struct QuietHost {
    asks: AtomicUsize,
}

#[async_trait]
impl Host for QuietHost {
    async fn open(&self, _agent: &str, _program: &Path) -> Result<Box<dyn Session>, String> {
        Err("unused".into())
    }
    async fn approve(&self, _tool: &str, _input: serde_json::Value) -> Decision {
        Decision::Allow
    }
    fn account_id(&self, agent: &str) -> String {
        format!("acc_{agent}")
    }
    async fn candidates(&self, _current: &str) -> Vec<Candidate> {
        vec![]
    }
    fn quiet_deadline(&self) -> Duration {
        Duration::from_millis(50)
    }
    fn asking(&self) -> bool {
        let less = |n: usize| n.checked_sub(1);
        (self
            .asks
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, less))
        .is_ok()
    }
}

#[tokio::test(start_paused = true)]
async fn a_session_silent_at_a_persons_question_is_left_alone() {
    let (session_tx, session_rx) = mpsc::channel(4);
    let session = SilentSession {
        _tx: session_tx,
        rx: session_rx,
        interrupted: Arc::default(),
    };
    let (out, _events) = mpsc::channel(8);
    let (_keep, mut stop) = oneshot::channel::<()>();
    let host = QuietHost { asks: 9.into() };
    let began = tokio::time::Instant::now();
    let session = Box::new(session);
    drive_outcome(&host, session, "claude", PROMPT, None, &out, &mut stop).await;
    // Nine deadlines passed over the question. The tenth found none.
    assert!(began.elapsed() >= Duration::from_millis(500));
}

#[tokio::test]
async fn a_silent_session_is_reported_failed_and_interrupted() {
    let (session_tx, session_rx) = mpsc::channel(4);
    let interrupted = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let session = SilentSession {
        _tx: session_tx,
        rx: session_rx,
        interrupted: interrupted.clone(),
    };
    let (out, mut events) = mpsc::channel(8);
    let (_keep, mut stop) = oneshot::channel::<()>();
    let (_, outcome) = drive_outcome(
        &QuietHost::default(),
        Box::new(session),
        "claude",
        PROMPT,
        None,
        &out,
        &mut stop,
    )
    .await;
    assert!(matches!(outcome, Outcome::Failed(ref why) if why.contains("no activity")));
    assert!(interrupted.load(Ordering::SeqCst));
    assert!(
        matches!(events.recv().await, Some(AgentEvent::Error { message }) if message.contains("no activity"))
    );
    assert!(matches!(
        events.recv().await,
        Some(AgentEvent::Exit { code: Some(0), .. })
    ));
}

struct ScriptedSession {
    rx: mpsc::Receiver<AgentEvent>,
    interrupted: Arc<std::sync::atomic::AtomicBool>,
}

#[async_trait]
impl Session for ScriptedSession {
    fn id(&self) -> Option<String> {
        Some("scripted".into())
    }
    fn events(&mut self) -> &mut mpsc::Receiver<AgentEvent> {
        &mut self.rx
    }
    async fn prompt(&mut self, _text: &str) -> seq_providers::Result<()> {
        Ok(())
    }
    async fn steer(&mut self, _text: &str) -> seq_providers::Result<()> {
        Ok(())
    }
    async fn interrupt(&mut self) -> seq_providers::Result<()> {
        self.interrupted.store(true, Ordering::SeqCst);
        Ok(())
    }
    async fn respond(
        &mut self,
        _approval_id: &str,
        _decision: Decision,
    ) -> seq_providers::Result<()> {
        Ok(())
    }
    async fn fork(&mut self) -> seq_providers::Result<String> {
        Err(seq_providers::Error::Protocol("unsupported".into()))
    }
    async fn close(&mut self) {}
}

fn failed_tool(id: usize) -> AgentEvent {
    failed_step(
        sequence_core::StepKind::Tool,
        "Run tests",
        "cargo test -p example",
        id,
        Some(1),
        Some("same-output"),
        Some("the same command"),
    )
}

fn failed_step(
    kind: sequence_core::StepKind,
    label: &str,
    target: &str,
    id: usize,
    exit_code: Option<i32>,
    output_hash: Option<&str>,
    detail: Option<&str>,
) -> AgentEvent {
    AgentEvent::Step {
        place: None,
        kind,
        label: label.into(),
        target: target.into(),
        status: sequence_core::StepStatus::Failed,
        id: Some(format!("call-{id}")),
        detail: detail.map(str::to_owned),
        added: None,
        removed: None,
        patch: None,
        exit_code,
        output_hash: output_hash.map(str::to_owned),
        duration_ms: Some(10),
        output: None,
        output_bytes: None,
        tool: None,
        result: None,
    }
}

fn tool_session(events: Vec<AgentEvent>) -> (Box<dyn Session>, Arc<std::sync::atomic::AtomicBool>) {
    let (tx, rx) = mpsc::channel(events.len().max(1));
    for ev in events {
        tx.try_send(ev).unwrap();
    }
    drop(tx);
    let interrupted = Arc::new(std::sync::atomic::AtomicBool::new(false));
    (
        Box::new(ScriptedSession {
            rx,
            interrupted: interrupted.clone(),
        }),
        interrupted,
    )
}

#[tokio::test]
async fn repeated_identical_failed_tools_stop_the_turn_even_when_call_ids_change() {
    let (session, interrupted) = tool_session((0..12).map(failed_tool).collect());
    let (out, mut events) = mpsc::channel(16);
    let (_keep, mut stop) = oneshot::channel::<()>();
    let (_, outcome) = drive_outcome(
        &QuietHost::default(),
        session,
        "claude",
        PROMPT,
        None,
        &out,
        &mut stop,
    )
    .await;
    assert!(
        matches!(outcome, Outcome::Failed(ref why) if why.contains("same tool call failed 12 times"))
    );
    assert!(interrupted.load(Ordering::SeqCst));
    drop(out);
    let mut got_error = false;
    while let Some(ev) = events.recv().await {
        got_error |= matches!(ev, AgentEvent::Error { message } if message.contains("same tool call failed 12 times"));
    }
    assert!(got_error, "the user should see why the loop stopped");
}

#[tokio::test]
async fn a_high_confidence_alternating_failed_command_cycle_stops_after_the_existing_threshold() {
    let mut script: Vec<AgentEvent> = (0..12)
        .map(|i| {
            if i % 2 == 0 {
                failed_step(
                    sequence_core::StepKind::Term,
                    "Ran",
                    "cargo test -p alpha",
                    i,
                    Some(1),
                    Some("alpha-failure"),
                    Some("exit 1"),
                )
            } else {
                failed_step(
                    sequence_core::StepKind::Term,
                    "Ran",
                    "cargo test -p beta",
                    i,
                    Some(1),
                    Some("beta-failure"),
                    Some("exit 1"),
                )
            }
        })
        .collect();
    script.push(AgentEvent::Done {
        summary: "unexpected".into(),
    });
    let (session, interrupted) = tool_session(script);
    let (out, _events) = mpsc::channel(16);
    let (_keep, mut stop) = oneshot::channel::<()>();
    let (_, outcome) = drive_outcome(
        &QuietHost::default(),
        session,
        "claude",
        PROMPT,
        None,
        &out,
        &mut stop,
    )
    .await;
    assert!(matches!(outcome, Outcome::Failed(ref why) if why.contains("alternated for 12 calls")));
    assert!(interrupted.load(Ordering::SeqCst));
}

#[tokio::test]
async fn alternating_reads_and_tests_with_changing_evidence_are_not_cycles() {
    let mut script: Vec<AgentEvent> = (0..12)
        .map(|i| {
            if i % 2 == 0 {
                // Read failures have no command exit/output evidence and are ordinary exploration.
                failed_step(
                    sequence_core::StepKind::Read,
                    "Read",
                    "/tmp/a.rs",
                    i,
                    None,
                    None,
                    None,
                )
            } else {
                failed_step(
                    sequence_core::StepKind::Read,
                    "Read",
                    "/tmp/b.rs",
                    i,
                    None,
                    None,
                    None,
                )
            }
        })
        .collect();
    script.extend((0..12).map(|i| {
        let target = if i % 2 == 0 {
            "cargo test -p alpha"
        } else {
            "cargo test -p beta"
        };
        let diagnostic = format!("new-diagnostic-{i}");
        failed_step(
            sequence_core::StepKind::Term,
            "Ran",
            target,
            i + 20,
            Some(1),
            Some(diagnostic.as_str()),
            Some("test failed"),
        )
    }));
    script.push(AgentEvent::Done {
        summary: "changed evidence permitted recovery".into(),
    });
    let (session, interrupted) = tool_session(script);
    let (out, _events) = mpsc::channel(32);
    let (_keep, mut stop) = oneshot::channel::<()>();
    let (_, outcome) = drive_outcome(
        &QuietHost::default(),
        session,
        "claude",
        PROMPT,
        None,
        &out,
        &mut stop,
    )
    .await;
    assert_eq!(outcome, Outcome::Finished);
    assert!(!interrupted.load(Ordering::SeqCst));
}

#[tokio::test]
async fn replayed_failure_events_with_the_same_call_id_do_not_look_like_a_loop() {
    let mut script = vec![failed_tool(0); 12];
    script.push(AgentEvent::Done {
        summary: "replayed event was ignored".into(),
    });
    let (session, interrupted) = tool_session(script);
    let (out, mut events) = mpsc::channel(32);
    let (_keep, mut stop) = oneshot::channel::<()>();
    let (_, outcome) = drive_outcome(
        &QuietHost::default(),
        session,
        "claude",
        PROMPT,
        None,
        &out,
        &mut stop,
    )
    .await;
    assert_eq!(outcome, Outcome::Finished);
    assert!(!interrupted.load(Ordering::SeqCst));
    drop(out);
    let mut got_error = false;
    while let Some(ev) = events.recv().await {
        got_error |= matches!(ev, AgentEvent::Error { .. });
    }
    assert!(
        !got_error,
        "duplicate terminal events are not distinct tool calls"
    );
}

#[tokio::test]
async fn visible_progress_clears_the_repeated_failure_streak() {
    let mut script: Vec<AgentEvent> = (0..11).map(failed_tool).collect();
    script.push(AgentEvent::Text {
        delta: "I changed the command and made progress.".into(),
        phase: None,
    });
    script.extend((11..22).map(failed_tool));
    script.push(AgentEvent::Done {
        summary: "recovered".into(),
    });
    let (session, interrupted) = tool_session(script);
    let (out, mut events) = mpsc::channel(32);
    let (_keep, mut stop) = oneshot::channel::<()>();
    let (_, outcome) = drive_outcome(
        &QuietHost::default(),
        session,
        "claude",
        PROMPT,
        None,
        &out,
        &mut stop,
    )
    .await;
    assert_eq!(outcome, Outcome::Finished);
    assert!(!interrupted.load(Ordering::SeqCst));
    drop(out);
    let mut got_error = false;
    while let Some(ev) = events.recv().await {
        got_error |= matches!(ev, AgentEvent::Error { .. });
    }
    assert!(
        !got_error,
        "progress should clear the previous failure streak"
    );
}

fn texts(evs: &[AgentEvent]) -> String {
    evs.iter()
        .filter_map(|e| match e {
            AgentEvent::Text { delta, .. } => Some(delta.as_str()),
            _ => None,
        })
        .collect()
}

/// What the CLI said back to each prompt it was given, in order (fake-claude: `got: <prompt>`).
fn answers(evs: &[AgentEvent]) -> Vec<String> {
    texts(evs)
        .split("got: ")
        .skip(1)
        .map(String::from)
        .collect()
}

fn count(evs: &[AgentEvent], p: fn(&AgentEvent) -> bool) -> usize {
    evs.iter().filter(|e| p(e)).count()
}

fn is_done(e: &AgentEvent) -> bool {
    matches!(e, AgentEvent::Done { .. })
}

fn is_session(e: &AgentEvent) -> bool {
    matches!(e, AgentEvent::Session { .. })
}

fn ends_with_exit(evs: &[AgentEvent]) -> bool {
    matches!(evs.last(), Some(AgentEvent::Exit { code: Some(0), .. }))
}

/// The kind of each event (`type` on the wire), to compare two runs whose texts and timings differ.
fn kinds(evs: &[AgentEvent]) -> Vec<String> {
    evs.iter()
        .map(|e| {
            serde_json::to_value(e).unwrap()["type"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect()
}

#[tokio::test]
async fn a_lead_that_ends_with_open_tasks_continues_with_their_results() {
    let host = GuardHost::new(Open::Once);
    let evs = run(&*host).await;
    let said = answers(&evs);
    assert_eq!(said.len(), 2, "the prompt, then one continuation: {evs:?}");
    assert!(said[0].starts_with(PROMPT), "{said:?}");
    assert!(
        said[1].contains("task-1") && said[1].contains("found X"),
        "the continuation carries the settled task and its result: {said:?}"
    );
    assert_eq!(
        count(&evs, is_session),
        1,
        "both prompts went to the one session: {evs:?}"
    );
    assert!(host.opened.lock().unwrap().is_empty());
    assert_eq!(host.asked(), 2, "asked at each end of the turn");
    assert_eq!(
        count(&evs, is_done),
        1,
        "only the last end of the turn is forwarded: {evs:?}"
    );
    let done_at = evs.iter().position(is_done).unwrap();
    assert!(
        texts(&evs[..done_at]).contains("found X"),
        "Done comes after the continued answer: {evs:?}"
    );
    assert!(ends_with_exit(&evs), "{evs:?}");
}

#[tokio::test]
async fn no_open_tasks_ends_the_turn_as_before() {
    let host = GuardHost::new(Open::Never);
    let evs = run(&*host).await;
    assert_eq!(
        host.asked(),
        1,
        "the driver asks once, at the end of the turn"
    );
    assert_eq!(
        answers(&evs).len(),
        1,
        "one prompt, no continuation: {evs:?}"
    );
    assert_eq!(count(&evs, is_done), 1, "{evs:?}");
    assert!(ends_with_exit(&evs), "{evs:?}");
    // The same events, in the same order, as a host that knows nothing of delegation (the trait's default).
    let before = run(&Plain).await;
    assert_eq!(kinds(&evs), kinds(&before));
}

#[tokio::test]
async fn stop_while_waiting_ends_without_a_second_prompt() {
    let host = GuardHost::new(Open::Pending);
    let dir = TempDir::new("cfg");
    let pids = TempDir::new("pids");
    let s = session(&dir.0, &[("FAKE_CLAUDE_GRANDCHILD", &pids.0)]).await;
    let cli = pid_file(&pids.0, "cli.pid").await;
    let grand = pid_file(&pids.0, "grandchild.pid").await;
    // Positive control: the CLI and the process it started are really running.
    assert!(
        alive(cli) && alive(grand),
        "liveness check must see live processes"
    );
    let (tx, mut rx) = mpsc::channel(256);
    let (stop_tx, mut stop) = oneshot::channel::<()>();
    let h = host.clone();
    let task =
        tokio::spawn(async move { drive(&*h, s, "claude", PROMPT, None, &tx, &mut stop).await });
    // The turn ended with tasks open, and the driver now waits for them.
    for _ in 0..100 {
        if host.asked() > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(
        host.asked(),
        1,
        "the driver never asked for the run's open tasks"
    );
    stop_tx.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(10), task)
        .await
        .expect("Stop ended the held turn")
        .unwrap();
    let mut evs = vec![];
    while let Some(e) = rx.recv().await {
        evs.push(e);
    }
    assert_eq!(
        answers(&evs).len(),
        1,
        "no continuation after Stop: {evs:?}"
    );
    assert!(ends_with_exit(&evs), "{evs:?}");
    // The session was closed: the CLI and its child are gone.
    gone(&[cli, grand]).await;
}

#[tokio::test]
async fn continuations_are_capped() {
    assert_eq!(MAX_CONTINUE, 3);
    let host = GuardHost::new(Open::Always);
    let evs = run(&*host).await;
    let said = answers(&evs);
    assert_eq!(said.len(), 4, "the prompt and three continuations: {evs:?}");
    for (k, a) in said.iter().enumerate().skip(1) {
        assert!(a.contains(&format!("task-{k}")), "{said:?}");
    }
    assert_eq!(host.asked(), MAX_CONTINUE, "not asked again once capped");
    assert_eq!(count(&evs, is_done), 1, "{evs:?}");
    assert!(ends_with_exit(&evs), "{evs:?}");
}

/// Real liveness (as in sessions.rs): opens the pid, reads the exit code, closes the handle.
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
    // A zombie (killed, not yet reaped) counts as gone.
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

async fn pid_file(dir: &Path, name: &str) -> u32 {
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

/// A host whose approval question is never answered.
struct Unanswered {
    asked: AtomicUsize,
}

#[async_trait]
impl Host for Unanswered {
    async fn open(&self, _agent: &str, _program: &Path) -> Result<Box<dyn Session>, String> {
        Err("these tests open no other session".into())
    }
    async fn approve(&self, _tool: &str, _input: serde_json::Value) -> Decision {
        self.asked.fetch_add(1, Ordering::SeqCst);
        std::future::pending().await
    }
    fn account_id(&self, agent: &str) -> String {
        format!("acc_{agent}")
    }
    async fn candidates(&self, _current: &str) -> Vec<Candidate> {
        vec![]
    }
}

/// Stop wins over a question nobody answers: the turn ends at once and the tool is never allowed. Before, `approve` was awaited
/// with no look at Stop, so a stopped run sat on its card for ever, and an Allow clicked afterwards ran the tool.
#[tokio::test]
async fn stop_while_a_question_waits_ends_the_turn_and_denies_it() {
    let host = Arc::new(Unanswered {
        asked: AtomicUsize::new(0),
    });
    let dir = TempDir::new("cfg");
    let s = session(&dir.0, &[]).await;
    let (tx, mut rx) = mpsc::channel(256);
    let (stop_tx, mut stop) = oneshot::channel::<()>();
    let h = host.clone();
    let task = tokio::spawn(async move {
        drive(
            &*h,
            s,
            "claude",
            "please approve this",
            None,
            &tx,
            &mut stop,
        )
        .await
    });
    for _ in 0..100 {
        if host.asked.load(Ordering::SeqCst) > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(
        host.asked.load(Ordering::SeqCst),
        1,
        "the question reached the host"
    );
    stop_tx.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .expect("Stop ended the turn that waited on a question")
        .unwrap();
    let mut evs = vec![];
    while let Some(e) = rx.recv().await {
        evs.push(e);
    }
    assert!(
        !texts(&evs).contains("tool allow"),
        "the stopped run's tool was never allowed: {}",
        texts(&evs)
    );
}

/// A task that never settles gets one timeout reminder. A second Done ends promptly instead of
/// waiting through another full settle deadline; child work remains available through its report.
#[tokio::test]
async fn a_task_that_never_settles_gets_only_one_timeout_reminder() {
    let host = GuardHost::new(Open::Pending);
    let evs = run(&*host).await;
    let a = answers(&evs);
    assert_eq!(a.len(), 2, "initial prompt and one reminder: {a:?}");
    assert!(
        a[1].contains("still running"),
        "the reminder is explicit: {a:?}"
    );
    assert_eq!(
        host.asked(),
        1,
        "the second Done does not start another wait"
    );
    assert_eq!(count(&evs, is_done), 1, "the turn ended once: {evs:?}");
    assert!(
        ends_with_exit(&evs),
        "the run still has a terminal event: {evs:?}"
    );
}

/// A consumer that stops draining a full output queue must not hold the drive forever, and must still get the turn's
/// final Done and Exit, after everything queued before them, once it reads again (out-of-band terminal delivery).
#[tokio::test]
async fn a_stalled_consumer_does_not_hold_the_drive_and_still_gets_done_then_exit() {
    let (session, _interrupted) = tool_session(vec![
        AgentEvent::Text {
            delta: "answer".into(),
            phase: None,
        },
        AgentEvent::Done {
            summary: "finished".into(),
        },
    ]);
    let (out, mut events) = mpsc::channel(1);
    out.send(AgentEvent::Text {
        delta: "queued before the turn".into(),
        phase: None,
    })
    .await
    .unwrap();
    let (_keep, mut stop) = oneshot::channel::<()>();
    // Nobody reads `events` while the drive runs: the queue stays full.
    let driven = tokio::time::timeout(
        Duration::from_secs(20),
        drive_outcome(
            &QuietHost::default(),
            session,
            "claude",
            PROMPT,
            None,
            &out,
            &mut stop,
        ),
    )
    .await;
    let (text, outcome) =
        driven.expect("a stalled consumer must not hold the drive past its final-delivery grace");
    assert_eq!(text, "answer");
    assert_eq!(outcome, Outcome::Finished);
    drop(out);
    let mut got = vec![];
    while let Some(ev) = tokio::time::timeout(Duration::from_secs(5), events.recv())
        .await
        .expect("the handed-off tail is delivered once the consumer reads")
    {
        got.push(ev);
    }
    assert!(
        matches!(&got[0], AgentEvent::Text { delta, .. } if delta == "queued before the turn"),
        "{got:?}"
    );
    assert!(
        matches!(&got[1], AgentEvent::Text { delta, .. } if delta == "answer"),
        "{got:?}"
    );
    assert!(
        matches!(&got[2], AgentEvent::Done { summary } if summary == "finished"),
        "{got:?}"
    );
    assert!(
        matches!(
            &got[3],
            AgentEvent::Exit {
                code: Some(0),
                termination: None,
                ..
            }
        ),
        "{got:?}"
    );
    assert_eq!(got.len(), 4, "{got:?}");
}

// The completion gate (AGENT-SYSTEM 4.5, slice A): fake-claude's "TOOL <name> <json>" lines are the agent's tool calls.
const EDIT: &str = r#"TOOL Edit {"file_path": "src/a.rs", "old_string": "a", "new_string": "b"}"#;
const NPM_TEST: &str = r#"TOOL Bash {"command": "npm test"}"#;

#[tokio::test]
async fn an_edit_with_no_check_gets_exactly_one_gate_continuation() {
    let host = GuardHost::new(Open::Never);
    let evs = run_with(&*host, &format!("fix the parser\n{EDIT}")).await;
    let said = answers(&evs);
    assert_eq!(
        said.len(),
        2,
        "the prompt, then one gate continuation: {evs:?}"
    );
    assert!(said[1].starts_with(CHECK_GATE), "{said:?}");
    assert_eq!(count(&evs, is_done), 1, "{evs:?}");
    assert!(ends_with_exit(&evs), "{evs:?}");
}

/// A coding thread's answer must not read "Fixed ... in README.md.This project has no tests or build to run.": a
/// continuation's answer (here a settled task's) is a new paragraph after the first answer,
/// never glued onto its last word. (After a step the reply already starts a new row.)
#[tokio::test]
async fn a_continuations_answer_starts_a_paragraph_of_its_own() {
    let host = GuardHost::new(Open::Once);
    let evs = run_with(&*host, "look at the parser").await;
    let said = texts(&evs);
    assert_eq!(
        answers(&evs).len(),
        2,
        "the prompt, then one continuation: {said:?}"
    );
    let second = said
        .rfind("config_dir=")
        .expect("the continuation's answer");
    assert!(
        !said[..second].trim().is_empty() && said[..second].ends_with("\n\n"),
        "a paragraph break before the continuation's answer: {said:?}"
    );
    assert!(
        !said.starts_with('\n'),
        "the first answer starts at its first word: {said:?}"
    );
}

#[tokio::test]
async fn an_edit_then_the_projects_tests_gets_no_continuation() {
    let host = GuardHost::new(Open::Never);
    let evs = run_with(&*host, &format!("fix the parser\n{EDIT}\n{NPM_TEST}")).await;
    assert_eq!(answers(&evs).len(), 1, "no continuation: {evs:?}");
    let r = host.record();
    assert!(r.verified && r.reason.is_none(), "{r:?}");
    assert_eq!(
        (r.last_check.as_deref(), r.edits_after_check),
        (Some("npm test"), 0)
    );
}

#[tokio::test]
async fn a_run_with_no_edits_gets_no_gate_continuation() {
    let host = GuardHost::new(Open::Never);
    let evs = run_with(&*host, &format!("look at the parser\n{NPM_TEST}")).await;
    assert_eq!(answers(&evs).len(), 1, "no continuation: {evs:?}");
    assert!(!texts(&evs).contains(CHECK_GATE), "{evs:?}");
    assert!(host.record().verified);
}

#[tokio::test]
async fn a_run_still_unchecked_after_the_gate_ends_not_verified_with_the_reason() {
    let host = GuardHost::new(Open::Never);
    let evs = run_with(&*host, &format!("fix the parser\n{EDIT}")).await;
    assert_eq!(answers(&evs).len(), 2, "{evs:?}");
    let r = host.record();
    assert!(!r.verified, "{r:?}");
    assert_eq!((r.last_check, r.edits_after_check), (None, 1));
    assert!(
        r.reason.as_deref().is_some_and(|w| w.contains("Pilot")),
        "the record says why: {:?}",
        r.reason
    );
}

#[tokio::test]
async fn the_gate_counts_against_max_continue() {
    // Delegated tasks settle at every end of the turn and take all three continuations: none is left for the gate.
    let host = GuardHost::new(Open::Always);
    let evs = run_with(&*host, &format!("fix the parser\n{EDIT}")).await;
    let said = answers(&evs);
    assert_eq!(said.len(), 1 + MAX_CONTINUE, "{evs:?}");
    assert!(!said.iter().any(|a| a.starts_with(CHECK_GATE)), "{said:?}");
    assert!(!host.record().verified);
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
        .map(|_| std::thread::spawn(|| (0..200).map(|_| TempDir::new("same")).collect::<Vec<_>>()))
        .collect();
    let dirs: Vec<TempDir> = made.into_iter().flat_map(|t| t.join().unwrap()).collect();
    let paths: std::collections::HashSet<_> = dirs.iter().map(|d| d.0.clone()).collect();
    assert_eq!(
        paths.len(),
        dirs.len(),
        "two tests were given the same directory"
    );
}
