//! The live engine's tests: the fixtures every section shares, then one module per area.
use super::*;
use seq_providers::test_support::isolated;
use seq_providers::{AccountEnv, SessionSpec};
use sequence_core::approval::Mode;

/// PR 1259 review: revoking a scope mid-run (src/live/tests/rev1259.rs).
mod rev1259;

/// A guest's run and the channel's coding threads (src/live/tests/guest_threads.rs).
mod guest_threads;

fn fake_bin(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(name)
        .with_extension(if cfg!(windows) { "cmd" } else { "" })
}

fn claude_spec(home: &std::path::Path, cwd: &std::path::Path, resume: &str) -> SessionSpec {
    let mut spec = SessionSpec::new(
        fake_bin("fake-claude"),
        AccountEnv {
            provider: "claude".into(),
            config_dir: home.to_path_buf(),
            env: vec![(
                "CLAUDE_CONFIG_DIR".into(),
                home.to_string_lossy().into_owned(),
            )]
            .into(),
            ..AccountEnv::default()
        },
    );
    spec.cwd = cwd.to_path_buf();
    spec.resume = Some(resume.into());
    spec
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("seq-live-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Read a session's events to the end of its turn; the reply text and every event.
async fn turn(s: &mut Box<dyn Session>) -> (String, Vec<AgentEvent>) {
    let (mut text, mut all) = (String::new(), vec![]);
    loop {
        let ev = tokio::time::timeout(std::time::Duration::from_secs(10), s.events().recv())
            .await
            .unwrap()
            .unwrap();
        if let AgentEvent::Text { delta, .. } = &ev {
            text.push_str(delta);
        }
        let end = matches!(ev, AgentEvent::Done { .. } | AgentEvent::Error { .. });
        all.push(ev);
        if end {
            return (text, all);
        }
    }
}

/// A Codex spec as `Live::open_in` builds it for a run of the person's own, in the project folder `dir`.
fn codex_spec(dir: &std::path::Path, run: &str) -> SessionSpec {
    let mut spec = SessionSpec::new(
        fake_bin("fake-codex"),
        AccountEnv {
            provider: "codex".into(),
            ..AccountEnv::default()
        },
    );
    spec.cwd = dir.to_path_buf();
    configure_harness_mcp(
        &mut spec,
        "codex",
        std::path::Path::new("C:/sequence/seqd.exe"),
        std::path::Path::new("C:/sequence/approvals.sock"),
        run,
        0,
    );
    spec
}

// ---- failover candidates (fake CLIs, temp accounts db, no real login) ----

struct Env {
    dir: PathBuf,
    accounts: seq_accounts::Accounts,
    // Drops last: the accounts db closes before the root goes.
    _guard: Dir,
}

/// The failover tests' throwaway root, removed when the Env drops, pass or fail (ticket 328).
struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn agents(c: &[Candidate]) -> Vec<&str> {
    c.iter().map(|c| c.agent.as_str()).collect()
}

fn order(kinds: &[&str]) -> Vec<String> {
    kinds.iter().map(|k| k.to_string()).collect()
}

/// A live app on `dir` (data and home under it), with `clis` (kind, program) as this computer's agent CLIs: the
/// fakes, so no real CLI is started. Its events go to `heard`, where a test listens as the window would.
struct TestApp {
    live: Arc<Live>,
    heard: Arc<Heard>,
    _asks: mpsc::UnboundedReceiver<sequence_core::asks::ApprovalRequest>,
}

type Listener = Box<dyn Fn(Value) + Send>;

/// The events a test's run engine sends, handed to the listeners of each topic.
#[derive(Default)]
struct Heard(Mutex<Vec<(String, Listener)>>);

impl crate::Events for Heard {
    fn emit(&self, topic: &str, payload: Value) {
        for (t, f) in self.0.lock().unwrap().iter() {
            if t == topic {
                f(payload.clone());
            }
        }
    }
}

impl Heard {
    fn listen_any(&self, topic: &str, f: impl Fn(Value) + Send + 'static) {
        self.0.lock().unwrap().push((topic.into(), Box::new(f)));
    }
}

fn live_app(dir: &std::path::Path, clis: Vec<(&str, PathBuf)>) -> TestApp {
    live_app_on(dir, Arc::new(Mutex::new(Store::memory_db().unwrap())), clis)
}

/// [`live_app`] on `store`: a second one on the first's store is the app started again after it closed.
fn live_app_on(
    dir: &std::path::Path,
    store: Arc<Mutex<Store>>,
    clis: Vec<(&str, PathBuf)>,
) -> TestApp {
    let heard = Arc::new(Heard::default());
    let (hub, asks) = ApprovalHub::new(Mode::Auto);
    let found: Vec<DetectedCli> = clis
        .into_iter()
        .map(|(kind, path)| DetectedCli {
            kind: kind.into(),
            name: kind.into(),
            path,
        })
        .collect();
    let live = Live::new_in(
        store,
        hub,
        Arc::new(sequence_core::runs::RunRegistry::default()),
        dir.join("approvals.sock"),
        dir.join("seqd-not-built.exe"),
        heard.clone(),
        dir.join("data"),
        dir.join("home"),
        Box::new(move || found.clone()),
    );
    TestApp {
        live,
        heard,
        _asks: asks,
    }
}

/// A launcher for a fake CLI that runs it with `env` set: the hooks the fakes read from their environment
/// (FAKE_LIMIT, FAKE_CODEX_START) reach that one program, never the other fakes of this test process.
pub(crate) fn fake_with_env(dir: &std::path::Path, name: &str, env: &[(&str, String)]) -> PathBuf {
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(name);
    if cfg!(windows) {
        let path = dir.join(format!("{name}.cmd"));
        let mut body = String::from("@echo off\r\n");
        for (k, v) in env {
            // Quoted, so a `|` or `&` in the value stays in it instead of piping to a command.
            body.push_str(&format!("set \"{k}={v}\"\r\n"));
        }
        body.push_str(&format!("python \"{}\" %*\r\n", script.display()));
        std::fs::write(&path, body).unwrap();
        path
    } else {
        let path = dir.join(name);
        let mut body = String::from("#!/bin/sh\n");
        for (k, v) in env {
            body.push_str(&format!("export {k}='{v}'\n"));
        }
        body.push_str(&format!("exec python3 '{}' \"$@\"\n", script.display()));
        std::fs::write(&path, body).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        path
    }
}

// Warm chat sessions (decision D1, docs/POLISH-PLAN.md 3.2), checked against the fakes' own records: one line
// per process start (FAKE_SPAWN_LOG), one per turn they were given (FAKE_PROMPT_LOG), every Codex request (handshake).
pub(crate) struct FakeLogs {
    spawns: PathBuf,
    prompts: PathBuf,
    handshake: PathBuf,
}

impl FakeLogs {
    pub(crate) fn new(dir: &std::path::Path) -> Self {
        FakeLogs {
            spawns: dir.join("spawns.jsonl"),
            prompts: dir.join("prompts.jsonl"),
            handshake: dir.join("handshake.txt"),
        }
    }
    pub(crate) fn env(&self) -> Vec<(&'static str, String)> {
        vec![
            ("FAKE_SPAWN_LOG", self.spawns.to_string_lossy().into_owned()),
            (
                "FAKE_PROMPT_LOG",
                self.prompts.to_string_lossy().into_owned(),
            ),
            (
                "FAKE_CODEX_HANDSHAKE",
                self.handshake.to_string_lossy().into_owned(),
            ),
        ]
    }
    fn lines(path: &std::path::Path) -> Vec<Value> {
        std::fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .map(|l| crate::json_from_str(l).unwrap())
            .collect()
    }
    fn spawns(&self) -> Vec<Value> {
        Self::lines(&self.spawns)
    }
    pub(crate) fn pids(&self) -> Vec<u32> {
        self.spawns()
            .iter()
            .map(|s| s["pid"].as_u64().unwrap() as u32)
            .collect()
    }
    pub(crate) fn prompts(&self) -> Vec<String> {
        Self::lines(&self.prompts)
            .iter()
            .map(|p| p["text"].as_str().unwrap().to_string())
            .collect()
    }
    pub(crate) fn requests(&self, method: &str) -> usize {
        std::fs::read_to_string(&self.handshake)
            .unwrap_or_default()
            .lines()
            .filter(|l| *l == method)
            .count()
    }
}

struct ChatTurn {
    run_id: String,
    prompt: String,
    text: String,
    outcome: fo::Outcome,
    warm: bool,
    resumed: bool,
}

/// One chat turn as `start_turn` runs it: the run's mode, the history before it, its user message, the warm, resumed
/// or fresh session, the prompt lean rules give it (packed history only for a fresh session), the pump, the drive, the
/// park once the records are stored, and the run's own fence.
async fn chat_turn(
    live: &Arc<Live>,
    thread: i64,
    agent: &str,
    program: &std::path::Path,
    ask: &str,
    extra: Vec<String>,
) -> ChatTurn {
    chat_turn_with(live, thread, agent, program, ask, extra, false, None).await
}

/// [`chat_turn`], pressing Stop as soon as the agent's first text arrives when `stop_on_text`, and calling `opened`
/// with the turn's run id once its session is open (before the prompt).
#[allow(clippy::too_many_arguments)]
async fn chat_turn_with(
    live: &Arc<Live>,
    thread: i64,
    agent: &str,
    program: &std::path::Path,
    ask: &str,
    extra: Vec<String>,
    stop_on_text: bool,
    opened_hook: Option<&(dyn Fn(&str) + Sync)>,
) -> ChatTurn {
    let run_id = live.run_ids.run_id(thread, agent);
    chat_turn_as(
        live,
        run_id,
        thread,
        agent,
        program,
        ask,
        extra,
        stop_on_text,
        opened_hook,
    )
    .await
}

/// [`chat_turn_with`] as run `run_id`, which a test may seat first (a friend's run, say); unseated, it runs on Auto.
#[allow(clippy::too_many_arguments)]
async fn chat_turn_as(
    live: &Arc<Live>,
    run_id: String,
    thread: i64,
    agent: &str,
    program: &std::path::Path,
    ask: &str,
    extra: Vec<String>,
    stop_on_text: bool,
    opened_hook: Option<&(dyn Fn(&str) + Sync)>,
) -> ChatTurn {
    use sequence_core::context::{brief_in, pack, Setting};
    if !live.hub.has_policy(&run_id) {
        live.hub.set_run_mode(&run_id, Mode::Auto);
    }
    let hist = {
        let s = live.store.lock().unwrap();
        let hist = s.text_messages(thread, 4000).unwrap();
        crate::record_turn_for_run(&s, thread, agent, ask, &run_id).unwrap();
        hist
    };
    let opened = live
        .open_chat(agent, program.to_path_buf(), thread, &run_id, extra, None)
        .await
        .unwrap();
    if let Some(hook) = opened_hook {
        hook(&run_id);
    }
    let (warm, resumed) = (opened.warm, opened.resumed);
    let continued = warm || resumed;
    let lead = brief_in(Setting::Chat, None);
    let body = if continued {
        pack(&[], &[], ask, 24_000)
    } else {
        pack(&[], &hist, ask, 24_000)
    }
    .prompt;
    let prompt = chat_turn_prompt(agent, continued, Some(&lead), &body, ask);
    let guard = live.run_guard(&run_id);
    let (tx, rx) = mpsc::channel(256);
    let (stop_tx, stop_rx) = oneshot::channel();
    let stop_tx = Arc::new(Mutex::new(Some(stop_tx)));
    let stopper = stop_tx.clone();
    let pumped = live.pump_with_resume(
        PumpRun {
            run_id: run_id.clone(),
            thread_id: thread,
            agent: agent.into(),
            class: seq_usage::RunClass::ChatTurn,
        },
        rx,
        move |ev| {
            if stop_on_text && matches!(ev, AgentEvent::Text { .. }) {
                if let Some(s) = stopper.lock().unwrap().take() {
                    let _ = s.send(());
                }
            }
            true
        },
        |_| {},
        opened.resume.clone(),
    );
    let (text, outcome, parked) = tokio::time::timeout(
        std::time::Duration::from_secs(60),
        live.drive_chat(
            opened.session,
            opened.keep,
            agent,
            thread,
            run_id.clone(),
            prompt.clone(),
            None,
            tx,
            stop_rx,
        ),
    )
    .await
    .expect("the turn ended");
    let stored = pumped.await.unwrap().is_ok();
    live.park(parked, stored && outcome == fo::Outcome::Finished)
        .await;
    guard.finish().await;
    drop(stop_tx);
    ChatTurn {
        run_id,
        prompt,
        text,
        outcome,
        warm,
        resumed,
    }
}

/// This test app's agent settings (`data/agent-settings.json`) with `native_resume` as given.
fn native_resume(dir: &std::path::Path, on: Option<bool>) {
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let s = sequence_core::router::AgentSettings {
        native_resume: on,
        ..Default::default()
    };
    std::fs::write(
        data.join("agent-settings.json"),
        crate::json_to_string(&s).unwrap(),
    )
    .unwrap();
}

fn thread_of(live: &Live, agent: &str) -> i64 {
    live.store
        .lock()
        .unwrap()
        .create_thread("t", agent, None)
        .unwrap()
}

// Worktrees for writing side threads (polish 3.1, decision D2), with the fake Codex ("save notes" writes
// notes.md in its thread's folder) and the real git in a temporary repository.

/// The test's own git: the repository's local config, never the machine's global one.
fn wt_git(dir: &std::path::Path, args: &[&str]) -> String {
    let mut c = std::process::Command::new("git");
    sequence_core::process::hide_console(&mut c);
    let o = c
        .arg("-C")
        .arg(dir)
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(args)
        .output()
        .expect("git must be installed to run these tests");
    assert!(
        o.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

/// A project that is a git repository on main with one commit.
fn wt_project(dir: &std::path::Path) -> PathBuf {
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    wt_git(&project, &["init", "-q", "-b", "main"]);
    for (k, v) in [
        ("user.name", "Test Person"),
        ("user.email", "t@example.com"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        wt_git(&project, &["config", k, v]);
    }
    std::fs::write(project.join("README.md"), "hello\n").unwrap();
    wt_git(&project, &["add", "README.md"]);
    wt_git(&project, &["commit", "-q", "-m", "init"]);
    project
}

/// #547: a group chat of one person and Pilot Ada (fake Claude Code), its thread pinned to a second account, in the
/// hub's `mode`. Ada is asked to write `out.txt`; the fake records its argv and its CLAUDE_CONFIG_DIR.
struct GroupFake {
    dir: PathBuf,
    live: Arc<Live>,
    api: Arc<crate::Api>,
    thread: i64,
    questions: mpsc::UnboundedReceiver<sequence_core::asks::ApprovalRequest>,
    account_home: PathBuf,
}

/// [`group_fake_asking`], its store kept at `<dir>/sequence.db` when `on_disk`: a test can then write a row no
/// writer of the store would.
fn group_fake_in(tag: &str, mode: Mode, agent: &str, calls: Value, on_disk: bool) -> GroupFake {
    let dir = scratch(tag);
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let asks = dir.join("asks.json");
    std::fs::write(&asks, calls.to_string()).unwrap();
    let env = [
        ("FAKE_ASKS_FILE", asks),
        ("FAKE_ARG_CAPTURE", dir.join("argv")),
        ("FAKE_HOME_CAPTURE", dir.join("home.json")),
    ]
    .map(|(k, v)| (k, v.to_string_lossy().into_owned()));
    let claude = fake_with_env(&dir, "fake-claude", &env);
    let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
    accounts.add("claude", "First", None, false).unwrap();
    let second = accounts.add("claude", "Second", None, false).unwrap();
    let store = match on_disk {
        true => Store::open(dir.join("sequence.db")).unwrap(),
        false => Store::memory_db().unwrap(),
    };
    let TestApp { live, _asks, .. } =
        live_app_on(&dir, Arc::new(Mutex::new(store)), vec![("claude", claude)]);
    live.hub.set_mode(mode);
    let api = Arc::new(crate::Api {
        store: live.store.clone(),
        trace_db_path: None,
        hub: live.hub.clone(),
        socket: dir.join("approvals.sock"),
        runs: live.run_ids.clone(),
        events: Arc::new(crate::NoEvents),
        live: std::sync::OnceLock::new(),
    });
    api.live.set(live.clone()).ok();
    live.api.set(Arc::downgrade(&api)).ok();
    let thread = {
        let s = live.store.lock().unwrap();
        let ada: sequence_core::teammates::Teammate =
            serde_json::from_value(json!({ "id": "ada", "name": "Ada", "agent": agent })).unwrap();
        s.put_teammate(&ada).unwrap();
        let t = s
            .create_thread_as(
                "crew",
                "claude",
                None,
                "chat",
                Some(&project.to_string_lossy()),
            )
            .unwrap();
        s.add_thread_person(t, "me", "Ana").unwrap();
        s.add_thread_teammate(t, "ada", "me").unwrap();
        t
    };
    accounts.pin_thread(thread, &second.id).unwrap();
    GroupFake {
        dir,
        live,
        api,
        thread,
        questions: _asks,
        account_home: second.home,
    }
}

type Heard547 = Arc<Mutex<Vec<(String, AgentEvent)>>>;

fn group_reply(
    g: &GroupFake,
    text: &str,
) -> (
    Heard547,
    tokio::task::JoinHandle<Result<Vec<sequence_core::groupchat::Reply>, String>>,
) {
    let heard: Heard547 = Arc::default();
    let h = heard.clone();
    let emit: crate::team::MemberEmit =
        Arc::new(move |m, ev| h.lock().unwrap().push((m.to_string(), ev)));
    let (api, thread, text) = (g.api.clone(), g.thread, text.to_string());
    let chat = sequence_core::groupchat::chat_id_of(thread);
    let turn = tokio::spawn(async move {
        api.group_chat_turn(chat, thread, "me".into(), text, vec![], emit, || None)
            .await
    });
    (heard, turn)
}

mod accounts;
mod artifacts;
mod connectors;
mod delegate;
mod distinct_title;
mod failover;
mod group;
mod machines;
mod memory;
mod models;
mod pilots;
mod policy;
mod pull_requests;
mod pump;
mod questions;
mod remote_binding;
mod resume;
mod run_fence;
mod seats;
mod taps;
mod tools;
mod warm;
mod worktrees;

impl Live {
    pub(crate) fn use_test_accounts(&self, accounts: seq_accounts::Accounts) {
        *self.accounts.db.lock().unwrap() = Some(accounts);
    }
}
