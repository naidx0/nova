//! Ticket 985: an ACP agent that dies in the middle of a turn ends the turn at once, with an end the caller can tell
//! from a timeout, even when a process it started (a tool, an MCP server) lives on and keeps its stdout open. The connection
//! used to learn of the death only from the end of that output, so it waited as long as the survivor lived.
//! fake-acp-dies is the agent. No real agent, account or network.
use seq_providers::{acp, AccountEnv, AgentEvent, ExitTermination, Session, SessionSpec};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn bin(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(format!("{name}{}", if cfg!(windows) { ".cmd" } else { "" }))
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = uniq();
        let p = std::env::temp_dir().join(format!("seqp-acd-{tag}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A process-wide count: two tests that start in one clock tick still get their own folder.
fn uniq() -> u32 {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// How long the process the agent started outlives it, holding its stdin, stdout and stderr: what the turn waited for
/// before the fix. Under [`NET`], so a red run measures the wait instead of timing out.
const HOLDER_SECS: u64 = 20;
/// The turn must have ended this soon after the agent died.
const AT_ONCE: Duration = Duration::from_secs(5);
/// A hang net only: above the holder's life, so a red run reports the measured wait.
const NET: Duration = Duration::from_secs(60);

fn spec(tag: &str, env: &[(&str, String)]) -> (SessionSpec, TempDir) {
    let home = TempDir::new(tag);
    let mut vars = vec![("HOME".to_string(), home.0.to_string_lossy().into_owned())];
    vars.extend(env.iter().map(|(k, v)| (k.to_string(), v.clone())));
    let account = AccountEnv {
        account_id: "acc_gemini".into(),
        provider: "gemini".into(),
        config_dir: home.0.clone(),
        env: vars.into(),
    };
    (SessionSpec::new(bin("fake-acp-dies"), account), home)
}

/// Read events until `stop` matches; returns everything seen. A closed stream or the net is a failure.
async fn until(s: &mut dyn Session, stop: impl Fn(&AgentEvent) -> bool) -> Vec<AgentEvent> {
    let mut seen = vec![];
    loop {
        let ev = tokio::time::timeout(NET, s.events().recv())
            .await
            .unwrap_or_else(|_| panic!("no event within {NET:?}; seen so far: {seen:?}"))
            .expect("event stream closed");
        let done = stop(&ev);
        seen.push(ev);
        if done {
            return seen;
        }
    }
}

fn is_end(e: &AgentEvent) -> bool {
    matches!(e, AgentEvent::Done { .. } | AgentEvent::Exit { .. })
}

/// The turn is running (its first text has arrived), then the agent is gone: the turn ends within [`AT_ONCE`] of `died`
/// with an unexpected Exit and no Done, then or in the second after.
async fn ends_at_once(s: &mut acp::AcpSession, died: Instant, how: &str) {
    let evs = until(s, |e| matches!(e, AgentEvent::Exit { .. })).await;
    let waited = died.elapsed();
    assert!(
        matches!(
            evs.last(),
            Some(AgentEvent::Exit {
                termination: Some(ExitTermination::Unexpected),
                ..
            })
        ),
        "{evs:?}"
    );
    assert!(
        waited < AT_ONCE,
        "the agent {how} mid-turn and the turn ended {waited:?} later (limit {AT_ONCE:?})"
    );
    eprintln!("985: the agent {how} mid-turn; the turn ended {waited:?} later");
    let mut all = evs;
    while let Ok(Some(ev)) = tokio::time::timeout(Duration::from_secs(1), s.events().recv()).await {
        all.push(ev);
    }
    assert!(
        !all.iter().any(|e| matches!(e, AgentEvent::Done { .. })),
        "a turn whose agent died did not finish: {all:?}"
    );
    let exits = all
        .iter()
        .filter(|e| matches!(e, AgentEvent::Exit { .. }))
        .count();
    assert_eq!(exits, 1, "one death is one Exit: {all:?}");
}

async fn running_turn(spec: SessionSpec) -> acp::AcpSession {
    let mut s = acp::AcpSession::start(spec).await.unwrap();
    s.prompt("hello").await.unwrap();
    until(&mut s, |e| matches!(e, AgentEvent::Text { .. })).await;
    s
}

/// The agent exits mid-turn while a process it started still holds its stdout.
#[tokio::test]
async fn an_acp_agent_that_exits_mid_turn_ends_the_turn_at_once_though_its_output_stays_open() {
    let (spec, _h) = spec(
        "exit",
        &[
            ("FAKE_END", "exit".into()),
            ("FAKE_HOLDER", HOLDER_SECS.to_string()),
        ],
    );
    let mut s = running_turn(spec).await;
    // It exits right after the text just read.
    ends_at_once(&mut s, Instant::now(), "exited").await;
}

/// The agent alone is killed mid-turn (not its process group): what it started lives on with its stdout.
#[cfg(unix)]
#[tokio::test]
async fn an_acp_agent_that_is_killed_mid_turn_ends_the_turn_at_once_though_its_output_stays_open() {
    let (mut spec, h) = spec("kill", &[("FAKE_HOLDER", HOLDER_SECS.to_string())]);
    let pid_file = h.0.join("pid");
    spec.account.env.extend([
        ("FAKE_END".to_string(), "wait".to_string()),
        (
            "FAKE_PID_FILE".to_string(),
            pid_file.to_string_lossy().into_owned(),
        ),
    ]);
    let mut s = running_turn(spec).await;
    let deadline = Instant::now() + NET;
    while !pid_file.is_file() && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let pid = std::fs::read_to_string(&pid_file).expect("the fake agent wrote its pid");
    let mut kill = std::process::Command::new("kill");
    sequence_core::process::hide_console(&mut kill);
    let killed = kill.args(["-9", pid.trim()]).status().unwrap();
    assert!(killed.success(), "kill -9 {pid}");
    ends_at_once(&mut s, Instant::now(), "was killed").await;
}

/// Control: with nothing holding its output, an exit mid-turn already ended the turn (the end of stdout). The two tests
/// above differ from this one only in the process that outlives the agent.
#[tokio::test]
async fn an_acp_agent_that_exits_mid_turn_with_its_output_closed_ends_the_turn_at_once() {
    let (spec, _h) = spec("exit-closed", &[("FAKE_END", "exit".into())]);
    let mut s = running_turn(spec).await;
    ends_at_once(&mut s, Instant::now(), "exited (output closed)").await;
}

/// Control: an agent that is alive but silent is not taken for dead. Its turn completes after its silence, no Exit comes,
/// and the session takes the next turn.
#[tokio::test]
async fn an_acp_agent_that_is_slow_but_alive_keeps_its_turn() {
    const SILENT_SECS: u64 = 3;
    let (spec, _h) = spec(
        "slow",
        &[
            ("FAKE_END", "slow".into()),
            ("FAKE_HOLD", SILENT_SECS.to_string()),
        ],
    );
    let mut s = acp::AcpSession::start(spec).await.unwrap();
    let asked = Instant::now();
    s.prompt("hello").await.unwrap();
    let evs = until(&mut s, is_end).await;
    assert!(
        matches!(evs.last(), Some(AgentEvent::Done { .. })),
        "{evs:?}"
    );
    assert!(
        asked.elapsed() >= Duration::from_secs(SILENT_SECS),
        "the turn ended before the agent answered: {:?}",
        asked.elapsed()
    );
    s.prompt("again").await.unwrap();
    let evs = until(&mut s, is_end).await;
    assert!(
        matches!(evs.last(), Some(AgentEvent::Done { .. })),
        "{evs:?}"
    );
    s.close().await;
}

/// Nov 20: `devin` started without its ACP switch asked "Trust <folder>?" on stderr and closed before `initialize`; the
/// start failed as "protocol: Incoming transport closed: {json}", which says nothing to the person. It now names the
/// program and says what it printed last.
#[tokio::test]
async fn an_acp_agent_that_quits_before_initialize_says_what_it_printed() {
    let (spec, _h) = spec("ask", &[("FAKE_END", "ask".into())]);
    let err = match acp::AcpSession::start(spec).await {
        Ok(_) => panic!("an agent that never answered initialize started"),
        Err(e) => e.to_string(),
    };
    assert!(err.contains("fake-acp-dies"), "names the program: {err}");
    assert!(err.contains("exited before it started"), "{err}");
    assert!(
        err.contains("Trust /work/project?"),
        "what it printed: {err}"
    );
    assert!(
        !err.contains("incoming_transport_closed"),
        "no wire JSON: {err}"
    );
}
