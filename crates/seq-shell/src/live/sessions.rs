//! Sessions: the ways a run opens one and the parts of its spec, warm sessions kept, parked, taken over and closed, and
//! the identity a resume must match.
use super::*;

impl Live {
    /// A chat session's harness identity serves `run_id` from now until [`Live::close_identity`]: its calls are accepted
    /// (with its secret) and are that turn's calls.
    pub(super) fn open_identity(&self, identity: &str, run_id: &str) {
        self.fences
            .guard()
            .insert(identity.into(), Arc::new(RunFence::default()));
        self.aliases.guard().insert(identity.into(), run_id.into());
    }

    /// The turn on a chat session ended: refuse new harness calls from it and wait for the accepted ones, as a run's own
    /// fence does before settlement. Its secret stays while the session is warm.
    pub(super) async fn close_identity(&self, identity: &str) {
        let fence = self.fences.guard().remove(identity);
        if let Some(fence) = fence {
            fence.revoke();
            fence.wait_drained().await;
        }
        self.aliases.guard().remove(identity);
    }

    /// The chat session is gone: forget its harness identity and secret.
    pub(super) fn release_identity(&self, identity: &str) {
        if let Some(fence) = self.fences.guard().remove(identity) {
            fence.revoke();
        }
        self.aliases.guard().remove(identity);
        self.secrets.guard().remove(identity);
        self.connector_runs.guard().remove(identity);
        self.connector_tokens.guard().retain(
            |_, scope| !matches!(scope, TokenScope::Connector { run_id: r, .. } if r == identity),
        );
    }

    /// The thread's warm session for `key`, serving `run_id` from now on; `None` when there is none to reuse. A warm
    /// session of the thread with another key, one idle too long, and one whose process ended are closed on the way.
    pub(super) async fn take_warm(
        &self,
        key: &crate::sessions::Key,
        run_id: &str,
        resume: Option<ResumeContext>,
    ) -> Option<OpenedSession> {
        let taken = self.sessions.take(key, std::time::Instant::now());
        self.close_warm(taken.close).await;
        let mut warm = taken.hit?;
        // What the CLI said while it waited. Usage of its last turn is repeated in this one; an exit, an error, an end
        // or a question means it cannot take a turn.
        let mut carry = Vec::new();
        let mut alive = true;
        loop {
            match warm.session.events().try_recv() {
                Ok(ev @ (AgentEvent::Usage { .. } | AgentEvent::Session { .. })) => carry.push(ev),
                Ok(
                    AgentEvent::Exit { .. }
                    | AgentEvent::Error { .. }
                    | AgentEvent::Done { .. }
                    | AgentEvent::Approval { .. },
                ) => alive = false,
                Ok(_) => {}
                Err(mpsc::error::TryRecvError::Empty) => break,
                Err(mpsc::error::TryRecvError::Disconnected) => {
                    alive = false;
                    break;
                }
            }
        }
        if !alive {
            self.close_warm(vec![warm]).await;
            return None;
        }
        self.open_identity(&warm.identity, run_id);
        Some(OpenedSession {
            session: warm.session,
            resumed: false,
            resume,
            warm: true,
            keep: Some(KeepTicket {
                key: warm.key,
                identity: warm.identity,
                session_event: warm.session_event,
                carry,
            }),
        })
    }

    /// Close warm sessions and forget their harness identities.
    /// A slot for a new CLI of `thread_id` at `depth`. While none is free the turn waits, read as waiting
    /// ([`sequence_core::agent_slots::AgentSlots::is_waiting`]): the wait closes the least recently used warm session
    /// (this app's `on_wait` hook) and gives its CLI time to exit and free the slot before it closes another, and a
    /// turn finishing meanwhile closes its CLI instead of keeping it warm ([`Live::park`]).
    pub(super) async fn agent_slot(
        &self,
        thread_id: i64,
        depth: u32,
        stop: Option<&mut oneshot::Receiver<()>>,
        reply_mark: Option<&str>,
    ) -> Result<sequence_core::agent_slots::Slot, String> {
        let slots = sequence_core::agent_slots::global();
        if let Some(slot) = slots.try_acquire(depth) {
            return Ok(slot);
        }
        // Only signed replies carry a fixed identity. A local thread can sync for the first time while waiting.
        let current = |s: &sequence_core::Store| {
            reply_mark.is_none_or(|mark| crate::peers::commands::same_reply(s, thread_id, mark))
        };
        let prior = {
            let s = self.store.guard();
            if !current(&s) {
                return Err("The original thread is unavailable.".into());
            }
            let prior = s.thread(thread_id).ok().flatten().map(|t| t.status);
            let _ = s.set_status(thread_id, "queued");
            prior
        };
        let restore = |live: &Live| {
            if let Some(status) = prior.as_deref() {
                let s = live.store.guard();
                if current(&s) {
                    let _ = s.set_status(thread_id, status);
                }
            }
        };
        let notify = || {
            let _ = self.events.send(
                "thread://agent_slot",
                json!({"thread_id": thread_id, "running": slots.running(), "cap": slots.cap()}),
            );
        };
        let waiting = slots.waiting(thread_id);
        notify();
        // Move the future into select so Stop drops its own waiting guard before the next read.
        let acquire = slots.acquire(thread_id, depth);
        let result = if let Some(stop) = stop {
            tokio::select! {
                biased;
                _ = stop => Err(OPEN_STOPPED.to_string()),
                slot = acquire => Ok(slot),
            }
        } else {
            Ok(acquire.await)
        };
        drop(waiting);
        restore(self);
        notify();
        result
    }

    pub(super) async fn close_warm(&self, warm: Vec<crate::sessions::Warm>) {
        for mut w in warm {
            w.session.close().await;
            self.release_identity(&w.identity);
        }
    }

    /// A chat turn of `thread_id` begins as `run_id`. Its exit marks the thread ended before its task writes what the
    /// next turn reads (the seat failover moved the thread to, the warm session it parks): until the guard drops, a turn
    /// that starts on the thread once that exit is stored waits ([`Live::after_ended_turns`]).
    pub(crate) fn turn_tail(self: &Arc<Self>, thread_id: i64, run_id: &str) -> TurnTail {
        self.tails
            .guard()
            .entry(thread_id)
            .or_default()
            .push(run_id.to_string());
        TurnTail {
            live: self.clone(),
            thread_id,
            run_id: run_id.to_string(),
        }
    }

    /// Wait while a turn of `thread_id` has its exit stored and has not yet written its tail ([`Live::turn_tail`]). A
    /// turn still streaming is not waited for: a send beside it goes on as before. A store that cannot say counts as
    /// exited; the wait still ends with the turn's tail.
    pub(crate) async fn after_ended_turns(&self, thread_id: i64) {
        loop {
            let done = self.tails_done.notified();
            tokio::pin!(done);
            done.as_mut().enable();
            let Some(runs) = self.tails.guard().get(&thread_id).cloned() else {
                return;
            };
            let exited = {
                let store = self.store.guard();
                runs.iter()
                    .any(|run| store.run_exited(thread_id, run).unwrap_or(true))
            };
            if !exited {
                return;
            }
            done.await;
        }
    }

    /// Keep a finished chat turn's session warm for the thread's next turn when `ok` (it finished and its records are
    /// stored), else close it. Sessions past the cap close here, and idle ones close when their time is up.
    pub async fn park(self: &Arc<Self>, parked: Option<Parked>, ok: bool) {
        let Some(warm) = parked.and_then(|mut p| p.warm.take()) else {
            return;
        };
        if !ok || sequence_core::agent_slots::global().has_waiters() {
            self.close_warm(vec![warm]).await;
            return;
        }
        let evicted = self.sessions.put(warm, std::time::Instant::now());
        self.close_warm(evicted).await;
        if self.sessions.claim_reaper() {
            let live = Arc::downgrade(self);
            crate::rt::spawn(async move {
                // Sleeps until the next session's idle time is up; ends when none is kept (the next park starts another).
                while let Some(at) = live.upgrade().and_then(|l| l.sessions.next_expiry()) {
                    tokio::time::sleep_until(tokio::time::Instant::from_std(at)).await;
                    let Some(l) = live.upgrade() else { return };
                    let expired = l.sessions.expire(std::time::Instant::now());
                    l.close_warm(expired).await;
                }
            });
        }
    }

    /// Put back a resume record a session open consumed (`take_resume`, or `clear_resume` when native resume is
    /// off): a fork that could not happen keeps the original thread resumable.
    pub(super) fn restore_resume(&self, thread_id: i64, record: &sequence_core::resume::Resumable) {
        if let Err(error) = self.store.guard().record_resume(thread_id, record) {
            eprintln!("could not restore thread {thread_id}'s resume record: {error}");
        }
    }

    /// Close the thread's warm session (Stop).
    pub async fn close_thread_session(&self, thread_id: i64) {
        if let Some(warm) = self.sessions.remove_thread(thread_id) {
            self.close_warm(vec![warm]).await;
        }
    }

    /// Close the warm sessions of `agent` (its CLI is about to be updated or resolved: an idle warm process is no run the
    /// update waits for, yet it holds the program's files open).
    pub async fn close_agent_sessions(&self, agent: &str) {
        let warm = self.sessions.remove_agent(agent);
        self.close_warm(warm).await;
    }

    /// Close every warm session (the app is closing). Synchronous, for the exit handler: dropping a session kills its
    /// process tree (kill-on-drop, and the job object on Windows), as `close` does.
    pub fn close_sessions(&self) {
        for warm in self.sessions.drain() {
            self.release_identity(&warm.identity);
            drop(warm);
        }
    }

    /// Open `agent` for a turn that hit a limit on another agent: in the turn's project folder, at the model and
    /// effort it asked for as far as `agent` takes them ([`failover_args`]), at its depth. A project folder that no
    /// longer exists refuses the failover: the turn must never continue in the app's own folder instead.
    pub(super) async fn take_over(
        self: &Arc<Self>,
        agent: &str,
        program: PathBuf,
        thread_id: i64,
        run_id: &str,
    ) -> Result<Box<dyn Session>, String> {
        // Never a guessed folder and depth: a turn whose start was not recorded is not taken over.
        let start = (self.starts.guard().get(run_id).cloned()).ok_or_else(|| {
            format!("{agent} cannot take over: this turn's start was not recorded")
        })?;
        // Connector fallback also comes here, even when project failover is off.
        if start.provider_pinned {
            return Err("A continuation can only run on its selected provider.".into());
        }
        if let Some(dir) = &start.project {
            if !dir.is_dir() {
                return Err(format!(
                    "{agent} cannot take over: the project folder {} no longer exists",
                    dir.display()
                ));
            }
        }
        let extra = failover_args(agent, start.model.as_deref(), start.effort.as_deref());
        let how = Opening::TakeOver(start.picks_mode);
        self.open_with(
            agent,
            program,
            thread_id,
            run_id,
            start.depth,
            extra,
            start.project,
            how,
            None,
        )
        .await
        .map(|opened| opened.session)
    }

    /// Whether a thread continues in the vendor's own session when no warm one is kept (the `native_resume` setting in
    /// this data folder's agent-settings.json, `crate::agents::settings_path` for the app). Every driver settles a resume
    /// before the first prompt: Codex by `thread/resume`, ACP agents by `session/load`, Claude by the presence of the
    /// CLI's own transcript of that session.
    pub(super) fn native_resume_on(&self) -> bool {
        sequence_core::router::load(&self.data.join("agent-settings.json")).native_resume_on()
    }

    /// What shaped a session (agent, account, canonical folder and the configuration fingerprint): the identity a native
    /// resume and a warm session must both match. `None` when it cannot be verified.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn session_identity(
        &self,
        thread_id: i64,
        agent: &str,
        account_id: &str,
        spec: &SessionSpec,
        launches: &[sequence_core::connectors::Launch],
        strict: bool,
        pilot: Option<&str>,
    ) -> Option<ResumeContext> {
        let s = self.store.guard();
        // The same Pilot the turn's brief is for: named directly, a member run's or the thread's DM
        // marker, else the side-thread `teammate` marker. Only a lead's turn is `None` and keys on
        // the roster note its brief renders; a Pilot's turn keys on the persona, so an edit the
        // persona renders (its instructions) always changes the key.
        let persona = pilot
            .and_then(|id| s.teammate(id).ok().flatten())
            .or_else(|| s.thread_teammate(thread_id))
            .or_else(|| {
                s.dm_teammate(thread_id)
                    .ok()
                    .flatten()
                    .and_then(|id| s.teammate(&id).ok().flatten())
            });
        let roster = if persona.is_none() {
            s.teammates().ok()?
        } else {
            Vec::new()
        };
        let config_id = resume_config_id(agent, spec, launches, strict, &persona, &roster)?;
        let cwd = spec.cwd.to_string_lossy().into_owned();
        Some(ResumeContext {
            agent: agent.to_string(),
            account_id: account_id.to_string(),
            cwd,
            config_id,
        })
    }
}

pub(super) fn resume_config_id(
    agent: &str,
    spec: &SessionSpec,
    launches: &[sequence_core::connectors::Launch],
    strict: bool,
    persona: &Option<sequence_core::teammates::Teammate>,
    roster: &[sequence_core::teammates::Teammate],
) -> Option<String> {
    let connectors: Vec<_> = launches
        .iter()
        .map(|l| {
            let mut args = Vec::with_capacity(l.args.len());
            let mut skip_run_id = false;
            for arg in &l.args {
                if skip_run_id {
                    skip_run_id = false;
                } else if arg == "--run" {
                    skip_run_id = true;
                } else {
                    args.push(arg);
                }
            }
            (&l.name, &l.command, args)
        })
        .collect();
    let program = std::fs::canonicalize(&spec.program).unwrap_or_else(|_| spec.program.clone());
    let config_home = std::fs::canonicalize(&spec.account.config_dir)
        .unwrap_or_else(|_| spec.account.config_dir.clone());
    // A friend's run starts the CLI in its asking mode, and a run that only reads in its read-only one.
    let mut permission = String::from(if spec.asks { "asks" } else { "full-auto" });
    if spec.codes_elsewhere {
        permission.push_str(":codes-elsewhere");
    }
    // The roster is in the key because a lead's brief renders `lead_note`; hashing the note itself
    // keeps Pilot edits the brief never renders (colour, mark, model, routine) from evicting warm
    // sessions and breaking native resume.
    let roster_note = sequence_core::teammates::lead_note(roster);
    let identity = crate::json_to_vec(&(
        agent,
        program.to_string_lossy(),
        config_home.to_string_lossy(),
        &spec.args,
        permission,
        strict,
        connectors,
        persona,
        roster_note,
    ))
    .ok()?;
    let fingerprint = sequence_core::resume::config_fingerprint(&identity);
    Some(format!(
        "{fingerprint}:harness-v{}",
        seq_mcp::HARNESS_CONTRACT_VERSION
    ))
}

/// A chat session's harness identity while its session is being opened: released if the open does not finish.
pub(super) struct Unclaimed<'a>(pub(super) Option<(&'a Live, String)>);

impl Drop for Unclaimed<'_> {
    fn drop(&mut self) {
        if let Some((live, identity)) = self.0.take() {
            live.release_identity(&identity);
        }
    }
}

/// [`Live::turn_tail`]'s guard: dropped once the turn wrote what the thread's next turn reads, or on any way out.
pub(crate) struct TurnTail {
    live: Arc<Live>,
    thread_id: i64,
    run_id: String,
}

impl Drop for TurnTail {
    fn drop(&mut self) {
        {
            let mut tails = self.live.tails.guard();
            if let Some(runs) = tails.get_mut(&self.thread_id) {
                if let Some(at) = runs.iter().position(|r| *r == self.run_id) {
                    runs.swap_remove(at);
                }
                if runs.is_empty() {
                    tails.remove(&self.thread_id);
                }
            }
        }
        self.live.tails_done.notify_waiters();
    }
}

impl Live {
    /// Open a provider session for `agent` on the thread's account, in the app's working directory.
    pub async fn open(
        self: &Arc<Self>,
        agent: &str,
        program: PathBuf,
        thread_id: i64,
        run_id: &str,
        depth: u32,
        extra: Vec<String>,
    ) -> Result<Box<dyn Session>, String> {
        self.open_in(agent, program, thread_id, run_id, depth, extra, None)
            .await
    }

    /// Like [`Live::open`], in the chat's project folder when it names one (which must exist: an error otherwise).
    #[allow(clippy::too_many_arguments)]
    pub async fn open_in(
        self: &Arc<Self>,
        agent: &str,
        program: PathBuf,
        thread_id: i64,
        run_id: &str,
        depth: u32,
        extra: Vec<String>,
        project: Option<PathBuf>,
    ) -> Result<Box<dyn Session>, String> {
        self.open_in_with_resume(agent, program, thread_id, run_id, depth, extra, project)
            .await
            .map(|opened| opened.session)
    }

    /// Open a session and report whether native resume was accepted, so callers can avoid replaying
    /// packed history into a resumed session and can persist the exact identity used at startup.
    #[allow(clippy::too_many_arguments)]
    pub async fn open_in_with_resume(
        self: &Arc<Self>,
        agent: &str,
        program: PathBuf,
        thread_id: i64,
        run_id: &str,
        depth: u32,
        extra: Vec<String>,
        project: Option<PathBuf>,
    ) -> Result<OpenedSession, String> {
        self.open_with(
            agent,
            program,
            thread_id,
            run_id,
            depth,
            extra,
            project,
            Opening::Run,
            None,
        )
        .await
    }

    /// A group chat member's session (#547): the one Session engine, on the thread's account, judged by the hub as
    /// `run_id`, with Pilot `mate`'s own connectors. Never kept warm nor resumed: several Pilots share the thread,
    /// and one must never continue another's session.
    #[allow(clippy::too_many_arguments)]
    pub async fn open_member(
        self: &Arc<Self>,
        agent: &str,
        program: PathBuf,
        thread_id: i64,
        run_id: &str,
        mate: &str,
        extra: Vec<String>,
        project: Option<PathBuf>,
    ) -> Result<OpenedSession, String> {
        let how = Opening::Member(mate);
        self.open_with(
            agent, program, thread_id, run_id, 0, extra, project, how, None,
        )
        .await
    }

    /// A chat turn's session (decision D1): the thread's warm session when nothing that shaped it changed
    /// ([`crate::sessions`]), else a native resume, else a fresh session that the prompt fills with packed history. Its
    /// harness identity is its own rather than the turn's run id, so later turns on the same process keep their tools.
    pub async fn open_chat(
        self: &Arc<Self>,
        agent: &str,
        program: PathBuf,
        thread_id: i64,
        run_id: &str,
        extra: Vec<String>,
        project: Option<PathBuf>,
    ) -> Result<OpenedSession, String> {
        let how = Opening::Chat(None);
        self.open_with(
            agent, program, thread_id, run_id, 0, extra, project, how, None,
        )
        .await
    }

    /// [`Live::open_chat`], with the run's stop receiver racing the machine-wide slot wait. `pilot`
    /// is the turn's own Pilot (named directly, or the thread's DM), the same one
    /// [`crate::teammates::turn_brief`] writes its `<sequence>` lines for.
    #[allow(clippy::too_many_arguments)]
    pub async fn open_chat_stoppable(
        self: &Arc<Self>,
        agent: &str,
        program: PathBuf,
        thread_id: i64,
        run_id: &str,
        depth: u32,
        extra: Vec<String>,
        project: Option<PathBuf>,
        pilot: Option<&str>,
        stop: &mut oneshot::Receiver<()>,
        expected_account: Option<&str>,
    ) -> Result<OpenedSession, String> {
        let how = expected_account.map_or(Opening::Chat(pilot), Opening::Continuation);
        self.open_with(
            agent,
            program,
            thread_id,
            run_id,
            depth,
            extra,
            project,
            how,
            Some(stop),
        )
        .await
    }
}

/// Provider `agent`'s environment variables (Settings, Providers) into `spec`, after the account's own, which they
/// never replace. Values ride the environment only; `EnvVars` prints names alone. A friend's run gets none: it is on the
/// account's sign-in only.
pub(super) fn provider_env_into(
    spec: &mut SessionSpec,
    store: &Store,
    vault: &dyn sequence_core::connectors::Secrets,
    agent: &str,
) {
    if spec.asks {
        return;
    }
    for (name, value) in crate::provider_env::env_for(store, vault, agent) {
        if !spec.account.env.has(&name) {
            spec.account.env.push((name, value));
        }
    }
}

/// Where a session starts. A project folder that is gone is an error: the agent must never start in the app's own folder
/// instead. A friend's run with no folder works in an empty one of its own; any other starts where the app runs.
pub(super) fn set_session_cwd(
    spec: &mut SessionSpec,
    project: Option<PathBuf>,
    friend: bool,
) -> Result<(), String> {
    if let Some(dir) = project {
        spec.cwd = std::fs::canonicalize(&dir).map_err(|error| {
            format!(
                "The project folder {} could not be resolved: {error}",
                dir.display()
            )
        })?;
        if !spec.cwd.is_dir() {
            return Err(format!(
                "The project folder {} is not a directory",
                dir.display()
            ));
        }
    } else if friend {
        spec.cwd = PathBuf::new();
    } else if let Ok(cwd) = std::env::current_dir() {
        spec.cwd = cwd;
    }
    Ok(())
}

/// The session's own server list (Claude's init `mcp_servers`, an ACP agent's step titles) becomes the account's
/// `brought` record (#568): names and states only, replaced on every report. An agent with no Nova account (Devin) keeps
/// its record by its name. Weak: a session kept warm lives inside this app, and a strong handle would keep both for good.
pub(super) fn brought_sink(
    live: std::sync::Weak<Live>,
    account: &str,
    agent: &str,
) -> seq_providers::BroughtSink {
    let (account, who) = (account.to_string(), agent.to_string());
    seq_providers::BroughtSink(Arc::new(move |servers| {
        let Some(live) = live.upgrade() else { return };
        if seq_accounts::PROVIDERS.contains(&who.as_str()) {
            live.accounts.with(|a| {
                if let Err(error) = a.set_brought(&account, &servers) {
                    eprintln!("could not record the account's session servers: {error}");
                }
            });
        } else if let Err(error) = crate::connectors::save_agent_brought(&live.data, &who, &servers)
        {
            eprintln!("could not record {who}'s session servers: {error}");
        }
    }))
}

/// One MCP server per agent (ticket 1053): the thread's tools are served by `seq`, which gets the thread's scope in its
/// env instead of a second `seqd mcp thread` server. Takes the thread server out of `launches` and returns its scope.
pub(super) fn thread_scope_into_seq(
    spec: &mut SessionSpec,
    launches: &mut Vec<sequence_core::connectors::Launch>,
) -> Option<sequence_core::threadtools::Scope> {
    let i = launches
        .iter()
        .position(|l| l.name == sequence_core::threadtools::SERVER)?;
    let thread = launches.remove(i);
    let scope = sequence_core::threadtools::Scope::from_env(|k| {
        thread
            .env
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.clone())
    })
    .ok();
    if let Some(m) = spec.mcp_servers.iter_mut().find(|m| m.name == "seq") {
        m.env.extend(thread.env.iter().cloned());
    }
    // Claude's `seq` lives in its `--mcp-config` JSON instead (its run secret is added beside this env).
    if let Some(cfg) = spec
        .args
        .iter()
        .position(|a| a == "--mcp-config")
        .and_then(|i| spec.args.get_mut(i + 1))
    {
        if let Ok(mut v) = crate::json_from_str::<serde_json::Value>(cfg) {
            if let Some(seq) = v
                .pointer_mut("/mcpServers/seq")
                .and_then(|s| s.as_object_mut())
            {
                let env = seq.entry("env").or_insert_with(|| serde_json::json!({}));
                for (k, val) in thread.env {
                    env[k] = serde_json::Value::String(val);
                }
                *cfg = v.to_string();
            }
        }
    }
    scope
}

/// Claude's `--mcp-config` JSON, with the run's secret, moves into a private file the session keeps alive; the argument
/// names the file.
pub(super) fn seal_claude_mcp_config(spec: &mut SessionSpec, secret: &str) -> Result<(), String> {
    let config_arg = spec
        .args
        .iter()
        .position(|a| a == "--mcp-config")
        .and_then(|i| spec.args.get_mut(i + 1))
        .ok_or_else(|| "Claude MCP config was not configured".to_string())?;
    let config = Arc::new(
        seq_mcp::create_claude_mcp_config_file(config_arg, secret)
            .map_err(|e| format!("cannot create private MCP config: {e}"))?,
    );
    *config_arg = config.path().to_string_lossy().into_owned();
    spec.keepalive.push(config);
    Ok(())
}
