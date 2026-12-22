//! Claude Code over bidirectional stream-json, kept alive across turns:
//! `claude -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages
//! --permission-prompt-tool stdio`, and with the
//! `seq` harness attached `--disallowedTools Task,Agent` (its own sub-agents go through `delegate`).
//! Permission asks arrive as `control_request{subtype:"can_use_tool"}` and are answered with
//! `control_response`. Interrupt is `control_request{subtype:"interrupt"}`. Fork respawns with
//! `--resume <id> --fork-session`.
use crate::codex::{gone, DEATH_POLL};
use crate::{proc, AgentEvent, Decision, Error, Result, Session, SessionSpec};
use async_trait::async_trait;
use process_wrap::tokio::ChildWrapper;
use sequence_core::connectors::{self as cx, BroughtServer};
use sequence_core::event::{
    edit_patch, first_error_line, name_words, plan_items, PlanItem, PlanStatus,
};
use sequence_core::failover::is_limit_message;
use sequence_core::sync::Mutex;
use sequence_core::{StepKind, StepStatus, TextPhase};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::ChildStdin;
use tokio::sync::{mpsc, watch, Mutex as AMutex};

pub struct ClaudeSession {
    spec: SessionSpec,
    child: Arc<AMutex<Box<dyn ChildWrapper>>>,
    stdin: ChildStdin,
    tx: mpsc::Sender<AgentEvent>,
    rx: mpsc::Receiver<AgentEvent>,
    sid: watch::Receiver<Option<String>>,
    pending: Arc<Mutex<HashMap<String, Value>>>,
    seq: u64,
    /// Which child is current: a fork replaces the child, and the old one ending is not the session ending.
    gen: Arc<AtomicU64>,
    /// A friend's run's own folder, kept for every CLI of the session and removed after them (fields drop in order).
    friend: Option<FriendHome>,
}

/// How long a dead CLI's stderr may take to close before its tail is read anyway: a process it started may hold it open.
const TAIL_WAIT: Duration = Duration::from_millis(500);

/// Transport flags, the run's permission mode and its `--settings <json>` (statusline wiring). A run of the person's own
/// is full auto: `--permission-mode bypassPermissions`, so the CLI asks about nothing on its own settings (its deny rules,
/// hooks and the tools denied below still hold). A friend's run ([`SessionSpec::asks`]) takes the CLI's default mode,
/// named here so the person's own `permissions.defaultMode` (the run uses their config home) never switches its asks
/// off; it asks through the prompt tool. It loads none of the person's settings files (`--setting-sources=`: their
/// allow rules and default mode are theirs, and so are their deny rules, which it loses too), runs no hook of theirs
/// (`disableAllHooks` in its `--settings`, which also stops the statusline) and never touches their memory: auto-memory is
/// off and its folder is the run's own (the CLI reads and writes its memory folder whatever `autoMemoryEnabled` says), and
/// the person's memory folders are denied outright, so a friend cannot plant a note for the person's next run. Nothing of
/// the person's answers or steers a friend's call; managed policy still applies. The prompt tool stays in both:
/// the agent's questions (AskUserQuestion asks under bypass too) reach the person through it.
pub fn transport_args_for(
    spec: &SessionSpec,
    resume: Option<&str>,
    fork: bool,
    friend: Option<&FriendHome>,
) -> Vec<String> {
    let mut a = transport_args(
        resume,
        fork,
        harness_attached(&spec.args),
        spec.setup_tools.as_deref(),
        spec.codes_elsewhere,
    );
    // One token each: an empty argument can be lost through a Windows `.cmd` launcher.
    if spec.ephemeral {
        a.push("--no-session-persistence".into());
    }
    if spec.text_only {
        a.push("--tools=".into());
        a.push("--strict-mcp-config".into());
    }
    let mode_arg = if spec.asks {
        "default"
    } else {
        match spec.permission_mode.as_deref() {
            None => "bypassPermissions",
            Some(raw) => match crate::PermissionMode::parse(raw) {
                Some(crate::PermissionMode::FullAccess) => "bypassPermissions",
                Some(crate::PermissionMode::Auto) => "auto",
                Some(crate::PermissionMode::AcceptEdits) => "acceptEdits",
                Some(crate::PermissionMode::Plan) => "plan",
                // Fail closed to prompting for Ask, unsupported, or unknown modes.
                Some(crate::PermissionMode::Ask) | Some(crate::PermissionMode::ReadOnly) | None => {
                    "default"
                }
            },
        }
    };
    a.push("--permission-mode".into());
    a.push(mode_arg.into());
    let settings = if spec.asks {
        // One token: an empty argument can be lost through a Windows `.cmd` launcher.
        a.push("--setting-sources=".into());
        let mut v = spec
            .settings
            .as_deref()
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .filter(Value::is_object)
            .unwrap_or_else(|| serde_json::json!({}));
        v["disableAllHooks"] = Value::Bool(true);
        v["autoMemoryEnabled"] = Value::Bool(false);
        // With no folder of its own (never from a session), a name that does not exist: the CLI writes nothing it
        // could not create.
        let memory = friend.map_or_else(
            || std::env::temp_dir().join(FRIEND_PARENT).join("none"),
            FriendHome::memory,
        );
        v["autoMemoryDirectory"] = Value::String(memory.to_string_lossy().into());
        let home = rule_path(&spec.account.config_dir);
        let mut deny = vec![];
        for t in ["Read", "Edit"] {
            for d in ["agent-memory", "projects/*/memory"] {
                deny.push(format!("{t}({home}/{d}/**)"));
            }
        }
        v["permissions"] = serde_json::json!({ "deny": deny });
        Some(v.to_string())
    } else if crate::speed_ask(&spec.args) == Some("fast") {
        // The person's pick for this model: fast mode for this session only, never written to their settings.
        let mut v = (spec.settings.as_deref())
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .filter(Value::is_object)
            .unwrap_or_else(|| serde_json::json!({}));
        v["fastMode"] = Value::Bool(true);
        Some(v.to_string())
    } else {
        spec.settings.clone()
    };
    if let Some(s) = settings {
        a.push("--settings".into());
        a.push(s);
    }
    a
}

/// Where every friend's run's own folder is made, under the app's temp folder.
const FRIEND_PARENT: &str = "nova-friend";

/// The variables a process takes its temp folder from: Claude Code's own, Node's on each platform, and so every shell
/// and tool the CLI starts.
const TEMP_VARS: [&str; 4] = ["CLAUDE_CODE_TMPDIR", "TMPDIR", "TEMP", "TMP"];

/// A friend's run's own folder, fresh, empty and owner-only, made when its session starts and removed when the session
/// ends: its auto-memory folder (the CLI reads and writes one whatever `autoMemoryEnabled` says, so the person's own must
/// never be it) and its temp folder, where the CLI keeps its scratch files, tasks and teams. The person's own sessions
/// keep theirs in the app's temp folder, which a friend's run would otherwise read as the CLI's own.
#[derive(Debug)]
pub struct FriendHome(std::path::PathBuf);

impl FriendHome {
    /// A folder already there is never taken as a run's: its name is random, and past a few tries it fails.
    pub fn new() -> std::io::Result<FriendHome> {
        use std::hash::{BuildHasher, Hasher};
        let parent = std::env::temp_dir().join(FRIEND_PARENT);
        std::fs::create_dir_all(&parent)?;
        #[cfg(unix)]
        let b = {
            let mut b = std::fs::DirBuilder::new();
            std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
            b
        };
        #[cfg(not(unix))]
        let b = std::fs::DirBuilder::new();
        for _ in 0..4 {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u128(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or_default(),
            );
            let dir = parent.join(format!("{}-{:016x}", std::process::id(), h.finish()));
            if b.create(&dir).is_ok() {
                let home = FriendHome(dir);
                b.create(home.memory())?;
                b.create(home.tmp())?;
                b.create(home.work())?;
                return Ok(home);
            }
        }
        Err(std::io::Error::other(
            "no folder of its own could be made for a friend's run",
        ))
    }

    pub fn memory(&self) -> std::path::PathBuf {
        self.0.join("memory")
    }

    pub fn tmp(&self) -> std::path::PathBuf {
        self.0.join("tmp")
    }

    /// Where a friend's run with no folder of its own works ([`SessionSpec::cwd`] empty): an empty folder.
    pub fn work(&self) -> std::path::PathBuf {
        self.0.join("work")
    }

    /// `spec`'s variables pointed at this folder's temp folder, after every other: the CLI, Node and what they start
    /// all keep their temp files there.
    fn point_temp(&self, spec: &mut SessionSpec) {
        let tmp = self.tmp().to_string_lossy().into_owned();
        for v in TEMP_VARS {
            spec.account.env.push((v.to_string(), tmp.clone()));
        }
    }
}

impl Drop for FriendHome {
    /// A CLI just killed (or what it started) can still hold a file there for a moment, on Windows above all: the folder
    /// is removed again in the background until it is gone, for a few seconds.
    fn drop(&mut self) {
        let dir = std::mem::take(&mut self.0);
        if std::fs::remove_dir_all(&dir).is_ok() || !dir.exists() {
            return;
        }
        std::thread::spawn(move || {
            for _ in 0..50 {
                std::thread::sleep(Duration::from_millis(100));
                if std::fs::remove_dir_all(&dir).is_ok() || !dir.exists() {
                    return;
                }
            }
        });
    }
}

/// Programs whose CLI took a friend's run's flags, by path, size and change time: each is asked once.
static FRIEND_FLAGS_OK: Mutex<Vec<(std::path::PathBuf, u64, Option<std::time::SystemTime>)>> =
    Mutex::new(Vec::new());

/// Why a friend's run is not started on a Claude Code that refuses its flags.
pub const FRIEND_FLAGS_REFUSED: &str = "This Claude Code refuses the settings a friend's run needs (its permission mode or setting sources), so the run was not started. Update Claude Code.";

/// Whether the CLI `spec` starts takes a friend's run's flags: the run's own transport flags, then `--version`. The
/// CLI checks the value of each option before `--version` (a renamed permission mode or setting source fails, with no
/// prompt, account or network); it does not refuse an option it does not know, which then fails the run itself. Asked
/// once per program.
async fn friend_flags_taken(spec: &SessionSpec, friend: &FriendHome) -> Result<()> {
    let program = sequence_core::detect::resolve_program(&spec.program, &spec.account.env);
    let meta = std::fs::metadata(&program).ok();
    let id = (
        program,
        meta.as_ref().map_or(0, std::fs::Metadata::len),
        meta.and_then(|m| m.modified().ok()),
    );
    if FRIEND_FLAGS_OK.lock().unwrap().contains(&id) {
        return Ok(());
    }
    let mut args = transport_args_for(spec, None, false, Some(friend));
    args.push("--version".into());
    let mut child = proc::spawn(spec, &args)?;
    drop(child.stdin().take());
    match tokio::time::timeout(PROBE_WAIT, child.wait()).await {
        Ok(Ok(status)) if status.success() => {
            FRIEND_FLAGS_OK.lock().unwrap().push(id);
            Ok(())
        }
        Ok(Ok(_)) => Err(Error::Refused(FRIEND_FLAGS_REFUSED.into())),
        Ok(Err(e)) => Err(Error::Spawn(e)),
        Err(_) => Err(Error::Timeout(
            "Claude Code to check a friend's run's settings",
        )),
    }
}

/// How long the CLI may take to print its version.
const PROBE_WAIT: Duration = Duration::from_secs(20);

/// `p` in a permission rule's absolute form: `//` and forward slashes, a Windows drive as `/c/` (the CLI matches
/// Windows paths in that POSIX form).
fn rule_path(p: &std::path::Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let s = match s.as_bytes() {
        [d, b':', ..] if d.is_ascii_alphabetic() => {
            format!("/{}{}", char::from(d.to_ascii_lowercase()), &s[2..])
        }
        _ => s,
    };
    format!("/{s}")
}

/// The built-in tools that run commands or change files: denied at the CLI to a run that is not a coding thread
/// ([`SessionSpec::codes_elsewhere`]), which reads and hands every change to a coding thread through `delegate`.
pub const CODE_TOOLS: &[&str] = &[
    "Bash",
    "BashOutput",
    "KillShell",
    "KillBash",
    "Edit",
    "MultiEdit",
    "Write",
    "NotebookEdit",
    "PowerShell",
];

/// Claude Code's own sub-agent tool, by both names it has had (`Task`, and `Agent` in newer CLIs). With the `seq` harness
/// attached it is denied (polish 1.7): sub-agents go through `delegate`, where the person can see and re-prompt them, as
/// Codex runs with `multi_agent` off.
pub const BUILTIN_SUBAGENT_TOOLS: &str = "Task,Agent";

/// Whether `args` attach the `seq` harness server: Nova passes it with `--mcp-config`, as inline JSON naming `seq`, or as
/// the private config file `seq_mcp::create_claude_mcp_config_file` writes, which it writes only around a `seq` server.
fn harness_attached(args: &[String]) -> bool {
    args.iter()
        .position(|a| a == "--mcp-config")
        .and_then(|i| args.get(i + 1))
        .is_some_and(|cfg| match crate::json_from_str::<Value>(cfg) {
            Ok(v) => v.pointer("/mcpServers/seq").is_some(),
            Err(_) => !cfg.trim_start().starts_with('{'),
        })
}

/// Claude Code's built-in tools. `--allowedTools` would only make a tool skip the CLI's prompt, so a setup's list is
/// applied the other way: every built-in tool it does not name is disallowed, which holds under bypass too. MCP tools
/// are not listed: a setup's list does not hold them.
const BUILTIN_TOOLS: &[&str] = &[
    "Bash",
    "BashOutput",
    "KillShell",
    "Edit",
    "MultiEdit",
    "Write",
    "NotebookEdit",
    "Read",
    "Glob",
    "Grep",
    "WebFetch",
    "WebSearch",
    "TodoWrite",
    "Task",
    "Agent",
    "SlashCommand",
    "ExitPlanMode",
    "LS",
    "NotebookRead",
    "Skill",
    "PowerShell",
    "KillBash",
    "TaskOutput",
    "TaskStop",
    "ListMcpResourcesTool",
    "ReadMcpResourceTool",
];

/// The built-in tools outside a setup's list, which the CLI is told to disallow.
pub fn setup_disallowed(tools: &[String]) -> Vec<&'static str> {
    BUILTIN_TOOLS
        .iter()
        .copied()
        .filter(|b| !tools.iter().any(|t| t.trim().eq_ignore_ascii_case(b)))
        .collect()
}

fn transport_args(
    resume: Option<&str>,
    fork: bool,
    harness: bool,
    setup_tools: Option<&[String]>,
    codes_elsewhere: bool,
) -> Vec<String> {
    let mut a: Vec<String> = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
    ]
    .map(String::from)
    .to_vec();
    let mut denied: Vec<&str> = match setup_tools.filter(|t| !t.is_empty()) {
        Some(t) => setup_disallowed(t),
        None => vec![],
    };
    if harness {
        for t in BUILTIN_SUBAGENT_TOOLS.split(',') {
            if !denied.contains(&t) {
                denied.push(t);
            }
        }
    }
    if codes_elsewhere {
        for t in CODE_TOOLS {
            if !denied.contains(t) {
                denied.push(t);
            }
        }
    }
    if !denied.is_empty() {
        // Before another flag, so the CLI's list of tools ends there.
        a.push("--disallowedTools".into());
        a.push(denied.join(","));
    }
    a.push("--permission-prompt-tool".into());
    a.push("stdio".into());
    if let Some(r) = resume {
        a.push("--resume".into());
        a.push(r.into());
        if fork {
            a.push("--fork-session".into());
        }
    }
    a
}

/// The folder name Claude Code keeps a project's session transcripts under: the working folder with every character
/// that is not an ASCII letter or digit turned into `-` (`C:\dev\next` is `C--dev-next`).
/// Strips a Windows `\\?\` verbatim prefix first so a canonicalized path matches the CLI's own slug.
pub fn project_slug(cwd: &std::path::Path) -> String {
    proc::plain_path(cwd)
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// The folder Claude Code keeps its own scratch files in for sessions working in `cwd`: `<temp>/claude/<project slug>`,
/// with each session's scratchpad under it (`<session id>/scratchpad`, where its system prompt tells the model to put
/// temporary files). Nothing of the person's is there; the approval hub lets an Auto run copy its files into it
/// (`ApprovalHub::set_run_scratch`). `<temp>` is this process's temp folder, which the spawned CLI inherits.
pub fn scratch_root(cwd: &std::path::Path) -> std::path::PathBuf {
    scratch_root_in(None, cwd)
}

/// [`scratch_root`] under temp folder `temp` (a friend's run's own), else this process's.
fn scratch_root_in(temp: Option<&std::path::Path>, cwd: &std::path::Path) -> std::path::PathBuf {
    temp.map_or_else(std::env::temp_dir, std::path::Path::to_path_buf)
        .join("claude")
        .join(project_slug(cwd))
}

/// The CLI's own transcript of session `sid` for `spec`'s folder and account exists: the evidence, before any prompt,
/// that `--resume` continues that conversation. Only the file's existence is checked, never its content.
pub fn has_transcript(spec: &SessionSpec, sid: &str) -> bool {
    if sid.is_empty()
        || !sid
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return false;
    }
    let config = spec
        .account
        .env
        .iter()
        .rev()
        .find(|(k, _)| k == "CLAUDE_CONFIG_DIR")
        .map(|(_, v)| std::path::PathBuf::from(v))
        .or_else(|| {
            (!spec.account.config_dir.as_os_str().is_empty())
                .then(|| spec.account.config_dir.clone())
        })
        .or_else(|| {
            std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                .map(|h| std::path::PathBuf::from(h).join(".claude"))
        });
    config.is_some_and(|c| {
        c.join("projects")
            .join(project_slug(&spec.cwd))
            .join(format!("{sid}.jsonl"))
            .is_file()
    })
}

impl ClaudeSession {
    /// Start the CLI. A `resume` id is used only when the CLI's own transcript of it is present; otherwise this fails
    /// before any prompt, so the caller can start fresh with packed history.
    pub async fn start(spec: SessionSpec) -> Result<Self> {
        if let Some(sid) = spec.resume.as_deref() {
            if !has_transcript(&spec, sid) {
                return Err(Error::Protocol(
                    "the session to resume has no transcript in this account's folder".into(),
                ));
            }
        }
        // A friend's run: a folder of its own for its memory and temp files, on a CLI that takes its flags.
        let mut spec = spec;
        let friend = match spec.asks {
            true => {
                let home = FriendHome::new()?;
                home.point_temp(&mut spec);
                if spec.cwd.as_os_str().is_empty() {
                    spec.cwd = home.work();
                }
                friend_flags_taken(&spec, &home).await?;
                Some(home)
            }
            false => None,
        };
        let (tx, rx) = mpsc::channel(256);
        let pending = Arc::new(Mutex::new(HashMap::new()));
        let resume = spec.resume.clone();
        let gen = Arc::new(AtomicU64::new(1));
        let temp = friend.as_ref().map(FriendHome::tmp);
        with_scratch(&pending, &scratch_root_in(temp.as_deref(), &spec.cwd));
        let (child, stdin, sid) = launch(
            &spec,
            friend.as_ref(),
            resume.as_deref(),
            false,
            &tx,
            &pending,
            (&gen, 1),
        )?;
        proc::watch_dead(&spec, &child);
        Ok(ClaudeSession {
            spec,
            child,
            stdin,
            tx,
            rx,
            sid,
            pending,
            seq: 0,
            gen,
            friend,
        })
    }

    async fn write(&mut self, v: Value) -> Result<()> {
        // A dead CLI's input can stay open too (a process it started holds it): the write would be taken and never read.
        if !matches!(self.child.lock().await.try_wait(), Ok(None)) {
            return Err(Error::Closed);
        }
        let mut s = v.to_string();
        s.push('\n');
        self.stdin
            .write_all(s.as_bytes())
            .await
            .map_err(|_| Error::Closed)?;
        self.stdin.flush().await.map_err(|_| Error::Closed)
    }

    async fn user(&mut self, text: &str) -> Result<()> {
        self.write(json!({"type":"user","message":{"role":"user","content":[{"type":"text","text":text}]}}))
            .await
    }
}

type Launched = (
    Arc<AMutex<Box<dyn ChildWrapper>>>,
    ChildStdin,
    watch::Receiver<Option<String>>,
);

fn launch(
    spec: &SessionSpec,
    friend: Option<&FriendHome>,
    resume: Option<&str>,
    fork: bool,
    tx: &mpsc::Sender<AgentEvent>,
    pending: &Arc<Mutex<HashMap<String, Value>>>,
    (gen, mine): (&Arc<AtomicU64>, u64),
) -> Result<Launched> {
    let (mut child, tail) =
        proc::spawn_tailed(spec, &transport_args_for(spec, resume, fork, friend))?;
    // The server names Nova puts in the session's own config: the init line reports them too, and they
    // are not connectors the account brings.
    let mut ours: HashSet<String> = spec.mcp_servers.iter().map(|m| m.name.clone()).collect();
    ours.insert(sequence_core::approval::MCP_SERVER.into());
    ours.insert(sequence_core::threadtools::SERVER.into());
    let hooks = Hooks {
        sink: spec.limit_sink.clone(),
        brought: spec.brought_sink.clone(),
        ours,
    };
    let stdin = child.stdin().take().ok_or(Error::Closed)?;
    let stdout = child.stdout().take().ok_or(Error::Closed)?;
    let (sid_tx, sid) = watch::channel(None);
    let tx = tx.clone();
    let pending = pending.clone();
    // `mine` is this CLI's generation, taken by the caller before it killed the one before (fork): that one's reader then
    // sees it is stale and sends no Exit, which would end the new CLI's turn and free the slot it holds (ticket 1091).
    let gen = gen.clone();
    let child = Arc::new(AMutex::new(child));
    // Weak: the reader must not keep a dropped session's process (and its kill on drop) alive. The end of the CLI's
    // output alone does not say it died: a process it started (a tool, an MCP server) can hold that output open.
    let gone = gone(Arc::downgrade(&child));
    tokio::spawn(async move {
        let mut lines = BufReader::new(stdout).lines();
        tokio::pin!(gone);
        let mut dead = false;
        let mut held = Held::default();
        // Whether the run's last event (or the held text) is words: a mark of what they were goes only right after them.
        let mut words = false;
        // The held text's window: one timer, moved when a window opens, never built again per line.
        let window = tokio::time::sleep(TEXT_EVERY);
        tokio::pin!(window);
        loop {
            // Output comes first; once the process is dead only what it had already written is read.
            let next = if dead {
                tokio::time::timeout(DEATH_POLL, lines.next_line())
                    .await
                    .unwrap_or(Ok(None))
            } else {
                tokio::select! {
                    biased;
                    next = lines.next_line() => next,
                    () = &mut gone => {
                        dead = true;
                        continue;
                    }
                    () = &mut window, if held.due().is_some() => {
                        if !held.send(&tx).await {
                            return;
                        }
                        continue;
                    }
                }
            };
            let Ok(Some(line)) = next else { break };
            // A window that closed while lines kept coming goes now, whatever this line is: lines that are no event (a
            // block's stop, a whole block its deltas showed, a tool call's input) never hold the reply's words back.
            if held
                .due()
                .is_some_and(|due| due <= tokio::time::Instant::now())
                && !held.send(&tx).await
            {
                return;
            }
            let (partial, events) = read_line(&line, &pending, &hooks);
            for ev in events {
                if let AgentEvent::Session { session_id, .. } = &ev {
                    let _ = sid_tx.send(Some(session_id.clone()));
                }
                match ev {
                    // A mark of what the words right before it were travels with them, held or sent. With another
                    // event between, or no words since the turn began, there is nothing for it to mark.
                    AgentEvent::Text {
                        delta,
                        phase: Some(phase),
                    } if delta.is_empty() => {
                        if !held.declare(phase)
                            && words
                            && tx
                                .send(AgentEvent::Text {
                                    delta,
                                    phase: Some(phase),
                                })
                                .await
                                .is_err()
                        {
                            return;
                        }
                    }
                    AgentEvent::Text { delta, .. } if partial => {
                        words = true;
                        if let Some(due) = held.push(delta, tokio::time::Instant::now()) {
                            window.as_mut().reset(due);
                        }
                    }
                    // Text held back goes first: the reply's words never land after what followed them.
                    ev => {
                        words = matches!(ev, AgentEvent::Text { .. });
                        if !held.send(&tx).await || tx.send(ev).await.is_err() {
                            return;
                        }
                    }
                }
            }
        }
        if !held.send(&tx).await {
            return;
        }
        // The process died or closed its output without a result: the turn in flight will never finish, and the end of its
        // stderr says why it died (a sign-in it lost, a flag it refuses), as Codex's and ACP's Exit carry.
        if gen.load(Ordering::SeqCst) == mine {
            let mut exit = crate::exited();
            if let AgentEvent::Exit { stderr_tail, .. } = &mut exit {
                *stderr_tail = tail.settled(TAIL_WAIT).await;
            }
            // Checked again: a fork can start the next CLI while this one's stderr settles.
            if gen.load(Ordering::SeqCst) == mine {
                let _ = tx.send(exit).await;
            }
        }
    });
    Ok((child, stdin, sid))
}

/// How long a reply's streamed words wait for the ones right behind them: the deltas of a partial message that arrive
/// within this go to the run as one text event, so it gets a few a second instead of one per token, and the window shows
/// each as it comes.
const TEXT_EVERY: Duration = Duration::from_millis(50);

/// The partial deltas the reader holds back to send together ([`TEXT_EVERY`]).
#[derive(Default)]
struct Held {
    text: String,
    /// What the held words were, once a mark said so before they went.
    phase: Option<TextPhase>,
    /// When the window the first held delta opened closes.
    due: Option<tokio::time::Instant>,
}

impl Held {
    /// `delta` arrived at `now`: it waits with the others until the first one's window closes. When it opens a window,
    /// when that window closes.
    fn push(&mut self, delta: String, now: tokio::time::Instant) -> Option<tokio::time::Instant> {
        let opens = self.text.is_empty().then(|| now + TEXT_EVERY);
        if opens.is_some() {
            self.due = opens;
        }
        self.text.push_str(&delta);
        opens
    }

    /// A mark of what the held words are: they go with it. False when nothing is held.
    fn declare(&mut self, phase: TextPhase) -> bool {
        if self.text.is_empty() {
            return false;
        }
        self.phase = self.phase.or(Some(phase));
        true
    }

    /// When the held text is due; none while nothing is held.
    fn due(&self) -> Option<tokio::time::Instant> {
        self.due.filter(|_| !self.text.is_empty())
    }

    /// Everything held, at once: its window closed, another event follows it, or the output ended.
    fn take(&mut self) -> Option<String> {
        self.due = None;
        (!self.text.is_empty()).then(|| std::mem::take(&mut self.text))
    }

    /// Sends everything held to the run, with what a mark said it was, if anything is; false once the run has gone.
    async fn send(&mut self, tx: &mpsc::Sender<AgentEvent>) -> bool {
        let phase = self.phase.take();
        match self.take() {
            Some(delta) => tx.send(AgentEvent::Text { delta, phase }).await.is_ok(),
            None => true,
        }
    }
}

/// What a session's stdout lines go to besides the run: the plan's limits (`rate_limit_event`) and the connectors the
/// account brings (`system/init`), without the servers Nova puts in the session's own config (`ours`).
struct Hooks {
    sink: Option<crate::LimitSink>,
    brought: Option<crate::BroughtSink>,
    ours: HashSet<String>,
}

/// One stdout line, parsed once: its limit and init reports handed on, and its events, with whether they are a partial
/// message's (whose text the reader holds to send together).
fn read_line(
    line: &str,
    pending: &Mutex<HashMap<String, Value>>,
    hooks: &Hooks,
) -> (bool, Vec<AgentEvent>) {
    let v = crate::json_from_str::<Value>(line.trim()).ok();
    if let (Some(s), Some(v)) = (&hooks.sink, &v) {
        if v["type"] == "rate_limit_event" {
            (s.0)(line);
        }
    }
    if let (Some(s), Some(v)) = (&hooks.brought, &v) {
        if let Some(servers) = servers_of(v, &hooks.ours) {
            (s.0)(servers);
        }
    }
    let partial = v.as_ref().is_some_and(|v| v["type"] == "stream_event");
    (partial, map_parsed(line, v, pending))
}

/// The MCP servers a `system/init` line says the session loaded (`mcp_servers`), name and status only
/// (#568): the connectors the account's own CLI brings, without the servers Nova puts in the session's
/// config (`ours`: `seq`, `sequence`, `seqc_*` and `spec.mcp_servers`). The real shape, captured in
/// `tests/fixtures/claude-stream-artifact.jsonl` (claude 2.1.307): `[{"name":"claude_ai_Figma","status":"connected"}]`.
/// `None` for a line that is not an init line; `Some([])` when the init names no server.
pub fn init_servers(line: &str, ours: &HashSet<String>) -> Option<Vec<BroughtServer>> {
    servers_of(&crate::json_from_str(line.trim()).ok()?, ours)
}

/// [`init_servers`] of a line already parsed.
fn servers_of(v: &Value, ours: &HashSet<String>) -> Option<Vec<BroughtServer>> {
    if v["type"] != "system" {
        return None;
    }
    match v.get("subtype").and_then(Value::as_str) {
        None | Some("init") => {}
        _ => return None,
    }
    let ours = |name: &str| ours.contains(name) || name.starts_with(cx::SERVER_PREFIX);
    Some(
        v.get("mcp_servers")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|s| {
                        let name = s["name"].as_str()?;
                        (!ours(name)).then(|| BroughtServer {
                            name: name.into(),
                            status: s["status"].as_str().unwrap_or_default().into(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default(),
    )
}

/// Map one Claude stdout line to events. Public for fixture tests.
///
/// Real `stream-json` shapes (claude 2.1.x, captured in `tests/fixtures/claude-stream-real.jsonl`):
/// one `system/init` per run, then many other `system` lines (`thinking_tokens`, `commands_changed`,
/// `task_summary`, `post_turn_summary`) that carry no chat content, one `assistant` line per content
/// block (`thinking`, `text`, `tool_use`), `user` lines carrying `tool_result`s, `rate_limit_event`,
/// and `result`. Only `init` opens a session; a `tool_use` is a running step that its `tool_result`
/// finishes; sub-agent text (`parent_tool_use_id` set) is not the answer.
///
/// A `rate_limit_event` whose own status is `rejected` says the plan's limit stopped the call (plan 0.6): the error that
/// ends that turn is then a limit, whatever words it has (`overageStatus: rejected` on an allowed event is about extra
/// usage, not this). The mark lasts until the turn ends.
pub fn map_line(line: &str, pending: &Mutex<HashMap<String, Value>>) -> Vec<AgentEvent> {
    map_parsed(line, crate::json_from_str(line.trim()).ok(), pending)
}

/// [`map_line`] of a line already parsed (`v`, none when it is not JSON).
fn map_parsed(
    line: &str,
    v: Option<Value>,
    pending: &Mutex<HashMap<String, Value>>,
) -> Vec<AgentEvent> {
    let mut out = map_event(line, v, pending);
    let rejected = pending.lock().unwrap().get(REJECTED).cloned();
    if let Some(info) = rejected {
        let error = out.iter_mut().find_map(|e| match e {
            AgentEvent::Error { message } => Some(message),
            _ => None,
        });
        if let Some(message) = error {
            if !is_limit_message(message) {
                *message = limit_words(&info, message);
            }
            pending.lock().unwrap().remove(REJECTED);
        }
    }
    if out.iter().any(|e| matches!(e, AgentEvent::Done { .. })) {
        pending.lock().unwrap().remove(REJECTED);
    }
    out
}

/// Where [`map_line`]'s pending map keeps the run's scratch folder ([`scratch_root`]) so a step that touched it can say so
/// ([`sequence_core::scratch_place`]). Set when the session starts; a map without it marks nothing.
const SCRATCH: &str = "scratch:root";

/// Tell [`map_line`] where the run's scratch folder is.
fn with_scratch(pending: &Mutex<HashMap<String, Value>>, dir: &std::path::Path) {
    pending
        .lock()
        .unwrap()
        .insert(SCRATCH.into(), json!(dir.to_string_lossy()));
}

/// The step's place for a call with this `input`: its scratch mark, when the run has a scratch folder and the call touched it.
fn place_of(
    pending: &Mutex<HashMap<String, Value>>,
    input: &Value,
) -> Option<sequence_core::StepPlace> {
    let dir = pending.lock().unwrap().get(SCRATCH)?.as_str()?.to_string();
    sequence_core::scratch_place(input, std::path::Path::new(&dir))
}

/// Where [`map_assistant`] marks a turn Claude Code refused because it is signed out.
const SIGNED_OUT: &str = "auth:signed_out";
/// Where [`map_assistant`] keeps the id of the assistant message whose text was shown last in this turn.
const SAID: &str = "text:said";
const LAST_CONTEXT: &str = "usage:context";
const LAST_MODEL: &str = "usage:model";
const USAGE_CALLS: &str = "usage:calls";
/// Where [`map_partial`] keeps the message whose text streams as partial messages: its `id`, and its text `blocks` in
/// the order they started, each with its `index`, the `text` its deltas carried, and whether its whole line has come
/// (`whole`).
const STREAMED: &str = "text:streamed";
/// Where [`mark`] keeps the message whose last words were marked, so they are marked once.
const PHASED: &str = "text:phased";

/// A mark that the words message `id` said last were `phase` (Claude declares none; a response's shape does): one text
/// event with no words, made when they are the turn's latest words and not marked yet. Words in a response that goes on
/// to call a tool are commentary, marked as the call starts; words in the response that ends the turn are the answer.
fn mark(p: &mut HashMap<String, Value>, id: &Value, phase: TextPhase) -> Vec<AgentEvent> {
    if id.is_null() || p.get(SAID) != Some(id) || p.get(PHASED) == Some(id) {
        return vec![];
    }
    p.insert(PHASED.into(), id.clone());
    vec![AgentEvent::Text {
        delta: String::new(),
        phase: Some(phase),
    }]
}

/// What the person reads when Claude Code is signed out: how to sign in, then the CLI's own words.
fn signed_out_words(said: &str) -> String {
    format!(
        "Claude Code is not signed in on this Mac. Sign in from Settings > Accounts (or run `claude auth login` in Terminal), or pick another model. Claude said: {}",
        said.trim()
    )
}

/// Where [`map_line`] keeps the turn's rejected `rate_limit_event` (its `rate_limit_info`) until the turn's error or end.
const REJECTED: &str = "limit:rejected";

/// An error the rejected `rate_limit_event` before it says is the plan's limit, in words that say so (and that
/// `is_limit_message` reads), with the window it names and the CLI's own words after.
fn limit_words(info: &Value, said: &str) -> String {
    let window = match info["rateLimitType"].as_str() {
        Some("five_hour") => "5-hour ",
        Some("seven_day") => "weekly ",
        Some("seven_day_opus") => "Opus weekly ",
        Some("seven_day_sonnet") => "Sonnet weekly ",
        _ => "",
    };
    format!("Claude {window}usage limit reached: {said}")
}

fn map_event(
    line: &str,
    v: Option<Value>,
    pending: &Mutex<HashMap<String, Value>>,
) -> Vec<AgentEvent> {
    let Some(v) = v else {
        return AgentEvent::parse_lines(line);
    };
    match v.get("type").and_then(Value::as_str) {
        Some("control_request")
            if v.pointer("/request/subtype") == Some(&json!("can_use_tool")) =>
        {
            let id = v["request_id"].as_str().unwrap_or_default().to_string();
            let tool = v
                .pointer("/request/tool_name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let input = v.pointer("/request/input").cloned().unwrap_or(Value::Null);
            let label = sequence_core::asks::label_for(tool, &input);
            pending
                .lock()
                .unwrap()
                .insert(format!("ask:{id}"), input.clone());
            vec![AgentEvent::Approval {
                id,
                label,
                tool: tool.into(),
                input,
            }]
        }
        Some("control_cancel_request") => {
            let Some(id) = v["request_id"].as_str() else {
                return vec![];
            };
            if pending
                .lock()
                .unwrap()
                .remove(&format!("ask:{id}"))
                .is_some()
            {
                vec![AgentEvent::ApprovalResolved {
                    id: id.into(),
                    decision: Decision::Deny,
                }]
            } else {
                vec![]
            }
        }
        Some("rate_limit_event") => {
            if v.pointer("/rate_limit_info/status") == Some(&json!("rejected")) {
                pending
                    .lock()
                    .unwrap()
                    .insert(REJECTED.into(), v["rate_limit_info"].clone());
            }
            vec![]
        }
        Some("control_response") => vec![],
        Some("system") => match v.get("subtype").and_then(Value::as_str) {
            None | Some("init") => AgentEvent::parse_lines(line),
            Some("status") if v["status"] == "compacting" && v["parent_tool_use_id"].is_null() => {
                vec![AgentEvent::Compaction {
                    running: true,
                    before: None,
                    after: None,
                }]
            }
            Some("compact_boundary") if v["parent_tool_use_id"].is_null() => {
                pending.lock().unwrap().remove(LAST_CONTEXT);
                let meta = &v["compact_metadata"];
                vec![AgentEvent::Compaction {
                    running: false,
                    before: meta["pre_tokens"].as_u64(),
                    after: meta["post_tokens"].as_u64(),
                }]
            }
            Some(_) => vec![],
        },
        Some("stream_event") => map_partial(&v, pending),
        Some("assistant") => map_assistant(&v, pending),
        Some("user") => map_tool_results(&v, pending),
        Some("result") => {
            // Words not marked yet when the turn ends well were its answer; only the result knows the turn ended.
            let ended = v["subtype"] == "success" && v["is_error"] != true;
            let said = pending.lock().unwrap().get(SAID).cloned();
            let marked = match said {
                Some(id) if ended => {
                    mark(&mut pending.lock().unwrap(), &id, TextPhase::FinalAnswer)
                }
                _ => vec![],
            };
            pending.lock().unwrap().remove(SAID);
            pending.lock().unwrap().remove(PHASED);
            pending.lock().unwrap().remove(STREAMED);
            let model = pending.lock().unwrap().remove(LAST_MODEL);
            let snapshot = pending.lock().unwrap().remove(LAST_CONTEXT);
            let mut reported = pending.lock().unwrap().remove(USAGE_CALLS);
            let mut out = AgentEvent::parse_lines(line);
            for e in &mut out {
                if let AgentEvent::Usage {
                    context_tokens,
                    context_window,
                    calls,
                    ..
                } = e
                {
                    if let Some(Value::Object(messages)) = reported.take() {
                        for (id, counts) in messages {
                            let counts = serde_json::from_value(counts).unwrap_or_else(|_| {
                                // Even when known counters balance, an id-only block is provisional.
                                calls.insert(String::new(), [0; 5]);
                                [0; 5]
                            });
                            calls.insert(id, counts);
                        }
                    }
                    if *context_tokens == 0 {
                        *context_tokens = snapshot.as_ref().and_then(Value::as_u64).unwrap_or(0);
                    }
                    // A helper model can have a much larger window than the conversation.
                    *context_window = v["modelUsage"]
                        .as_object()
                        .and_then(|models| {
                            let main = model
                                .as_ref()
                                .and_then(Value::as_str)
                                .and_then(|m| models.get(m))
                                .or_else(|| {
                                    (models.len() == 1)
                                        .then(|| models.values().next())
                                        .flatten()
                                })?;
                            main["contextWindow"].as_u64()
                        })
                        .unwrap_or(0);
                }
                if let AgentEvent::Error { message } = e {
                    if pending.lock().unwrap().remove(SIGNED_OUT).is_some() {
                        *message = signed_out_words(message);
                    }
                    if message.trim().is_empty() {
                        *message = v["subtype"]
                            .as_str()
                            .map(|s| s.replace('_', " "))
                            .unwrap_or_else(|| "The run failed".into());
                    }
                }
            }
            // A `result` always ends the turn, an error result too (the CLI then waits for the next prompt): Done
            // follows the error so the driver ends the turn as failed instead of waiting out its quiet deadline.
            if !out.iter().any(|e| matches!(e, AgentEvent::Done { .. })) {
                out.push(AgentEvent::Done {
                    summary: v["result"].as_str().unwrap_or_default().into(),
                });
            }
            marked.into_iter().chain(out).collect()
        }
        _ => AgentEvent::parse_lines(line),
    }
}

// A snapshot is not another billable call. The result still owns the turn totals.
fn context_snapshot(message: &Value, pending: &mut HashMap<String, Value>) -> Option<AgentEvent> {
    let model = message["model"].as_str().unwrap_or_default();
    if !model.is_empty() {
        pending.insert(LAST_MODEL.into(), json!(model));
    }
    let usage = message.get("usage")?;
    let tokens = [
        "input_tokens",
        "cache_read_input_tokens",
        "cache_creation_input_tokens",
        "output_tokens",
    ]
    .iter()
    .filter_map(|k| usage[*k].as_u64())
    .fold(0u64, u64::saturating_add);
    if tokens == 0 || pending.insert(LAST_CONTEXT.into(), json!(tokens)) == Some(json!(tokens)) {
        return None;
    }
    let window = if model.starts_with("claude-") {
        crate::models::claude_context(model, model)
    } else {
        0
    };
    Some(AgentEvent::Context {
        context_tokens: tokens,
        context_window: window,
    })
}

fn map_assistant(v: &Value, pending: &Mutex<HashMap<String, Value>>) -> Vec<AgentEvent> {
    // A synthetic line with `error` is the CLI talking, not the model: the turn's error result says it. Signed out is
    // marked so that result says how to sign in.
    if let Some(kind) = v["error"].as_str() {
        if kind == "authentication_failed" {
            pending
                .lock()
                .unwrap()
                .insert(SIGNED_OUT.into(), json!(true));
        }
        return vec![];
    }
    let sub_agent = !v["parent_tool_use_id"].is_null();
    // Claude emits one assistant line per block. The last usage of each message replaces its earlier counts.
    if let (false, Some(id)) = (
        sub_agent,
        v.pointer("/message/id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty()),
    ) {
        let mut pending = pending.lock().unwrap();
        let messages = pending
            .entry(USAGE_CALLS.into())
            .or_insert_with(|| json!({}));
        let counts = &mut messages[id];
        if let Some(usage) = v.pointer("/message/usage").filter(|u| u.is_object()) {
            let n = |k: &str| usage[k].as_u64().unwrap_or(0);
            let reasoning = usage
                .pointer("/output_tokens_details/thinking_tokens")
                .and_then(Value::as_u64)
                .unwrap_or_else(|| n("thinking_tokens"));
            *counts = json!([
                n("input_tokens"),
                n("output_tokens"),
                n("cache_creation_input_tokens"),
                n("cache_read_input_tokens"),
                reasoning
            ]);
        }
    }
    let mut out = vec![];
    if !sub_agent {
        out.extend(context_snapshot(
            &v["message"],
            &mut pending.lock().unwrap(),
        ));
    }
    for c in v
        .pointer("/message/content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        match c["type"].as_str() {
            Some("text") if !sub_agent => {
                let id = v.pointer("/message/id").cloned().unwrap_or(Value::Null);
                let t = unstreamed(pending, &id, c["text"].as_str().unwrap_or_default());
                if !t.trim().is_empty() {
                    // Another message than the one shown before it in the turn (the words after a tool call): a
                    // paragraph of its own, never glued to the last one's full stop (as `codex::Streamed` does).
                    let said = pending.lock().unwrap().insert(SAID.into(), id.clone());
                    pending.lock().unwrap().remove(PHASED);
                    let delta = match said {
                        Some(last) if last != id => format!("\n\n{t}"),
                        _ => t.into(),
                    };
                    out.push(AgentEvent::Text { delta, phase: None });
                }
            }
            Some("thinking") if !sub_agent => {
                let t = c["thinking"].as_str().unwrap_or_default();
                if !t.trim().is_empty() {
                    out.push(AgentEvent::Thinking { text: t.into() });
                }
            }
            Some("tool_use") => {
                if !sub_agent {
                    let id = v.pointer("/message/id").cloned().unwrap_or(Value::Null);
                    out.extend(mark(
                        &mut pending.lock().unwrap(),
                        &id,
                        TextPhase::Commentary,
                    ));
                }
                let name = c["name"].as_str().unwrap_or_default();
                let input = c.get("input").cloned().unwrap_or(Value::Null);
                let (kind, label, target) = tool_step(name, &input);
                let place = place_of(pending, &input);
                if let Some(id) = c["id"].as_str() {
                    pending.lock().unwrap().insert(
                        format!("tool:{id}"),
                        json!({"name": name, "kind": kind, "label": label, "target": target, "input": input, "at": timestamp_ms(v), "place": place}),
                    );
                }
                // An edit knows what it changes from its input: counts and the patch the workbench shows.
                let edit = (kind == StepKind::Edit)
                    .then(|| edit_patch(name, &input))
                    .flatten();
                if name == "TodoWrite" && !sub_agent {
                    out.push(AgentEvent::Plan {
                        items: plan_items(&input),
                    });
                }
                out.push(AgentEvent::Step {
                    place,
                    kind,
                    label,
                    target: target.clone(),
                    status: StepStatus::Running,
                    id: c["id"].as_str().map(String::from),
                    detail: None,
                    added: edit.as_ref().map(|e| e.1),
                    removed: edit.as_ref().map(|e| e.2),
                    patch: edit.map(|e| e.0),
                    exit_code: None,
                    output_hash: None,
                    duration_ms: None,
                    output: None,
                    output_bytes: None,
                    tool: sequence_core::StepTool::of_wire(name),
                    result: None,
                });
                if kind == StepKind::Edit {
                    let path = input["file_path"].as_str().unwrap_or(&target);
                    let full = input.get("content").and_then(Value::as_str);
                    out.push(sequence_core::artifacts::artifact_event(
                        path,
                        full.unwrap_or_default(),
                    ));
                }
            }
            _ => {}
        }
    }
    if !sub_agent {
        out.extend(fold_tasks(v, pending));
    }
    out
}

/// A `stream_event` line (`--include-partial-messages`): a message's start marks it as streaming, and its text blocks'
/// deltas are the reply as it is said. Thinking, tool calls and a sub agent's words come whole on the `assistant` line.
fn map_partial(v: &Value, pending: &Mutex<HashMap<String, Value>>) -> Vec<AgentEvent> {
    if !v["parent_tool_use_id"].is_null() {
        return vec![];
    }
    let ev = &v["event"];
    let mut p = pending.lock().unwrap();
    let text = |at: &str| ev.pointer(at).and_then(Value::as_str).unwrap_or_default();
    match ev["type"].as_str() {
        Some("message_start") => {
            let id = ev.pointer("/message/id").cloned().unwrap_or(Value::Null);
            p.insert(STREAMED.into(), json!({"id": id, "blocks": [], "model": ev["message"]["model"], "usage": ev["message"]["usage"]}));
            context_snapshot(&ev["message"], &mut p)
                .into_iter()
                .collect()
        }
        Some("content_block_start")
            if ev.pointer("/content_block/type") == Some(&json!("text")) =>
        {
            said_in_block(&mut p, &ev["index"], text("/content_block/text"))
        }
        Some("content_block_delta") if ev.pointer("/delta/type") == Some(&json!("text_delta")) => {
            said_in_block(&mut p, &ev["index"], text("/delta/text"))
        }
        // The response goes on to a tool: its words so far were narration, known as the call starts.
        Some("content_block_start")
            if ev.pointer("/content_block/type") == Some(&json!("tool_use")) =>
        {
            let id = p.get(STREAMED).map_or(Value::Null, |s| s["id"].clone());
            mark(&mut p, &id, TextPhase::Commentary)
        }
        // A response that ends its turn is not the answer until the turn's result says so: a Stop hook or the CLI can
        // still go on to more work.
        Some("message_delta") => {
            let mut out = vec![];
            if ev.pointer("/delta/stop_reason") == Some(&json!("tool_use")) {
                let id = p.get(STREAMED).map_or(Value::Null, |s| s["id"].clone());
                out.extend(mark(&mut p, &id, TextPhase::Commentary));
            }
            // The delta reports cumulative output. Keep the prompt from this message's start.
            if let (Some(start), Some(output)) =
                (p.get(STREAMED), ev["usage"]["output_tokens"].as_u64())
            {
                if start["usage"].is_object() {
                    let mut message = json!({"model":start["model"], "usage":start["usage"]});
                    message["usage"]["output_tokens"] = json!(output);
                    out.extend(context_snapshot(&message, &mut p));
                }
            }
            out
        }
        _ => vec![],
    }
}

/// Text `t` streamed into block `index` of the streaming message, and what of it shows: nothing until the block says
/// something (a block of spaces alone shows nothing, as a whole one), then the block's text so far, then each delta. A
/// message other than the one said last starts a paragraph of its own.
fn said_in_block(p: &mut HashMap<String, Value>, index: &Value, t: &str) -> Vec<AgentEvent> {
    let Some(streamed) = p.get_mut(STREAMED) else {
        return vec![];
    };
    let id = streamed["id"].clone();
    let Some(blocks) = streamed["blocks"].as_array_mut() else {
        return vec![];
    };
    let block = match blocks.iter().position(|b| b["index"] == *index) {
        Some(at) => &mut blocks[at],
        None => {
            blocks.push(json!({"index": index, "text": "", "whole": false}));
            blocks.last_mut().expect("just pushed")
        }
    };
    // Its whole line has said the block already.
    if block["whole"] == true {
        return vec![];
    }
    let Value::String(text) = &mut block["text"] else {
        return vec![];
    };
    if t.is_empty() {
        return vec![];
    }
    let quiet = text.trim().is_empty();
    text.push_str(t);
    if text.trim().is_empty() {
        return vec![];
    }
    let delta = if quiet { text.clone() } else { t.to_string() };
    let delta = match p.insert(SAID.into(), id.clone()) {
        Some(last) if last != id => format!("\n\n{delta}"),
        _ => delta,
    };
    p.remove(PHASED);
    vec![AgentEvent::Text { delta, phase: None }]
}

/// What of whole text block `t` of message `id` its partial deltas did not show. Blocks come whole in the order they
/// started, so it is the first streamed block whose whole line has not come; of it, what follows the start the two
/// share, which is nothing when the deltas carried it all (the usual case) and never the block again. All of `t` for a
/// message that did not stream.
fn unstreamed<'a>(pending: &Mutex<HashMap<String, Value>>, id: &Value, t: &'a str) -> &'a str {
    let mut p = pending.lock().unwrap();
    let Some(block) = p
        .get_mut(STREAMED)
        .filter(|s| s["id"] == *id)
        .and_then(|s| s["blocks"].as_array_mut())
        .and_then(|blocks| blocks.iter_mut().find(|b| b["whole"] != true))
    else {
        return t;
    };
    block["whole"] = true.into();
    &t[shared_start(block["text"].as_str().unwrap_or_default(), t)..]
}

/// How many bytes `a` and `b` start with in common, on a character boundary.
fn shared_start(a: &str, b: &str) -> usize {
    a.chars()
        .zip(b.chars())
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x.len_utf8())
        .sum()
}

/// A `user` line that carries `tool_result`s finishes the steps their `tool_use`s started.
fn map_tool_results(v: &Value, pending: &Mutex<HashMap<String, Value>>) -> Vec<AgentEvent> {
    let mut out = vec![];
    for c in v
        .pointer("/message/content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if c["type"] != "tool_result" {
            continue;
        }
        let Some(id) = c["tool_use_id"].as_str() else {
            continue;
        };
        let Some(t) = pending.lock().unwrap().remove(&format!("tool:{id}")) else {
            continue;
        };
        let failed = c["is_error"] == true;
        if t["name"] == "TaskCreate" {
            out.extend(settle_task_id(pending, id, failed, &result_text(c)));
        }
        // A failed call says why in its first line ("Exit code 1", "File does not exist."); the card shows that line.
        let text = result_text(c);
        let why = failed.then(|| first_error_line(&text));
        let name = t["name"].as_str().unwrap_or_default();
        let edit = edit_patch(name, &t["input"]);
        // The proof record (docs/TRACE.md): the output's hash and a capped copy for this machine, the exit code where the
        // stream says it, and the time between the call's line and its result's line by Claude Code's own clock.
        let duration = match (t["at"].as_i64(), timestamp_ms(v)) {
            (Some(a), Some(b)) if b >= a => Some((b - a) as u64),
            _ => None,
        };
        out.push(AgentEvent::Step {
            place: serde_json::from_value(t["place"].clone()).ok(),
            kind: serde_json::from_value(t["kind"].clone()).unwrap_or(StepKind::Tool),
            label: t["label"].as_str().unwrap_or_default().into(),
            target: t["target"].as_str().unwrap_or_default().into(),
            status: if failed {
                StepStatus::Failed
            } else {
                StepStatus::Done
            },
            id: Some(id.to_string()),
            detail: why,
            added: if failed {
                None
            } else {
                edit.as_ref().map(|e| e.1)
            },
            removed: if failed {
                None
            } else {
                edit.as_ref().map(|e| e.2)
            },
            patch: if failed { None } else { edit.map(|e| e.0) },
            exit_code: command_exit_code(name, failed, &text, &v["tool_use_result"]),
            output_hash: Some(sequence_core::proof::sha256_hex(text.as_bytes())),
            duration_ms: duration,
            // Only a command's output is kept (a read's is the file itself, which the trace does not need).
            output: matches!(name, "Bash" | "PowerShell")
                .then(|| sequence_core::proof::keep_output(&text)),
            output_bytes: matches!(name, "Bash" | "PowerShell").then_some(text.len() as u64),
            tool: sequence_core::StepTool::of_wire(name),
            result: came_of(&t, failed, &text, &v["tool_use_result"]),
        });
    }
    out
}

/// What came of a call in a few words: a command by its output, a `Read` by its lines. `None` for the other tools, and
/// for a command that went on in the background: that text is Claude Code's, not the command's.
fn came_of(call: &Value, failed: bool, text: &str, result: &Value) -> Option<String> {
    match call["name"].as_str()? {
        "Bash" | "PowerShell" if result["backgroundTaskId"].is_null() => {
            // Claude Code puts the exit code in a line of its own before the output.
            let own = text
                .split_once('\n')
                .filter(|(first, _)| failed && first.starts_with("Exit code "));
            let command = call["input"]["command"].as_str().unwrap_or_default();
            Some(sequence_core::proof::Outcome::of(own.map_or(text, |o| o.1)).words(command))
        }
        "Read" if !failed => lines_read(text, result),
        _ => None,
    }
}

/// How many lines a `Read` gave: Claude Code's own count, else the lines it numbered. `None` for a file that is not
/// text (a picture, a PDF).
fn lines_read(text: &str, result: &Value) -> Option<String> {
    let numbered = |line: &&str| {
        let rest = line
            .trim_start()
            .trim_start_matches(|c: char| c.is_ascii_digit());
        rest.len() < line.trim_start().len() && rest.starts_with(['\t', '\u{2192}'])
    };
    let own = result["file"]["numLines"].as_u64();
    let lines = own.or_else(|| Some(text.lines().filter(numbered).count() as u64));
    lines.filter(|n| *n > 0).map(|n| match n {
        1 => "1 line".into(),
        n => format!("{n} lines"),
    })
}

/// A command's exit code as Claude Code reports it, `None` whenever it does not say. Only `Bash` and `PowerShell` run
/// commands. A non-zero exit is an error result whose text starts "Exit code N". A zero exit has no number of its own: it is
/// a result that is not an error, ran in the foreground (`tool_use_result` has `stdout`, no `backgroundTaskId`), was not
/// interrupted, and was not reinterpreted (`returnCodeInterpretation`, which Claude Code adds when it reads a non-zero exit
/// such as grep's "no matches" as a success). Anything else stays absent.
fn command_exit_code(tool: &str, failed: bool, text: &str, result: &Value) -> Option<i32> {
    if tool != "Bash" && tool != "PowerShell" {
        return None;
    }
    if failed {
        let first = text
            .lines()
            .map(|l| {
                l.trim()
                    .trim_start_matches("<tool_use_error>")
                    .trim_end_matches("</tool_use_error>")
                    .trim()
            })
            .find(|l| !l.is_empty())?;
        return first.strip_prefix("Exit code ")?.trim().parse().ok();
    }
    let foreground = result.get("stdout").is_some_and(Value::is_string)
        && result.get("backgroundTaskId").is_none_or(Value::is_null)
        && result
            .get("returnCodeInterpretation")
            .is_none_or(Value::is_null)
        && result.get("interrupted").and_then(Value::as_bool) == Some(false);
    foreground.then_some(0)
}

/// The `timestamp` of a stream-json line (`2026-10-22T14:14:13.240Z`) in Unix milliseconds. Only UTC (`Z`) is read; any
/// other form is `None`, never a guess.
fn timestamp_ms(v: &Value) -> Option<i64> {
    let s = v.get("timestamp")?.as_str()?.strip_suffix('Z')?;
    let (date, time) = s.split_once('T')?;
    let mut d = date.split('-').map(|x| x.parse::<i64>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    let (hms, frac) = time.split_once('.').unwrap_or((time, "0"));
    let mut t = hms.split(':').map(|x| x.parse::<i64>().ok());
    let (h, mi, sec) = (t.next()??, t.next()??, t.next()??);
    if !(1..=12).contains(&m)
        || !(1..=31).contains(&day)
        || h > 23
        || mi > 59
        || sec > 60
        || !frac.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let ms: i64 = format!("{:0<3}", &frac[..frac.len().min(3)]).parse().ok()?;
    // Days from the civil date (Howard Hinnant's algorithm).
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * m + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(((days * 24 + h) * 60 + mi) * 60_000 + sec * 1000 + ms)
}

fn short(s: &str, max: usize) -> String {
    let first = s.lines().next().unwrap_or_default().trim();
    if first.chars().count() <= max {
        first.to_string()
    } else {
        format!("{}...", first.chars().take(max).collect::<String>())
    }
}

/// Kind, verb and target for a Claude tool call. The verb reads as a sentence start ("Ran", "Read");
/// the target is what it acted on, and is empty when the tool has none (never a placeholder).
pub fn tool_step(name: &str, input: &Value) -> (StepKind, String, String) {
    let g = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or_default();
    let step = |kind, label: &str, target: &str| (kind, label.to_string(), target.to_string());
    match name {
        "Read" => step(StepKind::Read, "Read", g("file_path")),
        "NotebookRead" => step(StepKind::Read, "Read", g("notebook_path")),
        "Grep" | "Glob" => step(StepKind::Search, "Searched", g("pattern")),
        "Bash" | "PowerShell" => (
            StepKind::Term,
            "Ran".into(),
            short(
                if g("command").is_empty() {
                    g("description")
                } else {
                    g("command")
                },
                120,
            ),
        ),
        "Edit" | "MultiEdit" => step(StepKind::Edit, "Edited", g("file_path")),
        "NotebookEdit" => step(StepKind::Edit, "Edited", g("notebook_path")),
        "Write" => step(StepKind::Edit, "Wrote", g("file_path")),
        "WebFetch" => step(StepKind::Web, "Fetched", g("url")),
        "WebSearch" => step(StepKind::Web, "Searched the web for", g("query")),
        "Task" | "Agent" => (
            StepKind::Tool,
            "Delegated".into(),
            short(
                if g("description").is_empty() {
                    g("subagent_type")
                } else {
                    g("description")
                },
                80,
            ),
        ),
        // The CLI's Skill tool took `{"command": name}` before `{"skill": name}`: either names the skill (slice 6).
        "Skill" => step(
            StepKind::Tool,
            "Used skill",
            if g("skill").is_empty() {
                g("command")
            } else {
                g("skill")
            },
        ),
        // The raw `select:mcp__seq__delegate,...` would run off the line. How many reads; the names wait.
        "ToolSearch" => match g("query").strip_prefix("select:") {
            Some(list) => {
                let names: Vec<&str> = list
                    .split(',')
                    .map(|n| n.trim().rsplit("__").next().unwrap_or(n))
                    .filter(|n| !n.is_empty())
                    .collect();
                let n = names.len();
                (
                    StepKind::Tool,
                    format!("Loaded {n} tool{}", if n == 1 { "" } else { "s" }),
                    names.join(", "),
                )
            }
            None => step(StepKind::Tool, "Searched for tools", g("query")),
        },
        "TodoWrite" => {
            let n = input["todos"].as_array().map_or(0, Vec::len);
            (
                StepKind::Tool,
                "Updated the task list".into(),
                if n > 0 {
                    format!("{n} tasks")
                } else {
                    String::new()
                },
            )
        }
        "TaskCreate" => step(
            StepKind::Tool,
            "Added a task",
            if g("subject").is_empty() {
                g("description")
            } else {
                g("subject")
            },
        ),
        "TaskUpdate" => step(StepKind::Tool, "Updated a task", g("status")),
        "TaskList" => step(StepKind::Tool, "Checked the task list", ""),
        "TaskGet" => step(StepKind::Tool, "Read a task", ""),
        "TaskStop" => step(StepKind::Tool, "Stopped a task", ""),
        "TaskOutput" => step(StepKind::Tool, "Read task output", ""),
        "ExitPlanMode" => step(StepKind::Tool, "Proposed a plan", ""),
        "EnterPlanMode" => step(StepKind::Tool, "Entered plan mode", ""),
        "Artifact" => artifact_step(input),
        "ArtifactComments" => match g("action") {
            "reply" | "create" | "post" => {
                step(StepKind::Tool, "Replied to an artifact comment", "")
            }
            "watch" | "subscribe" => step(StepKind::Tool, "Watched artifact comments", ""),
            _ => step(StepKind::Tool, "Checked artifact comments", ""),
        },
        "ArtifactData" => match g("action") {
            "get" | "list" | "query" | "" => {
                step(StepKind::Tool, "Read artifact data", g("collection"))
            }
            _ => step(StepKind::Tool, "Updated artifact data", g("collection")),
        },
        "AskUserQuestion" => (
            StepKind::Tool,
            "Asked".into(),
            short(
                input
                    .pointer("/questions/0/question")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
                80,
            ),
        ),
        "SendMessage" => step(StepKind::Tool, "Sent a message", g("to")),
        "EnterWorktree" => step(StepKind::Tool, "Entered a worktree", g("name")),
        "ExitWorktree" => step(StepKind::Tool, "Left the worktree", ""),
        "Monitor" => (
            StepKind::Term,
            "Watched".into(),
            short(g("description"), 80),
        ),
        "BashOutput" => step(StepKind::Term, "Read command output", ""),
        "KillShell" | "KillBash" => step(StepKind::Term, "Stopped a command", ""),
        "SlashCommand" => step(StepKind::Tool, "Ran command", g("command")),
        "LS" => step(StepKind::Read, "Listed", g("path")),
        "ListSkills" => step(StepKind::Tool, "Looked up skills", ""),
        "SearchSkills" => step(StepKind::Tool, "Searched skills", g("query")),
        "ListPlugins" => step(StepKind::Tool, "Listed plugins", ""),
        "SearchPlugins" => (
            StepKind::Tool,
            "Searched plugins".into(),
            input["keywords"]
                .as_array()
                .map(|k| {
                    k.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default(),
        ),
        "ReadMcpResourceTool" => step(StepKind::Read, "Read an MCP resource", g("uri")),
        "ListMcpResourcesTool" => step(StepKind::Tool, "Listed MCP resources", g("server")),
        n if n.starts_with("mcp__") => mcp_step(n, input),
        // A tool this list does not know yet still reads as a sentence; the name is all there is to say.
        other => (StepKind::Tool, format!("Used {other}"), String::new()),
    }
}

/// The Artifact tool (publish, read, list, delete, open, pin): what it did, and the page's title.
fn artifact_step(input: &Value) -> (StepKind, String, String) {
    let g = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or_default();
    // The title the agent gave, else the file's name without folder or extension ("pricing-page").
    let title = || {
        if !g("title").is_empty() {
            return short(g("title"), 80);
        }
        let file = g("file_path")
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or_default();
        file.rsplit_once('.')
            .map_or(file, |(stem, _)| stem)
            .to_string()
    };
    let (label, target) = match g("action") {
        "" | "publish" if input["asset"] == true => ("Uploaded to an artifact", String::new()),
        "" | "publish" if !g("type_url").is_empty() => ("Started an artifact", title()),
        "" | "publish" if !g("url").is_empty() => ("Updated artifact", title()),
        "" | "publish" => ("Published artifact", title()),
        "read" => ("Read artifact", String::new()),
        "list" => ("Listed artifacts", String::new()),
        "delete" => ("Deleted artifact", String::new()),
        "open" => ("Opened artifact", String::new()),
        "pin" => ("Pinned artifact", String::new()),
        "unpin" => ("Unpinned artifact", String::new()),
        "quickstart" => ("Looked up artifact types", String::new()),
        _ => ("Used an artifact", String::new()),
    };
    (StepKind::Tool, label.into(), target)
}

/// The name a person knows an agent by, for "Delegated to Codex"; `None` when no agent was named.
fn agent_name(id: &str) -> Option<String> {
    let known = [
        ("claude", "Claude Code"),
        ("codex", "Codex"),
        ("gemini", "Gemini CLI"),
        ("grok", "Grok Build"),
        ("cursor", "Cursor"),
        ("opencode", "OpenCode"),
    ];
    let id = id.trim();
    if id.is_empty() {
        return None;
    }
    Some(
        known
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(id))
            .map_or_else(|| id.to_string(), |(_, n)| n.to_string()),
    )
}

/// `mcp__<server>__<tool>` as a sentence: "Got design context in Figma", "Created issue in Linear" plus what it acted on.
/// The harness server (`seq`) names its calls by what they are for ("Recalled", "Started a thread").
fn mcp_step(name: &str, input: &Value) -> (StepKind, String, String) {
    let g = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or_default();
    let mut parts = name.splitn(3, "__").skip(1);
    let (server, tool) = (
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
    );
    let step = |label: &str, target: &str| (StepKind::Tool, label.to_string(), target.to_string());
    if server == "seq" || server == "sequence" {
        let first = |k: &str| short(g(k), 80);
        return match tool {
            "memory_read" => step(
                "Recalled",
                if g("query").is_empty() {
                    g("key")
                } else {
                    g("query")
                },
            ),
            "memory_write" => step("Remembered", g("key")),
            // Polish 1.5: one `memory` tool with an action, read like the two it replaced.
            "memory" => match g("action") {
                "write" => step("Remembered", g("key")),
                _ => step(
                    "Recalled",
                    if g("query").is_empty() {
                        g("key")
                    } else {
                        g("query")
                    },
                ),
            },
            // And one `thread` tool for the lead's earlier sub-agent threads.
            "thread" => {
                let id = input
                    .get("thread_id")
                    .map(|v| v.to_string())
                    .unwrap_or_default();
                match g("action") {
                    "list" => step("Listed threads", ""),
                    "read" => step("Read a thread", &id),
                    "message" => step("Messaged a thread", &first("prompt")),
                    "archive" => step("Archived a thread", &id),
                    "rename" => step("Renamed a thread", &first("title")),
                    "settle" => step("Settled a thread", &id),
                    _ => step("Used a thread", &id),
                }
            }
            "teammate_memory" => {
                let (label, target) = sequence_core::event::teammate_memory_phrase(input);
                step(&label, &target)
            }
            "team" => {
                let (label, target) = sequence_core::event::team_phrase(input);
                step(&label, &target)
            }
            "memory_search" => step("Searched memory", g("query")),
            "memory_forget" => step("Forgot", g("key")),
            // "Delegated to Codex" plus the task, which the chat draws as a card that opens the side thread.
            "delegate" => step(
                &match agent_name(g("agent")) {
                    Some(a) => format!("Delegated to {a}"),
                    None => "Started a thread".into(),
                },
                &if g("title").is_empty() {
                    first("prompt")
                } else {
                    first("title")
                },
            ),
            "await" => step("Waited for a thread", ""),
            // The harness browser: what the step does, and the address or words it acts on.
            "browser" => match g("action") {
                "open" => step("Opened", &first("url")),
                "search" => step("Searched the web for", &first("query")),
                "read" => step("Read the page", ""),
                "snapshot" => step("Looked at the page", ""),
                a => step("Used the browser", a),
            },
            "approve" => step("Asked to approve", ""),
            // The harness tools every agent gets: the same phrases as Codex and ACP calls (`event::mcp_call_phrase`).
            "artifact" | "show" => {
                let (label, target) = sequence_core::event::mcp_call_phrase(server, tool, input);
                (StepKind::Tool, label, short(&target, 80))
            }
            // Computer use draws with its own icon: "Clicked in Notepad".
            "computer" => {
                let (label, target) = sequence_core::event::computer_phrase(input);
                (StepKind::Computer, label, short(&target, 80))
            }
            // The other harness tools read as Codex and ACP calls do ("Read the thread"); a tool with no phrase reads
            // as its words.
            _ => match sequence_core::event::mcp_call_phrase(server, tool, input) {
                (label, _) if label.starts_with("Used ") => {
                    step(&format!("Used {}", name_words(tool).join(" ")), "")
                }
                (label, target) => (StepKind::Tool, label, short(&target, 80)),
            },
        };
    }
    let label = sequence_core::event::mcp_tool_label(server, tool);
    // What it acted on, when the input names it plainly.
    let target = [
        "title",
        "name",
        "query",
        "subject",
        "path",
        "file_path",
        "url",
        "uri",
        "key",
        "channel",
    ]
    .iter()
    .map(|k| g(k))
    .find(|v| !v.trim().is_empty())
    .map(|v| short(v, 80))
    .unwrap_or_default();
    (StepKind::Tool, label, target)
}

/// Claude Code 2.1 keeps its to-do list with `TaskCreate` and `TaskUpdate` calls (one task per call) instead of one
/// `TodoWrite` with the whole list. Fold those calls into the whole-list `Plan` event the UI reads. A task's id is
/// the one Claude Code reports in the `tool_result` of its `TaskCreate` ("Task #4 created successfully"): ids count up
/// from a high-water mark and are not reused after a delete, so they cannot be derived from the list. Until that result
/// arrives a new task carries a provisional id (the next one after the largest) and the id of its call, and
/// [`settle_task_id`] replaces it. A later `TaskUpdate { taskId }` finds its task by that id. The list lives in `state`
/// under a key no request id can have. An update for a task this session never created (a resumed session) is ignored
/// rather than guessed at.
const PLAN_KEY: &str = "\0plan";

/// `Task #N` from a `TaskCreate` result.
fn created_task_id(text: &str) -> Option<u64> {
    let rest = &text[text.find("Task #")? + "Task #".len()..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// The text of a `tool_result` block (a string, or blocks with `text`).
fn result_text(c: &Value) -> String {
    match &c["content"] {
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// The result of a `TaskCreate` call arrived: give its task the real id, or drop the task when the call failed.
/// Returns the new plan when the list changed visibly.
fn settle_task_id(
    state: &Mutex<HashMap<String, Value>>,
    call: &str,
    failed: bool,
    result: &str,
) -> Option<AgentEvent> {
    let mut st = state.lock().unwrap();
    let mut list: Vec<Value> = st.get(PLAN_KEY)?.as_array()?.clone();
    let at = list.iter().position(|x| x["call"].as_str() == Some(call))?;
    let mut shown = false;
    if failed {
        list.remove(at);
        shown = true;
    } else {
        if let Some(id) = created_task_id(result) {
            list[at]["id"] = json!(id);
        }
        if let Some(o) = list[at].as_object_mut() {
            o.remove("call");
        }
    }
    let items = plan_of(&list);
    st.insert(PLAN_KEY.to_string(), Value::Array(list));
    shown.then_some(AgentEvent::Plan { items })
}

fn plan_of(list: &[Value]) -> Vec<PlanItem> {
    list.iter()
        .map(|x| PlanItem {
            text: x["text"].as_str().unwrap_or_default().to_string(),
            status: match x["status"].as_str() {
                Some("active") => PlanStatus::Active,
                Some("done") => PlanStatus::Done,
                _ => PlanStatus::Pending,
            },
        })
        .collect()
}

fn fold_tasks(v: &Value, state: &Mutex<HashMap<String, Value>>) -> Option<AgentEvent> {
    const KEY: &str = PLAN_KEY;
    let blocks = v.pointer("/message/content")?.as_array()?;
    let mut changed = false;
    let mut st = state.lock().unwrap();
    let mut list: Vec<Value> = st
        .get(KEY)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for b in blocks {
        if b.get("type").and_then(Value::as_str) != Some("tool_use") {
            continue;
        }
        let input = b.get("input").unwrap_or(&Value::Null);
        let text = |k: &str| input.get(k).and_then(Value::as_str).map(str::trim);
        match b.get("name").and_then(Value::as_str) {
            Some("TaskCreate") => {
                let Some(t) = text("subject")
                    .filter(|t| !t.is_empty())
                    .or(text("description"))
                else {
                    continue;
                };
                let id = list
                    .iter()
                    .filter_map(|x| x["id"].as_u64())
                    .max()
                    .unwrap_or(0)
                    + 1;
                list.push(json!({"id": id, "text": t, "status": "pending", "call": b["id"]}));
                changed = true;
            }
            Some("TaskUpdate") => {
                let id = input.get("taskId").and_then(|x| {
                    x.as_u64().or_else(|| {
                        x.as_str()
                            .and_then(|s| s.trim_start_matches('#').parse().ok())
                    })
                });
                let Some(i) =
                    id.and_then(|id| list.iter().position(|x| x["id"].as_u64() == Some(id)))
                else {
                    continue;
                };
                match text("status") {
                    Some("deleted") => {
                        list.remove(i);
                    }
                    Some(s) => {
                        list[i]["status"] = json!(match s {
                            "in_progress" | "active" => "active",
                            "completed" | "done" => "done",
                            _ => "pending",
                        });
                    }
                    None => {}
                }
                if let Some(t) = text("subject").filter(|t| !t.is_empty()) {
                    if let Some(x) = list.get_mut(i) {
                        x["text"] = json!(t);
                    }
                }
                changed = true;
            }
            _ => {}
        }
    }
    if !changed {
        return None;
    }
    let items = plan_of(&list);
    st.insert(KEY.to_string(), Value::Array(list));
    Some(AgentEvent::Plan { items })
}

#[async_trait]
impl Session for ClaudeSession {
    fn id(&self) -> Option<String> {
        self.sid.borrow().clone()
    }
    fn events(&mut self) -> &mut mpsc::Receiver<AgentEvent> {
        &mut self.rx
    }
    async fn prompt(&mut self, text: &str) -> Result<()> {
        self.user(text).await
    }
    async fn steer(&mut self, text: &str) -> Result<()> {
        // Claude reads queued user lines between tool calls, which is its form of steering.
        self.user(text).await
    }
    async fn interrupt(&mut self) -> Result<()> {
        self.seq += 1;
        let id = format!("seq-int-{}", self.seq);
        self.write(
            json!({"type":"control_request","request_id":id,"request":{"subtype":"interrupt"}}),
        )
        .await
    }
    async fn respond(&mut self, approval_id: &str, decision: Decision) -> Result<()> {
        self.respond_with(approval_id, decision, None).await
    }
    async fn respond_with(
        &mut self,
        approval_id: &str,
        decision: Decision,
        message: Option<&str>,
    ) -> Result<()> {
        let input = self
            .pending
            .lock()
            .unwrap()
            .remove(&format!("ask:{approval_id}"))
            .ok_or_else(|| Error::UnknownRequest(approval_id.into()))?;
        // A vendor ask's Allow carries its input back with the person's answers: the same questions, nothing else.
        let input = match message.and_then(|m| serde_json::from_str::<serde_json::Value>(m).ok()) {
            Some(v) if v["answers"].is_object() && v["questions"] == input["questions"] => v,
            _ => input,
        };
        let response = if decision.allowed() {
            json!({"behavior":"allow","updatedInput":input})
        } else {
            json!({"behavior":"deny","message":message.unwrap_or("Rejected by the user")})
        };
        // Announced before the answer is written: the CLI continues the moment it has it, and its next events
        // (the turn's end included) must not overtake the resolution in the queue.
        let _ = self
            .tx
            .send(AgentEvent::ApprovalResolved {
                id: approval_id.into(),
                decision,
            })
            .await;
        self.write(json!({"type":"control_response","response":{"subtype":"success","request_id":approval_id,"response":response}}))
            .await
    }
    async fn fork(&mut self) -> Result<String> {
        // The CLI emits system/init only after the first stdin line, so before a turn there is
        // nothing to fork. Fail now rather than wait out the id timeout.
        let old = self.id().ok_or_else(|| {
            Error::Protocol(
                "cannot fork before the first prompt: claude reports its session id only after the first turn"
                    .into(),
            )
        })?;
        let mine = self.gen.fetch_add(1, Ordering::SeqCst) + 1;
        let _ = self.child.lock().await.start_kill();
        let (child, stdin, mut sid) = launch(
            &self.spec,
            self.friend.as_ref(),
            Some(&old),
            true,
            &self.tx,
            &self.pending,
            (&self.gen, mine),
        )?;
        proc::watch_dead(&self.spec, &child);
        self.child = child;
        self.stdin = stdin;
        // The forked child stays silent until it reads a line; this control request is that line,
        // so the fork's init (and id) arrives without spending a user turn.
        self.seq += 1;
        let req = format!("seq-init-{}", self.seq);
        self.write(
            json!({"type":"control_request","request_id":req,"request":{"subtype":"initialize"}}),
        )
        .await?;
        let new = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Some(s) = sid.borrow_and_update().clone() {
                    return Ok::<String, Error>(s);
                }
                sid.changed().await.map_err(|_| Error::Closed)?;
            }
        })
        .await
        .map_err(|_| Error::Timeout("forked session id"))??;
        self.sid = sid;
        Ok(new)
    }
    async fn close(&mut self) {
        let mut child = self.child.lock().await;
        let _ = child.start_kill();
        let _ = child.wait().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sequence_core::{StepKind, StepStatus};

    fn map_all(text: &str) -> Vec<AgentEvent> {
        let pending = Mutex::new(HashMap::new());
        text.lines().flat_map(|l| map_line(l, &pending)).collect()
    }

    /// A step says which MCP server and tool it went through because the call names them, never by its words: the
    /// connector's scrape carries its identity on its start and its end; the agent's own WebSearch and WebFetch, whose
    /// words can read the same, carry none.
    #[test]
    fn a_step_carries_the_mcp_tool_it_went_through() {
        let pending = Mutex::new(HashMap::new());
        let steps = |id: &str, name: &str, input: Value| {
            let use_ = json!({"type": "assistant", "message": {"content": [
                {"type": "tool_use", "id": id, "name": name, "input": input}]}});
            let result = json!({"type": "user", "message": {"content": [
                {"type": "tool_result", "tool_use_id": id, "content": "ok"}]}});
            [use_, result]
                .iter()
                .flat_map(|l| map_line(&l.to_string(), &pending))
                .filter_map(|e| match e {
                    AgentEvent::Step { label, tool, .. } => Some((label, tool)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let web = Some(sequence_core::StepTool {
            server: "seqc_web_search".into(),
            tool: "firecrawl_scrape".into(),
        });
        let got = steps(
            "t1",
            "mcp__seqc_web_search__firecrawl_scrape",
            json!({"url": "https://example.com"}),
        );
        assert_eq!(got.len(), 2, "{got:?}");
        assert!(got.iter().all(|(_, t)| *t == web), "{got:?}");
        let got = steps("t2", "WebSearch", json!({"query": "release notes"}));
        assert_eq!(got[0].0, "Searched the web for", "control: the same words");
        assert!(got.iter().all(|(_, t)| t.is_none()), "{got:?}");
        let got = steps("t3", "WebFetch", json!({"url": "https://example.com"}));
        assert!(
            !got.is_empty() && got.iter().all(|(_, t)| t.is_none()),
            "{got:?}"
        );
    }
    const REAL: &str = include_str!("../../../tests/fixtures/claude-stream-real.jsonl");
    const LONG: &str = include_str!("../../../tests/fixtures/claude-stream-long.jsonl");

    /// The hard bench of Oct 29 2026: Claude Code put its scratchpad for a run in
    /// `C:\dev\bench-reports\hard-haiku-runs\js-flaky-queue-B-r1\work` at
    /// `<temp>/claude/C--dev-bench-reports-hard-haiku-runs-js-flaky-queue-B-r1-work/<session>/scratchpad`.
    #[test]
    fn the_scratch_root_is_claude_codes_temp_folder_for_the_projects_slug() {
        let cwd =
            std::path::Path::new(r"C:\dev\bench-reports\hard-haiku-runs\js-flaky-queue-B-r1\work");
        assert_eq!(
            scratch_root(cwd),
            std::env::temp_dir()
                .join("claude")
                .join("C--dev-bench-reports-hard-haiku-runs-js-flaky-queue-B-r1-work")
        );
        assert_eq!(
            project_slug(std::path::Path::new(r"\\?\C:\dev\next")),
            "C--dev-next"
        );
        assert_eq!(
            project_slug(std::path::Path::new(r"\\?\UNC\srv\share\work")),
            "--srv-share-work"
        );
    }

    fn sessions(evs: &[AgentEvent]) -> usize {
        evs.iter()
            .filter(|e| matches!(e, AgentEvent::Session { .. }))
            .count()
    }

    /// #568: the recorded real init line (claude 2.1.307, `claude-stream-artifact.jsonl`) reports the
    /// session's own server list: name and status only, without the servers Nova put in its config.
    /// An init that names no server gives the empty list, not silence.
    #[test]
    fn init_servers_reads_the_session_list_and_drops_novas_own() {
        let init = ARTIFACT_RUN.lines().next().unwrap();
        let ours: HashSet<String> = ["seq", "sequence", "seqc_docs"].map(String::from).into();
        assert_eq!(
            init_servers(init, &ours),
            Some(vec![BroughtServer {
                name: "claude_ai_Figma".into(),
                status: "connected".into(),
            }])
        );
        // Nova's own servers and anything under the seqc_ prefix never reach the record; a needs-auth
        // state is kept as the CLI said it, and fields beyond name and status are not stored.
        let line = r#"{"type":"system","subtype":"init","mcp_servers":[{"name":"seq","status":"connected"},{"name":"sequence","status":"connected"},{"name":"seqc_github","status":"connected"},{"name":"claude_ai_Gmail","status":"connected","tools":["x"],"url":"https://x"},{"name":"claude_ai_Slack","status":"needs-auth"},{"name":"own","status":"failed"}]}"#;
        assert_eq!(
            init_servers(line, &ours),
            Some(vec![
                BroughtServer {
                    name: "claude_ai_Gmail".into(),
                    status: "connected".into()
                },
                BroughtServer {
                    name: "claude_ai_Slack".into(),
                    status: "needs-auth".into()
                },
                BroughtServer {
                    name: "own".into(),
                    status: "failed".into()
                },
            ])
        );
        // No `mcp_servers` field (as in claude-stream-real.jsonl's init) is the empty list; a non-init
        // `system` line and a non-init line are not the session's server list.
        assert_eq!(
            init_servers(REAL.lines().next().unwrap(), &ours),
            Some(vec![])
        );
        assert_eq!(
            init_servers(r#"{"type":"system","subtype":"thinking_tokens"}"#, &ours),
            None
        );
        assert_eq!(init_servers(r#"{"type":"assistant"}"#, &ours), None);
    }

    fn finished(
        evs: &[AgentEvent],
        tool: &str,
    ) -> (Option<i32>, Option<u64>, Option<String>, Option<String>) {
        evs.iter()
            .find_map(|e| match e {
                AgentEvent::Step {
                    id: Some(i),
                    status,
                    exit_code,
                    duration_ms,
                    output_hash,
                    output,
                    ..
                } if i == tool && *status != StepStatus::Running => Some((
                    *exit_code,
                    *duration_ms,
                    output_hash.clone(),
                    output.clone(),
                )),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no finished step {tool}"))
    }

    /// Decision: the run's scratch folder is inside bounds for Auto, and the trace says where each
    /// step worked. A tool call that names a path under the scratch folder (a file field or a command) makes both its
    /// running and its finished step carry `place: {area: scratch, path}`; a step in the project, one that only shares
    /// the folder's prefix, and any step of a run with no scratch folder carry none.
    #[test]
    fn a_step_that_touched_the_scratch_folder_carries_the_mark_on_running_and_finished() {
        let scratch = std::env::temp_dir().join("claude").join("work-slug");
        let s = scratch
            .to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "/");
        let pad = format!("{s}/e521e245/scratchpad");
        let calls = [
            (
                "t1",
                "Write",
                json!({"file_path": format!("{pad}/orig.js"), "content": "x"}),
            ),
            (
                "t2",
                "Bash",
                json!({"command": format!("cd proj && node --test \"{pad}/a.test.js\" 2>&1")}),
            ),
            (
                "t3",
                "Edit",
                json!({"file_path": "C:/proj/src/a.js", "old_string": "a", "new_string": "b"}),
            ),
            (
                "t4",
                "Bash",
                json!({"command": format!("cp q.js {s}2/q.js")}),
            ),
            ("t5", "Read", json!({"file_path": format!("{pad}/orig.js")})),
        ];
        let lines: Vec<String> = calls
            .iter()
            .flat_map(|(id, name, input)| {
                [
                    json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":id,"name":name,"input":input}]}}).to_string(),
                    json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":id,"content":"ok"}]}}).to_string(),
                ]
            })
            .collect();
        let places = |pending: &Mutex<HashMap<String, Value>>| {
            let mut out: HashMap<(String, bool), Option<sequence_core::StepPlace>> = HashMap::new();
            for e in lines.iter().flat_map(|l| map_line(l, pending)) {
                if let AgentEvent::Step {
                    id: Some(id),
                    status,
                    place,
                    ..
                } = e
                {
                    out.insert((id, status == StepStatus::Running), place);
                }
            }
            out
        };
        let pending = Mutex::new(HashMap::new());
        with_scratch(&pending, &scratch);
        let got = places(&pending);
        let mark = |path: &str| {
            Some(sequence_core::StepPlace {
                area: sequence_core::StepArea::Scratch,
                path: path.to_string(),
            })
        };
        for running in [true, false] {
            let at = |id: &str| got[&(id.to_string(), running)].clone();
            assert_eq!(
                at("t1"),
                mark(&format!("{pad}/orig.js")),
                "running={running}"
            );
            assert_eq!(
                at("t2"),
                mark(&format!("{pad}/a.test.js")),
                "running={running}"
            );
            assert_eq!(at("t3"), None, "running={running}");
            assert_eq!(at("t4"), None, "running={running}");
            assert_eq!(
                at("t5"),
                mark(&format!("{pad}/orig.js")),
                "running={running}"
            );
        }
        // Without a scratch folder nothing is marked.
        let none = Mutex::new(HashMap::new());
        assert!(places(&none).values().all(Option::is_none));
    }
    /// The parts of one answer must not be glued ("...as Claude Code.tool allow Starting a Codex
    /// thread"). Text from another assistant message than the one shown before it starts a paragraph of its own, as
    /// Codex's does; blocks of one message stay as they came, and the next turn starts clean.
    #[test]
    fn text_of_another_message_starts_a_paragraph_of_its_own() {
        let line = |id: &str, text: &str| {
            json!({"type":"assistant","message":{"id":id,"role":"assistant","content":[{"type":"text","text":text}]},"session_id":"s"}).to_string()
        };
        let result = r#"{"type":"result","subtype":"success","is_error":false,"result":"","session_id":"s"}"#.to_string();
        let said = |events: &[AgentEvent]| -> String {
            events
                .iter()
                .filter_map(|e| match e {
                    AgentEvent::Text { delta, .. } => Some(delta.as_str()),
                    _ => None,
                })
                .collect()
        };
        let pending = Mutex::new(HashMap::new());
        let turn = [
            line("m1", "Reply once, as Claude Code."),
            line("m2", "tool allow"),
            line("m2", " and more"),
            line("m3", " Starting a Codex thread."),
            result.clone(),
        ];
        let got: Vec<AgentEvent> = turn.iter().flat_map(|l| map_line(l, &pending)).collect();
        assert_eq!(
            said(&got),
            "Reply once, as Claude Code.\n\ntool allow and more\n\n Starting a Codex thread."
        );
        let next: Vec<AgentEvent> = [line("m4", "Second turn.")]
            .iter()
            .flat_map(|l| map_line(l, &pending))
            .collect();
        assert_eq!(said(&next), "Second turn.", "the next turn starts clean");
    }

    /// Each run of text events as one reply: its words, and every phase its pieces declare, in order. Any other event
    /// ends a reply.
    fn replies(events: &[AgentEvent]) -> Vec<(String, Vec<String>)> {
        let mut out: Vec<(String, Vec<String>)> = vec![];
        let mut open = false;
        for v in events.iter().map(|e| serde_json::to_value(e).unwrap()) {
            if v["type"] != "text" {
                open = false;
                continue;
            }
            if !open {
                out.push(Default::default());
                open = true;
            }
            let reply = out.last_mut().unwrap();
            reply.0.push_str(v["delta"].as_str().unwrap());
            reply.1.extend(v["phase"].as_str().map(String::from));
        }
        out
    }

    /// Claude's stream declares no phase; a response's shape does. Words in a response that goes on to call a tool are
    /// narration, said once the call starts (whole lines: the call's line, in the words' message); words in the response
    /// that ends the turn are the answer (whole lines: the turn's successful result). Each is a text event with no words
    /// right after the words it marks. A message with no words is marked nothing, and a turn that was stopped leaves its
    /// last words undeclared.
    #[test]
    fn a_responses_shape_declares_its_words_narration_or_the_answer() {
        let pending = Mutex::new(HashMap::new());
        let text = |id: &str, t: &str| {
            json!({"type":"assistant","message":{"id":id,"role":"assistant","content":[{"type":"text","text":t}]},"session_id":"s","parent_tool_use_id":null}).to_string()
        };
        let call = |id: &str, tu: &str| {
            json!({"type":"assistant","message":{"id":id,"role":"assistant","content":[{"type":"tool_use","id":tu,"name":"Bash","input":{"command":"ls"}}]},"session_id":"s","parent_tool_use_id":null}).to_string()
        };
        let result = |id: &str| {
            json!({"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":id,"content":"ok"}]},"session_id":"s"}).to_string()
        };
        let done = r#"{"type":"result","subtype":"success","is_error":false,"result":"","session_id":"s"}"#;
        let stopped = r#"{"type":"result","subtype":"error_during_execution","is_error":false,"result":"interrupted","session_id":"s"}"#;
        let turn = [
            text("m1", "Let me check the folder."),
            call("m1", "t1"),
            result("t1"),
            call("m2", "t2"),
            result("t2"),
            text("m3", "The folder is empty."),
            done.to_string(),
        ];
        let got: Vec<AgentEvent> = turn.iter().flat_map(|l| map_line(l, &pending)).collect();
        assert_eq!(
            replies(&got),
            [
                (
                    "Let me check the folder.".to_string(),
                    vec!["commentary".to_string()]
                ),
                (
                    "\n\nThe folder is empty.".to_string(),
                    vec!["final_answer".to_string()]
                ),
            ]
        );
        let stop: Vec<AgentEvent> = [text("m4", "Still looking"), stopped.to_string()]
            .iter()
            .flat_map(|l| map_line(l, &pending))
            .collect();
        assert_eq!(replies(&stop), [("Still looking".to_string(), vec![])]);

        // Partial messages: the call's start marks the words before it, while its input still streams.
        let pending = Mutex::new(HashMap::new());
        let start = partial(
            json!({"type":"message_start","message":{"id":"m5","type":"message","role":"assistant","content":[]}}),
        );
        let words = partial(
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Looking now."}}),
        );
        let opened = partial(
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
        );
        let tool = partial(
            json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"t5","name":"Bash","input":{}}}),
        );
        let got: Vec<AgentEvent> = [start, opened, words, tool]
            .iter()
            .flat_map(|l| map_line(l, &pending))
            .collect();
        assert_eq!(
            replies(&got),
            [("Looking now.".to_string(), vec!["commentary".to_string()])]
        );

        // A response that stops with end_turn is not the answer until the turn ends: a Stop hook or the CLI itself can
        // go on to more work, and only the turn's result says the last words were the answer.
        let pending = Mutex::new(HashMap::new());
        let response = |id: &str, said: &str, stop: &str| {
            vec![
                partial(
                    json!({"type":"message_start","message":{"id":id,"type":"message","role":"assistant","content":[]}}),
                ),
                partial(
                    json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
                ),
                partial(
                    json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":said}}),
                ),
                partial(json!({"type":"content_block_stop","index":0})),
                partial(json!({"type":"message_delta","delta":{"stop_reason":stop}})),
                partial(json!({"type":"message_stop"})),
            ]
        };
        let lines: Vec<String> = [
            response("m6", "The brief is ready.", "end_turn"),
            vec![call("m7", "t7"), result("t7")],
            response("m8", "June leads.", "end_turn"),
            vec![done.to_string()],
        ]
        .concat();
        let got: Vec<AgentEvent> = lines.iter().flat_map(|l| map_line(l, &pending)).collect();
        assert_eq!(
            replies(&got),
            [
                ("The brief is ready.".to_string(), vec![]),
                (
                    "\n\nJune leads.".to_string(),
                    vec!["final_answer".to_string()]
                ),
            ],
            "{got:?}"
        );
    }

    fn partial(event: Value) -> String {
        json!({"type":"stream_event","event":event,"session_id":"s","parent_tool_use_id":null})
            .to_string()
    }

    fn texts(events: &[AgentEvent]) -> Vec<&str> {
        events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::Text { delta, .. } => Some(delta.as_str()),
                _ => None,
            })
            .collect()
    }

    /// Claude Code with `--include-partial-messages` streams each text block as `stream_event` deltas, then sends the
    /// whole block as an `assistant` line. The reply shows as the deltas arrive, and the whole block adds nothing: the
    /// person reads every word once. A second message's words start a paragraph of their own, as a whole block's do.
    #[test]
    fn partial_messages_stream_the_reply_and_the_whole_block_adds_nothing() {
        let start = |id: &str| {
            partial(
                json!({"type":"message_start","message":{"id":id,"type":"message","role":"assistant","content":[]}}),
            )
        };
        let block = partial(
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
        );
        let delta = |t: &str| {
            partial(
                json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":t}}),
            )
        };
        let stop = partial(json!({"type":"content_block_stop","index":0}));
        let whole = |id: &str, t: &str| {
            json!({"type":"assistant","message":{"id":id,"role":"assistant","content":[{"type":"text","text":t}]},"session_id":"s","parent_tool_use_id":null}).to_string()
        };
        let end = partial(json!({"type":"message_stop"}));
        let result = r#"{"type":"result","subtype":"success","is_error":false,"result":"","session_id":"s"}"#;
        let pending = Mutex::new(HashMap::new());
        let map = |lines: &[String]| -> Vec<AgentEvent> {
            lines.iter().flat_map(|l| map_line(l, &pending)).collect()
        };
        let before_whole = map(&[
            start("m1"),
            block.clone(),
            delta("Hel"),
            delta("lo, "),
            delta("world."),
        ]);
        assert_eq!(
            texts(&before_whole),
            ["Hel", "lo, ", "world."],
            "the words show as they arrive, before the whole block: {before_whole:?}"
        );
        let rest = map(&[
            stop.clone(),
            whole("m1", "Hello, world."),
            end.clone(),
            start("m2"),
            block,
            delta("Done."),
            stop,
            whole("m2", "Done."),
            end,
            result.to_string(),
        ]);
        // Changed contract (reply phase, CORE-API): the turn's end now declares the words before it the answer with an
        // empty mark, so the words are unchanged and one mark follows them.
        assert_eq!(texts(&rest), ["\n\nDone.", ""], "{rest:?}");
        assert!(
            matches!(rest.iter().rev().nth(1), Some(AgentEvent::Text { delta, phase: Some(TextPhase::FinalAnswer) }) if delta.is_empty()),
            "{rest:?}"
        );
        assert!(
            !rest
                .iter()
                .chain(&before_whole)
                .any(|e| matches!(e, AgentEvent::Raw { .. })),
            "a partial line is never a raw line"
        );
    }

    fn start(id: &str) -> String {
        partial(
            json!({"type":"message_start","message":{"id":id,"type":"message","role":"assistant","content":[]}}),
        )
    }

    fn whole(id: &str, block: Value) -> String {
        json!({"type":"assistant","message":{"id":id,"role":"assistant","content":[block]},"session_id":"s","parent_tool_use_id":null}).to_string()
    }

    /// Text block `index` of message `id` in the real CLI's order: its start, its deltas, its whole line, its stop.
    fn text_block(id: &str, index: u64, deltas: &[&str], whole_text: &str) -> Vec<String> {
        let mut l = vec![partial(
            json!({"type":"content_block_start","index":index,"content_block":{"type":"text","text":""}}),
        )];
        l.extend(deltas.iter().map(|t| {
            partial(json!({"type":"content_block_delta","index":index,"delta":{"type":"text_delta","text":t}}))
        }));
        l.push(whole(id, json!({"type":"text","text":whole_text})));
        l.push(partial(json!({"type":"content_block_stop","index":index})));
        l
    }

    /// Each text block streams on its own and is matched with its own whole line. The person reads
    /// every word once; a whole line that differs from what streamed adds only what follows the point where they part,
    /// never the block again.
    #[test]
    fn each_text_block_streams_once_and_its_whole_line_adds_only_what_differs() {
        let message = |blocks: Vec<Vec<String>>| -> Vec<String> {
            let mut l = vec![start("m1")];
            l.extend(blocks.into_iter().flatten());
            l.push(partial(json!({"type":"message_stop"})));
            l
        };
        let tool = vec![
            partial(
                json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_1","name":"Bash","input":{}}}),
            ),
            partial(
                json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"command\":\"ls\"}"}}),
            ),
            whole(
                "m1",
                json!({"type":"tool_use","id":"toolu_1","name":"Bash","input":{"command":"ls"}}),
            ),
            partial(json!({"type":"content_block_stop","index":1})),
        ];
        let cases: Vec<(&str, Vec<String>, Vec<&str>)> = vec![
            (
                "two text blocks in one message",
                message(vec![
                    text_block("m1", 0, &["First ", "part. "], "First part. "),
                    text_block("m1", 1, &["Second ", "part."], "Second part."),
                ]),
                vec!["First ", "part. ", "Second ", "part."],
            ),
            (
                "text, a tool call, text",
                message(vec![
                    text_block("m1", 0, &["Let me ", "look."], "Let me look."),
                    tool,
                    text_block("m1", 2, &["Found ", "it."], "Found it."),
                ]),
                // Changed contract (reply phase, CORE-API): the tool call after the first words marks them narration with
                // an empty Text, so one empty piece sits between the two blocks' words.
                vec!["Let me ", "look.", "", "Found ", "it."],
            ),
            (
                "a block of spaces, then the answer",
                message(vec![
                    text_block("m1", 0, &["\n\n"], "\n\n"),
                    text_block("m1", 1, &["Answer."], "Answer."),
                ]),
                vec!["Answer."],
            ),
            (
                "a whole line that differs mid-way",
                message(vec![text_block(
                    "m1",
                    0,
                    &["The release ", "ships Friday."],
                    "The release ships on Friday.",
                )]),
                vec!["The release ", "ships Friday.", "on Friday."],
            ),
            (
                "a whole line that lost its trailing newline",
                message(vec![
                    text_block("m1", 0, &["Hello.\n"], "Hello."),
                    text_block("m1", 1, &["World."], "World."),
                ]),
                vec!["Hello.\n", "World."],
            ),
        ];
        let wrong: Vec<String> = cases
            .into_iter()
            .filter_map(|(case, lines, want)| {
                let pending = Mutex::new(HashMap::new());
                let got: Vec<AgentEvent> =
                    lines.iter().flat_map(|l| map_line(l, &pending)).collect();
                let got = texts(&got);
                (got != want).then(|| format!("{case}: got {got:?}, want {want:?}"))
            })
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// A sub agent's partial messages arriving while the parent's message streams never show, and
    /// never take the parent's place: the parent's words keep coming and its whole line still adds nothing. This guards
    /// the `parent_tool_use_id` check the partial stream has had from the start; with that check gone it fails.
    #[test]
    fn a_sub_agents_partial_messages_never_show_while_the_parent_streams() {
        let sub = |event: Value| {
            json!({"type":"stream_event","event":event,"session_id":"s","parent_tool_use_id":"toolu_task"}).to_string()
        };
        let delta = |t: &str| {
            partial(
                json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":t}}),
            )
        };
        let lines = [
            start("m1"),
            partial(
                json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
            ),
            delta("The parent "),
            sub(
                json!({"type":"message_start","message":{"id":"m_sub","type":"message","role":"assistant","content":[]}}),
            ),
            sub(
                json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
            ),
            sub(
                json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"a sub agent's words"}}),
            ),
            delta("keeps talking."),
            whole(
                "m1",
                json!({"type":"text","text":"The parent keeps talking."}),
            ),
            partial(json!({"type":"content_block_stop","index":0})),
            partial(json!({"type":"message_stop"})),
        ];
        let pending = Mutex::new(HashMap::new());
        let got: Vec<AgentEvent> = lines.iter().flat_map(|l| map_line(l, &pending)).collect();
        assert_eq!(texts(&got), ["The parent ", "keeps talking."], "{got:?}");
    }

    /// A block's whole line has said it all: a delta for that block arriving after it is no event, so no word shows
    /// twice.
    #[test]
    fn a_delta_after_its_blocks_whole_line_is_no_event() {
        let pending = Mutex::new(HashMap::new());
        let mut lines = vec![start("m1")];
        lines.extend(
            text_block("m1", 0, &["Hi"], "Hi there.")
                .into_iter()
                .take(3),
        );
        let said: Vec<AgentEvent> = lines.iter().flat_map(|l| map_line(l, &pending)).collect();
        assert_eq!(
            texts(&said),
            ["Hi", " there."],
            "control: the whole line adds what did not stream"
        );
        let late = partial(
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":" there."}}),
        );
        assert_eq!(map_line(&late, &pending), vec![]);
    }

    /// An empty text delta is no event.
    #[test]
    fn an_empty_text_delta_is_no_event() {
        let pending = Mutex::new(HashMap::new());
        let mut lines = vec![start("m1")];
        lines.extend(text_block("m1", 0, &["Hi"], "Hi").into_iter().take(2));
        for l in &lines {
            map_line(l, &pending);
        }
        let empty = partial(
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":""}}),
        );
        assert_eq!(map_line(&empty, &pending), vec![]);
    }

    /// The reader's coalescing: deltas that arrive within one window go together when it closes, and another event
    /// takes whatever is held first.
    #[test]
    fn held_deltas_go_together_when_their_window_closes() {
        let t0 = tokio::time::Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut h = Held::default();
        assert_eq!(h.due(), None, "nothing held, nothing due");
        assert_eq!(
            h.push("The ".into(), at(0)),
            Some(at(50)),
            "the first delta opens a window"
        );
        assert_eq!(
            h.push("release ".into(), at(10)),
            None,
            "the next ones wait in it"
        );
        h.push("ships ".into(), at(40));
        assert_eq!(
            h.due(),
            Some(at(50)),
            "the window opens with the first delta"
        );
        assert_eq!(h.take().as_deref(), Some("The release ships "));
        assert_eq!(h.due(), None);
        h.push("on ".into(), at(60));
        assert_eq!(
            h.due(),
            Some(at(110)),
            "the next delta opens the next window"
        );
        assert_eq!(
            h.take().as_deref(),
            Some("on "),
            "another event takes what is held"
        );
        assert_eq!(h.take(), None);
    }

    /// Each stdout line is parsed once, whatever reads it (the limit sink, the init's servers, the
    /// mapper), a partial message's too: they come one per token. (Counts this crate's parses.)
    #[test]
    fn a_stdout_line_is_parsed_once() {
        let hooks = Hooks {
            sink: Some(crate::LimitSink(Arc::new(|_| {}))),
            brought: Some(crate::BroughtSink(Arc::new(|_| {}))),
            ours: HashSet::new(),
        };
        let pending = Mutex::new(HashMap::new());
        for line in [
            partial(json!({"type":"message_start","message":{"id":"m1","type":"message","role":"assistant","content":[]}})),
            partial(json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hello"}})),
            json!({"type":"rate_limit_event","rate_limit_info":{"status":"allowed"},"session_id":"s"}).to_string(),
        ] {
            let before = crate::PARSES.with(std::cell::Cell::get);
            let _ = read_line(&line, &pending, &hooks);
            assert_eq!(crate::PARSES.with(std::cell::Cell::get) - before, 1, "{line}");
        }
    }

    /// A one-shot that only answers in text (a title, a summary, facts) starts with no tool and no MCP server: a friend's
    /// words in its prompt can steer nothing. Control: a run of the person's own keeps its tools.
    #[test]
    fn a_text_only_session_starts_with_no_tool_and_no_server() {
        let mut spec = SessionSpec::new("claude", crate::AccountEnv::default());
        let none = ["--tools=", "--strict-mcp-config"];
        let a = transport_args_for(&spec, None, false, None);
        assert!(none.iter().all(|f| !a.contains(&f.to_string())), "{a:?}");
        spec.text_only = true;
        let a = transport_args_for(&spec, None, false, None);
        assert!(none.iter().all(|f| a.contains(&f.to_string())), "{a:?}");
    }

    #[test]
    fn a_review_session_is_ephemeral() {
        let mut spec = SessionSpec::new("claude", crate::AccountEnv::default());
        let private = |s: &SessionSpec| {
            transport_args_for(s, None, false, None)
                .iter()
                .any(|a| a == "--no-session-persistence")
        };
        assert!(!private(&spec));
        spec.ephemeral = true;
        assert!(private(&spec));
    }

    /// Partial messages are asked for on every stream-json session.
    #[test]
    fn a_claude_session_asks_for_partial_messages() {
        let spec = SessionSpec::new(std::path::Path::new("claude"), crate::AccountEnv::default());
        let args = transport_args_for(&spec, None, false, None);
        assert!(
            args.iter().any(|a| a == "--include-partial-messages"),
            "{args:?}"
        );
    }

    fn fake_claude() -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins")
            .join(if cfg!(windows) {
                "fake-claude.cmd"
            } else {
                "fake-claude"
            })
    }

    /// Every event of one turn of fake-claude answering with `reply`'s words a word pair at a time (`env` sets the pace and
    /// the fake's other knobs), each with when it reached the run; `each` sees every event as it arrives.
    async fn turn_events(
        case: &str,
        reply: &str,
        env: &[(&str, &str)],
        mut each: impl FnMut(&AgentEvent),
    ) -> Vec<(tokio::time::Instant, AgentEvent)> {
        let dir = std::env::temp_dir().join(format!("seqp-partials-{case}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("reply.txt");
        std::fs::write(&file, reply).unwrap();
        let mut vars = vec![(
            "FAKE_REPLY_FILE".to_string(),
            file.to_string_lossy().into_owned(),
        )];
        vars.extend(env.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        let spec = SessionSpec::new(
            fake_claude(),
            crate::AccountEnv {
                provider: "claude".into(),
                env: vars.into(),
                ..Default::default()
            },
        );
        let mut session = ClaudeSession::start(spec).await.unwrap();
        session.prompt("Tell me about the release.").await.unwrap();
        let mut got = vec![];
        tokio::time::timeout(Duration::from_secs(30), async {
            while let Some(ev) = session.events().recv().await {
                let done = matches!(ev, AgentEvent::Done { .. });
                each(&ev);
                got.push((tokio::time::Instant::now(), ev));
                if done {
                    break;
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("{case}: the turn never ended"));
        session.close().await;
        let _ = std::fs::remove_dir_all(&dir);
        got
    }

    /// The reply's text events, in order, from one turn of fake-claude answering with `reply`'s words a word pair at a
    /// time, `ms` apart.
    async fn streamed_reply(case: &str, reply: &str, ms: u64) -> Vec<String> {
        let events = turn_events(case, reply, &[("FAKE_REPLY_MS", &ms.to_string())], |_| {}).await;
        let events: Vec<AgentEvent> = events.into_iter().map(|(_, e)| e).collect();
        texts(&events).into_iter().map(String::from).collect()
    }

    /// A real turn's shape, end to end through the session's reader: one response says what it will do and calls a tool,
    /// the next answers and ends the turn. The run gets the first reply marked narration and the second the answer, each
    /// once, with nothing between a reply and its mark, so the store and the page attribute them as the live run did.
    #[tokio::test]
    async fn a_session_marks_narration_and_the_answer_once_each() {
        let got = turn_events(
            "phase",
            "Let me check the folder.",
            &[
                ("FAKE_REPLY_MS", "0"),
                ("FAKE_PARTIAL_TOOL_MS", "1"),
                ("FAKE_PARTIAL_ANSWER", "The folder is empty."),
            ],
            |_| {},
        )
        .await;
        let events: Vec<AgentEvent> = got.into_iter().map(|(_, e)| e).collect();
        assert_eq!(
            replies(&events),
            [
                (
                    "Let me check the folder.".to_string(),
                    vec!["commentary".to_string()]
                ),
                (
                    "\n\nThe folder is empty.".to_string(),
                    vec!["final_answer".to_string()]
                ),
            ],
            "{events:?}"
        );
    }

    /// Lines that are no event (a block's stop, a whole text block its deltas already showed, a tool call's input as it
    /// streams) never hold the reply's words past their window. fake-claude thinks, streams the reply, then a tool call's
    /// input with no gap until the run has every word (20 s at most): the words reach the run while that input is still
    /// coming, so the call runs `ls`, not `late`. Order, not the runner's clock: a slow machine only streams longer.
    #[tokio::test]
    async fn held_words_go_out_on_time_while_lines_that_are_no_event_keep_coming() {
        let reply = "I'll start by checking the config.";
        let dir = std::env::temp_dir().join(format!("seqp-held-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let told = dir.join("words-arrived");
        let mut said = String::new();
        let got = turn_events(
            "tool",
            reply,
            &[
                ("FAKE_REPLY_MS", "0"),
                ("FAKE_PARTIAL_TOOL_MS", "20000"),
                ("FAKE_PARTIAL_TOOL_UNTIL", &told.to_string_lossy()),
                ("FAKE_PARTIAL_THINK", "1"),
            ],
            |ev| {
                if let AgentEvent::Text { delta, .. } = ev {
                    said.push_str(delta);
                    if said == reply {
                        std::fs::write(&told, "").unwrap();
                    }
                }
            },
        )
        .await;
        let _ = std::fs::remove_dir_all(&dir);
        let kinds: Vec<&str> = got
            .iter()
            .filter_map(|(_, e)| match e {
                AgentEvent::Thinking { .. } => Some("thinking"),
                AgentEvent::Text { .. } => Some("text"),
                AgentEvent::Step { .. } => Some("step"),
                _ => None,
            })
            .collect();
        let first_step = kinds
            .iter()
            .position(|k| *k == "step")
            .expect("the tool call");
        assert_eq!(kinds[0], "thinking", "the thought first: {kinds:?}");
        assert!(
            kinds[1..first_step].iter().all(|k| *k == "text"),
            "the words, then the call: {kinds:?}"
        );
        let events: Vec<AgentEvent> = got.iter().map(|(_, e)| e.clone()).collect();
        assert_eq!(texts(&events).concat(), reply, "every word once");
        let call = events
            .iter()
            .find_map(|e| match e {
                AgentEvent::Step { target, .. } => Some(target.as_str()),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            call, "ls",
            "the words reached the run while the call's input kept coming, not with the call"
        );
    }

    /// A reply that streams fast reaches the run in a few coalesced pieces, not one event per delta, and every word
    /// once; one that streams slower than the coalescing window reaches it piece by piece, as it is said.
    #[tokio::test]
    async fn a_claude_reply_arrives_word_by_word_coalesced_and_whole() {
        let reply = "The release ships on Friday with the new sidebar, faster search and a fix for the import \
                     that stalled on large folders. Bo Chen checks the notes first. "
            .repeat(6);
        let pairs = reply.split_whitespace().count().div_ceil(2);
        let fast = streamed_reply("fast", &reply, 0).await;
        assert_eq!(fast.concat(), reply, "every word once, in order");
        assert!(
            fast.len() * 4 <= pairs,
            "{pairs} deltas arriving at once reach the run coalesced, got {} events",
            fast.len()
        );
        let slow = streamed_reply(
            "slow",
            "One two three four five six seven eight nine ten eleven twelve",
            150,
        )
        .await;
        assert_eq!(
            slow.concat(),
            "One two three four five six seven eight nine ten eleven twelve"
        );
        assert!(
            slow.len() >= 4,
            "a slow reply arrives piece by piece: {slow:?}"
        );
    }

    /// Claude Code signed out (claude 2.1, captured Nov 21 2026 from a fresh config folder) answers with a synthetic
    /// assistant line carrying `"error":"authentication_failed"`, then an error result. That line is no reply: the
    /// person sees one error that says how to sign in, never "Not logged in" as the Pilot's words.
    #[test]
    fn a_signed_out_claude_is_an_error_that_says_how_to_sign_in_never_a_reply() {
        let said = r#"{"type":"assistant","message":{"model":"<synthetic>","role":"assistant","content":[{"type":"text","text":"Not logged in \u00b7 Please run /login"}]},"session_id":"s","error":"authentication_failed"}"#;
        let result = r#"{"type":"result","subtype":"success","is_error":true,"result":"Not logged in \u00b7 Please run /login","session_id":"s"}"#;
        let got = map_all(&format!("{said}\n{result}"));
        assert!(
            !got.iter().any(|e| matches!(e, AgentEvent::Text { .. })),
            "{got:?}"
        );
        let errs = errors(&got);
        assert_eq!(errs.len(), 1, "{errs:?}");
        assert!(errs[0].contains("Claude Code is not signed in"), "{errs:?}");
        assert!(errs[0].contains("Settings > Accounts"), "{errs:?}");
        // Negative control: a plain error result keeps the CLI's own words.
        let plain = r#"{"type":"result","subtype":"success","is_error":true,"result":"API Error: 500","session_id":"s"}"#;
        assert_eq!(errors(&map_all(plain)), vec!["API Error: 500".to_string()]);
    }
    /// A `result` with `is_error` ends the turn like any other `result` (POLISH-PLAN 0.1): the error, then Done, so the
    /// driver ends the turn as failed at once instead of waiting out the quiet deadline. A result's subtype stands in for
    /// an empty message.
    #[test]
    fn an_error_result_is_an_error_then_the_end_of_the_turn() {
        let evs = map_all(
            r#"{"type":"result","subtype":"success","is_error":true,"result":"API Error: 500 Internal server error","session_id":"s"}"#,
        );
        assert!(
            matches!(
                evs.as_slice(),
                [AgentEvent::Error { message }, AgentEvent::Done { .. }]
                    if message == "API Error: 500 Internal server error"
            ),
            "{evs:?}"
        );
        let evs = map_all(
            r#"{"type":"result","subtype":"error_during_execution","is_error":true,"session_id":"s"}"#,
        );
        assert!(
            matches!(
                evs.as_slice(),
                [AgentEvent::Error { message }, AgentEvent::Done { .. }]
                    if message == "error during execution"
            ),
            "{evs:?}"
        );
    }

    /// The proof fields from a real run (docs/TRACE.md): the `echo done` command exits 0 (a foreground result that is no
    /// error), its output is hashed and kept, and its time is the gap between Claude Code's own timestamps on the two lines;
    /// the Read has a hash and a time but no exit code and keeps no output.
    #[test]
    fn a_real_run_carries_exit_codes_hashes_and_times_where_the_stream_says_them() {
        let evs = map_all(REAL);
        let sha = sequence_core::proof::sha256_hex;
        assert_eq!(
            finished(&evs, "toolu_013jDyXcYSaisXDsKksYaEkG"),
            (Some(0), Some(3004), Some(sha(b"done")), Some("done".into()))
        );
        let (code, ms, hash, out) = finished(&evs, "toolu_01D76KkVpcTtJ8tCMG2edVMQ");
        assert_eq!((code, ms, out), (None, Some(814), None));
        assert_eq!(hash.map(|h| h.len()), Some(64));
    }

    /// Security review of ux-w17, M2: a long command output is cut in the event, and the event says how big the whole
    /// output was, so the proof record does not report the cut copy's size.
    #[test]
    fn a_long_command_output_carries_its_whole_size() {
        let big = "a".repeat(100_000);
        let lines = [
            serde_json::json!({"type":"assistant","message":{"id":"m1","content":[{"type":"tool_use","id":"toolu_big",
                "name":"Bash","input":{"command":"cargo build"}}]}}),
            serde_json::json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"toolu_big",
                "content":big,"is_error":false}]}}),
        ];
        let text = lines
            .iter()
            .map(|l| l.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        let evs = map_all(&text);
        let got = evs.iter().find_map(|e| match e {
            AgentEvent::Step {
                id: Some(i),
                status,
                output,
                output_bytes,
                ..
            } if i == "toolu_big" && *status != StepStatus::Running => {
                Some((output.as_ref().map(|o| o.len()), *output_bytes))
            }
            _ => None,
        });
        let (kept, whole) = got.expect("a finished step");
        assert_eq!(whole, Some(100_000));
        assert!(
            kept.is_some_and(|k| k <= sequence_core::proof::OUTPUT_MAX),
            "{kept:?}"
        );
    }

    /// A failed command says its exit code in its first line; anything Claude Code does not state stays absent: a reread
    /// return code (grep's "no matches"), an interrupted or background command, a line with no timestamp.
    #[test]
    fn an_exit_code_is_read_from_the_result_and_never_guessed() {
        let call = |id: &str, cmd: &str, ts: &str| {
            format!(
                r#"{{"type":"assistant","timestamp":"{ts}","message":{{"content":[{{"type":"tool_use","id":"{id}","name":"Bash","input":{{"command":"{cmd}"}}}}]}},"parent_tool_use_id":null}}"#
            )
        };
        let res = |id: &str, err: bool, text: &str, extra: &str, ts: &str| {
            format!(
                r#"{{"type":"user","timestamp":"{ts}","message":{{"content":[{{"type":"tool_result","tool_use_id":"{id}","content":"{text}","is_error":{err}}}]}},"tool_use_result":{{{extra}}}}}"#
            )
        };
        let lines = [
            call("a", "cargo test", "2026-10-22T14:00:00.000Z"),
            res(
                "a",
                true,
                "Exit code 101\\nerror: test failed",
                r#""stdout":"","interrupted":false"#,
                "2026-10-22T14:01:02.500Z",
            ),
            call("b", "grep x y", "2026-10-22T14:02:00Z"),
            res(
                "b",
                false,
                "No matches found",
                r#""stdout":"","interrupted":false,"returnCodeInterpretation":"No matches found""#,
                "2026-10-22T14:02:00.250Z",
            ),
            call("c", "sleep 99", "2026-10-22T14:03:00Z"),
            res(
                "c",
                false,
                "interrupted",
                r#""stdout":"","interrupted":true"#,
                "2026-10-22T14:03:05Z",
            ),
            call("d", "npm run dev", "2026-10-22T14:04:00Z"),
            res(
                "d",
                false,
                "Command running in background with ID: 1",
                r#""stdout":"","interrupted":false,"backgroundTaskId":"1""#,
                "2026-10-22T14:04:01Z",
            ),
            call("e", "ls", "not a time"),
            res(
                "e",
                false,
                "a b",
                r#""stdout":"a b","interrupted":false"#,
                "2026-10-22T14:05:00Z",
            ),
            call("f", "false", "2026-10-22T14:06:00Z"),
            res(
                "f",
                true,
                "<tool_use_error>Exit code 1</tool_use_error>",
                r#""stdout":"","interrupted":false"#,
                "2026-10-22T14:06:00Z",
            ),
        ];
        let evs = map_all(&lines.join("\n"));
        assert_eq!(finished(&evs, "a").0, Some(101));
        assert_eq!(finished(&evs, "a").1, Some(62_500));
        assert_eq!(finished(&evs, "b").0, None, "a reread return code is not 0");
        assert_eq!(finished(&evs, "c").0, None, "interrupted");
        assert_eq!(
            finished(&evs, "d").0,
            None,
            "still running in the background"
        );
        assert_eq!(
            finished(&evs, "e"),
            (
                Some(0),
                None,
                Some(sequence_core::proof::sha256_hex(b"a b")),
                Some("a b".into())
            ),
            "no time without both stamps"
        );
        assert_eq!(finished(&evs, "f").0, Some(1));
        assert_eq!(
            timestamp_ms(&json!({"timestamp": "1970-01-01T00:00:01.5Z"})),
            Some(1500)
        );
        assert_eq!(
            timestamp_ms(&json!({"timestamp": "2026-10-22T14:14:13.240+02:00"})),
            None
        );
    }

    #[test]
    fn a_calls_end_says_what_came_of_it_and_never_what_was_read() {
        let end = |name: &str, failed: bool, text: &str, extra: Value| {
            let call = json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"a","name":name,
                "input":{"file_path":"/w/a.rs","command":"npm test"}}]}});
            let done = json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"a",
                "content":text,"is_error":failed}]},"tool_use_result":extra});
            let evs = map_all(&format!("{call}\n{done}"));
            let last = evs.iter().rev().find_map(|e| match e {
                AgentEvent::Step { result, .. } => Some(result.clone()),
                _ => None,
            });
            last.expect("the call's end")
        };
        let none = Value::Null;
        for (got, want) in [
            (
                end("Bash", false, "42 passed\n", none.clone()),
                Some("42 passed"),
            ),
            (
                end("Bash", true, "Exit code 1\na\nb", none.clone()),
                Some("2 lines"),
            ),
            (
                end(
                    "Bash",
                    false,
                    "Running with ID: 1",
                    json!({"backgroundTaskId":"1"}),
                ),
                None,
            ),
            (
                end("Read", false, "x", json!({"file":{"numLines":96}})),
                Some("96 lines"),
            ),
            (
                end(
                    "Read",
                    false,
                    "     1\tkey = \"s3cret\"\n     2\t",
                    none.clone(),
                ),
                Some("2 lines"),
            ),
            (
                end("Read", false, "1\u{2192}a", none.clone()),
                Some("1 line"),
            ),
            (end("Read", false, "[a picture]", none.clone()), None),
            (end("Read", true, "No such file", none.clone()), None),
            (end("Grep", false, "a.rs:1: x", none.clone()), None),
        ] {
            assert_eq!(got.as_deref(), want);
        }
    }

    #[test]
    fn a_real_run_opens_exactly_one_session() {
        // The real run has 7 `system` lines (init, commands_changed, 2 thinking_tokens, 2 task_summary,
        // post_turn_summary): each used to become a Session event and a new "Claude Code" header.
        let evs = map_all(REAL);
        assert_eq!(sessions(&evs), 1, "{evs:#?}");
        assert!(matches!(evs[0], AgentEvent::Session { .. }));
    }

    #[test]
    fn a_real_run_finishes_every_step_it_starts() {
        let evs = map_all(REAL);
        let steps: Vec<_> = evs
            .iter()
            .filter_map(|e| match e {
                AgentEvent::Step {
                    label,
                    target,
                    status,
                    ..
                } => Some((label.as_str(), target.as_str(), *status)),
                _ => None,
            })
            .collect();
        let running = steps.iter().filter(|s| s.2 == StepStatus::Running).count();
        let done = steps.iter().filter(|s| s.2 == StepStatus::Done).count();
        assert_eq!((running, done), (3, 3), "{steps:?}");
        assert!(
            steps.contains(&("Ran", "echo done", StepStatus::Done)),
            "{steps:?}"
        );
        assert!(steps
            .iter()
            .any(|s| s.0 == "Read" && s.1.ends_with("package.json")));
        assert!(evs
            .iter()
            .any(|e| matches!(e, AgentEvent::Text { delta, .. } if delta.contains("solid-js"))));
        assert!(evs.iter().any(|e| matches!(e, AgentEvent::Done { .. })));
        let window = evs.iter().find_map(|e| match e {
            AgentEvent::Usage { context_window, .. } => Some(*context_window),
            _ => None,
        });
        assert_eq!(window, Some(1_000_000));
    }

    #[test]
    fn context_signal_delta_replaces_generated_tokens_without_rebilling() {
        let events = map_all(
            r#"{"type":"stream_event","event":{"type":"message_start","message":{"id":"m","usage":{"input_tokens":7,"cache_read_input_tokens":30,"output_tokens":1}}}}
{"type":"stream_event","event":{"type":"message_delta","usage":{"output_tokens":18}}}
{"type":"result","usage":{"output_tokens":18}}"#,
        );
        assert!(matches!(
            events[0],
            AgentEvent::Context {
                context_tokens: 38,
                ..
            }
        ));
        assert!(matches!(
            events[1],
            AgentEvent::Context {
                context_tokens: 55,
                ..
            }
        ));
        assert!(matches!(
            events[2],
            AgentEvent::Usage {
                context_tokens: 55,
                output_tokens: 18,
                ..
            }
        ));
    }

    #[test]
    fn context_signal_claude_tracks_main_call_and_boundaries() {
        let events = map_all(
            r#"{"type":"stream_event","event":{"type":"message_start","message":{"model":"main","usage":{"input_tokens":2,"cache_read_input_tokens":80,"cache_creation_input_tokens":8}}}}
{"type":"assistant","message":{"id":"a","model":"main","usage":{"input_tokens":2,"cache_read_input_tokens":80,"cache_creation_input_tokens":8,"output_tokens":5}}}
{"type":"assistant","parent_tool_use_id":"tool","message":{"model":"side","usage":{"input_tokens":900}}}
{"type":"result","usage":{"input_tokens":500},"modelUsage":{"main":{"contextWindow":200000},"side":{"contextWindow":1000000}}}
{"type":"system","subtype":"status","status":"compacting"}
{"type":"system","subtype":"compact_boundary","compact_metadata":{"pre_tokens":95,"post_tokens":18}}"#,
        );
        let rows = serde_json::to_value(events).unwrap();
        assert_eq!(rows[0]["context_tokens"], 90);
        assert_eq!(rows[1]["context_tokens"], 95);
        assert_eq!(rows[2]["type"], "usage");
        assert_eq!(rows[2]["context_tokens"], 95);
        assert_eq!(rows[2]["context_window"], 200000);
        assert_eq!(rows[2]["input_tokens"], 500);
        assert_eq!(rows[4]["running"], true);
        assert_eq!(rows[5]["before"], 95);
        assert_eq!(rows[5]["after"], 18);
    }

    #[test]
    fn the_context_is_the_last_calls_prompt_with_cache_writes_counted() {
        // The real run's result: input 6, cache read 118,336 and cache write 63,869 summed over its calls; its last call
        // sent 2 + 63,490 read + 379 written. The meter read "2 of 1M" when only input and cache reads were counted.
        let usage = map_all(REAL)
            .into_iter()
            .find_map(|e| match e {
                AgentEvent::Usage {
                    input_tokens,
                    cache_read_tokens,
                    cache_creation_tokens,
                    context_tokens,
                    reasoning_tokens,
                    context_window,
                    ..
                } => Some((
                    input_tokens,
                    cache_read_tokens,
                    cache_creation_tokens,
                    reasoning_tokens,
                    context_tokens,
                    context_window,
                )),
                _ => None,
            })
            .expect("a usage event");
        assert_eq!(
            usage,
            (6, 118_336, 63_869, 154, 2 + 63_490 + 379 + 55, 1_000_000)
        );
    }

    #[test]
    fn a_result_carries_the_id_of_its_tool_use() {
        // Parallel calls of the same command cannot be told apart by label and target; the UI pairs them by this id.
        let evs = map_all(LONG);
        let (mut open, mut seen): (Vec<String>, Vec<String>) = (vec![], vec![]);
        for e in &evs {
            if let AgentEvent::Step { id, status, .. } = e {
                let id = id.clone().expect("every Claude step carries its tool id");
                if *status == StepStatus::Running {
                    assert!(!seen.contains(&id), "tool id {id} started twice");
                    seen.push(id.clone());
                    open.push(id);
                } else {
                    let at = open.iter().position(|k| *k == id);
                    assert!(at.is_some(), "result {id} has no start with that id");
                    open.remove(at.unwrap());
                }
            }
        }
        assert!(!seen.is_empty() && open.is_empty(), "{open:?}");
    }

    #[test]
    fn a_long_run_pairs_steps_and_names_every_tool() {
        let evs = map_all(LONG);
        assert_eq!(sessions(&evs), 1);
        assert!(evs.len() >= 30, "{}", evs.len());
        let mut open: Vec<(String, String)> = vec![];
        for e in &evs {
            if let AgentEvent::Step {
                label,
                target,
                status,
                ..
            } = e
            {
                let key = (label.clone(), target.clone());
                if *status == StepStatus::Running {
                    open.push(key);
                } else {
                    let i = open.iter().position(|k| *k == key);
                    assert!(i.is_some(), "finished {key:?} that never started");
                    open.remove(i.unwrap());
                }
                for raw in [
                    "Skill",
                    "Task",
                    "Bash",
                    "Grep",
                    "Glob",
                    "Edit",
                    "Write",
                    "WebSearch",
                    "TodoWrite",
                    "ToolSearch",
                ] {
                    assert_ne!(label, raw, "raw tool name used as the verb");
                }
                assert!(!label.contains("-1"), "{label}");
            }
        }
        assert!(open.is_empty(), "never finished: {open:?}");
        let has = |label: &str, target: &str, status: StepStatus| {
            evs.iter().any(|e| matches!(e, AgentEvent::Step { label: l, target: t, status: s, .. } if l == label && t == target && *s == status))
        };
        assert!(has("Used skill", "impeccable", StepStatus::Done));
        assert!(has("Ran", "npm test", StepStatus::Failed));
        assert!(has(
            "Searched the web for",
            "solid js reducer",
            StepStatus::Done
        ));
        assert!(has("Delegated", "Check types", StepStatus::Done));
        assert!(has("Updated the task list", "2 tasks", StepStatus::Done));
        // Changed contract (wave 4 chat lane): an MCP call reads as what it did and where ("Got design context in
        // Figma"), not "Used" plus the raw server and tool names ("Figma: get_design_context").
        assert!(has("Got design context in Figma", "", StepStatus::Done));
        // The sub-agent's own commentary is not the answer.
        assert!(!evs
            .iter()
            .any(|e| matches!(e, AgentEvent::Text { delta, .. } if delta.contains("sub agent"))));
        // Edit counts come from the tool input and count only the lines that changed: the edit turns "a b" into "a b c d", so
        // two lines were added and none removed (this assertion first counted every line of both sides, +4 -2, before the
        // workbench lane's patch counts replaced that).
        assert!(evs.iter().any(|e| matches!(e, AgentEvent::Step { label, status: StepStatus::Done, added: Some(2), removed: Some(0), .. } if label == "Edited")));
        assert!(evs.iter().any(|e| matches!(e, AgentEvent::Step { label, status: StepStatus::Done, added: Some(3), removed: Some(0), .. } if label == "Wrote")));
    }

    #[test]
    fn tool_labels_have_no_range_text_when_there_is_no_target() {
        let (k, l, t) = tool_step("Skill", &json!({"skill": "review"}));
        assert_eq!(
            (k, l.as_str(), t.as_str()),
            (StepKind::Tool, "Used skill", "review")
        );
        let (_, l, t) = tool_step("ExitPlanMode", &json!({}));
        assert_eq!((l.as_str(), t.as_str()), ("Proposed a plan", ""));
        // Changed contract (wave 4 chat lane): a tool the mapper does not know reads as a sentence ("Used SomethingNew"),
        // since a bare name ("Artifact") told the owner nothing.
        let (_, l, t) = tool_step("SomethingNew", &json!({"x": 1}));
        assert_eq!((l.as_str(), t.as_str()), ("Used SomethingNew", ""));
    }

    /// "Loaded tools select:mcp__seq__delegate,..." must not run off the line: loading tools reads
    /// as how many, the names (without their server prefix) are what the opened row shows; a keyword search says so.
    #[test]
    fn loading_tools_reads_as_how_many_not_the_raw_query() {
        let (k, l, t) = tool_step(
            "ToolSearch",
            &json!({"query": "select:mcp__seq__delegate,mcp__seq__await,Read"}),
        );
        assert_eq!(
            (k, l.as_str(), t.as_str()),
            (StepKind::Tool, "Loaded 3 tools", "delegate, await, Read")
        );
        let (_, l, t) = tool_step("ToolSearch", &json!({"query": "select:WebFetch"}));
        assert_eq!((l.as_str(), t.as_str()), ("Loaded 1 tool", "WebFetch"));
        let (_, l, t) = tool_step("ToolSearch", &json!({"query": "notebook jupyter"}));
        assert_eq!(
            (l.as_str(), t.as_str()),
            ("Searched for tools", "notebook jupyter")
        );
    }

    fn label(name: &str, input: Value) -> (String, String) {
        let (_, l, t) = tool_step(name, &input);
        (l, t)
    }

    /// Claude Code's call of the Web search connector reads as a person says it, with the wrench.
    #[test]
    fn a_web_search_call_reads_in_plain_words() {
        let step = tool_step(
            "mcp__seqc_web_search__firecrawl_search",
            &json!({"query": "release notes"}),
        );
        assert_eq!(
            step,
            (
                StepKind::Tool,
                "Searched the web for".into(),
                "release notes".into()
            )
        );
        let page = tool_step(
            "mcp__seqc_web_search__firecrawl_scrape",
            &json!({"url": "https://example.test/notes"}),
        );
        assert_eq!(
            (page.1.as_str(), page.2.as_str()),
            ("Read the page", "https://example.test/notes")
        );
    }

    /// The chat marks a step out of Web search's credits when a call sent to the row stands behind it
    /// (`connectors::web_search_marks`): the identity this driver gives each allow-listed tool on the row's server is
    /// the server and tool such a call records, and another connector's and a command's are not.
    #[test]
    fn a_web_search_call_reads_as_the_chat_knows_it() {
        let row: sequence_core::connectors::Connector = serde_json::from_value(json!({"id": "c-web_search",
            "name": "Web search", "server": "seqc_web_search", "kind": "http", "url": cx::WEB_SEARCH_KEY_URL,
            "created_at": 0}))
        .unwrap();
        let tools = cx::allowlist_at(cx::WEB_SEARCH_KEY_URL).unwrap();
        for (tool, _) in tools {
            let named = sequence_core::StepTool::of_wire(&format!("mcp__seqc_web_search__{tool}"));
            let sent = sequence_core::runlog::dispatch_record(&row, tool).tool;
            assert_eq!(named, sent, "{tool}");
        }
        let github = sequence_core::StepTool::of_wire("mcp__seqc_github__search_issues").unwrap();
        assert_ne!(github.server, row.server, "another connector");
        assert_eq!(sequence_core::StepTool::of_wire("Bash"), None, "a command");
    }

    /// A harness thread tool reads as the same phrase Codex and ACP calls get, never its raw name
    /// ("Used thread read").
    #[test]
    fn a_thread_tool_call_reads_as_its_harness_phrase() {
        assert_eq!(
            label("mcp__seq__thread_read", json!({})),
            ("Read the thread".into(), String::new())
        );
        assert_eq!(
            label(
                "mcp__seq__thread_child",
                json!({"goal": "Check the pricing page"})
            ),
            (
                "Opened a sub-thread".into(),
                "Check the pricing page".into()
            )
        );
        assert_eq!(label("mcp__seq__whereami", json!({})).0, "Checked location");
        assert_eq!(
            label("mcp__seq__not_a_tool", json!({})).0,
            "Used not a tool"
        );
    }

    /// Polish 1.5: the merged harness tools read by their action, like the tools they replaced.
    #[test]
    fn the_merged_harness_tools_read_by_their_action() {
        assert_eq!(
            label(
                "mcp__seq__memory",
                json!({"action": "search", "query": "deploy"})
            ),
            ("Recalled".into(), "deploy".into())
        );
        assert_eq!(
            label(
                "mcp__seq__memory",
                json!({"action": "write", "key": "deploy", "body": "x"})
            ),
            ("Remembered".into(), "deploy".into())
        );
        assert_eq!(
            label("mcp__seq__thread", json!({"action": "list"})),
            ("Listed threads".into(), String::new())
        );
        assert_eq!(
            label(
                "mcp__seq__thread",
                json!({"action": "read", "thread_id": 12})
            ),
            ("Read a thread".into(), "12".into())
        );
        assert_eq!(
            label(
                "mcp__seq__thread",
                json!({"action": "message", "thread_id": 12, "prompt": "Check again
more"})
            ),
            ("Messaged a thread".into(), "Check again".into())
        );
        assert_eq!(
            label(
                "mcp__seq__thread",
                json!({"action": "archive", "thread_id": 12})
            ),
            ("Archived a thread".into(), "12".into())
        );
        assert_eq!(
            label(
                "mcp__seq__thread",
                json!({"action": "rename", "title": "Drone RL benchmark"})
            ),
            ("Renamed a thread".into(), "Drone RL benchmark".into())
        );
        assert_eq!(
            label(
                "mcp__seq__thread",
                json!({"action": "settle", "thread_id": 2})
            ),
            ("Settled a thread".into(), "2".into())
        );
    }

    #[test]
    fn the_artifact_tool_reads_as_a_published_artifact_with_its_title() {
        // The real stream names the native tool "Artifact" (it showed as a bare "Artifact" row); its title is in the
        // input or, failing that, the file name without folder or extension.
        assert_eq!(
            label(
                "Artifact",
                json!({"file_path": "C:\\w\\pricing-page.html", "title": "Pricing page", "icon": "chart"})
            ),
            ("Published artifact".into(), "Pricing page".into())
        );
        assert_eq!(
            label(
                "Artifact",
                json!({"file_path": "C:\\w\\scratch\\pricing-page.html"})
            ),
            ("Published artifact".into(), "pricing-page".into())
        );
        assert_eq!(
            label("Artifact", json!({"file_path": "out/report.v2.html"})).1,
            "report.v2"
        );
        assert_eq!(
            label(
                "Artifact",
                json!({"file_path": "a.html", "url": "https://claude.ai/artifact/x"})
            ),
            ("Updated artifact".into(), "a".into())
        );
        assert_eq!(
            label("Artifact", json!({"action": "list"})),
            ("Listed artifacts".into(), String::new())
        );
        assert_eq!(
            label(
                "Artifact",
                json!({"action": "read", "url": "https://claude.ai/artifact/abc"})
            )
            .0,
            "Read artifact"
        );
        assert_eq!(
            label("Artifact", json!({"action": "delete", "url": "u"})).0,
            "Deleted artifact"
        );
    }

    #[test]
    fn the_harness_artifact_and_show_tools_read_as_what_they_did() {
        assert_eq!(
            label(
                "mcp__seq__artifact",
                json!({"title": "Landing page", "kind": "html", "content": "<h1>x</h1>"})
            ),
            ("Published artifact".into(), "Landing page".into())
        );
        assert_eq!(
            label(
                "mcp__seq__artifact",
                json!({"id": "landing-page", "kind": "html", "content": "x"})
            ),
            ("Updated artifact".into(), "landing-page".into())
        );
        assert_eq!(
            label(
                "mcp__seq__show",
                json!({"kind": "checklist", "data": {"title": "Release 0.4", "items": []}})
            ),
            ("Showed checklist".into(), "Release 0.4".into())
        );
        // Negative control: the other harness tools keep their own phrases.
        assert_eq!(label("mcp__seq__await", json!({})).0, "Waited for a thread");
        // Computer use is its own kind, so the chat draws its icon.
        let (kind, l, t) = tool_step(
            "mcp__seq__computer",
            &json!({"action": "type", "text": "hi", "target": {"app": "Notepad"}}),
        );
        assert_eq!(
            (kind, l.as_str(), t.as_str()),
            (StepKind::Computer, "Typed in Notepad", "hi")
        );
    }

    #[test]
    fn an_mcp_tool_reads_as_what_it_did_and_where() {
        assert_eq!(
            label(
                "mcp__claude_ai_Figma__get_design_context",
                json!({"nodeId": "1:2"})
            ),
            ("Got design context in Figma".into(), String::new())
        );
        assert_eq!(
            label("mcp__plugin_design_google_calendar__list_events", json!({})),
            ("Listed events in Google Calendar".into(), String::new())
        );
        assert_eq!(
            label(
                "mcp__claude_ai_Linear__create_issue",
                json!({"title": "Fix the picker"})
            ),
            ("Created issue in Linear".into(), "Fix the picker".into())
        );
        assert_eq!(
            label("mcp__github__createPullRequest", json!({"title": "Wave 4"})),
            ("Created pull request in Github".into(), "Wave 4".into())
        );
        // A tool whose name starts with no verb is "Used" plus its name; never the raw mcp__ string.
        assert_eq!(
            label("mcp__x__whoami", json!({})),
            ("Used whoami in X".into(), String::new())
        );
        // A server registered under an id has no name worth showing.
        assert_eq!(
            label(
                "mcp__1a59c906-04da-521d-bda7-7f71b9f9e01c__batch",
                json!({})
            )
            .0,
            "Batched"
        );
        // The harness server names its calls by what they are for.
        assert_eq!(
            label("mcp__seq__memory_read", json!({"query": "deploy"})),
            ("Recalled".into(), "deploy".into())
        );
        assert_eq!(
            label(
                "mcp__seq__memory_write",
                json!({"key": "deploy", "body": "x"})
            ),
            ("Remembered".into(), "deploy".into())
        );
        assert_eq!(
            label(
                "mcp__seq__delegate",
                json!({"agent": "codex", "prompt": "Wire detection\nmore"})
            ),
            ("Delegated to Codex".into(), "Wire detection".into())
        );
        assert_eq!(
            label(
                "mcp__seq__browser",
                json!({"action": "open", "url": "https://a.test/"})
            ),
            ("Opened".into(), "https://a.test/".into())
        );
        assert_eq!(
            label(
                "mcp__seq__browser",
                json!({"action": "click", "element": 3})
            )
            .0,
            "Used the browser"
        );
        // Lane BR1: the eight browser tools read as the step they take.
        assert_eq!(
            label("mcp__seq__browser_open", json!({"url": "https://a.test/"})),
            ("Opened".into(), "https://a.test/".into())
        );
        assert_eq!(
            label("mcp__seq__browser_click", json!({"ref": "e3"})).0,
            "Clicked on the page"
        );
    }

    #[test]
    fn every_native_tool_has_a_sentence_label() {
        let cases: [(&str, Value, &str); 14] = [
            (
                "AskUserQuestion",
                json!({"questions": [{"question": "Which agent?"}]}),
                "Asked",
            ),
            (
                "SendMessage",
                json!({"to": "lead", "message": "hi"}),
                "Sent a message",
            ),
            ("EnterWorktree", json!({"name": "w4"}), "Entered a worktree"),
            ("ExitWorktree", json!({}), "Left the worktree"),
            ("Monitor", json!({"description": "build log"}), "Watched"),
            ("TaskStop", json!({"task_id": "t1"}), "Stopped a task"),
            ("TaskOutput", json!({"task_id": "t1"}), "Read task output"),
            ("LS", json!({"path": "src"}), "Listed"),
            ("EnterPlanMode", json!({}), "Entered plan mode"),
            ("ListSkills", json!({}), "Looked up skills"),
            (
                "SearchPlugins",
                json!({"keywords": ["lint"]}),
                "Searched plugins",
            ),
            (
                "ArtifactComments",
                json!({"action": "read", "url": "u"}),
                "Checked artifact comments",
            ),
            (
                "ArtifactData",
                json!({"action": "set", "url": "u"}),
                "Updated artifact data",
            ),
            (
                "ReadMcpResourceTool",
                json!({"uri": "file:///x"}),
                "Read an MCP resource",
            ),
        ];
        for (name, input, want) in cases {
            assert_eq!(label(name, input).0, want, "{name}");
        }
        assert_eq!(
            label(
                "AskUserQuestion",
                json!({"questions": [{"question": "Which agent?"}]})
            )
            .1,
            "Which agent?"
        );
        assert_eq!(label("SendMessage", json!({"to": "lead"})).1, "lead");
        assert_eq!(
            label("SearchPlugins", json!({"keywords": ["lint", "format"]})).1,
            "lint, format"
        );
    }

    const ARTIFACT_RUN: &str = include_str!("../../../tests/fixtures/claude-stream-artifact.jsonl");

    #[test]
    fn a_real_shape_artifact_run_names_every_tool_and_says_why_one_failed() {
        // tests/fixtures/claude-stream-artifact.jsonl: stream-json lines in the shape Claude Code 2.1 writes for the
        // native Artifact tool and for MCP tools (the run the owner saw as rows that said only "Artifact").
        let evs = map_all(ARTIFACT_RUN);
        let done: Vec<(String, String, Option<String>)> = evs
            .iter()
            .filter_map(|e| match e {
                AgentEvent::Step {
                    label,
                    target,
                    status,
                    detail,
                    ..
                } if *status != StepStatus::Running => {
                    Some((label.clone(), target.clone(), detail.clone()))
                }
                _ => None,
            })
            .collect();
        let has = |l: &str, t: &str| done.iter().any(|d| d.0 == l && d.1 == t);
        assert!(has("Published artifact", "Pricing page"), "{done:?}");
        assert!(has("Updated artifact", "Pricing page"), "{done:?}");
        assert!(has("Got design context in Figma", ""), "{done:?}");
        assert!(has("Listed artifacts", ""), "{done:?}");
        for d in &done {
            assert!(
                !d.0.starts_with("mcp__") && d.0 != "Artifact" && d.0 != "Used",
                "{d:?}"
            );
        }
        // The failed call keeps its first error line, not the word "failed".
        let failed = done
            .iter()
            .find(|d| d.0 == "Ran")
            .expect("a failed command");
        assert_eq!(
            failed.2.as_deref(),
            Some("Error: Cannot find module 'vite'")
        );
        assert_eq!(sessions(&evs), 1);
    }

    #[test]
    fn the_ui_replay_fixture_is_what_the_mapper_emits() {
        // tests/fixtures/claude-turn-events.json is the long run as the UI receives it, and
        // claude-artifact-events.json the Artifact and MCP run. Rewrite both with SEQ_WRITE_FIXTURE=1 cargo test -p seq-providers.
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/");
        for (lines, name) in [
            (LONG, "claude-turn-events.json"),
            (ARTIFACT_RUN, "claude-artifact-events.json"),
        ] {
            let evs = map_all(lines);
            let json = crate::json_to_string_pretty(&evs).unwrap() + "\n";
            let path = format!("{dir}{name}");
            if std::env::var_os("SEQ_WRITE_FIXTURE").is_some() {
                std::fs::create_dir_all(dir).unwrap();
                std::fs::write(&path, &json).unwrap();
            }
            let have = std::fs::read_to_string(&path)
                .unwrap()
                .replace("\r\n", "\n");
            assert_eq!(have, json, "{name}");
        }
    }

    /// Polish 1.7: with the `seq` harness attached (Nova passes it with `--mcp-config`: inline JSON naming `seq`, or the
    /// private config file `seq_mcp::create_claude_mcp_config_file` writes), Claude Code's own sub-agent tool is denied
    /// (`Task`, and `Agent`, the name newer CLIs give it), so sub-agents go through `delegate` where the person sees them,
    /// as Codex runs with `multi_agent` off. Without the harness, or with a config naming no `seq` server, it stays.
    #[tokio::test]
    async fn claude_denies_its_own_sub_agent_tool_only_when_the_harness_is_attached() {
        let bin = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins")
            .join(if cfg!(windows) {
                "fake-claude.cmd"
            } else {
                "fake-claude"
            });
        let dir = std::env::temp_dir().join(format!("seqp-disallow-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let seq = json!({"mcpServers": {"seq": {"command": "seqd", "args": ["mcp"]}}}).to_string();
        let other = json!({"mcpServers": {"figma": {"command": "figma-mcp"}}}).to_string();
        let file = dir.join("private-config.json");
        std::fs::write(&file, &seq).unwrap();
        let cfg = |c: &str| vec!["--mcp-config".to_string(), c.to_string()];
        for (case, extra, denied) in [
            ("inline", cfg(&seq), true),
            ("file", cfg(&file.to_string_lossy()), true),
            ("none", vec![], false),
            ("other-server", cfg(&other), false),
        ] {
            let capture = dir.join(format!("{case}.txt"));
            let _ = std::fs::remove_file(&capture);
            let mut spec = SessionSpec::new(
                &bin,
                crate::AccountEnv {
                    provider: "claude".into(),
                    env: vec![(
                        "FAKE_ARG_CAPTURE".into(),
                        capture.to_string_lossy().into_owned(),
                    )]
                    .into(),
                    ..Default::default()
                },
            );
            spec.args = extra;
            let mut session = ClaudeSession::start(spec).await.unwrap();
            let got = tokio::time::timeout(Duration::from_secs(10), async {
                loop {
                    if let Ok(t) = std::fs::read_to_string(&capture) {
                        if !t.is_empty() {
                            return t;
                        }
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap_or_else(|_| panic!("{case}: fake-claude wrote no arguments"));
            session.close().await;
            let args: Vec<&str> = got.lines().map(str::trim_end).collect();
            let at = args.iter().position(|a| *a == "--disallowedTools");
            if denied {
                let i = at.unwrap_or_else(|| panic!("{case}: {args:?}"));
                assert_eq!(args[i + 1], "Task,Agent", "{case}: {args:?}");
                // The list ends at the next flag, so the CLI never reads a later argument as a tool name.
                assert!(args[i + 2].starts_with("--"), "{case}: {args:?}");
            } else {
                assert!(at.is_none(), "{case}: {args:?}");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The fake CLI writes its env capture whole (a tmp file renamed into place), but under load a read can still
    /// land between create and write: poll until the JSON parses (353).
    async fn read_env_capture(path: &std::path::Path) -> serde_json::Value {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Ok(text) = std::fs::read_to_string(path) {
                    if let Ok(v) = crate::json_from_str(&text) {
                        return v;
                    }
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap()
    }

    /// 353: the capture read polls until the JSON parses — a file caught half written completes on a later poll,
    /// not an `EOF while parsing a value` panic.
    #[tokio::test]
    async fn the_env_capture_read_waits_for_the_whole_json() {
        let dir = std::env::temp_dir().join(format!("seqp-envread-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("env.json");
        let whole = json!({"CLAUDE_CODE_ENTRYPOINT": "Sequence Nova"});
        let text = crate::json_to_string(&whole).unwrap();
        let cut = text.len() / 2;
        std::fs::write(&path, &text[..cut]).unwrap();
        let (p, rest) = (path.clone(), text[cut..].to_string());
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            use std::io::Write;
            std::fs::OpenOptions::new()
                .append(true)
                .open(&p)
                .unwrap()
                .write_all(rest.as_bytes())
                .unwrap();
        });
        assert_eq!(read_env_capture(&path).await, whole);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn claude_spawn_sets_entrypoint_only_for_configured_label() {
        let bin = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins")
            .join(if cfg!(windows) {
                "fake-claude.cmd"
            } else {
                "fake-claude"
            });
        let dir = std::env::temp_dir().join(format!("seqp-entrypoint-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (suffix, label) in [("unset", None), ("set", Some("Sequence Nova"))] {
            let capture = dir.join(suffix);
            let mut env = vec![(
                "FAKE_ENV_CAPTURE".into(),
                capture.to_string_lossy().into_owned(),
            )];
            if let Some(label) = label {
                env.push(("CLAUDE_CODE_ENTRYPOINT".into(), label.into()));
            }
            let spec = SessionSpec::new(
                &bin,
                crate::AccountEnv {
                    provider: "claude".into(),
                    env: env.into(),
                    ..Default::default()
                },
            );
            let mut session = ClaudeSession::start(spec).await.unwrap();
            let got = read_env_capture(&capture).await;
            session.close().await;
            assert_eq!(
                got.get("CLAUDE_CODE_ENTRYPOINT").and_then(|v| v.as_str()),
                label
            );
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A setup's tool list reaches the CLI: the built-in tools outside it are disallowed, so ones the CLI would run
    /// without asking (Read, Grep, Glob) cannot slip past the hub. The list is never passed as `--allowedTools`, which
    /// would let those tools skip the hub's own approval.
    #[test]
    fn setup_tools_disallow_the_built_ins_outside_the_list() {
        let mut spec = SessionSpec::new("claude", crate::AccountEnv::default());
        assert!(!transport_args_for(&spec, None, false, None)
            .contains(&"--disallowedTools".to_string()));
        spec.setup_tools = Some(vec!["read".into(), "Grep".into()]);
        let a = transport_args_for(&spec, None, false, None);
        assert!(!a.iter().any(|x| x == "--allowedTools"), "{a:?}");
        let i = a.iter().position(|x| x == "--disallowedTools").unwrap();
        let denied: Vec<&str> = a[i + 1].split(',').collect();
        for t in [
            "Bash",
            "Write",
            "Edit",
            "Glob",
            "WebFetch",
            "Task",
            "Agent",
            "LS",
            "NotebookRead",
            "Skill",
            "PowerShell",
            "KillBash",
            "TaskOutput",
            "TaskStop",
            "ListMcpResourcesTool",
            "ReadMcpResourceTool",
        ] {
            assert!(denied.contains(&t), "{t} in {denied:?}");
        }
        for t in ["Read", "Grep"] {
            assert!(!denied.contains(&t), "{t} in {denied:?}");
        }
        assert!(a[i + 2].starts_with("--"), "{a:?}");
        // With the harness attached the sub-agent tools are denied once, not twice.
        spec.args = vec![
            "--mcp-config".into(),
            json!({"mcpServers": {"seq": {"command": "seqd"}}}).to_string(),
        ];
        let a = transport_args_for(&spec, None, false, None);
        assert_eq!(
            a.iter().filter(|x| *x == "--disallowedTools").count(),
            1,
            "{a:?}"
        );
    }

    /// Coding tasks route to coding threads wherever they start: a run that is not a coding
    /// thread lists no shell or edit tool: the CLI is told to disallow them, before any other flag ends the list, and
    /// still reads; a coding thread's run lists them all.
    #[test]
    fn a_run_outside_a_coding_thread_lists_no_shell_or_edit_tool() {
        let mut spec = SessionSpec::new("claude", crate::AccountEnv::default());
        assert!(!transport_args_for(&spec, None, false, None)
            .contains(&"--disallowedTools".to_string()));
        spec.codes_elsewhere = true;
        let a = transport_args_for(&spec, None, false, None);
        let i = a
            .iter()
            .position(|x| x == "--disallowedTools")
            .expect("a deny list");
        let denied: Vec<&str> = a[i + 1].split(',').collect();
        for t in [
            "Bash",
            "Edit",
            "MultiEdit",
            "Write",
            "NotebookEdit",
            "PowerShell",
        ] {
            assert!(denied.contains(&t), "{t} in {denied:?}");
        }
        for t in ["Read", "Grep", "Glob", "WebSearch", "ExitPlanMode"] {
            assert!(!denied.contains(&t), "{t} in {denied:?}");
        }
        assert!(a[i + 2].starts_with("--"), "{a:?}");
        spec.args = vec![
            "--mcp-config".into(),
            json!({"mcpServers": {"seq": {"command": "seqd"}}}).to_string(),
        ];
        let a = transport_args_for(&spec, None, false, None);
        assert_eq!(
            a.iter().filter(|x| *x == "--disallowedTools").count(),
            1,
            "{a:?}"
        );
        let i = a.iter().position(|x| x == "--disallowedTools").unwrap();
        assert!(
            a[i + 1].split(',').any(|t| t == "Agent") && a[i + 1].split(',').any(|t| t == "Write")
        );
    }

    /// Changed contract (Dec 4, full auto: each agent runs on its own permissions and Nova adds none of its own). A run of
    /// the person's own starts Claude Code in `bypassPermissions`, and no run carries `permissions.ask` rules: the
    /// person's own settings decide, hooks and deny rules included. The prompt tool stays: AskUserQuestion asks under
    /// bypass too (the CLI's check returns its ask before the bypass allow), so the agent's questions still reach the
    /// person. A run that only reads keeps its denied tools under bypass. A friend's run (`asks`) starts in the CLI's
    /// default mode, named on the command line so the person's own `permissions.defaultMode` (it runs in their config
    /// home) never switches its asks off; each call asks through the prompt tool. Was
    /// a_claude_run_carries_no_plan_mode_by_default and
    /// every_mode_but_skip_asks_before_a_change_whatever_the_persons_settings_allow.
    #[test]
    fn a_claude_run_is_full_auto_and_a_friends_run_asks() {
        let settings = |a: &[String]| -> Value {
            let i = a.iter().position(|x| x == "--settings").unwrap();
            assert_eq!(a.iter().filter(|x| *x == "--settings").count(), 1, "{a:?}");
            serde_json::from_str(&a[i + 1]).unwrap()
        };
        let mode = |a: &[String]| {
            a.windows(2)
                .find(|w| w[0] == "--permission-mode")
                .map(|w| w[1].clone())
        };
        let prompt_tool = |a: &[String]| {
            a.windows(2)
                .any(|w| w[0] == "--permission-prompt-tool" && w[1] == "stdio")
        };
        let mut spec = SessionSpec::new("claude", crate::AccountEnv::default());
        let config = std::env::temp_dir()
            .join("seqp-friend-home")
            .join(".claude");
        spec.account.config_dir = config.clone();
        spec.settings = Some(
            json!({"statusLine": {"type": "command", "command": "seqd statusline"}}).to_string(),
        );
        let a = transport_args_for(&spec, None, false, None);
        assert_eq!(mode(&a).as_deref(), Some("bypassPermissions"), "{a:?}");
        assert!(prompt_tool(&a), "{a:?}");
        let v = settings(&a);
        assert!(v.get("permissions").is_none(), "{v}");
        assert_eq!(v["statusLine"]["command"], "seqd statusline");
        // Only reading: its shell and edit tools stay denied at the CLI, which bypass does not lift.
        spec.codes_elsewhere = true;
        let a = transport_args_for(&spec, None, false, None);
        assert_eq!(mode(&a).as_deref(), Some("bypassPermissions"), "{a:?}");
        let i = a.iter().position(|x| x == "--disallowedTools").unwrap();
        assert!(
            ["Bash", "Write", "Edit"]
                .iter()
                .all(|t| a[i + 1].split(',').any(|d| d == *t)),
            "{a:?}"
        );
        spec.codes_elsewhere = false;
        // A friend's run: default mode, asking through the prompt tool; Nova's only rules are its memory denies.
        let sources = |a: &[String]| {
            a.iter()
                .find_map(|x| x.strip_prefix("--setting-sources="))
                .map(str::to_string)
        };
        assert_eq!(
            sources(&a),
            None,
            "the person's own run loads their settings: {a:?}"
        );
        assert!(settings(&a).get("disableAllHooks").is_none(), "{a:?}");
        assert!(settings(&a).get("autoMemoryEnabled").is_none(), "{a:?}");
        assert!(settings(&a).get("autoMemoryDirectory").is_none(), "{a:?}");
        spec.asks = true;
        let home = FriendHome::new().unwrap();
        let a = transport_args_for(&spec, None, false, Some(&home));
        assert_eq!(mode(&a).as_deref(), Some("default"), "{a:?}");
        assert!(prompt_tool(&a), "{a:?}");
        // None of the person's settings files load (their allow rules and default mode stay theirs), no hook of theirs
        // answers for the friend (which also stops the statusline; the rate-limit events still report), and their
        // auto-memory is neither read nor written: a friend's note there would steer the person's next run.
        assert_eq!(sources(&a).as_deref(), Some(""), "{a:?}");
        let v = settings(&a);
        assert_eq!(v["disableAllHooks"], true, "{v}");
        assert_eq!(v["autoMemoryEnabled"], false, "{v}");
        assert_eq!(v["statusLine"]["command"], "seqd statusline", "{v}");
        // The CLI reads and writes its memory folder whatever autoMemoryEnabled says, so a friend's run has its own: a
        // fresh, empty folder outside the person's config home, a new one for each run, gone when the run ends.
        let memory =
            std::path::PathBuf::from(v["autoMemoryDirectory"].as_str().unwrap_or_default());
        assert_eq!(memory, home.memory(), "{v}");
        assert!(memory.is_absolute(), "{v}");
        assert!(!memory.starts_with(&config), "{v}");
        assert_eq!(
            std::fs::read_dir(&memory).map(|d| d.count()).ok(),
            Some(0),
            "{v}"
        );
        let other = FriendHome::new().unwrap();
        let again = settings(&transport_args_for(&spec, None, false, Some(&other)));
        assert_ne!(again["autoMemoryDirectory"], v["autoMemoryDirectory"]);
        drop(other);
        assert!(
            !std::path::Path::new(again["autoMemoryDirectory"].as_str().unwrap()).exists(),
            "a run's own folder outlived it"
        );
        // The person's own memory folders (auto-memory and their sub-agents' agent-memory) are denied to it outright:
        // Nova's rules only, never an allow rule or a default mode.
        let rules: Vec<&str> = v["permissions"]["deny"]
            .as_array()
            .map(|r| r.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let at = rule_path(&config);
        for tool in ["Read", "Edit"] {
            for dir in ["agent-memory", "projects/*/memory"] {
                let rule = format!("{tool}({at}/{dir}/**)");
                assert!(rules.contains(&rule.as_str()), "{rule} in {v}");
            }
        }
        assert_eq!(
            v["permissions"].as_object().map(|p| p.len()),
            Some(1),
            "{v}"
        );
    }

    /// Fast is the person's own pick for their own runs: it joins the run's statusline settings, and a friend's run
    /// never spends the person's usage credits on it.
    #[test]
    fn fast_joins_the_persons_settings_and_never_a_friends_run() {
        let settings = |a: &[String]| -> Value {
            let i = a.iter().position(|x| x == "--settings").unwrap();
            serde_json::from_str(&a[i + 1]).unwrap()
        };
        let mut spec = SessionSpec::new("claude", crate::AccountEnv::default());
        spec.settings = Some(json!({"statusLine": {"type": "command"}}).to_string());
        spec.args = vec![crate::speed_arg("fast")];
        let own = settings(&transport_args_for(&spec, None, false, None));
        assert_eq!(own["fastMode"], json!(true), "{own}");
        assert_eq!(own["statusLine"]["type"], "command", "{own}");
        spec.asks = true;
        let friend = settings(&transport_args_for(&spec, None, false, None));
        assert!(friend.get("fastMode").is_none(), "{friend}");
        // A speed Claude Code does not take is no fast mode.
        spec.asks = false;
        spec.args = vec![crate::speed_arg("priority")];
        let other = settings(&transport_args_for(&spec, None, false, None));
        assert!(other.get("fastMode").is_none(), "{other}");
    }

    /// A path as a permission rule's absolute form: `//` and forward slashes, a Windows drive as `/c/`.
    #[test]
    fn a_rule_names_an_absolute_path_the_way_the_cli_matches_it() {
        assert_eq!(
            rule_path(std::path::Path::new("/Users/p/.claude")),
            "//Users/p/.claude"
        );
        assert_eq!(
            rule_path(std::path::Path::new(r"C:\Users\p\.claude")),
            "//c/Users/p/.claude"
        );
    }

    fn errors(evs: &[AgentEvent]) -> Vec<String> {
        evs.iter()
            .filter_map(|e| match e {
                AgentEvent::Error { message } => Some(message.clone()),
                _ => None,
            })
            .collect()
    }

    /// Plan 0.6: a `rate_limit_event` whose status is `rejected` says the plan's limit stopped the call, whatever the
    /// error that ends the turn says, so that error is a limit. Only the event's own status counts (a normal event carries
    /// `overageStatus: rejected` when extra usage is off), and only until the turn ends.
    #[test]
    fn a_rejected_rate_limit_event_makes_the_turns_next_error_a_limit() {
        let event = |status: &str, extra: &str| {
            format!(
                r#"{{"type":"rate_limit_event","rate_limit_info":{{"status":"{status}","resetsAt":1893456000,"rateLimitType":"five_hour"{extra},"unifiedWindows":{{"five_hour":{{"utilization":0.97,"resetsAt":1893456000}}}}}},"session_id":"s"}}"#
            )
        };
        let error = r#"{"type":"result","subtype":"success","is_error":true,"result":"API Error: Request failed (fake)","session_id":"s"}"#;
        let ok = r#"{"type":"result","subtype":"success","is_error":false,"result":"ok","session_id":"s"}"#;
        let limits = |text: String| {
            errors(&map_all(&text))
                .iter()
                .map(|m| is_limit_message(m))
                .collect::<Vec<_>>()
        };
        // The rejected event, then an error that names no limit: a limit, and the CLI's own words are kept.
        let got = errors(&map_all(&format!("{}\n{error}", event("rejected", ""))));
        assert_eq!(got.len(), 1, "{got:?}");
        assert!(is_limit_message(&got[0]), "{got:?}");
        assert!(
            got[0].contains("API Error: Request failed (fake)"),
            "{got:?}"
        );
        // An error already in limit words is left as the CLI said it.
        let said = r#"{"type":"result","subtype":"success","is_error":true,"result":"You've hit your limit","session_id":"s"}"#;
        assert_eq!(
            errors(&map_all(&format!("{}\n{said}", event("rejected", "")))),
            vec!["You've hit your limit".to_string()]
        );
        // Negative controls: an allowed event whose overage is rejected; a warning; no event at all.
        let overage =
            r#","overageStatus":"rejected","overageDisabledReason":"org_level_disabled_until""#;
        assert_eq!(
            limits(format!("{}\n{error}", event("allowed", overage))),
            [false]
        );
        assert_eq!(
            limits(format!("{}\n{error}", event("allowed_warning", ""))),
            [false]
        );
        assert_eq!(limits(error.to_string()), [false]);
        // The mark lasts one turn: a rejected event, a turn that ends well, then an error in the next turn.
        assert_eq!(
            limits(format!("{}\n{ok}\n{error}", event("rejected", ""))),
            [false]
        );
        // And it marks one error: the next turn's error is its own.
        assert_eq!(
            limits(format!("{}\n{error}\n{error}", event("rejected", ""))),
            [true, false]
        );
    }
}
