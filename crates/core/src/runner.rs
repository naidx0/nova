//! Agent process runner: spawns a CLI as a child, streams stdout lines as typed events.
use crate::approval::{ApprovalHub, Decision};
use crate::event::{AgentEvent, ExitTermination};
#[cfg(unix)]
use process_wrap::tokio::ProcessGroup;
use process_wrap::tokio::{ChildWrapper, CommandWrap, KillOnDrop};
#[cfg(windows)]
use process_wrap::tokio::{CreationFlags, JobObject};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Instant;
use tokio::io::AsyncWriteExt;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::sync::{mpsc, oneshot};
#[cfg(windows)]
use windows::Win32::System::Threading::PROCESS_CREATION_FLAGS;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// What to run. `args` should already contain the prompt in the CLI's own syntax.
#[derive(Debug, Clone)]
pub struct AgentSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    pub env: Vec<(String, String)>,
    /// Route the child's approval requests to this hub (Codex app-server JSON-RPC on stdio).
    pub approvals: Option<Approvals>,
    /// Drive a Codex app-server session: initialize, start a thread, send this prompt as a turn.
    pub codex_app_server_prompt: Option<String>,
    /// Pipe stdin so JSON-RPC requests from the child can be answered (Codex app-server).
    pub rpc_stdio: bool,
    /// Text written to the child's stdin, then closed (a CLI that takes its prompt there: Grok's
    /// `--output-format plain` never takes `-p` — a `.cmd` shim splits a multi-line argument).
    pub stdin: Option<String>,
    /// Stdout is the reply itself, not JSON lines (Grok's plain output): `Raw` lines count as text.
    pub plain: bool,
}

#[derive(Clone)]
pub struct Approvals {
    pub hub: Arc<ApprovalHub>,
    pub run_id: String,
}

impl std::fmt::Debug for Approvals {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Approvals({})", self.run_id)
    }
}

impl AgentSpec {
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            args: vec![],
            cwd: None,
            env: vec![],
            approvals: None,
            codex_app_server_prompt: None,
            rpc_stdio: false,
            stdin: None,
            plain: false,
        }
    }
    pub fn arg(mut self, a: impl Into<String>) -> Self {
        self.args.push(a.into());
        self
    }
    pub fn env(mut self, k: impl Into<String>, v: impl Into<String>) -> Self {
        self.env.push((k.into(), v.into()));
        self
    }

    pub fn with_approvals(mut self, hub: Arc<ApprovalHub>, run_id: impl Into<String>) -> Self {
        self.approvals = Some(Approvals {
            hub,
            run_id: run_id.into(),
        });
        self
    }

    /// Claude Code headless with approvals routed through Sequence's MCP prompt tool.
    /// `seqd` is the daemon binary that serves `mcp-approve`; `socket` is where the hub listens.
    pub fn claude(
        program: impl Into<PathBuf>,
        prompt: &str,
        seqd: &str,
        socket: &str,
        run_id: &str,
    ) -> Self {
        Self::new(program)
            .arg("-p")
            .arg(prompt)
            .arg("--output-format")
            .arg("stream-json")
            .arg("--verbose")
            .arg("--mcp-config")
            .arg(crate::approval::claude_mcp_config(seqd, socket, run_id))
            .arg("--permission-prompt-tool")
            .arg(crate::approval::claude_prompt_tool())
    }

    /// Codex via `codex app-server` (JSON-RPC over stdio) so approvals come back to us.
    pub fn codex_app_server(
        program: impl Into<PathBuf>,
        prompt: &str,
        hub: Arc<ApprovalHub>,
        run_id: &str,
    ) -> Self {
        let mut s = Self::new(program)
            .arg("app-server")
            .with_approvals(hub, run_id);
        s.codex_app_server_prompt = Some(prompt.to_string());
        s.rpc_stdio = true;
        s
    }

    /// Build the argument list for a known CLI kind and prompt (no approval routing).
    pub fn for_cli(kind: &str, program: impl Into<PathBuf>, prompt: &str) -> Self {
        let s = Self::new(program);
        match kind {
            "claude" => s
                .arg("-p")
                .arg(prompt)
                .arg("--output-format")
                .arg("stream-json")
                .arg("--verbose"),
            "codex" => s.arg("exec").arg("--json").arg(prompt),
            "gemini" => s.arg("-p").arg(prompt),
            "grok" => {
                let mut s = s.arg("--output-format").arg("plain");
                s.stdin = Some(prompt.into());
                s.plain = true;
                s
            }
            _ => s.arg("-p").arg(prompt),
        }
    }

    /// The CLI flags a member run needs for `mode`: the person (or a Pilot on full autonomy) chose
    /// Skip, so the CLI never stops a chat turn on a permission prompt of its own. Ask and Auto keep
    /// the CLI's defaults, which fail closed on a call that would ask.
    pub fn with_permission(mut self, kind: &str, mode: crate::approval::Mode) -> Self {
        if mode != crate::approval::Mode::Skip {
            return self;
        }
        let (at, flag): (usize, &[&str]) = match kind {
            // `--permission-mode bypassPermissions`, the flag the CLI's own help lists.
            "claude" => (0, &["--permission-mode", "bypassPermissions"]),
            // `codex exec` never asks interactively; the sandbox is all a Skip run changes.
            "codex" => (1, &["-s", "danger-full-access"]),
            "gemini" => (0, &["--yolo"]),
            _ => return self,
        };
        for (i, f) in flag.iter().enumerate() {
            self.args.insert(at + i, f.to_string());
        }
        self
    }
}

/// Handle to a running agent. Drop the receiver or call `kill` to stop.
pub struct RunHandle {
    pub events: mpsc::Receiver<AgentEvent>,
    kill: Option<oneshot::Sender<()>>,
    pub pid: Option<u32>,
}

impl RunHandle {
    /// Take the stop switch so the event receiver can move into another task.
    pub fn take_kill(&mut self) -> Option<oneshot::Sender<()>> {
        self.kill.take()
    }
    pub fn kill(&mut self) {
        if let Some(k) = self.kill.take() {
            let _ = k.send(());
        }
    }
}

pub struct AgentRun;

/// The arguments to start `spec` with, and text to write to its stdin instead. Windows cannot pass a line break to a
/// `.cmd` or `.bat` program (std refuses: cmd.exe would end the command there), so a multi-line `-p` prompt for such a
/// launcher (an npm-installed CLI) goes on stdin after a bare `-p`, which reads it from there. Everything else is
/// unchanged.
pub fn launch_args(spec: &AgentSpec) -> (Vec<String>, Option<String>) {
    let batch = spec
        .program
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    if !cfg!(windows) || !batch || spec.rpc_stdio {
        return (spec.args.clone(), spec.stdin.clone());
    }
    let mut args = spec.args.clone();
    if let Some(i) = args.iter().position(|a| a == "-p") {
        if args
            .get(i + 1)
            .is_some_and(|prompt| prompt.contains(['\n', '\r']))
        {
            let prompt = args.remove(i + 1);
            return (args, Some(prompt));
        }
    }
    // `codex exec .. <prompt>` (npm's `codex.cmd` on Windows): a prompt of several lines cannot be a batch file's
    // argument, so it goes on stdin, which `codex exec` reads when no prompt is given.
    if args.first().is_some_and(|a| a == "exec")
        && args.len() > 1
        && args
            .last()
            .is_some_and(|prompt| prompt.contains(['\n', '\r']))
    {
        let prompt = args.pop();
        return (args, prompt.or(spec.stdin.clone()));
    }
    (args, spec.stdin.clone())
}

impl AgentRun {
    /// Spawn the child. Events are delivered in stdout order; the final event is always `Exit`.
    /// A folder that holds Sequence's own settings is refused before anything starts ([`crate::runfolder`]).
    pub fn spawn(spec: &AgentSpec) -> std::io::Result<RunHandle> {
        if let Some(dir) = spec.cwd.clone().or_else(|| std::env::current_dir().ok()) {
            crate::runfolder::check(&dir).map_err(std::io::Error::other)?;
        }
        let (args, stdin_text) = launch_args(spec);
        let mut wrap = CommandWrap::with_new(&spec.program, |cmd| {
            cmd.args(&args)
                .stdin(if spec.rpc_stdio || stdin_text.is_some() {
                    Stdio::piped()
                } else {
                    Stdio::null()
                })
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            if let Some(c) = &spec.cwd {
                cmd.current_dir(c);
            }
            for (k, v) in &spec.env {
                cmd.env(k, v);
            }
        });
        // Own process group (Unix) or Job Object with kill-on-close (Windows), so stopping the
        // run, or dropping it, takes down the CLI and everything it spawned.
        #[cfg(unix)]
        wrap.wrap(ProcessGroup::leader());
        #[cfg(windows)]
        {
            wrap.wrap(CreationFlags(PROCESS_CREATION_FLAGS(CREATE_NO_WINDOW)));
            wrap.wrap(JobObject);
        }
        wrap.wrap(KillOnDrop);
        let started = Instant::now();
        let mut child = wrap.spawn()?;
        let pid = child.id();
        let stdout = child.stdout().take().expect("piped stdout");
        let mut stderr = child.stderr().take().expect("piped stderr");
        if let Some(text) = stdin_text {
            if let Some(mut w) = child.stdin().take() {
                // Written, then closed, so the CLI sees the whole prompt and its end.
                tokio::spawn(async move {
                    let _ = w.write_all(text.as_bytes()).await;
                    let _ = w.shutdown().await;
                });
            }
        }
        let stdin = child
            .stdin()
            .take()
            .map(|s| Arc::new(tokio::sync::Mutex::new(s)));
        let approvals = spec.approvals.clone();
        let codex_prompt = spec.codex_app_server_prompt.clone();
        let cwd = spec
            .cwd
            .clone()
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        let (tx, rx) = mpsc::channel(256);
        let (ktx, mut krx) = oneshot::channel::<()>();
        if let Some(ap) = &spec.approvals {
            ap.hub.attach(&ap.run_id, tx.clone());
        }
        let detach = spec.approvals.clone();
        tokio::spawn(async move {
            let err_task = tokio::spawn(async move {
                let mut buf = Vec::new();
                let _ = stderr.read_to_end(&mut buf).await;
                let s = String::from_utf8_lossy(&buf).to_string();
                let mut cut = s.len().saturating_sub(2000);
                while !s.is_char_boundary(cut) {
                    cut += 1;
                }
                s[cut..].to_string()
            });
            if let (Some(_), Some(w)) = (&codex_prompt, &stdin) {
                let init = [
                    json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"clientInfo":{"name":"sequence","version":env!("CARGO_PKG_VERSION")}}}),
                    json!({"jsonrpc":"2.0","method":"initialized"}),
                    json!({"jsonrpc":"2.0","id":2,"method":"thread/start","params":{"cwd":cwd,"approvalPolicy":"on-request"}}),
                ];
                let mut w = w.lock().await;
                for m in init {
                    let _ = w.write_all(format!("{m}\n").as_bytes()).await;
                }
                let _ = w.flush().await;
                drop(w);
            }
            let mut lines = BufReader::new(stdout).lines();
            let mut intentionally_stopped = false;
            let mut kill_sender_closed = false;
            let mut receiver_closed = false;
            loop {
                tokio::select! {
                    line = lines.next_line() => match line {
                        Ok(Some(l)) => {
                            if l.trim().is_empty() { continue; }
                            if let Some(rpc) = json_rpc(&l) {
                                handle_rpc(rpc, &stdin, &approvals, &codex_prompt, &tx).await;
                                continue;
                            }
                            let mut closed = false;
                            for ev in AgentEvent::parse_lines(&l) {
                                if tx.send(ev).await.is_err() { closed = true; break; }
                            }
                            if closed { intentionally_stopped = true; kill_tree(child.as_mut()); break; }
                        }
                        _ => break,
                    },
                    stop = &mut krx, if !kill_sender_closed => match stop {
                        Ok(()) => {
                            kill_sender_closed = true;
                            intentionally_stopped = true;
                            kill_tree(child.as_mut());
                            break;
                        }
                        Err(_) => kill_sender_closed = true,
                    },
                    _ = tx.closed(), if !receiver_closed => {
                        receiver_closed = true;
                        intentionally_stopped = true;
                        kill_tree(child.as_mut());
                        break;
                    }
                }
            }
            // Wait on the agent itself: a Job Object wait would also block on stragglers.
            // Stop remains live after stdout closes: some CLIs close their stream before exiting.
            // Sender closure is not a stop request; only a successfully sent signal is.
            let status = loop {
                let event = tokio::select! {
                    biased;
                    status = child.inner_mut().wait() => (Some(status), None, false),
                    stop = &mut krx, if !kill_sender_closed => (None, Some(stop), false),
                    _ = tx.closed(), if !receiver_closed => (None, None, true),
                };
                match event {
                    (Some(status), _, _) => break status,
                    (None, Some(Ok(())), _) => {
                        kill_sender_closed = true;
                        intentionally_stopped = true;
                        kill_tree(child.as_mut());
                    }
                    (None, Some(Err(_)), _) => kill_sender_closed = true,
                    (None, None, true) => {
                        receiver_closed = true;
                        intentionally_stopped = true;
                        kill_tree(child.as_mut());
                    }
                    (None, None, false) => unreachable!("wait or stop must complete"),
                }
            };
            let code = status.ok().and_then(|s| s.code());
            kill_tree(child.as_mut());
            if let Some(ap) = &detach {
                ap.hub.detach(&ap.run_id);
            }
            // A grandchild may still hold stderr open; never block exit on it.
            let stderr_tail = tokio::time::timeout(std::time::Duration::from_millis(250), err_task)
                .await
                .ok()
                .and_then(|r| r.ok())
                .unwrap_or_default();
            let _ = tx
                .send(AgentEvent::Exit {
                    code,
                    duration_ms: started.elapsed().as_millis() as u64,
                    stderr_tail,
                    termination: if intentionally_stopped {
                        Some(ExitTermination::Stopped)
                    } else {
                        code.is_none().then_some(ExitTermination::Unexpected)
                    },
                })
                .await;
        });
        Ok(RunHandle {
            events: rx,
            kill: Some(ktx),
            pid,
        })
    }
}

fn kill_tree(child: &mut dyn ChildWrapper) {
    let _ = child.start_kill();
}

/// A JSON-RPC message from the child that is a request (has `id` and `method`) or a response (has `id`, no `method`).
fn json_rpc(line: &str) -> Option<Value> {
    let t = line.trim_start();
    if !t.starts_with('{') || !t.contains("\"id\"") {
        return None;
    }
    let v: Value = crate::json_from_str(t).ok()?;
    (v.get("id").is_some()
        && (v.get("method").is_some() || v.get("result").is_some() || v.get("error").is_some()))
    .then_some(v)
}

type Stdin = Option<Arc<tokio::sync::Mutex<tokio::process::ChildStdin>>>;

async fn write_line(stdin: &Stdin, v: Value) {
    if let Some(w) = stdin {
        let mut w = w.lock().await;
        let _ = w.write_all(format!("{v}\n").as_bytes()).await;
        let _ = w.flush().await;
    }
}

/// Answer approval requests (Codex app-server) and drive the app-server handshake.
async fn handle_rpc(
    v: Value,
    stdin: &Stdin,
    approvals: &Option<Approvals>,
    codex_prompt: &Option<String>,
    tx: &mpsc::Sender<AgentEvent>,
) {
    let id = v["id"].clone();
    let Some(method) = v.get("method").and_then(Value::as_str) else {
        // Response. thread/start (id 2) returns the thread id; then start the turn.
        if id == json!(2) {
            if let (Some(prompt), Some(tid)) = (
                codex_prompt,
                v.pointer("/result/thread/id").and_then(Value::as_str),
            ) {
                let _ = tx
                    .send(AgentEvent::Session {
                        session_id: tid.into(),
                        model: String::new(),
                    })
                    .await;
                write_line(stdin, json!({"jsonrpc":"2.0","id":3,"method":"turn/start","params":{"threadId":tid,"input":[{"type":"text","text":prompt}]}})).await;
            }
        }
        return;
    };
    let params = v.get("params").cloned().unwrap_or_default();
    let is_v1 = matches!(method, "execCommandApproval" | "applyPatchApproval");
    let (tool, input) = match method {
        "item/commandExecution/requestApproval" => (
            "Bash",
            json!({"command": params.get("command").cloned().unwrap_or_default()}),
        ),
        "execCommandApproval" => {
            let cmd = params
                .get("command")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .unwrap_or_default();
            ("Bash", json!({"command": cmd}))
        }
        "item/fileChange/requestApproval" | "applyPatchApproval" => ("fileChange", params.clone()),
        _ => {
            write_line(
                stdin,
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"unsupported"}}),
            )
            .await;
            return;
        }
    };
    let Some(ap) = approvals.clone() else {
        write_line(stdin, json!({"jsonrpc":"2.0","id":id,"result":{"decision": if is_v1 {"denied"} else {"decline"}}})).await;
        return;
    };
    let stdin = stdin.clone();
    // Do not block the stdout pump while the human decides.
    tokio::spawn(async move {
        let d = ap.hub.request(&ap.run_id, tool, input).await;
        let decision = match (d, is_v1) {
            (Decision::Allow, false) => "accept",
            (Decision::AllowAlways, false) => "acceptForSession",
            (Decision::Deny, false) => "decline",
            (Decision::Allow, true) => "approved",
            (Decision::AllowAlways, true) => "approved_for_session",
            (Decision::Deny, true) => "denied",
        };
        write_line(
            &stdin,
            json!({"jsonrpc":"2.0","id":id,"result":{"decision":decision}}),
        )
        .await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1169: a one-shot run in `/` (or a link to it) never starts: its whole error is the one plain sentence.
    #[test]
    fn a_run_in_a_folder_that_holds_the_settings_never_starts() {
        let root = tempfile::tempdir().unwrap();
        let link = root.path().join("to-root");
        #[cfg(unix)]
        std::os::unix::fs::symlink("/", &link).unwrap();
        for dir in [PathBuf::from("/"), link]
            .into_iter()
            .filter(|d| d.exists())
        {
            let mut spec = AgentSpec::new("/no/such/agent");
            spec.cwd = Some(dir.clone());
            let err = AgentRun::spawn(&spec).err().expect("refused");
            assert_eq!(
                err.to_string(),
                crate::runfolder::REFUSED,
                "{}",
                dir.display()
            );
        }
        let mut spec = AgentSpec::new("/no/such/agent");
        spec.cwd = Some(root.path().to_path_buf());
        let err = AgentRun::spawn(&spec).err().expect("no such agent");
        assert_ne!(
            err.to_string(),
            crate::runfolder::REFUSED,
            "a plain folder is not refused"
        );
    }

    /// Grok's headless shape is not `-p`: the prompt goes on stdin under `--output-format plain`,
    /// never argv — fake-grok exits 2 on a `-p` argument, which is how the member turn stopped dead.
    #[test]
    fn a_grok_member_run_takes_its_prompt_on_stdin() {
        let spec = AgentSpec::for_cli("grok", "grok", "line one\nline two");
        assert_eq!(spec.args, ["--output-format", "plain"]);
        assert_eq!(spec.stdin.as_deref(), Some("line one\nline two"));
        assert!(spec.plain);
        let (args, stdin) = launch_args(&spec);
        assert_eq!(args, ["--output-format", "plain"]);
        assert_eq!(stdin.as_deref(), Some("line one\nline two"));
    }

    /// A Skip member run carries its CLI's never-ask flag; Ask and Auto keep the fail-closed
    /// defaults (a member run has no approval hub to route a prompt to).
    #[test]
    fn skip_member_runs_bypass_the_clis_own_permission_prompt() {
        use crate::approval::Mode;
        let skip = |kind, p| AgentSpec::for_cli(kind, p, "hi").with_permission(kind, Mode::Skip);
        assert_eq!(
            skip("claude", "c").args[..4],
            ["--permission-mode", "bypassPermissions", "-p", "hi"]
        );
        assert_eq!(
            skip("codex", "c").args[..5],
            ["exec", "-s", "danger-full-access", "--json", "hi"]
        );
        assert_eq!(skip("gemini", "g").args[..3], ["--yolo", "-p", "hi"]);
        // No known flag: Grok keeps its headless shape untouched.
        assert_eq!(skip("grok", "g").args, ["--output-format", "plain"]);
        for mode in [Mode::Ask, Mode::Auto] {
            assert_eq!(
                AgentSpec::for_cli("claude", "c", "hi")
                    .with_permission("claude", mode)
                    .args[0],
                "-p",
                "{mode:?} keeps the defaults"
            );
        }
    }
}
