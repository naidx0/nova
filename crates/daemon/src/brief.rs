//! `seqd brief <file.md> [--project <dir>] [--agent claude] [--program <path>] [--hold-minutes N] [--report <out.md>]
//! [--in-thread]: the lead's `seq` server gets its thread's scope env too — the MCP surface an app run pays.
//! [--config-dir <dir>] [--model <id>] [--effort <level>] [--json]`:
//! the walk-away run. A brief of at most 4 KB goes to the agent in the prompt, a longer one by path (so a whole plan or
//! document fits; `brief_prompt_for_file`), in a real session with the
//! harness tools (delegate, await, memory), the turn guard that keeps the lead open until its helpers finish, and held
//! approvals: a question nobody answers within the hold is denied, never allowed. One report is written at the end, saying
//! how it ended, what the helpers did, what is waiting for the person, and what it cost: the tokens of this run's sessions
//! (the lead and the helpers that ran in the same folder), read from the CLI's own logs under `--config-dir` (its default
//! home when not given), with the API-equivalent price when every model is priced. `--json` prints the report as JSON on
//! stdout instead of the report path. A brief that asks for an app ends with the app rule (`APP_RULE`, repo-to-app slice 2),
//! and the JSON's `app_url` is the local URL of the agent's `App:` line, null when there is none.
use futures::FutureExt;
use seq_mcp::{ApprovalAsk, Approver, Decision as McpDecision, LocalHarness};
use seq_providers::brief::{brief_prompt_for_file, report, report_json, BriefReport, BriefTokens};
use seq_providers::failover::{drive_outcome, Host};
use seq_providers::{AccountEnv, Decision, Session, SessionSpec};
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::control::{MAX_SETTLE_CHECKS, MAX_SETTLE_TIMEOUT_SECS};
use sequence_core::failover::Candidate;
use sequence_core::settle::{CheckEvidence, CheckStatus, RunStatus, SettleSummary};
use sequence_core::sync::Mutex;
use sequence_core::{AgentEvent, Store};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::{mpsc, oneshot};

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

/// The variable a CLI reads its config home from. Switching homes is the next spawn's env, never the CLI's own files.
/// `--mode ask|edits|auto|skip` (default ask): how the unattended run's questions are judged. Nobody answers a brief, so a
/// question that is asked is held and then denied; a benchmark that compares Nova with a CLI run on its own skip mode
/// passes `skip`, which runs everything.
fn brief_mode(args: &[String]) -> Result<Mode, String> {
    match flag(args, "--mode").as_deref() {
        None | Some("ask") => Ok(Mode::Ask),
        Some("edits") => Ok(Mode::Edits),
        Some("auto") => Ok(Mode::Auto),
        Some("skip") => Ok(Mode::Skip),
        Some(other) => Err(format!(
            "--mode must be ask, edits, auto or skip, not {other}"
        )),
    }
}

/// A brief run's environment text through the same builder an app run uses. `in_thread` says whether this run's `seq`
/// server serves the thread tools too; the facts and card are the thread's either way.
fn brief_environment(
    store: &Store,
    scope: &sequence_core::threadtools::Scope,
    depth: u32,
    in_thread: bool,
    with_card: bool,
) -> String {
    let thread_tools = in_thread.then_some(scope.read_only);
    if with_card {
        seq_mcp::environment_text(store, scope, seq_mcp::Caps::default(), depth, thread_tools)
    } else {
        seq_mcp::environment_notice(store, scope, seq_mcp::Caps::default(), depth, thread_tools)
    }
}

fn environment_store(db: impl AsRef<Path>) -> Result<Arc<Mutex<Store>>, String> {
    Store::open_read_only(db)
        .map(|store| Arc::new(Mutex::new(store)))
        .map_err(|e| e.to_string())
}

fn acp_where_block(
    store: Arc<Mutex<Store>>,
    scope: sequence_core::threadtools::Scope,
) -> seq_providers::WhereBlock {
    Arc::new(move || {
        store
            .lock()
            .ok()
            .and_then(|store| seq_mcp::thread::scope_block(&store, &scope, true))
    })
}

fn brief_scope(
    thread: i64,
    agent: &str,
    read_only: bool,
    on_its_own: bool,
) -> sequence_core::threadtools::Scope {
    sequence_core::threadtools::Scope {
        thread_id: thread,
        pilot: agent.to_string(),
        read_only,
        on_its_own,
    }
}

fn home_var(agent: &str) -> Option<&'static str> {
    match agent {
        "claude" => Some("CLAUDE_CONFIG_DIR"),
        "codex" => Some("CODEX_HOME"),
        "gemini" => Some("GEMINI_CLI_HOME"),
        _ => None,
    }
}

/// The account a brief runs on: `config_dir` when given (`--config-dir`), else the CLI's default home. The home goes in
/// the spawn's env explicitly, so the logs the report counts are the logs the CLI wrote.
fn account(agent: &str, config_dir: Option<&Path>) -> AccountEnv {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_default();
    let config_dir = config_dir
        .map(Path::to_path_buf)
        .unwrap_or_else(|| seq_accounts::default_home(agent, &home));
    let value = seq_accounts::home_value(agent, &config_dir);
    let env = home_var(agent)
        .map(|v| vec![(v.to_string(), value.to_string_lossy().into_owned())])
        .unwrap_or_default();
    AccountEnv {
        account_id: format!("default-{agent}"),
        provider: agent.into(),
        config_dir,
        env: env.into(),
    }
}

/// `canonicalize` on Windows gives a `\\?\` path. The CLI sees the plain one as its working folder and names its logs by
/// it (Claude's project slug), so the plain one is what the run is known by.
pub(crate) fn plain(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix("\\\\?\\") {
        Some(rest) => match rest.strip_prefix("UNC\\") {
            Some(unc) => PathBuf::from(format!("\\\\{unc}")),
            None => PathBuf::from(rest),
        },
        None => p,
    }
}

/// `--model` and `--effort` as the agent's CLI takes them (`providers.json`): nothing for an unsafe model id or an
/// effort that is not a level name, so the CLI falls back to its own default instead of failing on a flag.
fn model_args(agent: &str, model: Option<&str>, effort: Option<&str>) -> Vec<String> {
    let Some(p) = sequence_core::providers::registry().provider(agent) else {
        return vec![];
    };
    let level =
        |e: &str| !e.is_empty() && e.len() <= 16 && e.chars().all(|c| c.is_ascii_lowercase());
    match (model, effort) {
        (Some(m), e) => p.args(m, e),
        (None, Some(e)) if level(e) => p
            .effort_args
            .iter()
            .map(|a| a.replace("{effort}", e))
            .collect(),
        _ => vec![],
    }
}

/// What this run cost, from the logs the CLI wrote under the account's home: Claude's transcripts of the project's slug
/// folder, Codex's rollouts for the project folder, from `since` on. Helpers in the same folder are part of the run.
fn count_tokens(agent: &str, account: &AccountEnv, project: &Path, since: i64) -> BriefTokens {
    let (root, key) = match agent {
        "claude" => (
            seq_usage::LogRoot::claude(&account.account_id, &account.config_dir),
            seq_providers::claude::project_slug(project),
        ),
        "codex" => (
            seq_usage::LogRoot::codex(&account.account_id, &account.config_dir),
            project.to_string_lossy().into_owned(),
        ),
        _ => return BriefTokens::default(),
    };
    match seq_usage::run_tokens(
        &root,
        &seq_usage::RunFilter {
            project: &key,
            since,
        },
    ) {
        Ok(t) => BriefTokens {
            input: t.input,
            output: t.output,
            cache_read: t.cache_read,
            cache_write: t.cache_write,
            requests: t.requests,
            unpriced: t.unpriced,
            usd: t.usd,
        },
        Err(e) => {
            eprintln!("brief: the usage logs could not be read: {e}");
            BriefTokens::default()
        }
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn run_status(outcome: &seq_providers::failover::Outcome) -> RunStatus {
    use seq_providers::failover::Outcome;
    match outcome {
        Outcome::Finished => RunStatus::Finished,
        Outcome::Stopped => RunStatus::Stopped,
        Outcome::Failed(_) | Outcome::Limit(_) => RunStatus::Failed,
    }
}

/// The thread's stored status when a brief run ends: a stop is `stopped`, never `failed` or `done`.
fn thread_end(outcome: &seq_providers::failover::Outcome) -> sequence_core::store::ThreadStatus {
    use seq_providers::failover::Outcome;
    use sequence_core::store::ThreadStatus;
    match outcome {
        Outcome::Finished => ThreadStatus::Done,
        Outcome::Stopped => ThreadStatus::Stopped,
        Outcome::Failed(_) | Outcome::Limit(_) => ThreadStatus::Failed,
    }
}

fn settle_budget_error(gates: &[sequence_core::control::Gate]) -> Option<String> {
    if gates.len() > MAX_SETTLE_CHECKS {
        Some(format!(
            "Too many settle checks are configured; the maximum is {MAX_SETTLE_CHECKS}"
        ))
    } else if gates
        .iter()
        .fold(0u32, |sum, gate| sum.saturating_add(gate.timeout_secs))
        > MAX_SETTLE_TIMEOUT_SECS
    {
        Some(format!(
            "Settle checks exceed the {MAX_SETTLE_TIMEOUT_SECS} second total timeout budget"
        ))
    } else {
        None
    }
}

fn evidence_for_gate(
    gate: &sequence_core::control::Gate,
    run: &sequence_core::control::NewGateRun,
    persisted: Result<i64, String>,
) -> (CheckEvidence, Option<String>) {
    let status = sequence_core::settle::status_from_gate_run(run);
    match persisted {
        Ok(id) => (
            CheckEvidence {
                id: gate.id.clone(),
                name: gate.name.clone(),
                status,
                exit_code: run.exit_code,
                evidence_id: Some(format!("gate:{id}")),
                detail: (status != CheckStatus::Passed).then(|| run.output.clone()),
            },
            None,
        ),
        Err(error) => {
            let detail = format!("Check result could not be saved: {error}");
            (
                CheckEvidence {
                    id: gate.id.clone(),
                    name: gate.name.clone(),
                    status,
                    exit_code: run.exit_code,
                    evidence_id: None,
                    detail: Some(detail.clone()),
                },
                Some(detail),
            )
        }
    }
}

async fn after_event_drain<R, C, Run, Collect, Settle, SettleFuture, Output>(
    run: Run,
    collect: Collect,
    settle: Settle,
) -> Output
where
    Run: Future<Output = R>,
    Collect: Future<Output = C>,
    Settle: FnOnce(R, C) -> SettleFuture,
    SettleFuture: Future<Output = Output>,
{
    let (run_result, collected) = tokio::join!(run, collect);
    settle(run_result, collected).await
}

/// Where a brief's own usage goes: one row per `AgentEvent::Usage` in Nova's usage database, as a walk-away brief
/// (`RunClass::Brief`), so the cost matrix has a measured row for it. A failed write is reported once on stderr and never
/// fails the brief. (A failover to another provider mid-run keeps the first provider's label on later rows; the model
/// that was priced is the one the session reported.)
struct UsageTap {
    usage: seq_usage::Usage,
    provider: String,
    account_id: String,
    session_id: String,
    model: String,
    warned: bool,
}

impl UsageTap {
    /// Nova's usage database beside the store `db`: the app's own file when the store is the default one, a private one
    /// when `SEQUENCE_DB` points elsewhere.
    fn open(db: &Path, provider: &str, account_id: &str) -> Option<UsageTap> {
        let path = db.parent()?.join("usage.db");
        match seq_usage::Usage::open(path, jiff::tz::TimeZone::system()) {
            Ok(usage) => Some(UsageTap {
                usage,
                provider: provider.into(),
                account_id: account_id.into(),
                session_id: String::new(),
                model: String::new(),
                warned: false,
            }),
            Err(e) => {
                eprintln!(
                    "brief: the usage database could not be opened, this run is not recorded: {e}"
                );
                None
            }
        }
    }

    fn see(&mut self, event: &AgentEvent) {
        match event {
            AgentEvent::Session { session_id, model } => {
                self.session_id.clone_from(session_id);
                self.model.clone_from(model);
            }
            AgentEvent::Usage {
                input_tokens,
                output_tokens,
                cache_read_tokens,
                cache_creation_tokens,
                reasoning_tokens,
                calls,
                ..
            } => {
                let run = seq_usage::RunUsage {
                    provider: self.provider.clone(),
                    account_id: self.account_id.clone(),
                    session_id: self.session_id.clone(),
                    project: String::new(),
                    model: self.model.clone(),
                    ts: now_ms(),
                    input: *input_tokens,
                    output: *output_tokens,
                    cache_write: *cache_creation_tokens,
                    cache_read: *cache_read_tokens,
                    reasoning: *reasoning_tokens,
                    request_id: None,
                    task_class: seq_usage::RunClass::Brief,
                };
                if let Err(e) = self.usage.insert_turn(run, calls) {
                    if !self.warned {
                        self.warned = true;
                        eprintln!("brief: a usage row could not be stored: {e}");
                    }
                }
            }
            _ => {}
        }
    }
}

/// What [`collect_run_events`] reads off the events besides storing them: the usage tap, and the servers the agent's
/// steps name (for the report's own-connectors line).
#[derive(Default)]
struct Watch<'a> {
    tap: Option<UsageTap>,
    servers: Option<&'a Mutex<std::collections::BTreeMap<String, bool>>>,
}

async fn collect_run_events(
    store: &Store,
    run_id: &str,
    thread: i64,
    agent: &str,
    day: &str,
    mut rx: mpsc::Receiver<AgentEvent>,
    watch: Watch<'_>,
) -> (usize, Vec<String>) {
    let Watch { mut tap, servers } = watch;
    let (mut events, mut errors) = (0usize, Vec::new());
    while let Some(event) = rx.recv().await {
        events += 1;
        // The servers the agent's steps name (Devin titles its own connectors' calls), for the report.
        if let (Some(seen), AgentEvent::Step { label, .. }) = (servers, &event) {
            if let Some((name, waited)) = seq_providers::acp::step_server(label) {
                *seen.lock().unwrap().entry(name).or_default() |= waited;
            }
        }
        if let Some(tap) = tap.as_mut() {
            tap.see(&event);
        }
        if let Err(error) = store.record_run_event_id(run_id, thread, agent, day, &event) {
            errors.push(format!("An agent event could not be saved: {error}"));
        }
    }
    (events, errors)
}

async fn brief_settlement(
    store: &Store,
    thread: i64,
    run_id: &str,
    project: &Path,
    outcome: &seq_providers::failover::Outcome,
    mut missing: Vec<String>,
) -> (SettleSummary, bool, Option<String>) {
    let run_status = run_status(outcome);
    let key = project.to_string_lossy().into_owned();
    let mut checks = Vec::new();
    let gates = match store.gates(&key) {
        Ok(gates) => Some(
            gates
                .into_iter()
                .filter(|g| g.enabled && g.run_on_settle)
                .collect::<Vec<_>>(),
        ),
        Err(error) => {
            missing.push(format!(
                "Configured settle checks could not be read: {error}"
            ));
            None
        }
    };
    let gates = gates.unwrap_or_default();
    let budget_error = settle_budget_error(&gates);
    if let Some(detail) = &budget_error {
        missing.push(detail.clone());
    }
    if let Some(detail) = budget_error {
        checks.extend(gates.iter().map(|g| CheckEvidence {
            id: g.id.clone(),
            name: g.name.clone(),
            status: CheckStatus::NotRun,
            exit_code: None,
            evidence_id: None,
            detail: Some(detail.clone()),
        }));
    } else if run_status != RunStatus::Finished {
        let detail = match run_status {
            RunStatus::Stopped => "The run was stopped before checks could run",
            RunStatus::Failed => "The run failed before checks could run",
            _ => "The run is not finished",
        };
        checks.extend(gates.iter().map(|g| CheckEvidence {
            id: g.id.clone(),
            name: g.name.clone(),
            status: CheckStatus::NotRun,
            exit_code: None,
            evidence_id: None,
            detail: Some(detail.into()),
        }));
    } else {
        for gate in gates {
            let dir = project.to_path_buf();
            let run_gate = gate.clone();
            let run_result = tokio::task::spawn_blocking(move || {
                sequence_core::gatehook::run_settle_check(&dir, &run_gate)
            })
            .await;
            match run_result {
                Ok(Ok(run)) => {
                    let (evidence, save_error) = evidence_for_gate(
                        &gate,
                        &run,
                        store.gate_record_run_with_snapshot(
                            &key,
                            &run,
                            Some((&gate.name, &gate.command)),
                        ),
                    );
                    if let Some(error) = save_error {
                        missing.push(error);
                    }
                    checks.push(evidence);
                }
                Ok(Err(error)) => checks.push(CheckEvidence {
                    id: gate.id.clone(),
                    name: gate.name.clone(),
                    status: CheckStatus::CouldNotStart,
                    exit_code: None,
                    evidence_id: None,
                    detail: Some(error),
                }),
                Err(error) => checks.push(CheckEvidence {
                    id: gate.id.clone(),
                    name: gate.name.clone(),
                    status: CheckStatus::CouldNotStart,
                    exit_code: None,
                    evidence_id: None,
                    detail: Some(format!("Check runner failed: {error}")),
                }),
            }
        }
    }
    if checks.is_empty()
        && !missing
            .iter()
            .any(|m| m.starts_with("Configured settle checks could not be read:"))
    {
        missing.push("No enabled checks were explicitly opted in for run settlement".into());
    }
    let (claims, run_output, documents, run_evidence_missing) = match store
        .run_proof_snapshot(run_id, thread)
    {
        Ok(snapshot) => sequence_core::settle::run_evidence_from_snapshot(&snapshot, run_status),
        Err(error) => (
            Vec::new(),
            None,
            Vec::new(),
            vec![format!("Run evidence could not be read: {error}")],
        ),
    };
    missing.extend(run_evidence_missing);
    let summary = SettleSummary::build(run_status, checks, claims, missing)
        .with_documents(documents)
        .with_run_output(run_output);
    match store.record_settle_summary(thread, run_id, &summary) {
        Ok(_) => (summary, true, None),
        Err(error) => {
            let error = format!("Settle summary could not be saved: {error}");
            let mut missing = summary.missing_evidence.clone();
            missing.push(error.clone());
            let summary = SettleSummary::build(
                summary.run_status,
                summary.checks.clone(),
                summary.claims.clone(),
                missing,
            )
            .with_documents(summary.documents.clone())
            .with_run_output(summary.run_output.clone());
            (summary, false, Some(error))
        }
    }
}

fn settlement_markdown(
    summary: &SettleSummary,
    persisted: bool,
    persistence_error: Option<&str>,
) -> String {
    use sequence_core::settle::{CheckStatus, SettleVerdict};
    let verdict = match summary.verdict {
        SettleVerdict::Verified => "Verified",
        SettleVerdict::Failed => "Failed",
        SettleVerdict::Unverified => "Unverified",
    };
    let mut md = format!("\n## Checks and evidence\n\nSettlement: {verdict}\n");
    if summary.checks.is_empty() {
        if summary
            .missing_evidence
            .iter()
            .any(|m| m.starts_with("Configured settle checks could not be read:"))
        {
            md.push_str("Checks: configuration could not be read\n");
        } else {
            md.push_str("Checks: none opted in for run settlement\n");
        }
    }
    for check in &summary.checks {
        let state = match check.status {
            CheckStatus::Passed => "passed",
            CheckStatus::Failed => "failed",
            CheckStatus::TimedOut => "timed out",
            CheckStatus::CouldNotStart => "could not start",
            CheckStatus::OutputLimit => "output limit",
            CheckStatus::NotRun => "not run",
        };
        md.push_str(&format!(
            "- {}: {state}{}{}\n",
            check.name,
            check
                .exit_code
                .map(|n| format!(" (exit {n})"))
                .unwrap_or_default(),
            check
                .detail
                .as_ref()
                .map(|d| format!("; {d}"))
                .unwrap_or_default()
        ));
    }
    for note in &summary.missing_evidence {
        md.push_str(&format!("- Evidence note: {note}\n"));
    }
    if let Some(output) = &summary.run_output {
        md.push_str("\nRun output (unverified):\n\n");
        for line in output.text.lines() {
            md.push_str(&format!("> {line}\n"));
        }
        md.push_str(&format!("\n{}\n", output.detail));
    }
    md.push_str(&format!(
        "Summary saved: {}\n",
        if persisted { "yes" } else { "no" }
    ));
    if let Some(error) = persistence_error {
        md.push_str(&format!("Persistence error: {error}\n"));
    }
    md
}

/// The program for a helper of kind `agent`: `--program-for agent=path` (tests, a custom install), else the one found on this
/// computer, else the lead's own program.
fn program_of(overrides: &[(String, PathBuf)], agent: &str, lead: &(String, PathBuf)) -> PathBuf {
    if let Some((_, p)) = overrides.iter().find(|(a, _)| a == agent) {
        return p.clone();
    }
    if agent == lead.0 {
        return lead.1.clone();
    }
    seq_clis::detect()
        .into_iter()
        .find(|d| d.kind == agent)
        .map(|d| d.path)
        .unwrap_or_else(|| lead.1.clone())
}

/// The lead's host: its approvals go through the held hub, its open tasks are the harness's.
struct BriefHost {
    hub: Arc<ApprovalHub>,
    run_id: String,
    harness: Arc<LocalHarness>,
    thread: i64,
    denied: Arc<Mutex<Vec<String>>>,
}

/// Revoke approval and MCP access on every exit path, including failures before the event
/// collector can enter the normal drain-and-settle callback.
struct BriefRunCleanup<'a> {
    hub: Arc<ApprovalHub>,
    run_id: String,
    harness: Option<Arc<LocalHarness>>,
    socket_task: Option<tokio::task::JoinHandle<std::io::Result<()>>>,
    temp_dir: Option<PathBuf>,
    store: &'a Store,
    thread: i64,
    completed: bool,
}

impl BriefRunCleanup<'_> {
    fn revoke(&mut self) {
        if let Some(task) = self.socket_task.take() {
            task.abort();
        }
        self.hub.detach(&self.run_id);
        if let Some(harness) = self.harness.take() {
            harness.revoke_run(&self.run_id);
        }
    }

    fn complete(&mut self) {
        self.revoke();
        self.completed = true;
    }
}

impl Drop for BriefRunCleanup<'_> {
    fn drop(&mut self) {
        self.revoke();
        if let Some(dir) = self.temp_dir.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
        let _ = self.store.delete_kv(&Store::brief_pid_key(self.thread));
        if !self.completed {
            // A cancelled brief cannot run async settlement, but it must not leave a green or
            // running thread that a later consumer could mistake for completed work.
            let _ = self.store.set_status(self.thread, "failed");
        }
    }
}

#[async_trait::async_trait]
impl Host for BriefHost {
    async fn open(&self, _agent: &str, _program: &Path) -> Result<Box<dyn Session>, String> {
        Err("a brief run stays on one agent".into())
    }
    async fn approve(&self, tool: &str, input: serde_json::Value) -> Decision {
        self.approve_why(tool, input).await.0
    }
    /// Nobody is here: a call whose question waited out the hold is denied with how to carry on, not a bare "rejected".
    async fn approve_why(
        &self,
        tool: &str,
        input: serde_json::Value,
    ) -> (Decision, Option<String>) {
        let label = sequence_core::asks::label_for(tool, &input);
        let (d, why) = self.hub.request_why_text(&self.run_id, tool, input).await;
        if d == Decision::Deny {
            self.denied.lock().unwrap().push(label);
        }
        (d, why)
    }
    fn account_id(&self, agent: &str) -> String {
        format!("default-{agent}")
    }
    async fn candidates(&self, _current: &str) -> Vec<Candidate> {
        vec![]
    }
    async fn settle_open_tasks(&self) -> Option<Vec<sequence_core::runs::Settled>> {
        self.harness.settle_open_tasks(self.thread).await
    }
}

/// Runs the brief and returns the line for stdout: the report path, or with `--json` the report as JSON.
/// Install SIGTERM before marking the thread running so a stop sent as soon as the row appears is never lost.
#[cfg(unix)]
fn install_term_signal() -> Option<tokio::signal::unix::Signal> {
    use tokio::signal::unix::{signal, SignalKind};
    signal(SignalKind::terminate()).ok()
}

#[cfg(not(unix))]
fn install_term_signal() -> Option<()> {
    None
}

/// Ctrl-C or SIGTERM. A signal this process cannot listen for never fires, so it never stops a run by itself.
#[cfg(unix)]
async fn stop_signal(term: Option<tokio::signal::unix::Signal>) {
    if let Some(mut term) = term {
        tokio::select! {
            r = tokio::signal::ctrl_c() => {
                if r.is_err() {
                    term.recv().await;
                }
            }
            _ = term.recv() => {}
        }
        return;
    }
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}

#[cfg(not(unix))]
async fn stop_signal(_term: Option<()>) {
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}

pub async fn run(args: &[String], store: &Store, db: &Path) -> Result<String, String> {
    let file = args.first().filter(|a| !a.starts_with("--")).ok_or("usage: seqd brief <file.md> [--project <dir>] [--agent claude] [--program <path>] [--hold-minutes N] [--report <out.md>] [--config-dir <dir>] [--model <id>] [--effort <level>] [--mode ask|auto|skip] [--in-thread] [--json]")?;
    let mode = brief_mode(args)?;
    let text = std::fs::read_to_string(file).map_err(|e| format!("cannot read {file}: {e}"))?;
    if text.trim().is_empty() {
        return Err("The brief is empty.".into());
    }
    let brief_path = std::fs::canonicalize(file).map_err(|e| e.to_string())?;
    let project = plain(
        std::fs::canonicalize(flag(args, "--project").unwrap_or_else(|| ".".into()))
            .map_err(|e| format!("the project folder: {e}"))?,
    );
    let agent = flag(args, "--agent").unwrap_or_else(|| "claude".into());
    let config_dir = flag(args, "--config-dir").map(PathBuf::from);
    let lead_account = account(&agent, config_dir.as_deref());
    // No `--model`: the order a label names for the agent (Main's Settings default, then its first listed).
    let (model, effort) = sequence_core::groupchat::delegate_default(
        store,
        None,
        &agent,
        flag(args, "--model").as_deref(),
        flag(args, "--effort").as_deref(),
        false,
    );
    let lead_args = seq_providers::start_args(
        &agent,
        model_args(&agent, model.as_deref(), effort.as_deref()),
    );
    let json_out = args.iter().any(|a| a == "--json");
    // The app surface for a bench arm: the lead's `seq` server carries its thread's scope env (and for Codex and ACP
    // the server itself, which a plain brief does not inject), so the arm measures what an app run pays.
    let in_thread = args.iter().any(|a| a == "--in-thread");
    let started_ms = now_ms();
    let program = match flag(args, "--program") {
        Some(p) => PathBuf::from(p),
        None => seq_clis::detect()
            .into_iter()
            .find(|d| d.kind == agent)
            .map(|d| d.path)
            .ok_or_else(|| format!("{agent} is not installed (or pass --program <path>)"))?,
    };
    let hold_ms = flag(args, "--hold-minutes")
        .and_then(|m| m.parse::<f64>().ok())
        .map(|m| (m * 60_000.0) as u64)
        .unwrap_or(10 * 60_000);
    let overrides: Vec<(String, PathBuf)> = args
        .windows(2)
        .filter(|w| w[0] == "--program-for")
        .filter_map(|w| {
            w[1].split_once('=')
                .map(|(a, p)| (a.to_string(), PathBuf::from(p)))
        })
        .collect();
    let report_path = PathBuf::from(
        flag(args, "--report")
            .unwrap_or_else(|| format!("{}.report.md", file.trim_end_matches(".md"))),
    );

    // A brief killed from outside (a timeout, a kill) never settles its thread; the next brief does, by its pid record.
    if let Err(error) = store.settle_dead_briefs(
        sequence_core::process::pid_running,
        "This brief ended when its process was stopped from outside.",
    ) {
        eprintln!("could not settle the threads of stopped briefs: {error}");
    }
    let thread = store
        .create_thread_as(
            &format!("Brief: {file}"),
            &agent,
            None,
            "chat",
            project.to_str(),
        )
        .map_err(|e| e.to_string())?;
    store
        .set_kv(
            &Store::brief_pid_key(thread),
            &std::process::id().to_string(),
        )
        .map_err(|e| e.to_string())?;
    let run_id = sequence_core::runs::RunRegistry::default().run_id(thread, &agent);
    let (hub, mut asks) = ApprovalHub::new(mode);
    // Nobody is here: the question goes nowhere, and the hold denies it.
    tokio::spawn(async move { while asks.recv().await.is_some() {} });
    hub.set_run_held_with_mode(&run_id, hold_ms, mode);
    let mut cleanup = BriefRunCleanup {
        hub: hub.clone(),
        run_id: run_id.clone(),
        harness: None,
        socket_task: None,
        temp_dir: None,
        store,
        thread,
        completed: false,
    };
    if let Some(why) = sequence_core::workspace_rules::agent_barred(store, thread, &agent) {
        return Err(why);
    }

    // The harness: delegate and await for the lead, on a socket only this run can use.
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = std::env::temp_dir().join(format!("seqd-brief-{}", std::process::id()));
    cleanup.temp_dir = Some(dir.clone());
    private_dir(&dir).map_err(|e| e.to_string())?;
    let sock = dir.join("harness.sock");
    let denied: Arc<Mutex<Vec<String>>> = Arc::default();
    let approver: Approver = {
        let (hub, denied) = (hub.clone(), denied.clone());
        Arc::new(move |a: ApprovalAsk| {
            let (hub, denied) = (hub.clone(), denied.clone());
            async move {
                // Every run in a brief is nobody-home: one the hub has not met yet is held too, never left waiting.
                if !hub.is_held(&a.run_id) {
                    hub.set_run_held(&a.run_id, hold_ms);
                }
                let label = a.label.clone();
                match hub.request(&a.run_id, &a.tool, a.input).await {
                    Decision::Deny => {
                        // A helper's question that nobody answered is waiting for the person too.
                        denied.lock().unwrap().push(label);
                        McpDecision::Deny
                    }
                    _ => McpDecision::Allow,
                }
            }
            .boxed()
        })
    };
    let spawner: seq_mcp::Spawner = {
        let db = db.to_string_lossy().into_owned();
        let (program, exe, sock, hub, run_id, project, overrides, lead_agent, lead_home) = (
            program.clone(),
            exe.clone(),
            sock.clone(),
            hub.clone(),
            run_id.clone(),
            project.clone(),
            overrides.clone(),
            agent.clone(),
            config_dir.clone(),
        );
        Arc::new(move |sp: seq_mcp::Spawn| {
            let (program, exe, sock, hub, run_id, project, overrides, lead_agent, lead_home, db) = (
                program.clone(),
                exe.clone(),
                sock.clone(),
                hub.clone(),
                run_id.clone(),
                project.clone(),
                overrides.clone(),
                lead_agent.clone(),
                lead_home.clone(),
                db.clone(),
            );
            async move {
                // A helper is judged like its lead: held, never allowed by a nobody-home default.
                hub.inherit_run(&run_id, &sp.run_id);
                // The app surface carries it too: the helper's `seq` serves its own thread's tools, with the scope
                // its inherited pilot limits give it.
                let read_only = hub.run_read_only(&sp.run_id);
                let on_its_own = hub.run_on_its_own(&sp.run_id);
                let run_scope = brief_scope(sp.thread, &sp.agent, read_only, on_its_own);
                let scope = in_thread.then(|| {
                    sequence_core::connectors::thread_env(
                        sp.thread,
                        &sp.agent,
                        Some(db.as_str()),
                        read_only,
                        on_its_own,
                    )
                });
                // A helper of the lead's kind shares its home (and so its logs, where the report counts it).
                let home = lead_home.filter(|_| sp.agent == lead_agent);
                let prog = program_of(&overrides, &sp.agent, &(lead_agent, program));
                let mut spec = SessionSpec::new(prog, account(&sp.agent, home.as_deref()));
                // Full auto, as the app's runs; a read only helper reads by its CLI's own setting.
                spec.codes_elsewhere = hub.run_read_only(&sp.run_id);
                spec.cwd = project;
                spec.args = seq_providers::start_args(&sp.agent, sp.args);
                if sp.agent == "claude" {
                    let secret = sp
                        .run_secret
                        .as_deref()
                        .ok_or("managed child run has no MCP secret")?;
                    let mut config = seq_mcp::claude_mcp_config(
                        &exe.to_string_lossy(),
                        &sock.to_string_lossy(),
                        &sp.run_id,
                        sp.depth,
                    );
                    if let Some(env) = &scope {
                        config = seq_mcp::claude_mcp_config_with_env(
                            &config,
                            &env.iter()
                                .map(|(k, v)| (k.as_str(), v.as_str()))
                                .collect::<Vec<_>>(),
                        );
                    }
                    let config = seq_mcp::create_claude_mcp_config_file(&config, secret)
                        .map_err(|e| format!("cannot create private MCP config: {e}"))?;
                    spec.args.extend([
                        "--mcp-config".into(),
                        config.path().to_string_lossy().into_owned(),
                    ]);
                    let config = Arc::new(config);
                    spec.keepalive.push(config);
                } else {
                    // The `seq` server every helper gets, as a Claude helper does: with its thread's scope in
                    // `--in-thread`, plain otherwise.
                    {
                        let env = scope.unwrap_or_default();
                        spec.mcp_servers.push(seq_providers::McpServerSpec {
                            name: "seq".into(),
                            command: exe.clone(),
                            args: vec![
                                "mcp".into(),
                                "--socket".into(),
                                sock.to_string_lossy().into_owned(),
                                "--run".into(),
                                sp.run_id.clone(),
                                "--depth".into(),
                                sp.depth.to_string(),
                            ],
                            env,
                        });
                    }
                    if let Some(secret) = sp.run_secret.as_deref() {
                        if let Some(mcp) = spec.mcp_servers.iter_mut().find(|m| m.name == "seq") {
                            mcp.env.push(("SEQ_RUN_TOKEN".into(), secret.into()));
                        }
                    }
                }
                let transport = seq_providers::transport_for(&sp.agent);
                if transport != seq_providers::Transport::ClaudeStreamJson {
                    let environment = environment_store(&db)?;
                    {
                        let store = environment.lock().unwrap();
                        spec.instructions = Some(brief_environment(
                            &store,
                            &run_scope,
                            sp.depth,
                            in_thread,
                            transport != seq_providers::Transport::Acp,
                        ));
                    }
                    if transport == seq_providers::Transport::Acp {
                        spec.where_block = Some(acp_where_block(environment, run_scope));
                    }
                }
                // The helper's slot at its real depth (ticket 1054): the reserve keeps one free for its own helpers.
                let slot = sequence_core::agent_slots::global()
                    .acquire(thread, sp.depth)
                    .await;
                spec.keepalive.push(Arc::new(slot));
                seq_providers::open(spec).await.map_err(|e| e.to_string())
            }
            .boxed()
        })
    };
    let harness_store = Store::open(db).map_err(|e| e.to_string())?;
    let harness = LocalHarness::new(harness_store, approver, spawner, seq_mcp::DEFAULT_MAX_DEPTH);
    harness.require_managed_runs();
    harness.bind_run(&run_id, thread);
    let run_secret = harness
        .run_secret_for(&run_id)
        .ok_or_else(|| "brief run could not register its MCP secret".to_string())?;
    cleanup.harness = Some(harness.clone());
    {
        let (sock, h) = (sock.clone(), harness.clone());
        let hd: Arc<dyn seq_mcp::Harness> = Arc::new(h);
        cleanup.socket_task = Some(tokio::spawn(async move {
            seq_mcp::serve_socket(&sock, hd).await
        }));
    }
    for _ in 0..100 {
        if sock.exists() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }

    let thread_scope = in_thread.then(|| {
        sequence_core::connectors::thread_env(
            thread,
            &agent,
            Some(db.to_string_lossy().as_ref()),
            false,
            false,
        )
    });
    let mut spec = SessionSpec::new(program.clone(), lead_account.clone());
    spec.cwd = project.clone();
    spec.args = lead_args;
    // Full auto, as the app's runs; a read only lead reads by its CLI's own setting.
    spec.codes_elsewhere = hub.run_read_only(&run_id);
    let transport = seq_providers::transport_for(&agent);
    if transport != seq_providers::Transport::ClaudeStreamJson {
        let run_scope = brief_scope(thread, &agent, false, false);
        let environment = environment_store(db)?;
        {
            let environment_store = environment.lock().unwrap();
            spec.instructions = Some(brief_environment(
                &environment_store,
                &run_scope,
                0,
                in_thread,
                transport != seq_providers::Transport::Acp,
            ));
        }
        if transport == seq_providers::Transport::Acp {
            spec.where_block = Some(acp_where_block(environment, run_scope));
        }
    }
    if let Ok(root) = std::fs::canonicalize(&project) {
        hub.set_run_root(&run_id, root);
    }
    if agent == "claude" {
        // Claude Code keeps an original to compare against in its own scratchpad: a copy there is no edit outside the
        // folder.
        hub.set_run_scratch(&run_id, seq_providers::claude::scratch_root(&project));
        let mut config =
            seq_mcp::claude_mcp_config(&exe.to_string_lossy(), &sock.to_string_lossy(), &run_id, 0);
        if let Some(env) = &thread_scope {
            config = seq_mcp::claude_mcp_config_with_env(
                &config,
                &env.iter()
                    .map(|(k, v)| (k.as_str(), v.as_str()))
                    .collect::<Vec<_>>(),
            );
        }
        let config = seq_mcp::create_claude_mcp_config_file(&config, &run_secret)
            .map_err(|e| format!("cannot create private MCP config: {e}"))?;
        spec.args.extend([
            "--mcp-config".into(),
            config.path().to_string_lossy().into_owned(),
        ]);
        let config = Arc::new(config);
        spec.keepalive.push(config);
    } else {
        // Codex and ACP get the same `seq` server as Claude (Nov 20: a plain brief gave them none, so a Devin Pilot spent
        // its run looking for Nova's tools), with the thread's scope in `--in-thread`.
        let mut env = thread_scope.clone().unwrap_or_default();
        env.push(("SEQ_RUN_TOKEN".into(), run_secret.clone()));
        spec.mcp_servers.push(seq_providers::McpServerSpec {
            name: "seq".into(),
            command: exe.clone(),
            args: vec![
                "mcp".into(),
                "--socket".into(),
                sock.to_string_lossy().into_owned(),
                "--run".into(),
                run_id.clone(),
                "--depth".into(),
                "0".into(),
            ],
            env,
        });
    }
    let prompt = brief_prompt_for_file(&text, &brief_path, &project);
    if let Err(error) = store.add_run_message(&run_id, thread, "user", "text", &prompt) {
        let error = format!("could not save brief input: {error}");
        let _ = store.set_status(thread, "failed");
        cleanup.revoke();
        let _ = brief_settlement(
            store,
            thread,
            &run_id,
            &project,
            &seq_providers::failover::Outcome::Failed(error.clone()),
            vec![error.clone()],
        )
        .await;
        cleanup.complete();
        return Err(error);
    }
    // The lead's slot at depth 0, leaving the reserve its helpers and theirs need (ticket 1054).
    spec.keepalive.push(Arc::new(
        sequence_core::agent_slots::global()
            .acquire(thread, 0)
            .await,
    ));
    // The servers Nova gave the lead (its own `seq`, which Claude gets through --mcp-config, and any in the spec): the
    // report lists only the others.
    let given: Vec<String> = spec
        .mcp_servers
        .iter()
        .map(|m| m.name.clone())
        .chain(["seq".to_string()])
        .collect();
    let mut session = match seq_providers::open(spec).await {
        Ok(session) => session,
        Err(error) => {
            let error = format!("cannot start {}: {error}", program.display());
            let _ = store.set_status(thread, "failed");
            cleanup.revoke();
            let _ = brief_settlement(
                store,
                thread,
                &run_id,
                &project,
                &seq_providers::failover::Outcome::Failed(error.clone()),
                vec![error.clone()],
            )
            .await;
            cleanup.complete();
            return Err(error);
        }
    };

    let term_signal = install_term_signal();
    if let Err(error) = store.set_status(thread, "running") {
        cleanup.revoke();
        session.close().await;
        let error = format!("could not mark the brief run as running: {error}");
        let _ = store.set_status(thread, "failed");
        let _ = brief_settlement(
            store,
            thread,
            &run_id,
            &project,
            &seq_providers::failover::Outcome::Failed(error.clone()),
            vec![error.clone()],
        )
        .await;
        cleanup.complete();
        return Err(error);
    }
    let host = BriefHost {
        hub: hub.clone(),
        run_id: run_id.clone(),
        harness: harness.clone(),
        thread,
        denied: denied.clone(),
    };
    let started = Instant::now();
    let (tx, rx) = mpsc::channel::<AgentEvent>(256);
    let (stop_tx, mut stop) = oneshot::channel::<()>();
    // A brief told to stop (Ctrl-C, or SIGTERM from `timeout` or a supervisor) stops its turn and settles like a Stop, so
    // its thread never stays "running" (Nov 20: a timed-out Devin brief did). The sender lives in this task until then.
    let on_signal = tokio::spawn(async move {
        stop_signal(term_signal).await;
        let _ = stop_tx.send(());
    });
    let day = crate::day();
    let run = async {
        let done = drive_outcome(&host, session, &agent, &prompt, None, &tx, &mut stop).await;
        drop(tx);
        done
    };
    let tap = UsageTap::open(db, &agent, &lead_account.account_id);
    let servers = Mutex::new(std::collections::BTreeMap::<String, bool>::new());
    let collect = collect_run_events(
        store,
        &run_id,
        thread,
        &agent,
        &day,
        rx,
        Watch {
            tap,
            servers: Some(&servers),
        },
    );
    let settle_hub = hub.clone();
    let settle_run_id = run_id.clone();
    let settle_project = project.clone();
    let settle_store = store;
    let settle_harness = harness.clone();
    let ((reply, outcome), events, (summary, persisted, persistence_error)) = after_event_drain(
        run,
        collect,
        move |(reply, outcome), (events, mut settlement_errors)| async move {
            settle_hub.detach(&settle_run_id);
            settle_harness.finish_run(&settle_run_id).await;
            if let Err(error) = settle_store.set_status(thread, thread_end(&outcome).as_str()) {
                settlement_errors.push(format!("The thread status could not be saved: {error}"));
            }
            let settlement = brief_settlement(
                settle_store,
                thread,
                &settle_run_id,
                &settle_project,
                &outcome,
                settlement_errors,
            )
            .await;
            ((reply, outcome), events, settlement)
        },
    )
    .await;
    on_signal.abort();
    cleanup.complete();
    let (sub_done, sub_failed) = harness.task_counts();
    let unanswered = denied.lock().unwrap().clone();
    // A second before the start: the CLI stamps its log lines from the same clock, with no skew to allow for, but a
    // whole-second timestamp of the first line can land just before a millisecond start.
    let tokens = count_tokens(&agent, &lead_account, &project, started_ms - 1_000);
    let brief_report = BriefReport {
        agent,
        project: project.display().to_string(),
        outcome,
        reply,
        seconds: started.elapsed().as_secs(),
        events,
        sub_done,
        sub_failed,
        unanswered,
        tokens,
        own_servers: servers
            .into_inner()
            .unwrap_or_default()
            .into_iter()
            .filter(|(name, _)| !given.contains(name))
            .collect(),
    };
    let mut md = report(&brief_report);
    md.push_str(&settlement_markdown(
        &summary,
        persisted,
        persistence_error.as_deref(),
    ));
    std::fs::write(&report_path, md)
        .map_err(|e| format!("cannot write {}: {e}", report_path.display()))?;
    if json_out {
        let mut j = report_json(&brief_report);
        j["report_path"] = serde_json::Value::String(report_path.display().to_string());
        return Ok(j.to_string());
    }
    Ok(report_path.display().to_string())
}

#[cfg(all(test, unix))]
mod settlement_tests {
    use super::*;
    use seq_mcp::Harness;
    use sequence_core::control::Gate;
    use sequence_core::settle::{CheckStatus, SettleVerdict};

    #[tokio::test]
    async fn run_cleanup_revokes_approval_and_mcp_artifact_access() {
        let cleanup_store = Store::memory_db().unwrap();
        let thread = cleanup_store
            .create_thread("cleanup", "claude", None)
            .unwrap();
        let approver: Approver = Arc::new(|_| async { McpDecision::Deny }.boxed());
        let spawner: seq_mcp::Spawner = Arc::new(|_| async { Err("unused".to_string()) }.boxed());
        let harness = LocalHarness::new(
            Store::memory_db().unwrap(),
            approver,
            spawner,
            seq_mcp::DEFAULT_MAX_DEPTH,
        );
        let run_id = "brief-cleanup-run";
        harness.bind_run(run_id, thread);
        let (hub, _asks) = ApprovalHub::new(Mode::Ask);
        let (tx, _rx) = mpsc::channel(1);
        hub.attach(run_id, tx);
        drop(BriefRunCleanup {
            hub: hub.clone(),
            run_id: run_id.into(),
            harness: Some(harness.clone()),
            socket_task: None,
            temp_dir: None,
            store: &cleanup_store,
            thread,
            completed: false,
        });
        assert_eq!(
            cleanup_store.thread(thread).unwrap().unwrap().status,
            "failed"
        );
        assert!(
            !hub.post(
                run_id,
                AgentEvent::Widget {
                    kind: "checklist".into(),
                    data: serde_json::json!({}),
                },
            )
            .await
        );
        assert!(harness
            .artifact(
                &seq_mcp::Caller {
                    run_id: run_id.into(),
                    depth: 0,
                },
                seq_mcp::ArtifactArgs {
                    id: None,
                    title: Some("late".into()),
                    kind: "html".into(),
                    content: "<p>late</p>".into(),
                    open: false,
                },
            )
            .await
            .is_err());
    }

    #[tokio::test]
    async fn brief_event_collector_associates_rows_and_surfaces_write_errors() {
        let store = Store::memory_db().unwrap();
        let thread = store.create_thread("brief proof", "claude", None).unwrap();
        let run_id = "brief-run-proof";
        let input = store
            .add_run_message(run_id, thread, "user", "text", "current brief")
            .unwrap();
        let (tx, rx) = mpsc::channel(4);
        tx.send(AgentEvent::Text {
            delta: "finished reply".into(),
            phase: None,
        })
        .await
        .unwrap();
        drop(tx);
        let (events, errors) =
            collect_run_events(&store, run_id, thread, "claude", "d0", rx, Watch::default()).await;
        assert_eq!(events, 1);
        assert!(errors.is_empty());
        let proof = store.run_proof_snapshot(run_id, thread).unwrap();
        assert_eq!(proof.messages.len(), 2);
        assert_eq!(proof.messages[0].id, input);
        let (summary, persisted, _) = brief_settlement(
            &store,
            thread,
            run_id,
            Path::new("/"),
            &seq_providers::failover::Outcome::Finished,
            Vec::new(),
        )
        .await;
        assert!(persisted);
        assert!(summary.claims.is_empty());
        assert_eq!(summary.run_output.as_ref().unwrap().text, "finished reply");
        assert_eq!(
            summary.verdict,
            sequence_core::settle::SettleVerdict::Unverified
        );

        let (tx, rx) = mpsc::channel(1);
        tx.send(AgentEvent::Error {
            message: "unpersistable thread".into(),
        })
        .await
        .unwrap();
        drop(tx);
        let (events, errors) = collect_run_events(
            &store,
            run_id,
            thread + 1000,
            "claude",
            "d0",
            rx,
            Watch::default(),
        )
        .await;
        assert_eq!(events, 1, "the collector drains even after a write error");
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("An agent event could not be saved"));
        assert_eq!(
            store
                .run_proof_snapshot(run_id, thread)
                .unwrap()
                .messages
                .len(),
            2
        );
    }

    struct Temp(PathBuf);
    impl Temp {
        fn new(tag: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("seqd-brief-settle-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(std::fs::canonicalize(path).unwrap())
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn setup(
        project: &Path,
        id: &str,
        mode: &str,
        enabled: bool,
        opt_in: bool,
        timeout: u32,
    ) -> (Store, i64, Gate) {
        let store = Store::memory_db().unwrap();
        let thread = store.create_thread("brief test", "claude", None).unwrap();
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-settle-check.py");
        let gate = Gate {
            id: id.into(),
            name: format!("fixture {mode}"),
            event: "push".into(),
            branch: "*".into(),
            command: format!("python3 '{}' {mode}", fixture.display()),
            timeout_secs: timeout,
            blocking: false,
            enabled,
            run_on_settle: opt_in,
        };
        store.gate_put(&project.to_string_lossy(), &gate).unwrap();
        (store, thread, gate)
    }

    async fn settle(
        store: &Store,
        thread: i64,
        id: &str,
        project: &Path,
        outcome: seq_providers::failover::Outcome,
    ) -> (SettleSummary, bool, Option<String>) {
        brief_settlement(store, thread, id, project, &outcome, Vec::new()).await
    }

    #[tokio::test]
    async fn opted_in_pass_and_failure_are_run_and_persisted_as_gate_evidence() {
        for (mode, expected) in [("pass", CheckStatus::Passed), ("fail", CheckStatus::Failed)] {
            let project = Temp::new(mode);
            let (store, thread, gate) = setup(&project.0, mode, mode, true, true, 2);
            let (summary, persisted, error) = settle(
                &store,
                thread,
                "run-1",
                &project.0,
                seq_providers::failover::Outcome::Finished,
            )
            .await;
            assert!(persisted, "{error:?}");
            assert_eq!(summary.checks[0].status, expected);
            assert!(summary.checks[0]
                .evidence_id
                .as_deref()
                .unwrap()
                .starts_with("gate:"));
            if expected == CheckStatus::Failed {
                assert!(summary.checks[0]
                    .detail
                    .as_deref()
                    .unwrap()
                    .contains("fixture failed"));
            }
            assert_eq!(
                store
                    .gate_runs(&project.0.to_string_lossy(), 10)
                    .unwrap()
                    .len(),
                1
            );
            assert_eq!(
                store
                    .settle_summary(thread, "run-1")
                    .unwrap()
                    .unwrap()
                    .summary,
                summary
            );
            assert_eq!(gate.id, mode);
        }
    }

    #[tokio::test]
    async fn settle_timeout_is_bounded_and_recorded() {
        let project = Temp::new("timeout");
        let (store, thread, _) = setup(&project.0, "timeout", "timeout", true, true, 1);
        let (summary, persisted, _) = settle(
            &store,
            thread,
            "run-timeout",
            &project.0,
            seq_providers::failover::Outcome::Finished,
        )
        .await;
        assert!(persisted);
        assert_eq!(summary.checks[0].status, CheckStatus::TimedOut);
        assert!(summary.checks[0].evidence_id.is_some());
    }

    #[tokio::test]
    async fn oversized_check_output_is_capped_and_reported() {
        let project = Temp::new("output-limit");
        let (store, thread, _) = setup(&project.0, "output-limit", "output-limit", true, true, 2);
        let (summary, persisted, _) = settle(
            &store,
            thread,
            "run-output",
            &project.0,
            seq_providers::failover::Outcome::Finished,
        )
        .await;
        assert!(persisted);
        assert_eq!(summary.checks[0].status, CheckStatus::OutputLimit);
        assert!(summary.checks[0]
            .detail
            .as_deref()
            .unwrap()
            .contains("output exceeded"));
        assert!(
            store.gate_runs(&project.0.to_string_lossy(), 10).unwrap()[0]
                .output
                .len()
                <= 8000
        );
    }

    #[tokio::test]
    async fn disabled_unopted_and_wrong_project_gates_do_not_run() {
        for (tag, enabled, opted) in [("disabled", false, true), ("unopted", true, false)] {
            let project = Temp::new(tag);
            let (store, thread, _) = setup(&project.0, tag, "fail", enabled, opted, 2);
            let (summary, persisted, _) = settle(
                &store,
                thread,
                "run-no-gate",
                &project.0,
                seq_providers::failover::Outcome::Finished,
            )
            .await;
            assert!(persisted);
            assert!(summary.checks.is_empty());
            assert_eq!(summary.verdict, SettleVerdict::Unverified);
            assert!(store
                .gate_runs(&project.0.to_string_lossy(), 10)
                .unwrap()
                .is_empty());
        }
        let actual = Temp::new("exact-key");
        let other = actual.0.with_file_name("different-spelling");
        let (store, thread, _) = setup(&other, "wrong-key", "fail", true, true, 2);
        let (summary, persisted, _) = settle(
            &store,
            thread,
            "run-exact",
            &actual.0,
            seq_providers::failover::Outcome::Finished,
        )
        .await;
        assert!(persisted);
        assert!(summary.checks.is_empty());
        assert!(store
            .gate_runs(&other.to_string_lossy(), 10)
            .unwrap()
            .is_empty());
    }

    /// A brief run someone stopped is stored `stopped`, as a chat turn's is; finished is `done`, the rest `failed`.
    #[test]
    fn a_stopped_brief_run_is_stored_stopped() {
        use seq_providers::failover::Outcome;
        for (outcome, want) in [
            (Outcome::Finished, "done"),
            (Outcome::Stopped, "stopped"),
            (Outcome::Failed("x".into()), "failed"),
            (Outcome::Limit("x".into()), "failed"),
        ] {
            assert_eq!(thread_end(&outcome).as_str(), want, "{outcome:?}");
        }
    }

    #[tokio::test]
    async fn failed_or_stopped_runs_never_run_configured_checks() {
        for (tag, outcome, expected) in [
            (
                "failed",
                seq_providers::failover::Outcome::Failed("fixture".into()),
                RunStatus::Failed,
            ),
            (
                "stopped",
                seq_providers::failover::Outcome::Stopped,
                RunStatus::Stopped,
            ),
        ] {
            let project = Temp::new(tag);
            let (store, thread, _) = setup(&project.0, tag, "fail", true, true, 2);
            let (summary, persisted, _) =
                settle(&store, thread, "run-nonfinish", &project.0, outcome).await;
            assert!(persisted);
            assert_eq!(summary.run_status, expected);
            assert_eq!(summary.checks[0].status, CheckStatus::NotRun);
            assert!(store
                .gate_runs(&project.0.to_string_lossy(), 10)
                .unwrap()
                .is_empty());
        }
    }

    #[tokio::test]
    async fn summary_write_failure_is_reported_and_downgrades_summary() {
        let project = Temp::new("persist-fail");
        let (store, thread, _) = setup(&project.0, "persist-fail", "pass", true, true, 2);
        let long_id = "r".repeat(201);
        let (summary, persisted, error) = settle(
            &store,
            thread,
            &long_id,
            &project.0,
            seq_providers::failover::Outcome::Finished,
        )
        .await;
        assert!(!persisted);
        assert!(error.as_deref().unwrap().contains("could not be saved"));
        assert_eq!(summary.verdict, SettleVerdict::Unverified);
        assert!(summary
            .missing_evidence
            .iter()
            .any(|m| m.contains("could not be saved")));
    }

    #[test]
    fn gate_record_write_failure_has_no_evidence_reference() {
        let project = Temp::new("gate-persist-fail");
        let (_store, _thread, gate) = setup(&project.0, "gate-persist-fail", "pass", true, true, 2);
        let run = sequence_core::gatehook::run_settle_check(&project.0, &gate).unwrap();
        let (check, missing) =
            evidence_for_gate(&gate, &run, Err("fixture database failure".into()));
        assert_eq!(check.status, CheckStatus::Passed);
        assert!(check.evidence_id.is_none());
        assert!(check
            .detail
            .as_deref()
            .unwrap()
            .contains("could not be saved"));
        assert!(missing.unwrap().contains("fixture database failure"));
    }

    #[test]
    fn settlement_budget_rejects_count_and_aggregate_timeout_overages() {
        let project = Temp::new("budget");
        let (_store, _thread, gate) = setup(&project.0, "budget", "pass", true, true, 2);
        assert!(
            settle_budget_error(&vec![gate.clone(); MAX_SETTLE_CHECKS + 1])
                .unwrap()
                .contains("Too many")
        );
        let slow = Gate {
            timeout_secs: MAX_SETTLE_TIMEOUT_SECS,
            ..gate
        };
        assert!(settle_budget_error(&[slow.clone(), slow])
            .unwrap()
            .contains("total timeout budget"));
    }

    #[tokio::test]
    async fn settlement_callback_waits_until_event_receiver_drains() {
        use std::sync::atomic::{AtomicBool, Ordering};

        let (tx, mut rx) = mpsc::channel::<()>(2);
        let collect = async move {
            let mut events = 0;
            while rx.recv().await.is_some() {
                events += 1;
            }
            events
        };
        let started = Arc::new(AtomicBool::new(false));
        let callback_started = started.clone();
        let task = tokio::spawn(after_event_drain(
            async { "finished" },
            collect,
            move |outcome, event_count| async move {
                assert_eq!(outcome, "finished");
                assert_eq!(event_count, 1);
                callback_started.store(true, Ordering::SeqCst);
            },
        ));
        tx.send(()).await.unwrap();
        tokio::task::yield_now().await;
        assert!(!started.load(Ordering::SeqCst));
        drop(tx);
        task.await.unwrap();
        assert!(started.load(Ordering::SeqCst));
    }
}

/// A folder only this user can open, for a harness socket: made `0700`, and refused when it already exists with
/// another owner or looser rights (its name is the pid, so a neighbour on a shared `/tmp` could have made it first).
pub(crate) fn private_dir(dir: &std::path::Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt};
        // No group or other rights and a file we can make in it: the folder is this user's (root aside).
        match std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
        {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
        let m = std::fs::symlink_metadata(dir)?;
        let probe = dir.join(".probe");
        if !m.is_dir()
            || m.mode() & 0o077 != 0
            || std::fs::File::create(&probe)
                .and_then(|_| std::fs::remove_file(&probe))
                .is_err()
        {
            return Err(std::io::Error::other(format!(
                "{} is not a private folder of this user",
                dir.display()
            )));
        }
        Ok(())
    }
    #[cfg(not(unix))]
    std::fs::create_dir_all(dir)
}

#[cfg(test)]
mod private_dir_tests {
    /// Gemini CLI's home variable names the folder that holds `.gemini`: a brief on the default `~/.gemini` hands it
    /// `~`, never `~/.gemini` (where Gemini would look in `~/.gemini/.gemini` and run signed out).
    #[test]
    fn a_gemini_brief_hands_the_cli_the_folder_that_holds_dot_gemini() {
        let home = std::path::PathBuf::from("/h");
        let a = super::account("gemini", Some(&home.join(".gemini")));
        let got: Vec<(String, String)> = a
            .env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        assert_eq!(got, vec![("GEMINI_CLI_HOME".to_string(), "/h".to_string())]);
        let c = super::account("codex", Some(&home.join(".codex")));
        let got: Vec<String> = c.env.iter().map(|(_, v)| v.to_string()).collect();
        let want = home.join(".codex").to_string_lossy().into_owned();
        assert_eq!(
            got,
            vec![want],
            r"the folder itself (/h/.codex; /h\.codex on Windows)"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_harness_folder_is_private_or_refused() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let root =
            std::env::temp_dir().join(format!("seqd-private-dir-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir(&root).unwrap();
        let fresh = root.join("seqd-brief-1");
        super::private_dir(&fresh).unwrap();
        assert_eq!(fresh.metadata().unwrap().mode() & 0o777, 0o700);
        // Positive control: the same private folder again is fine.
        super::private_dir(&fresh).unwrap();
        // A folder that already exists with room for others is not ours to use.
        let loose = root.join("seqd-brief-2");
        std::fs::create_dir(&loose).unwrap();
        std::fs::set_permissions(&loose, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(super::private_dir(&loose).is_err());
        // Nor is a symlink standing in for it.
        let link = root.join("seqd-brief-3");
        std::os::unix::fs::symlink(&fresh, &link).unwrap();
        assert!(super::private_dir(&link).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod brief_mode_tests {
    use sequence_core::approval::Mode;

    #[test]
    fn brief_mode_defaults_to_ask_and_refuses_unknown_values() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(super::brief_mode(&a(&["b.md"])).unwrap(), Mode::Ask);
        assert_eq!(
            super::brief_mode(&a(&["b.md", "--mode", "skip"])).unwrap(),
            Mode::Skip
        );
        assert_eq!(
            super::brief_mode(&a(&["b.md", "--mode", "auto"])).unwrap(),
            Mode::Auto
        );
        assert!(super::brief_mode(&a(&["b.md", "--mode", "yolo"])).is_err());
    }
}
