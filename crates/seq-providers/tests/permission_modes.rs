//! The person's pick of a CLI's own permission mode reaches the CLI through its own flag or protocol call, driven
//! against the fake binaries in tests/fixtures/fake-bins (each records the mode it was started in). No real CLI.
use seq_providers::{acp, claude, codex, modes, AccountEnv, AgentEvent, Session, SessionSpec};
use std::path::PathBuf;
use std::time::Duration;

fn bin(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(format!("{name}{}", if cfg!(windows) { ".cmd" } else { "" }))
}

/// A folder of the test's own, removed when it ends.
struct Dir(PathBuf, #[allow(dead_code)] tempfile::TempDir);
impl Dir {
    fn new(tag: &str) -> Self {
        let t = tempfile::Builder::new()
            .prefix(&format!("seq-modes-{tag}-"))
            .tempdir()
            .unwrap();
        Dir(t.path().to_path_buf(), t)
    }
}

fn spec(provider: &str, program: &str, d: &Dir, extra: &[(&str, &str)]) -> SessionSpec {
    let mut env = vec![
        ("HOME".to_string(), d.0.to_string_lossy().into_owned()),
        (
            "FAKE_MODE_CAPTURE".to_string(),
            d.0.join("modes.jsonl").to_string_lossy().into_owned(),
        ),
    ];
    env.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    let mut s = SessionSpec::new(
        bin(program),
        AccountEnv {
            account_id: format!("acc_{provider}"),
            provider: provider.into(),
            config_dir: d.0.clone(),
            env: env.into(),
        },
    );
    s.cwd = d.0.clone();
    s
}

/// What the fake recorded, one JSON object per start.
fn captured(d: &Dir) -> Vec<serde_json::Value> {
    std::fs::read_to_string(d.0.join("modes.jsonl"))
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

async fn until(s: &mut dyn Session, stop: impl Fn(&AgentEvent) -> bool) -> Vec<AgentEvent> {
    let mut out = vec![];
    loop {
        // wait: each event ends the wait the moment it arrives; the bound only catches a hung fake CLI.
        let ev = tokio::time::timeout(Duration::from_secs(60), s.events().recv())
            .await
            .expect("the fake answers")
            .expect("the session is open");
        let done = stop(&ev);
        out.push(ev);
        if done {
            return out;
        }
    }
}

/// Each Claude Code mode the composer offers starts the CLI with `--permission-mode <that mode>`; the default is its
/// full-auto `bypassPermissions`.
#[tokio::test]
async fn claude_starts_in_the_picked_mode() {
    for m in modes::provider_modes("claude").unwrap().modes {
        let d = Dir::new("claude");
        let mut s = spec(
            "claude",
            "fake-claude",
            &d,
            &[("CLAUDE_CONFIG_DIR", &d.0.to_string_lossy())],
        );
        modes::apply(&mut s, &m.id);
        let mut c = claude::ClaudeSession::start(s).await.unwrap();
        c.prompt("hello").await.unwrap();
        until(&mut c, |e| matches!(e, AgentEvent::Done { .. })).await;
        c.close().await;
        let got = captured(&d);
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got[0]["mode"], m.id.as_str(), "{m:?}");
    }
}

/// Each Codex preset starts its thread with Codex's own approval policy and sandbox.
#[tokio::test]
async fn codex_starts_its_thread_in_the_picked_preset() {
    for (mode, policy, sandbox) in [
        ("read-only", "on-request", "read-only"),
        ("auto", "on-request", "workspace-write"),
        ("full-access", "never", "danger-full-access"),
    ] {
        let d = Dir::new("codex");
        let mut s = spec(
            "codex",
            "fake-codex",
            &d,
            &[("CODEX_HOME", &d.0.to_string_lossy())],
        );
        modes::apply(&mut s, mode);
        let mut c = codex::CodexSession::start(s).await.unwrap();
        c.prompt("hello").await.unwrap();
        until(&mut c, |e| matches!(e, AgentEvent::Done { .. })).await;
        c.close().await;
        let got = captured(&d);
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(
            (
                got[0]["approvalPolicy"].as_str(),
                got[0]["sandbox"].as_str()
            ),
            (Some(policy), Some(sandbox)),
            "{mode}"
        );
    }
}

/// An ACP agent's modes are the ones its session advertised: once it has started they are offered, and a pick of one
/// is set with `session/set_mode` and named in the session's mode event. Control: its own default sets nothing.
#[tokio::test]
async fn an_acp_agent_is_set_to_the_picked_advertised_mode() {
    let start = |pick: Option<&'static str>| async move {
        let d = Dir::new("acp");
        let mut s = spec("gemini", "fake-acp", &d, &[("FAKE_ACP_MODES", "1")]);
        if let Some(p) = pick {
            modes::apply(&mut s, p);
        }
        let mut a = acp::AcpSession::start(s).await.unwrap();
        let evs = until(&mut a, |e| matches!(e, AgentEvent::Mode { .. })).await;
        a.close().await;
        (captured(&d), evs)
    };
    let (got, _) = start(None).await;
    assert!(got.is_empty(), "the agent's own mode sets nothing: {got:?}");
    let offered = modes::provider_modes("gemini").expect("advertised once started");
    assert_eq!(offered.default, "code");
    assert!(offered.has("architect"), "{offered:?}");

    let (got, evs) = start(Some("architect")).await;
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0]["mode"], "architect");
    let named = evs.iter().find_map(|e| match e {
        AgentEvent::Mode { mode, name } => Some((mode.clone(), name.clone())),
        _ => None,
    });
    assert_eq!(
        named,
        Some(("architect".into(), Some("Architect".into()))),
        "{evs:?}"
    );

    let (got, _) = start(Some("code")).await;
    assert!(got.is_empty(), "picking the default sets nothing: {got:?}");
}

/// A pick an ACP agent's session cannot take is never dropped for the agent's own mode: before its modes are known here
/// the pick goes to the session as is, and a session that does not list it (or lists no modes) refuses to start, with
/// nothing set. Control: a listed pick starts in it.
#[tokio::test]
async fn an_acp_agent_refuses_to_start_in_a_mode_its_session_does_not_list() {
    let start = |provider: &'static str, pick: &'static str, listed: bool| async move {
        let d = Dir::new("acp-gone");
        let extra: &[(&str, &str)] = if listed {
            &[("FAKE_ACP_MODES", "1")]
        } else {
            &[]
        };
        let mut s = spec(provider, "fake-acp", &d, extra);
        modes::apply(&mut s, pick);
        assert_eq!(
            s.permission_mode.as_deref(),
            Some(pick),
            "unlearned: passed as is"
        );
        let started = acp::AcpSession::start(s).await;
        let ok = started.is_ok();
        if let Ok(mut a) = started {
            a.close().await;
        }
        (ok, captured(&d))
    };
    let (ok, set) = start("fake-acp-gone-mode", "yolo", true).await;
    assert!(!ok, "a mode the session does not list refuses the start");
    assert!(set.is_empty(), "{set:?}");
    let (ok, set) = start("fake-acp-modeless-pick", "architect", false).await;
    assert!(!ok, "a session that lists no modes cannot take a pick");
    assert!(set.is_empty(), "{set:?}");
    let (ok, set) = start("fake-acp-listed-pick", "architect", true).await;
    assert!(ok, "a listed pick starts");
    assert_eq!(set.len(), 1, "{set:?}");
}

/// An ACP agent showed no mode pill until it had started once here: its modes come only in a session answer. The
/// probe learns them before the first run with `initialize` and `session/new` alone (no prompt, the agent stopped
/// after), and they are offered from then on. Control: an agent whose answer lists no modes leaves nothing offered.
#[tokio::test]
async fn a_probe_learns_an_acp_agents_modes_before_its_first_run_and_sends_no_prompt() {
    let d = Dir::new("probe");
    let calls = d.0.join("calls.txt");
    let calls_env = calls.to_string_lossy().into_owned();
    let s = spec(
        "fake-acp-probed",
        "fake-acp",
        &d,
        &[("FAKE_ACP_MODES", "1"), ("FAKE_ACP_CALLS", &calls_env)],
    );
    assert_eq!(modes::provider_modes("fake-acp-probed"), None);
    let got = modes::probe_acp("fake-acp-probed", &s.program, &[], &s.account, &s.cwd)
        .await
        .unwrap()
        .expect("its answer listed modes");
    assert_eq!(
        (
            got.modes.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            got.default.as_str()
        ),
        (vec!["ask", "code", "architect"], "code")
    );
    assert_eq!(
        modes::provider_modes("fake-acp-probed"),
        Some(got),
        "offered from now on"
    );
    let asked = std::fs::read_to_string(&calls).unwrap();
    assert_eq!(
        asked.lines().collect::<Vec<_>>(),
        ["initialize", "session/new"],
        "the probe asks only these two and sends no prompt"
    );

    let none = Dir::new("probe-none");
    let s = spec("fake-acp-modeless", "fake-acp", &none, &[]);
    let got = modes::probe_acp("fake-acp-modeless", &s.program, &[], &s.account, &s.cwd)
        .await
        .unwrap();
    assert_eq!(got, None);
    assert_eq!(modes::provider_modes("fake-acp-modeless"), None);
}

/// Model discovery already opens one `session/new` per ACP agent; the modes in that answer are kept as well.
#[tokio::test]
async fn model_discovery_keeps_the_modes_an_acp_agent_advertised() {
    let d = Dir::new("discover");
    let s = spec(
        "fake-acp-discovered",
        "fake-acp",
        &d,
        &[("FAKE_ACP_MODES", "1"), ("FAKE_ACP_MODELS", "1")],
    );
    assert_eq!(modes::provider_modes("fake-acp-discovered"), None);
    seq_providers::models::discover("fake-acp-discovered", &s.program, &[], &s.account, &s.cwd)
        .await
        .unwrap();
    let m = modes::provider_modes("fake-acp-discovered").expect("kept from discovery");
    assert_eq!(m.default, "code");
}
