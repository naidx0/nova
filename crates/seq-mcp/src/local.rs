//! In-process harness: approvals go to a callback (the UI), delegation spawns a provider session
//! through `seq-providers`, memory lives in the core store.
use crate::browser::{BrowserAsk, BrowserDriver, BrowserTool};
use crate::{
    ArtifactArgs, ArtifactRef, BrowserArgs, BrowserOut, Caller, Caps, ChatsArgs, CorpusArgs,
    Decision, DelegateArgs, EditedThread, Harness, HarnessError, InboxView, MemoryEntry,
    TaskResult, TaskStatus, TeamThread, TeamTranscript, ThreadEdit, TokenScope,
};
use async_trait::async_trait;
use futures::future::BoxFuture;
use seq_providers::{AgentEvent, Session};
use sequence_core::inbox;
use sequence_core::store::ThreadStatus;
use sequence_core::sync::Mutex;
use sequence_core::team::{self, TeamSlots};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::sync::Notify;

struct LocalRunFence {
    state: Mutex<(bool, usize)>,
    drained: Notify,
    cancellation: crate::RunCancellation,
}

impl LocalRunFence {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new((true, 0)),
            drained: Notify::new(),
            cancellation: crate::RunCancellation::default(),
        })
    }
    fn enter(self: &Arc<Self>) -> Option<LocalRunLease> {
        let mut state = self.state.lock().unwrap();
        if !state.0 {
            return None;
        }
        state.1 += 1;
        Some(LocalRunLease(self.clone()))
    }
    fn revoke(&self) {
        self.state.lock().unwrap().0 = false;
        self.cancellation.cancel();
        self.drained.notify_waiters();
    }
    async fn wait_drained(&self) {
        loop {
            let notified = self.drained.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.state.lock().unwrap().1 == 0 {
                return;
            }
            notified.await;
        }
    }
}

struct LocalRunLease(Arc<LocalRunFence>);
impl Drop for LocalRunLease {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap();
        state.1 -= 1;
        if state.1 == 0 {
            self.0.drained.notify_waiters();
        }
    }
}

struct AskingCleanup {
    asking: Arc<Mutex<HashMap<String, String>>>,
    run_id: String,
}
impl Drop for AskingCleanup {
    fn drop(&mut self) {
        self.asking.lock().unwrap().remove(&self.run_id);
    }
}
use tokio::sync::{mpsc, watch};

pub const NOT_A_BOT_CHAT: &str = "scope bot needs a chat a bot started; this chat has no bot";

fn current_day() -> String {
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() / 86_400)
        .unwrap_or_default();
    // Howard Hinnant's civil-from-days, with Unix epoch day zero.
    let z = days as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    if month <= 2 {
        year += 1;
    }
    format!("{year:04}-{month:02}-{day:02}")
}

#[derive(Debug, Clone, Serialize)]
pub struct ApprovalAsk {
    pub run_id: String,
    pub tool: String,
    pub label: String,
    pub input: Value,
}

/// Human decision callback. Must fail closed (Deny) when no UI is attached.
pub type Approver = Arc<dyn Fn(ApprovalAsk) -> BoxFuture<'static, Decision> + Send + Sync>;
type LogSink = Box<dyn Fn(HarnessLog) + Send + Sync>;
/// What a side thread is started with: the agent and the CLI flags for the model and effort the lead asked for
/// (`sequence_core::providers::delegate_args`).
#[derive(Clone, Default, PartialEq)]
pub struct Spawn {
    pub agent: String,
    /// Always `None` from this harness: no model names an account, and the local harness tracks none. The embedder
    /// picks the account of the caller's thread (the app: the lead's pin, else the provider's first account).
    pub account_id: Option<String>,
    pub args: Vec<String>,
    /// The child's unique per-turn run id, known before the CLI starts, so the spawner can give the child the
    /// harness tools as itself ([`crate::claude_mcp_config`]); its artifacts, inbox and hand-offs are its thread's.
    pub run_id: String,
    /// The child's own store thread, made before the CLI starts: the `SEQUENCE_THREAD_ID` a spawner that scopes its
    /// thread tools puts on the child's harness server.
    pub thread: i64,
    /// Per-run MCP credential when the host enforces managed run identity.
    pub run_secret: Option<String>,
    /// The child's delegation depth (its lead's plus one); the harness server it gets enforces the cap with it.
    pub depth: u32,
}

impl std::fmt::Debug for Spawn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Spawn")
            .field("agent", &self.agent)
            .field("account_id", &self.account_id)
            .field("args", &self.args)
            .field("run_id", &self.run_id)
            .field("thread", &self.thread)
            .field(
                "run_secret",
                &self.run_secret.as_ref().map(|_| "<redacted>"),
            )
            .field("depth", &self.depth)
            .finish()
    }
}
/// Opens a provider session for a [`Spawn`], passing its `args` to the CLI. Return an error to refuse.
pub type Spawner =
    Arc<dyn Fn(Spawn) -> BoxFuture<'static, Result<Box<dyn Session>, String>> + Send + Sync>;

/// Everything the harness did, in order, for logs, the UI and the demo transcript.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HarnessLog {
    ApprovalAsked {
        run_id: String,
        tool: String,
        label: String,
    },
    ApprovalAnswered {
        run_id: String,
        decision: Decision,
    },
    Delegated {
        parent: String,
        task_id: String,
        /// The side thread in the store, which the lead lists, reads and messages.
        thread_id: i64,
        agent: String,
        depth: u32,
        prompt: String,
        /// The model and effort the lead asked for (resolved), when it named them.
        #[serde(skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        effort: Option<String>,
    },
    SubAgent {
        task_id: String,
        event: AgentEvent,
    },
    TaskFinished {
        task_id: String,
        status: TaskStatus,
        result: String,
    },
    MemoryWritten {
        by: String,
        scope: String,
        key: String,
    },
    /// The `artifact` tool stored a version in the caller's harness thread.
    Artifact {
        run_id: String,
        id: String,
        version: i64,
        title: String,
    },
    /// The `show` tool put a card in the caller's chat.
    Widget {
        run_id: String,
        widget: String,
        data: Value,
    },
}

pub struct LocalHarness {
    store: Mutex<sequence_core::Store>,
    approver: Approver,
    spawner: Spawner,
    tasks: Mutex<HashMap<String, watch::Receiver<TaskResult>>>,
    /// The lead's `thread stop` for each side thread that has a turn running or waiting: the turn ends at the signal.
    stops: Mutex<HashMap<i64, Arc<Notify>>>,
    /// The active per-turn identity for each task id, used to surface approval waits in `await`.
    task_runs: Mutex<HashMap<String, String>>,
    run_fences: Mutex<HashMap<String, Arc<LocalRunFence>>>,
    closed_runs: Mutex<std::collections::HashSet<String>>,
    require_managed_runs: AtomicBool,
    /// The secret each run must present on the socket ([`Harness::run_secret`]).
    secrets: Mutex<HashMap<String, String>>,
    connector_secrets: Mutex<HashMap<String, TokenScope>>,
    connector_runs: Mutex<HashMap<String, Vec<Vec<String>>>>,
    /// The store thread each caller's artifacts go to, made on its first `artifact` call.
    threads: Mutex<HashMap<String, i64>>,
    next: AtomicU64,
    max_depth: u32,
    log: Option<LogSink>,
    /// How many side threads of one lead run at once; the others wait as `queued`.
    slots: TeamSlots,
    /// The `browser` tool, once a driver is given ([`LocalHarness::use_browser`]); without one the tool refuses.
    browser: Mutex<Option<Arc<BrowserTool>>>,
    run_ids: sequence_core::runs::RunRegistry,
    /// The question each run is waiting on the person for (run id -> label), so `await` knows a sub-agent is waiting
    /// on the person rather than working.
    asking: Arc<Mutex<HashMap<String, String>>>,
    /// Serves `chats` (ticket 80) once switched on ([`LocalHarness::serve_chats`]): off by default, so `seqd brief` and
    /// the demo keep their lean list.
    chats: AtomicBool,
    /// The person's imported history (`brain.db`) `query_user_brain` reads, once given ([`LocalHarness::serve_brain`]).
    brain: Mutex<Option<std::path::PathBuf>>,
    /// The corpus (`corpus.db`) `corpus` reads, once given ([`LocalHarness::serve_corpus`]).
    corpus: Mutex<Option<std::path::PathBuf>>,
}

struct LocalRunCleanup {
    harness: Arc<LocalHarness>,
    run_id: String,
    armed: bool,
}
impl LocalRunCleanup {
    async fn finish(&mut self) {
        self.harness.finish_run(&self.run_id).await;
        self.armed = false;
    }
}
impl Drop for LocalRunCleanup {
    fn drop(&mut self) {
        if self.armed {
            self.harness.revoke_run(&self.run_id);
        }
    }
}

impl LocalHarness {
    /// Lower the child budget of the chat behind `run_id` to a setup's `seq-max-agents`.
    pub fn set_profile_cap(&self, run_id: &str, n: u32) {
        if let Ok(lead) = self.thread_of(run_id) {
            let _ = team::set_profile_cap(&self.store.lock().unwrap(), lead, n as usize);
        }
    }
    /// Require `secret` on every socket request that names `run_id` ([`Harness::run_secret`]).
    pub fn require_secret(&self, run_id: &str, secret: &str) {
        self.secrets
            .lock()
            .unwrap()
            .insert(run_id.into(), secret.into());
    }

    /// Register one wrapper token for `(run_id, connector_id)`. The token, not a caller-supplied field, carries the scope.
    pub fn require_connector_secret(&self, run_id: &str, connector_id: &str, secret: &str) {
        self.connector_secrets.lock().unwrap().insert(
            secret.into(),
            TokenScope::Connector {
                run_id: run_id.into(),
                connector_id: connector_id.into(),
            },
        );
    }

    /// Register the exact argv tail (after `connector-run`) a live run may start for one wrapper.
    pub fn register_connector_run(&self, run_id: &str, args: &[String]) {
        self.connector_runs
            .lock()
            .unwrap()
            .entry(run_id.into())
            .or_default()
            .push(args.to_vec());
    }

    /// Give the `browser` tool a driver. Its questions (a new domain, a form submit) go to this harness's approver.
    pub fn use_browser(&self, driver: Arc<dyn BrowserDriver>) {
        let approver = self.approver.clone();
        let ask: BrowserAsk = Arc::new(move |run_id, input| {
            let label = sequence_core::asks::label_for("browser", &input);
            approver(ApprovalAsk {
                run_id,
                tool: "browser".into(),
                label,
                input,
            })
        });
        *self.browser.lock().unwrap() = Some(BrowserTool::new(driver, ask));
    }

    pub fn new(
        store: sequence_core::Store,
        approver: Approver,
        spawner: Spawner,
        max_depth: u32,
    ) -> Arc<Self> {
        Self::build(
            store,
            approver,
            spawner,
            max_depth,
            None,
            TeamSlots::default(),
        )
    }
    pub fn with_log(
        store: sequence_core::Store,
        approver: Approver,
        spawner: Spawner,
        max_depth: u32,
        log: mpsc::UnboundedSender<HarnessLog>,
    ) -> Arc<Self> {
        Self::with_log_sink(store, approver, spawner, max_depth, move |event| {
            let _ = log.send(event);
        })
    }
    /// Deliver events inline so callers can order their output with approval callbacks.
    pub fn with_log_sink(
        store: sequence_core::Store,
        approver: Approver,
        spawner: Spawner,
        max_depth: u32,
        log: impl Fn(HarnessLog) + Send + Sync + 'static,
    ) -> Arc<Self> {
        Self::build(
            store,
            approver,
            spawner,
            max_depth,
            Some(Box::new(log)),
            TeamSlots::default(),
        )
    }
    /// A team of at most `limit` running threads per lead (the default is `sequence_core::team::TEAM_LIMIT`).
    /// A further `delegate` is refused until one finishes.
    pub fn with_team_limit(
        store: sequence_core::Store,
        approver: Approver,
        spawner: Spawner,
        max_depth: u32,
        log: mpsc::UnboundedSender<HarnessLog>,
        limit: usize,
    ) -> Arc<Self> {
        Self::build(
            store,
            approver,
            spawner,
            max_depth,
            Some(Box::new(move |event| {
                let _ = log.send(event);
            })),
            TeamSlots::new(limit),
        )
    }
    fn build(
        store: sequence_core::Store,
        approver: Approver,
        spawner: Spawner,
        max_depth: u32,
        log: Option<LogSink>,
        slots: TeamSlots,
    ) -> Arc<Self> {
        Arc::new(LocalHarness {
            secrets: Mutex::default(),
            connector_secrets: Mutex::default(),
            connector_runs: Mutex::default(),
            store: Mutex::new(store),
            approver,
            spawner,
            tasks: Mutex::default(),
            stops: Mutex::default(),
            task_runs: Mutex::default(),
            run_fences: Mutex::default(),
            closed_runs: Mutex::default(),
            require_managed_runs: AtomicBool::new(false),
            threads: Mutex::default(),
            next: AtomicU64::new(1),
            max_depth,
            log,
            slots,
            browser: Mutex::default(),
            run_ids: Default::default(),
            asking: Arc::default(),
            chats: AtomicBool::new(false),
            brain: Mutex::default(),
            corpus: Mutex::default(),
        })
    }
    /// Open a side thread's CLI, unless its thread's workspace bars the agent: the one door a helper starts through (a
    /// delegate, a queued turn, a message), so a barred agent is never opened and the lead is told why.
    async fn open(&self, sp: Spawn) -> Result<Box<dyn Session>, String> {
        let barred = sequence_core::workspace_rules::agent_barred(
            &self.store.lock().unwrap(),
            sp.thread,
            &sp.agent,
        );
        match barred {
            Some(why) => Err(why),
            None => (self.spawner)(sp).await,
        }
    }
    /// The store thread of a caller's run, made on first use (its artifacts and its side threads live under it).
    fn thread_of(&self, run_id: &str) -> Result<i64, HarnessError> {
        let mut threads = self.threads.lock().unwrap();
        if let Some(t) = threads.get(run_id) {
            return Ok(*t);
        }
        if self.closed_runs.lock().unwrap().contains(run_id)
            || self.require_managed_runs.load(Ordering::Acquire)
        {
            return Err(HarnessError::Failed(
                sequence_core::refusal::Refusal::RelayNotAccepted.message(),
            ));
        }
        let s = self.store.lock().unwrap();
        let t = s
            .create_thread(run_id, "harness", None)
            .map_err(|e| HarnessError::Failed(e.to_string()))?;
        threads.insert(run_id.to_string(), t);
        Ok(t)
    }
    /// Titles of the artifacts in a caller's own thread (what its Library lists), oldest first.
    pub fn artifact_titles(&self, run_id: &str) -> Vec<String> {
        let Some(t) = self.known_thread_of(run_id) else {
            return vec![];
        };
        let s = self.store.lock().unwrap();
        s.artifacts(t)
            .map(|v| v.into_iter().map(|a| a.title).collect())
            .unwrap_or_default()
    }
    /// Serve `chats` to the lead of every run: this harness's store is the person's own, and it has no peers.
    pub fn serve_chats(&self) {
        self.chats.store(true, Ordering::Release);
    }
    /// Serve `query_user_brain` from the brain at `db` to the lead of every run: this harness has no peers.
    pub fn serve_brain(&self, db: std::path::PathBuf) {
        *self.brain.lock().unwrap() = Some(db);
    }
    fn brain_db(&self) -> Option<std::path::PathBuf> {
        self.brain.lock().unwrap().clone().filter(|p| p.is_file())
    }
    /// Serve `corpus` from the corpus at `db` to the lead of every run: the seat is the person's own, so its reader
    /// holds every tag in use.
    pub fn serve_corpus(&self, db: std::path::PathBuf) {
        *self.corpus.lock().unwrap() = Some(db);
    }
    fn corpus_db(&self) -> Option<std::path::PathBuf> {
        self.corpus.lock().unwrap().clone().filter(|p| p.is_file())
    }
    fn known_thread_of(&self, run_id: &str) -> Option<i64> {
        self.threads.lock().unwrap().get(run_id).copied()
    }
    /// The turn guard's view of this harness: the tasks `lead_thread` delegated that are still running. Resolves once they
    /// have all settled, with their results; `None` when nothing was open.
    pub async fn settle_open_tasks(
        &self,
        lead_thread: i64,
    ) -> Option<Vec<sequence_core::runs::Settled>> {
        use crate::TaskStatus;
        let mine: Vec<(String, watch::Receiver<TaskResult>)> = {
            let tasks = self.tasks.lock().unwrap();
            let store = self.store.lock().unwrap();
            tasks
                .iter()
                .filter(|(_, rx)| {
                    let r = rx.borrow();
                    r.status == TaskStatus::Running
                        && r.thread_id.is_some_and(|child| {
                            sequence_core::team::owned(&store, lead_thread, child).is_ok()
                        })
                })
                .map(|(id, rx)| (id.clone(), rx.clone()))
                .collect()
        };
        if mine.is_empty() {
            return None;
        }
        let mut done = Vec::with_capacity(mine.len());
        for (task_id, mut rx) in mine {
            let _ = rx.wait_for(|r| r.status != TaskStatus::Running).await;
            let r = rx.borrow().clone();
            let receipt = r.thread_id.and_then(|child| {
                sequence_core::runs::child_receipt(&self.store.lock().unwrap(), child)
            });
            done.push(sequence_core::runs::Settled {
                task_id,
                status: r.status,
                result: r.result,
                receipt,
            });
        }
        Some(done)
    }
    /// How many delegated tasks ended done, and how many failed (for a report). A stopped task is neither.
    pub fn task_counts(&self) -> (usize, usize) {
        use crate::TaskStatus;
        let tasks = self.tasks.lock().unwrap();
        let (mut done, mut failed) = (0, 0);
        for rx in tasks.values() {
            match rx.borrow().status {
                TaskStatus::Done => done += 1,
                TaskStatus::Failed => failed += 1,
                TaskStatus::Running | TaskStatus::Stopped => {}
            }
        }
        (done, failed)
    }
    pub fn bind_run(&self, run_id: &str, thread: i64) {
        self.threads
            .lock()
            .unwrap()
            .insert(run_id.to_string(), thread);
        self.closed_runs.lock().unwrap().remove(run_id);
        self.run_fences
            .lock()
            .unwrap()
            .entry(run_id.to_string())
            .or_insert_with(LocalRunFence::new);
        if self.require_managed_runs.load(Ordering::Acquire) {
            self.ensure_run_secret(run_id);
        }
    }
    /// In strict mode, only explicitly bound lead identities and active spawned turns can use the socket.
    pub fn require_managed_runs(&self) {
        self.require_managed_runs.store(true, Ordering::Release);
    }

    fn ensure_run_secret(&self, run_id: &str) -> String {
        self.secrets
            .lock()
            .unwrap()
            .entry(run_id.to_string())
            .or_insert_with(|| {
                let mut bytes = [0u8; 32];
                getrandom::fill(&mut bytes).expect("the OS random source");
                bytes.iter().map(|byte| format!("{byte:02x}")).collect()
            })
            .clone()
    }

    pub fn run_secret_for(&self, run_id: &str) -> Option<String> {
        self.run_fences
            .lock()
            .unwrap()
            .contains_key(run_id)
            .then(|| self.ensure_run_secret(run_id))
    }

    /// Synchronous fail-closed revocation for Drop/cancellation paths.
    pub fn revoke_run(&self, run_id: &str) {
        if let Some(fence) = self.run_fences.lock().unwrap().remove(run_id) {
            fence.revoke();
        }
        self.closed_runs.lock().unwrap().insert(run_id.to_string());
        self.threads.lock().unwrap().remove(run_id);
        self.secrets.lock().unwrap().remove(run_id);
        self.connector_secrets.lock().unwrap().retain(
            |_, scope| !matches!(scope, TokenScope::Connector { run_id: r, .. } if r == run_id),
        );
        self.connector_runs.lock().unwrap().remove(run_id);
    }

    /// Close admission, cancel accepted long calls, wait for their effects to finish, then erase
    /// the mapping before the caller settles this run.
    pub async fn finish_run(&self, run_id: &str) {
        let fence = self.run_fences.lock().unwrap().remove(run_id);
        let thread = self.threads.lock().unwrap().get(run_id).copied();
        self.closed_runs.lock().unwrap().insert(run_id.to_string());
        if let Some(fence) = &fence {
            fence.revoke();
            fence.wait_drained().await;
        }
        if let Some(thread) = thread {
            // An accepted delegate call may have created its child just before admission closed.
            // Join those tasks too, so they cannot report into this thread after its settlement.
            self.settle_open_tasks(thread).await;
        }
        self.threads.lock().unwrap().remove(run_id);
        self.secrets.lock().unwrap().remove(run_id);
        self.connector_secrets.lock().unwrap().retain(
            |_, scope| !matches!(scope, TokenScope::Connector { run_id: r, .. } if r == run_id),
        );
        self.connector_runs.lock().unwrap().remove(run_id);
    }
    /// Run one turn of side thread `job.thread` and hand its result to the lead, as the app does: wait for a slot when
    /// the lead's batch is full (the thread is `queued` meanwhile), open the session, stream it, store the reply, report
    /// to the lead's thread, then answer `await`.
    #[allow(clippy::too_many_arguments)]
    /// The stop signal of a side thread's turn, made on first use. A stop sent before the turn waits is kept for it.
    fn stop_signal(&self, thread: i64) -> Arc<Notify> {
        self.stops
            .lock()
            .unwrap()
            .entry(thread)
            .or_default()
            .clone()
    }

    fn run_turn(self: &Arc<Self>, job: Turn, session: Option<Box<dyn Session>>) {
        let me = self.clone();
        tokio::spawn(async move {
            let Turn {
                thread,
                lead,
                task_id,
                spawn,
                prompt,
                title,
                label,
                permit,
                tx,
            } = job;
            let id = task_id.clone();
            let run_id = spawn.run_id.clone();
            let stop = me.stop_signal(thread);
            let mut run_cleanup = LocalRunCleanup {
                harness: me.clone(),
                run_id: run_id.clone(),
                armed: true,
            };
            let agent = spawn.agent.clone();
            let fail = |text: String| TaskResult {
                thread_id: Some(thread),
                agent: Some(agent.clone()),
                model: label.clone(),
                ..TaskResult::new(&id, TaskStatus::Failed, &text)
            };
            let permit = match permit {
                Some(p) => p,
                None => me.slots.acquire(lead).await,
            };
            let mut session = match session {
                Some(s) => s,
                None => match me.open(spawn).await {
                    Ok(s) => s,
                    Err(e) => {
                        run_cleanup.finish().await;
                        let mut failure = e.clone();
                        for event in [
                            AgentEvent::Error { message: e.clone() },
                            AgentEvent::Exit {
                                code: Some(1),
                                duration_ms: 0,
                                stderr_tail: String::new(),
                                termination: None,
                            },
                        ] {
                            if let Err(write_error) = me.store.lock().unwrap().record_run_event_id(
                                &run_id,
                                thread,
                                &agent,
                                &current_day(),
                                &event,
                            ) {
                                failure = format!(
                                    "{e}; run failure evidence could not be saved: {write_error}"
                                );
                                break;
                            }
                        }
                        let _ = me.store.lock().unwrap().set_status(thread, "failed");
                        me.emit(HarnessLog::TaskFinished {
                            task_id: id.clone(),
                            status: TaskStatus::Failed,
                            result: failure.clone(),
                        });
                        let _ = tx.send(fail(failure));
                        me.task_runs.lock().unwrap().remove(&id);
                        return;
                    }
                },
            };
            let _ = me.store.lock().unwrap().set_status(thread, "running");
            // Handoffs waiting for this thread start the turn, recorded as delivered before the prompt goes out.
            let delivery = inbox::deliver_turn(&me.store.lock().unwrap(), thread)
                .ok()
                .flatten();
            let prompt = match &delivery {
                Some(d) => format!("{}{prompt}", d.preamble),
                None => prompt,
            };
            if let Err(e) = session.prompt(&prompt).await {
                if let Some(d) = &delivery {
                    let _ = inbox::revert(&me.store.lock().unwrap(), d);
                }
                run_cleanup.finish().await;
                session.close().await;
                let mut failure = e.to_string();
                for event in [
                    AgentEvent::Error {
                        message: failure.clone(),
                    },
                    AgentEvent::Exit {
                        code: Some(1),
                        duration_ms: 0,
                        stderr_tail: String::new(),
                        termination: None,
                    },
                ] {
                    if let Err(write_error) = me.store.lock().unwrap().record_run_event_id(
                        &run_id,
                        thread,
                        &agent,
                        &current_day(),
                        &event,
                    ) {
                        failure = format!(
                            "{failure}; run failure evidence could not be saved: {write_error}"
                        );
                        break;
                    }
                }
                let _ = me.store.lock().unwrap().set_status(thread, "failed");
                let _ = tx.send(fail(failure));
                me.task_runs.lock().unwrap().remove(&id);
                return;
            }
            let mut text = String::new();
            let mut status = TaskStatus::Failed;
            loop {
                let ev = tokio::select! {
                    biased;
                    () = stop.notified() => {
                        let _ = session.interrupt().await;
                        text = "You stopped it before it finished.".into();
                        status = TaskStatus::Stopped;
                        break;
                    }
                    ev = session.events().recv() => ev,
                };
                let Some(ev) = ev else { break };
                // Persist each provider event under the child's unique run before handling it. Raw
                // provider stdout remains excluded by Store::record_run_event_id.
                let day = current_day();
                if let Err(e) = me
                    .store
                    .lock()
                    .unwrap()
                    .record_run_event_id(&run_id, thread, &agent, &day, &ev)
                {
                    text = format!("could not persist run event: {e}");
                    status = TaskStatus::Failed;
                    break;
                }
                me.emit(HarnessLog::SubAgent {
                    task_id: id.clone(),
                    event: ev.clone(),
                });
                match ev {
                    AgentEvent::Text { delta } => text.push_str(&delta),
                    AgentEvent::Approval {
                        id: aid,
                        label,
                        tool,
                        input,
                    } => {
                        // Sub-agent approvals surface to the same human, tagged with the task, with the call's own
                        // input: the hub's rules read the command, so a workspace's Ask rule holds for a helper too.
                        let d = me
                            .ask(ApprovalAsk {
                                run_id: run_id.clone(),
                                tool,
                                label,
                                input,
                            })
                            .await;
                        if session.respond(&aid, d).await.is_err() {
                            break;
                        }
                    }
                    AgentEvent::Done { .. } => {
                        status = TaskStatus::Done;
                        break;
                    }
                    AgentEvent::Error { message } => {
                        text = message;
                        break;
                    }
                    // The CLI process ended without a result: the task failed, it did not hang.
                    AgentEvent::Exit { .. } => {
                        if text.is_empty() {
                            text = "the agent stopped unexpectedly".into();
                        }
                        break;
                    }
                    _ => {}
                }
            }
            me.stops.lock().unwrap().remove(&thread);
            // Revoke the MCP caller as soon as its provider turn ends. A process that lingers
            // after Done/Exit must not publish more artifacts into the completed run.
            run_cleanup.finish().await;
            session.close().await;
            drop(permit);
            me.emit(HarnessLog::TaskFinished {
                task_id: id.clone(),
                status,
                result: text.clone(),
            });
            // The reply is stored in the side thread and reported to the lead's (its pages and documents come along).
            let mut artifacts = vec![];
            let mut receipt = None;
            {
                let s = me.store.lock().unwrap();
                let _ = s.set_status(
                    thread,
                    match status {
                        TaskStatus::Done => "done",
                        TaskStatus::Stopped => "stopped",
                        TaskStatus::Running | TaskStatus::Failed => "failed",
                    },
                );
                if let Ok(r) = sequence_core::runs::report_to_parent(
                    &s,
                    thread,
                    lead,
                    &agent,
                    &title,
                    &text,
                    label.as_deref(),
                ) {
                    artifacts = r.artifacts.iter().map(|a| a.title.clone()).collect();
                    artifacts.extend(
                        r.pages
                            .iter()
                            .filter_map(|p| p["title"].as_str().map(String::from)),
                    );
                    receipt = r.receipt;
                }
                if receipt.is_none() {
                    receipt = sequence_core::runs::child_receipt(&s, thread);
                }
            }
            let _ = tx.send(TaskResult {
                level: receipt.as_ref().map(|r| r.level_words()),
                meta: receipt.as_ref().and_then(|r| r.meta()),
                thread_id: Some(thread),
                agent: Some(agent),
                model: label,
                artifacts,
                ..TaskResult::new(&id, status, &text)
            });
            me.task_runs.lock().unwrap().remove(&id);
        });
    }
    fn emit(&self, l: HarnessLog) {
        if let Some(log) = &self.log {
            log(l);
        }
    }
    async fn ask(&self, a: ApprovalAsk) -> Decision {
        self.emit(HarnessLog::ApprovalAsked {
            run_id: a.run_id.clone(),
            tool: a.tool.clone(),
            label: a.label.clone(),
        });
        let run = a.run_id.clone();
        self.asking
            .lock()
            .unwrap()
            .insert(run.clone(), a.label.clone());
        let cleanup = AskingCleanup {
            asking: self.asking.clone(),
            run_id: run.clone(),
        };
        let d = (self.approver)(a).await;
        self.emit(HarnessLog::ApprovalAnswered {
            run_id: run,
            decision: d,
        });
        drop(cleanup);
        d
    }
}

/// One turn of a side thread, queued or running.
struct Turn {
    thread: i64,
    lead: i64,
    task_id: String,
    spawn: Spawn,
    prompt: String,
    title: String,
    label: Option<String>,
    permit: Option<tokio::sync::OwnedSemaphorePermit>,
    tx: watch::Sender<TaskResult>,
}

#[async_trait]
impl Harness for Arc<LocalHarness> {
    /// A browser when one was set ([`LocalHarness::use_browser`]); no screen and no teammates here.
    async fn caps(&self, _caller: &Caller) -> Caps {
        Caps {
            browser: self.browser.lock().unwrap().is_some(),
            chats: self.chats.load(Ordering::Acquire),
            brain: self.brain_db().is_some(),
            corpus: self.corpus_db().is_some(),
            ..Caps::default()
        }
    }
    fn run_secret(&self, run_id: &str) -> Option<String> {
        if !self.run_fences.lock().unwrap().contains_key(run_id) {
            return None;
        }
        self.secrets.lock().unwrap().get(run_id).cloned()
    }

    fn begin_run_call(&self, run_id: &str, token: &str) -> Result<crate::RunCall, HarnessError> {
        let strict = self.require_managed_runs.load(Ordering::Acquire);
        let secret = self.secrets.lock().unwrap().get(run_id).cloned();
        if strict && secret.is_none() {
            return Err(HarnessError::Failed(
                sequence_core::refusal::Refusal::RelayNotAccepted.message(),
            ));
        }
        let same = |want: &str| {
            want.len() == token.len()
                && want
                    .bytes()
                    .zip(token.bytes())
                    .fold(0u8, |a, (x, y)| a | (x ^ y))
                    == 0
        };
        let connector_scopes = self.connector_secrets.lock().unwrap();
        let scoped = connector_scopes.get(token).cloned();
        let connector_registered = connector_scopes
            .values()
            .any(|scope| matches!(scope, TokenScope::Connector { run_id: r, .. } if r == run_id));
        drop(connector_scopes);
        let scope = match (secret.as_deref(), scoped) {
            (Some(want), _) if same(want) => TokenScope::Run,
            (_, Some(scope)) if matches!(&scope, TokenScope::Connector { run_id: r, .. } if r == run_id) => {
                scope
            }
            (_, _) if secret.is_some() || connector_registered || strict => {
                return Err(HarnessError::Failed(
                    sequence_core::refusal::Refusal::RelayNotAccepted.message(),
                ));
            }
            _ => TokenScope::Run,
        };
        let fence = self.run_fences.lock().unwrap().get(run_id).cloned();
        if let Some(fence) = fence {
            let lease = fence.enter().ok_or_else(|| {
                HarnessError::Failed(sequence_core::refusal::Refusal::RelayNotAccepted.message())
            })?;
            return Ok(crate::RunCall::managed_scoped(
                Box::new(lease),
                fence.cancellation.clone(),
                scope,
            ));
        }
        if strict || self.closed_runs.lock().unwrap().contains(run_id) {
            return Err(HarnessError::Failed(
                sequence_core::refusal::Refusal::RelayNotAccepted.message(),
            ));
        }
        // Explicitly unmanaged harnesses keep the local demo/test behavior.
        Ok(crate::RunCall::unmanaged_scoped(scope))
    }
    async fn connector_run_authorize(
        &self,
        caller: &Caller,
        connector: &str,
        args: &[String],
    ) -> Result<bool, HarnessError> {
        let registered = self
            .connector_runs
            .lock()
            .unwrap()
            .get(&caller.run_id)
            .cloned()
            .unwrap_or_default();
        Ok(registered.iter().any(|argv| {
            argv == args
                && argv
                    .iter()
                    .position(|a| a == "--id")
                    .and_then(|i| argv.get(i + 1))
                    .is_some_and(|id| id == connector)
        }))
    }

    async fn approve(&self, caller: &Caller, tool: &str, input: &Value) -> Decision {
        // #1051: a connector call's scope and "Never ask for sends" come only from a stored row, and this harness has
        // none: the claims are dropped and the approver reads a send that asks.
        let input = match tool == sequence_core::connectors::APPROVAL_TOOL {
            true => sequence_core::connectors::stamp_scope(input, None),
            false => input.clone(),
        };
        let label = sequence_core::asks::label_for(tool, &input);
        self.ask(ApprovalAsk {
            run_id: caller.run_id.clone(),
            tool: tool.into(),
            label,
            input,
        })
        .await
    }

    async fn connector_approve(
        &self,
        caller: &Caller,
        _connector: &str,
        input: &Value,
    ) -> (Decision, Option<String>) {
        (
            self.approve(caller, sequence_core::connectors::APPROVAL_TOOL, input)
                .await,
            None,
        )
    }

    async fn delegate(&self, caller: &Caller, task: &DelegateArgs) -> Result<String, HarnessError> {
        if task.profile.is_some() {
            return Err(HarnessError::Failed(
                "delegate profile is unsupported".into(),
            ));
        }
        if caller.depth >= self.max_depth {
            return Err(HarnessError::DepthCap(self.max_depth));
        }
        if task
            .machine
            .as_deref()
            .is_some_and(|name| !crate::local_machine(name))
        {
            return Err(HarnessError::Failed(
                "Linked computers require the desktop app.".into(),
            ));
        }
        if task.teammate.is_some() {
            return Err(HarnessError::Failed(format!(
                "AI teammates run in the {} app, not here",
                sequence_core::brand::PRODUCT
            )));
        }
        let (agent, prompt) = (task.agent.as_str(), task.prompt.as_str());
        let lead = self.thread_of(&caller.run_id)?;
        // No model named: the order a label names for the agent (Settings' default for the lead's workspace, then its
        // first listed); a read-only one keeps its cheap child model.
        let (model, effort) = {
            let s = (self.store.lock()).map_err(|e| HarnessError::Failed(e.to_string()))?;
            sequence_core::groupchat::delegate_default(
                &s,
                Some(lead),
                agent,
                task.model.as_deref(),
                task.effort.as_deref(),
                task.readonly,
            )
        };
        let run = sequence_core::providers::delegate_args_for(
            agent,
            model.as_deref(),
            effort.as_deref(),
            task.readonly,
        )
        .map_err(HarnessError::Failed)?;
        let task_id = format!("task-{}", self.next.fetch_add(1, Ordering::Relaxed));
        let permit = self.slots.try_acquire(lead);
        let title = task
            .title
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| team::title_of(prompt));
        // The thread comes first, so the child starts knowing its own run id (and can call the harness tools as itself).
        let (thread, run_id) = {
            let s = self.store.lock().unwrap();
            // The cap is checked under the lock that makes the thread, so parallel delegates cannot all pass it.
            if let Some(cap) = team::extra_child_cap(&s, lead, self.slots.limit())
                .map_err(|e| HarnessError::Failed(e.to_string()))?
            {
                return Err(HarnessError::ChildCap(cap));
            }
            let t = s
                .create_thread_as(&title, agent, Some(lead), "chat", None)
                .map_err(|e| HarnessError::Failed(e.to_string()))?;
            let run_id = self.run_ids.run_id(t, agent);
            s.add_run_message(&run_id, t, "user", "text", prompt)
                .map_err(|e| HarnessError::Failed(e.to_string()))?;
            if let Some(mark) = team::model_marker(&run) {
                let _ = s.add_message(t, "agent", "model", &mark);
            }
            let _ = s.set_status(
                t,
                if permit.is_some() {
                    "running"
                } else {
                    "queued"
                },
            );
            (t, run_id)
        };
        let spawn = Spawn {
            agent: agent.into(),
            account_id: None,
            args: run.args.clone(),
            run_id: run_id.clone(),
            thread,
            run_secret: self
                .require_managed_runs
                .load(Ordering::Acquire)
                .then(|| self.ensure_run_secret(&run_id)),
            depth: caller.depth + 1,
        };
        self.bind_run(&run_id, thread);
        let mut run_cleanup = LocalRunCleanup {
            harness: self.clone(),
            run_id: run_id.clone(),
            armed: true,
        };
        // A free slot: the CLI starts now, and a refusal is the lead's error with the new thread taken back, so nothing
        // is left behind. A full batch: the thread is `queued` and starts when a slot frees.
        let session = match permit {
            Some(_) => match self.open(spawn.clone()).await {
                Ok(s) => Some(s),
                Err(e) => {
                    run_cleanup.finish().await;
                    let _ = self.store.lock().unwrap().discard_thread(thread);
                    return Err(HarnessError::Failed(e));
                }
            },
            None => None,
        };
        self.emit(HarnessLog::Delegated {
            parent: caller.run_id.clone(),
            task_id: task_id.clone(),
            thread_id: thread,
            agent: agent.into(),
            depth: caller.depth + 1,
            prompt: prompt.into(),
            model: run.model,
            effort: run.effort,
        });
        let (tx, rx) = watch::channel(TaskResult {
            thread_id: Some(thread),
            agent: Some(agent.into()),
            model: run.label.clone(),
            ..TaskResult::new(&task_id, TaskStatus::Running, "")
        });
        self.tasks.lock().unwrap().insert(task_id.clone(), rx);
        self.task_runs
            .lock()
            .unwrap()
            .insert(task_id.clone(), run_id.clone());
        run_cleanup.armed = false;
        // The session-start card stays byte-stable for the provider's prompt cache, so it no longer
        // names sibling sessions; the helper hears them once, in its task prompt.
        let siblings = sequence_core::whereami::siblings(&self.store.lock().unwrap(), thread);
        let prompt = match siblings.is_empty() {
            true => prompt.into(),
            false => format!("Other sessions here: {}.\n\n{prompt}", siblings.join(", ")),
        };
        self.run_turn(
            Turn {
                thread,
                lead,
                task_id: task_id.clone(),
                spawn,
                prompt,
                title,
                label: run.label,
                permit,
                tx,
            },
            session,
        );
        Ok(task_id)
    }

    async fn threads(&self, caller: &Caller) -> Result<Vec<TeamThread>, HarnessError> {
        let Some(lead) = self.known_thread_of(&caller.run_id) else {
            return Ok(vec![]);
        };
        team::list(&self.store.lock().unwrap(), lead)
            .map_err(|e| HarnessError::Failed(e.to_string()))
    }

    async fn thread_read(
        &self,
        caller: &Caller,
        thread_id: i64,
        limit: u32,
    ) -> Result<TeamTranscript, HarnessError> {
        self.thread_read_page(caller, thread_id, limit, 0).await
    }

    async fn thread_read_page(
        &self,
        caller: &Caller,
        thread_id: i64,
        limit: u32,
        offset: u32,
    ) -> Result<TeamTranscript, HarnessError> {
        let lead = self
            .known_thread_of(&caller.run_id)
            .ok_or_else(|| HarnessError::NoTeam("you have started no sub-agents".into()))?;
        team::read_page(
            &self.store.lock().unwrap(),
            lead,
            thread_id,
            limit as usize,
            offset as usize,
        )
        .map_err(HarnessError::NoTeam)
    }

    async fn thread_archive(
        &self,
        caller: &Caller,
        thread_id: i64,
        archived: bool,
    ) -> Result<TeamThread, HarnessError> {
        let lead = self
            .known_thread_of(&caller.run_id)
            .ok_or_else(|| HarnessError::NoTeam("you have started no sub-agents".into()))?;
        team::set_archived(&self.store.lock().unwrap(), lead, thread_id, archived)
            .map_err(HarnessError::NoTeam)
    }

    async fn thread_edit(
        &self,
        caller: &Caller,
        thread_id: Option<i64>,
        edit: &ThreadEdit,
    ) -> Result<EditedThread, HarnessError> {
        let lead = self.thread_of(&caller.run_id)?;
        team::edit(&self.store.lock().unwrap(), lead, thread_id, edit).map_err(HarnessError::NoTeam)
    }

    /// The lead ends one of its own side threads while it works: the turn stops at once and `await` reports it.
    async fn thread_stop(
        &self,
        caller: &Caller,
        thread_id: i64,
    ) -> Result<TeamThread, HarnessError> {
        let lead = self
            .known_thread_of(&caller.run_id)
            .ok_or_else(|| HarnessError::NoTeam("you have started no sub-agents".into()))?;
        let s = self.store.lock().unwrap();
        let target = team::stop_view(&s, lead, thread_id).map_err(HarnessError::NoTeam)?;
        self.stop_signal(thread_id).notify_one();
        Ok(target)
    }

    async fn thread_message(
        &self,
        caller: &Caller,
        thread_id: i64,
        prompt: &str,
    ) -> Result<String, HarnessError> {
        // A new turn is a new side agent at the next depth, like `delegate` (security review of ux-w17, L5).
        if caller.depth >= self.max_depth {
            return Err(HarnessError::DepthCap(self.max_depth));
        }
        let lead = self
            .known_thread_of(&caller.run_id)
            .ok_or_else(|| HarnessError::NoTeam("you have started no sub-agents".into()))?;
        let (t, packed, model, effort) = {
            let s = self.store.lock().unwrap();
            let t = team::owned(&s, lead, thread_id).map_err(HarnessError::NoTeam)?;
            if matches!(
                ThreadStatus::parse(&t.status),
                Some(ThreadStatus::Running | ThreadStatus::Queued)
            ) {
                return Err(HarnessError::NoTeam(format!(
                    "thread {thread_id} is still working. await it, then message it."
                )));
            }
            // A resume is a running child again, so it takes a token like `delegate`.
            if let Some(cap) = team::extra_child_cap(&s, lead, self.slots.limit())
                .map_err(|e| HarnessError::Failed(e.to_string()))?
            {
                return Err(HarnessError::ChildCap(cap));
            }
            let hist = s.text_messages(thread_id, 4000).unwrap_or_default();
            let packed = sequence_core::context::pack(&[], &hist, prompt, 24_000).prompt;
            let (model, effort) = team::asked_of(&s, thread_id);
            (t, packed, model, effort)
        };
        let run =
            sequence_core::providers::delegate_args(&t.agent, model.as_deref(), effort.as_deref())
                .map_err(HarnessError::Failed)?;
        let run_id = self.run_ids.run_id(thread_id, &t.agent);
        let task_id = format!("task-{}", self.next.fetch_add(1, Ordering::Relaxed));
        let spawn = Spawn {
            agent: t.agent.clone(),
            account_id: None,
            args: run.args.clone(),
            run_id: run_id.clone(),
            thread: thread_id,
            run_secret: self
                .require_managed_runs
                .load(Ordering::Acquire)
                .then(|| self.ensure_run_secret(&run_id)),
            depth: caller.depth + 1,
        };
        // Checked again and claimed in one call under the store lock (security review of ux-w17, M1).
        team::claim_turn_for_run(
            &self.store.lock().unwrap(),
            lead,
            thread_id,
            prompt,
            &run_id,
        )
        .map_err(HarnessError::NoTeam)?;
        self.bind_run(&run_id, thread_id);
        let (tx, rx) = watch::channel(TaskResult {
            thread_id: Some(thread_id),
            agent: Some(t.agent.clone()),
            model: run.label.clone(),
            ..TaskResult::new(&task_id, TaskStatus::Running, "")
        });
        self.tasks.lock().unwrap().insert(task_id.clone(), rx);
        self.task_runs
            .lock()
            .unwrap()
            .insert(task_id.clone(), run_id.clone());
        self.run_turn(
            Turn {
                thread: thread_id,
                lead,
                task_id: task_id.clone(),
                spawn,
                prompt: packed,
                title: t.title,
                label: run.label,
                permit: self.slots.try_acquire(lead),
                tx,
            },
            None,
        );
        Ok(task_id)
    }

    async fn handoff(
        &self,
        caller: &Caller,
        to: i64,
        stage: &str,
        body: &str,
    ) -> Result<i64, HarnessError> {
        // Like `thread_message`: a caller at the delegation cap hands nothing on.
        if caller.depth >= self.max_depth {
            return Err(HarnessError::DepthCap(self.max_depth));
        }
        let from = self.thread_of(&caller.run_id)?;
        inbox::send_in(
            &self.store.lock().unwrap(),
            Some(&caller.run_id),
            from,
            to,
            stage,
            body,
            caller.depth,
        )
        .map_err(HarnessError::NoTeam)
    }

    async fn inbox(&self, caller: &Caller) -> Result<InboxView, HarnessError> {
        let me = self.thread_of(&caller.run_id)?;
        inbox::view(&self.store.lock().unwrap(), me).map_err(HarnessError::Failed)
    }

    async fn await_task(
        &self,
        _caller: &Caller,
        task_id: &str,
        timeout_ms: u64,
    ) -> Result<TaskResult, HarnessError> {
        let rx = self
            .tasks
            .lock()
            .unwrap()
            .get(task_id)
            .cloned()
            .ok_or_else(|| HarnessError::UnknownTask(task_id.into()))?;
        let thread = rx.borrow().thread_id;
        let run_id = self.task_runs.lock().unwrap().get(task_id).cloned();
        let waiting = || {
            if let Some(q) = run_id
                .as_ref()
                .and_then(|run| self.asking.lock().unwrap().get(run).cloned())
            {
                return Some(format!("approval: {q}"));
            }
            let queued = thread
                .and_then(|t| self.store.lock().unwrap().thread(t).ok().flatten())
                .is_some_and(|t| ThreadStatus::Queued.is(&t.status));
            queued.then(|| "a free slot in its batch".to_string())
        };
        Ok(crate::await_with(rx, timeout_ms, crate::AWAIT_HARD_MS, waiting).await)
    }

    async fn memory_read(
        &self,
        caller: &Caller,
        query: &str,
        limit: u32,
    ) -> Result<Vec<MemoryEntry>, HarnessError> {
        self.memory_read_scoped(caller, query, None, limit).await
    }

    async fn memory_read_scoped(
        &self,
        caller: &Caller,
        query: &str,
        scope: Option<&str>,
        limit: u32,
    ) -> Result<Vec<MemoryEntry>, HarnessError> {
        let thread = self.known_thread_of(&caller.run_id);
        let s = self.store.lock().unwrap();
        // A read page is a search, not a turn's pack: `mem_search` ranks every visible match (or all
        // of them, newest first) with no lane caps; `unverified` marks the note's review state.
        if scope == Some("bot") {
            let bot = s
                .bot_of_thread(thread.unwrap_or(-1))
                .map(|(b, _)| b)
                .ok_or_else(|| HarnessError::Failed(NOT_A_BOT_CHAT.into()))?;
            let r = s
                .mem_search(
                    &sequence_core::memlayers::Who::Bot(bot.clone()),
                    &sequence_core::memlayers::Place::default(),
                    query,
                )
                .map_err(HarnessError::Failed)?;
            return Ok(r
                .into_iter()
                .take(limit as usize)
                .map(|(e, unverified)| MemoryEntry {
                    scope: "bot".into(),
                    key: bot.clone(),
                    body: if unverified {
                        format!("[unverified] {}", e.text)
                    } else {
                        e.text
                    },
                    project: None,
                    aliases: None,
                })
                .collect());
        }
        if matches!(scope, Some("workspace") | Some("team")) {
            // The workspace layer is the team's shared brain (`mem_entries`): notes every run in any
            // project of the workspace reads, whatever wrote them (bot notes stay quarantined until
            // reviewed). A run whose project links no workspace has no shared brain to read. A run bound
            // to a peer chat reads that chat's brain instead (S10): its host couriered it to every machine.
            let (who, place) = s.mem_brain_seat(thread.unwrap_or(-1));
            let team_scope = scope == Some("team") && place.team.is_some();
            if place.workspace.is_none() && !team_scope {
                return Err(HarnessError::Failed(
                    "this run's project sits in no workspace".into(),
                ));
            }
            let r = s
                .mem_search_in(thread.unwrap_or(-1), &who, &place, query)
                .map_err(HarnessError::Failed)?;
            return Ok(r
                .into_iter()
                .filter(|(e, _)| {
                    if team_scope {
                        e.layer == sequence_core::memlayers::Layer::Chat
                            && Some(&e.key) == place.team.as_ref()
                    } else {
                        e.layer == sequence_core::memlayers::Layer::Workspace
                    }
                })
                .take(limit as usize)
                .map(|(e, unverified)| MemoryEntry {
                    scope: "workspace".into(),
                    key: e.topic,
                    body: if unverified {
                        format!("[unverified] {}", e.text)
                    } else {
                        e.text
                    },
                    project: None,
                    aliases: None,
                })
                .collect());
        }
        // The reader sees what its seat's turns are given: its person layer, its own
        // project's and chat's layers, its grants — never another project's or chat's. `personal`
        // filters to the person layer, `agent` to the work layers, an unknown scope answers empty.
        let layers = sequence_core::memlayers::scope_layers(scope);
        if layers.is_empty() {
            return Ok(vec![]);
        }
        let (who, place) = s.mem_brain_seat(thread.unwrap_or(-1));
        let r = s
            .mem_search_in(thread.unwrap_or(-1), &who, &place, query)
            .map_err(HarnessError::Failed)?;
        Ok(r.into_iter()
            .filter(|(e, _)| layers.contains(&e.layer))
            .take(limit as usize)
            .map(|(e, unverified)| {
                let scope = match e.layer {
                    sequence_core::memlayers::Layer::Person => "personal",
                    sequence_core::memlayers::Layer::Workspace => "workspace",
                    sequence_core::memlayers::Layer::Bot => "bot",
                    _ => "agent",
                }
                .into();
                let project = (e.layer == sequence_core::memlayers::Layer::Project)
                    .then(|| e.key.clone())
                    .and_then(|k| sequence_core::matememory::scope_folder(&k).map(str::to_string));
                MemoryEntry {
                    scope,
                    key: if e.topic.is_empty() { e.key } else { e.topic },
                    body: if unverified {
                        format!("[unverified] {}", e.text)
                    } else {
                        e.text
                    },
                    project,
                    aliases: None,
                }
            })
            .collect())
    }

    /// The person's past words on a choice, for the calling thread's project (`sequence_core::brain`).
    async fn query_user_brain(
        &self,
        caller: &Caller,
        args: &crate::BrainArgs,
    ) -> Result<Value, HarnessError> {
        let Some(db) = self.brain_db() else {
            return Err(HarnessError::Failed("no imported history to read".into()));
        };
        let project = match self.known_thread_of(&caller.run_id) {
            Some(t) => {
                self.store
                    .lock()
                    .unwrap()
                    .memory_tags_for_thread(t)
                    .map_err(|e| HarnessError::Failed(e.to_string()))?
                    .project
            }
            None => None,
        };
        let here = sequence_core::brain::Here {
            project,
            now_ms: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0),
        };
        let ask = args.ask();
        tokio::task::spawn_blocking(move || {
            let b =
                sequence_core::brain::BrainStore::open_read_only(&db).map_err(|e| e.to_string())?;
            b.ask(&ask, &here).map(|a| a.reply.to_value())
        })
        .await
        .map_err(|e| HarnessError::Failed(e.to_string()))?
        .map_err(HarnessError::Failed)
    }

    /// The team's corpus, searched and read as the person themselves would (every tag, `sequence_core::corpus`).
    async fn corpus(&self, _caller: &Caller, a: &CorpusArgs) -> Result<Value, HarnessError> {
        let Some(db) = self.corpus_db() else {
            return Ok(crate::corpus_unavailable());
        };
        let a = a.clone();
        tokio::task::spawn_blocking(move || {
            use sequence_core::corpus::{CorpusStore, Reader};
            use sequence_core::memembed::Embedder;
            let s = CorpusStore::open(&db).map_err(|e| e.to_string())?;
            let reader = Reader::new(s.all_tags().map_err(|e| e.to_string())?);
            if a.action == "read" {
                return match s
                    .read_doc(a.doc_id.unwrap_or_default(), &reader)
                    .map_err(|e| e.to_string())?
                {
                    Some(d) => Ok(crate::corpus_doc_json(
                        &d,
                        a.offset.unwrap_or_default() as usize,
                    )),
                    None => Ok(serde_json::json!({"status": "not_found"})),
                };
            }
            let embedder = seq_providers::embed_ollama::OllamaEmbedder::detect();
            let budget = a
                .budget
                .unwrap_or(crate::CORPUS_BUDGET)
                .clamp(crate::CORPUS_BUDGET_MIN, crate::CORPUS_BUDGET_MAX)
                as usize;
            let f = s
                .search(
                    a.query.as_deref().unwrap_or_default(),
                    &reader,
                    embedder.as_ref().map(|e| e as &dyn Embedder),
                    budget,
                )
                .map_err(|e| e.to_string())?;
            Ok(crate::corpus_found_json(&f))
        })
        .await
        .map_err(|e| HarnessError::Failed(e.to_string()))?
        .map_err(HarnessError::Failed)
    }

    /// The person's chats in this store, the caller's own chat left out (`sequence_core::mychats`).
    async fn chats(&self, caller: &Caller, a: &ChatsArgs) -> Result<Value, HarnessError> {
        if !self.chats.load(Ordering::Acquire) {
            return Err(HarnessError::Failed(crate::CHATS_REFUSED.into()));
        }
        let from = self.known_thread_of(&caller.run_id);
        let ask = sequence_core::mychats::Ask {
            action: a.action.clone(),
            query: a.query.clone(),
            chat_id: a.chat_id,
            limit: a.limit,
            scope: None,
        };
        sequence_core::mychats::call(&self.store.lock().unwrap(), from, &ask)
            .map_err(HarnessError::Failed)
    }

    async fn memory_write(&self, caller: &Caller, e: MemoryEntry) -> Result<(), HarnessError> {
        if e.scope == "bot" {
            let thread = self.thread_of(&caller.run_id)?;
            let s = self.store.lock().unwrap();
            let bot = s
                .bot_of_thread(thread)
                .map(|(b, _)| b)
                .ok_or_else(|| HarnessError::Failed(NOT_A_BOT_CHAT.into()))?;
            let text = if e.key.trim().is_empty() {
                e.body.clone()
            } else {
                format!("{}: {}", e.key.trim(), e.body)
            };
            // The topic and aliases are the agent's; where it came from is the calling run's chat, never an argument.
            let title = s.thread(thread).ok().flatten().map(|t| t.title);
            let opts = sequence_core::memlayers::MemOpts {
                kind: "note".into(),
                source: format!("run:{}", caller.run_id),
                topic: e.key.trim().to_string(),
                aliases: e.aliases.clone().unwrap_or_default(),
                origin: sequence_core::memlayers::Origin {
                    anchor: None,
                    kind: "chat".into(),
                    reference: thread.to_string(),
                    label: title.map(|t| format!("# {t}")).unwrap_or_default(),
                },
                ..Default::default()
            };
            s.mem_remember(
                &sequence_core::memlayers::Who::Bot(bot),
                &sequence_core::memlayers::Place::default(),
                sequence_core::memlayers::Layer::Bot,
                &text,
                &opts,
            )
            .map_err(HarnessError::Failed)?;
            drop(s);
            self.emit(HarnessLog::MemoryWritten {
                by: caller.run_id.clone(),
                scope: e.scope,
                key: e.key,
            });
            return Ok(());
        }
        if matches!(e.scope.as_str(), "workspace" | "team") {
            let thread = self.thread_of(&caller.run_id)?;
            let s = self.store.lock().unwrap();
            let (who, place) = s.mem_brain_seat(thread);
            // A run bound to a peer chat writes to the chat's own shared brain (S10): queued here, sealed
            // and couriered by the chat's host, materialized on every machine. A bot does not sign its
            // person's notes.
            if e.scope == "team" && place.team.is_some() {
                if matches!(who, sequence_core::memlayers::Who::Bot(_)) {
                    return Err(HarnessError::Failed(
                        "a bot does not write the team's brain".into(),
                    ));
                }
                let at = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or_default();
                s.mem_team_queue(
                    place.team.as_deref().unwrap_or_default(),
                    e.key.trim(),
                    &e.body,
                    at,
                )
                .map_err(HarnessError::Failed)?;
                drop(s);
                self.emit(HarnessLog::MemoryWritten {
                    by: caller.run_id.clone(),
                    scope: e.scope,
                    key: e.key,
                });
                return Ok(());
            }
            // The workspace layer of `mem_entries` is the team's shared brain: the note reaches every
            // run in any project of it, and the seat decides what may write (a bot is refused: it keeps
            // only its own memory). A run whose project links no workspace has no brain to write to.
            if place.workspace.is_none() {
                return Err(HarnessError::Failed(
                    "this run's project sits in no workspace".into(),
                ));
            }
            s.mem_may_write_in(thread, sequence_core::memlayers::Layer::Workspace, &place)
                .map_err(HarnessError::Failed)?;
            let text = if e.key.trim().is_empty() {
                e.body.clone()
            } else {
                format!("{}: {}", e.key.trim(), e.body)
            };
            let title = s.thread(thread).ok().flatten().map(|t| t.title);
            let opts = sequence_core::memlayers::MemOpts {
                kind: "note".into(),
                source: format!("run:{}", caller.run_id),
                topic: e.key.trim().to_string(),
                aliases: e.aliases.clone().unwrap_or_default(),
                origin: sequence_core::memlayers::Origin {
                    anchor: None,
                    kind: "chat".into(),
                    reference: thread.to_string(),
                    label: title.map(|t| format!("# {t}")).unwrap_or_default(),
                },
                ..Default::default()
            };
            s.mem_remember(
                &who,
                &place,
                sequence_core::memlayers::Layer::Workspace,
                &text,
                &opts,
            )
            .map_err(HarnessError::Failed)?;
            drop(s);
            self.emit(HarnessLog::MemoryWritten {
                by: caller.run_id.clone(),
                scope: e.scope,
                key: e.key,
            });
            return Ok(());
        }
        if !["personal", "agent"].contains(&e.scope.as_str()) {
            return Err(HarnessError::Failed(crate::unknown_memory_scope(&e.scope)));
        }
        // A note an agent writes lands at the layer its scope names in this run's own place, as the app's
        // harness files it (factory ticket 15: every note was written global, so every project's runs read
        // it): `personal` is the person's own layer, `agent` this run's project, chat or — neither present —
        // the person's. An agent writes only where it sits: a project it names must be its own.
        let thread = self.thread_of(&caller.run_id)?;
        {
            let s = self.store.lock().unwrap();
            let tags = s
                .memory_tags_for_thread(thread)
                .map_err(|x| HarnessError::Failed(x.to_string()))?;
            if let Some(asked) = e
                .project
                .as_deref()
                .map(str::trim)
                .filter(|p| !p.is_empty())
            {
                let own = tags
                    .project
                    .as_deref()
                    .map(sequence_core::store::project_key);
                if own.as_deref() != Some(sequence_core::store::project_key(asked).as_str()) {
                    return Err(HarnessError::Failed(format!(
                        "memory_write files a note in this run's own project only ({}); leave project out",
                        tags.project.as_deref().unwrap_or("this chat has no project folder")
                    )));
                }
            }
            s.mem_remember_scoped(
                thread,
                &e.scope,
                &e.key,
                &e.body,
                e.aliases.as_deref(),
                &caller.run_id,
            )
            .map_err(HarnessError::Failed)?;
        }
        self.emit(HarnessLog::MemoryWritten {
            by: caller.run_id.clone(),
            scope: e.scope,
            key: e.key,
        });
        Ok(())
    }

    async fn run_search(
        &self,
        caller: &Caller,
        query: &str,
        thread_id: Option<i64>,
        kinds: &[sequence_core::runlog::Kind],
        limit: u32,
    ) -> Result<Vec<sequence_core::runlog::Hit>, HarnessError> {
        let thread = crate::own_runlog_thread(self.known_thread_of(&caller.run_id), thread_id)?;
        let root = {
            let s = self.store.lock().unwrap();
            crate::check_runlog_thread(&s, thread)?;
            s.runlog_root()
                .map(std::path::Path::to_path_buf)
                .ok_or_else(|| HarnessError::Failed("this harness has no run log".into()))?
        };
        sequence_core::runlog::RunLog::at(root)
            .search(query, Some(thread), kinds, limit as usize)
            .map_err(|e| HarnessError::Failed(e.to_string()))
    }

    async fn session_search(
        &self,
        caller: &Caller,
        query: &str,
        thread_id: Option<i64>,
        kinds: &[sequence_core::runlog::Kind],
        limit: u32,
    ) -> Result<Vec<sequence_core::runlog::Hit>, HarnessError> {
        let own = self.known_thread_of(&caller.run_id);
        let pilot = own.and_then(|t| self.store.lock().unwrap().session_pilot(t));
        let Some(pilot) = pilot else {
            return self
                .run_search(caller, query, thread_id, kinds, limit)
                .await;
        };
        self.store
            .lock()
            .unwrap()
            .session_search(&pilot, query, thread_id, kinds, limit as usize)
            .map_err(HarnessError::Failed)
    }

    async fn run_read(
        &self,
        caller: &Caller,
        thread_id: i64,
        from: u64,
        to: Option<u64>,
    ) -> Result<sequence_core::runlog::Page, HarnessError> {
        let own = self.known_thread_of(&caller.run_id);
        // A Pilot's run reads any session it may search (MEMORY-SYNC S4); any other run, its own chat only.
        let thread = crate::own_runlog_thread(own, Some(thread_id)).or_else(|e| {
            let s = self.store.lock().unwrap();
            own.and_then(|t| s.session_pilot(t))
                .and_then(|c| s.session_scope(&c, Some(thread_id)).ok())
                .map(|_| thread_id)
                .ok_or(e)
        })?;
        let root = {
            let s = self.store.lock().unwrap();
            crate::check_runlog_thread(&s, thread)?;
            s.runlog_root()
                .map(std::path::Path::to_path_buf)
                .ok_or_else(|| HarnessError::Failed("this harness has no run log".into()))?
        };
        sequence_core::runlog::RunLog::at(root)
            .read_page(thread, from, to)
            .map_err(|e| HarnessError::Failed(e.to_string()))
    }

    async fn artifact(
        &self,
        caller: &Caller,
        a: ArtifactArgs,
    ) -> Result<ArtifactRef, HarnessError> {
        let p = sequence_core::artifacts::publish(
            a.id.as_deref(),
            a.title.as_deref(),
            &a.kind,
            &a.content,
        )
        .map_err(HarnessError::Failed)?;
        // Keep the run mapping locked through the store write. `finish_run` takes this same
        // lock, so it either waits for an in-flight publish or revokes later calls.
        let runs = self.threads.lock().unwrap();
        let thread = runs.get(&caller.run_id).copied().ok_or_else(|| {
            HarnessError::Failed(sequence_core::refusal::Refusal::RelayNotAccepted.message())
        })?;
        let row = self
            .store
            .lock()
            .unwrap()
            .add_run_artifact(
                &caller.run_id,
                thread,
                &p.key,
                &p.title,
                "",
                &p.kind,
                &p.language,
                &p.content,
            )
            .map_err(|e| HarnessError::Failed(e.to_string()))?;
        drop(runs);
        self.emit(HarnessLog::Artifact {
            run_id: caller.run_id.clone(),
            id: row.key.clone(),
            version: row.version,
            title: row.title.clone(),
        });
        Ok(ArtifactRef {
            id: row.key,
            version: row.version,
            title: row.title,
            kind: p.language,
        })
    }

    async fn show(&self, caller: &Caller, kind: &str, data: &Value) -> Result<(), HarnessError> {
        if matches!(kind, "file" | "artifact") {
            return Err(HarnessError::Failed(
                "Inline previews need a chat open in the app".into(),
            ));
        }
        let thread = self.threads.lock().unwrap().get(&caller.run_id).copied();
        sequence_core::artifacts::check_widget_in(kind, data, thread)
            .map_err(HarnessError::Failed)?;
        self.emit(HarnessLog::Widget {
            run_id: caller.run_id.clone(),
            widget: kind.into(),
            data: data.clone(),
        });
        Ok(())
    }

    async fn browser(&self, caller: &Caller, a: &BrowserArgs) -> Result<BrowserOut, HarnessError> {
        let tool = self.browser.lock().unwrap().clone();
        match tool {
            Some(t) => t.call(caller, a).await,
            None => Err(HarnessError::Failed(
                "this harness has no browser; the Sequence app provides one".into(),
            )),
        }
    }
}

#[cfg(test)]
mod run_proof_tests {
    use super::*;

    #[tokio::test]
    async fn local_mcp_artifact_is_associated_with_the_calling_run() {
        let store = sequence_core::Store::memory_db().unwrap();
        let approver: Approver = Arc::new(|_| Box::pin(async { Decision::Deny }));
        let spawner: Spawner = Arc::new(|_| Box::pin(async { Err("unused".into()) }));
        let harness = LocalHarness::new(store, approver, spawner, 2);
        let run_id = "mcp-proof-run";
        let thread = harness
            .store
            .lock()
            .unwrap()
            .create_thread("mcp proof", "claude", None)
            .unwrap();
        harness.bind_run(run_id, thread);
        harness
            .store
            .lock()
            .unwrap()
            .add_run_message(run_id, thread, "user", "text", "publish a page")
            .unwrap();

        harness
            .artifact(
                &Caller {
                    run_id: run_id.into(),
                    depth: 0,
                },
                ArtifactArgs {
                    id: None,
                    title: Some("MCP page".into()),
                    kind: "html".into(),
                    content: "<h1>run proof</h1>".into(),
                    open: false,
                },
            )
            .await
            .unwrap();

        let snapshot = harness
            .store
            .lock()
            .unwrap()
            .run_proof_snapshot(run_id, thread)
            .unwrap();
        assert_eq!(snapshot.messages.len(), 1);
        assert_eq!(snapshot.artifacts.len(), 1);
        assert_eq!(snapshot.artifacts[0].title, "MCP page");

        harness.finish_run(run_id).await;
        assert!(harness.begin_run_call(run_id, "").is_err());
        assert!(harness
            .delegate(
                &Caller {
                    run_id: run_id.into(),
                    depth: 0
                },
                &DelegateArgs::new("codex", "must not resurrect a finished run"),
            )
            .await
            .is_err());
        assert!(harness
            .artifact(
                &Caller {
                    run_id: run_id.into(),
                    depth: 0
                },
                ArtifactArgs {
                    id: None,
                    title: Some("Late page".into()),
                    kind: "html".into(),
                    content: "<h1>too late</h1>".into(),
                    open: false,
                },
            )
            .await
            .is_err());
        assert_eq!(
            harness
                .store
                .lock()
                .unwrap()
                .run_proof_snapshot(run_id, thread)
                .unwrap()
                .artifacts
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn local_mcp_publish_racing_run_finish_is_either_saved_before_or_refused_after() {
        let store = sequence_core::Store::memory_db().unwrap();
        let approver: Approver = Arc::new(|_| Box::pin(async { Decision::Deny }));
        let spawner: Spawner = Arc::new(|_| Box::pin(async { Err("unused".into()) }));
        let harness = LocalHarness::new(store, approver, spawner, 2);
        let run_id = "mcp-race-run";
        let thread = harness
            .store
            .lock()
            .unwrap()
            .create_thread("race", "claude", None)
            .unwrap();
        harness.bind_run(run_id, thread);

        let publishing = {
            let harness = harness.clone();
            let lease = harness.begin_run_call(run_id, "").unwrap();
            tokio::spawn(async move {
                let _lease = lease;
                harness
                    .artifact(
                        &Caller {
                            run_id: run_id.into(),
                            depth: 0,
                        },
                        ArtifactArgs {
                            id: None,
                            title: Some("Race page".into()),
                            kind: "html".into(),
                            content: "<p>race</p>".into(),
                            open: false,
                        },
                    )
                    .await
            })
        };
        let finishing = {
            let harness = harness.clone();
            tokio::spawn(async move { harness.finish_run(run_id).await })
        };
        let published = publishing.await.unwrap();
        finishing.await.unwrap();
        assert!(
            published.is_ok(),
            "an admitted write drains before finish: {published:?}"
        );
        assert!(harness.begin_run_call(run_id, "").is_err());
        assert_eq!(
            harness
                .store
                .lock()
                .unwrap()
                .run_proof_snapshot(run_id, thread)
                .unwrap()
                .artifacts
                .len(),
            1
        );
        assert!(harness
            .artifact(
                &Caller {
                    run_id: run_id.into(),
                    depth: 0,
                },
                ArtifactArgs {
                    id: None,
                    title: Some("Late page".into()),
                    kind: "html".into(),
                    content: "<p>late</p>".into(),
                    open: false,
                },
            )
            .await
            .is_err());
        assert_eq!(
            harness
                .store
                .lock()
                .unwrap()
                .run_proof_snapshot(run_id, thread)
                .unwrap()
                .artifacts
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn strict_managed_runs_require_their_secret_and_drain_before_revoke_returns() {
        let store = sequence_core::Store::memory_db().unwrap();
        let approver: Approver = Arc::new(|_| Box::pin(async { Decision::Deny }));
        let spawner: Spawner = Arc::new(|_| Box::pin(async { Err("unused".into()) }));
        let harness = LocalHarness::new(store, approver, spawner, 2);
        harness.require_managed_runs();
        let thread = harness
            .store
            .lock()
            .unwrap()
            .create_thread("managed", "claude", None)
            .unwrap();
        harness.bind_run("managed-run", thread);
        let secret = harness.run_secret_for("managed-run").unwrap();
        assert!(harness.begin_run_call("managed-run", "").is_err());
        assert!(harness.begin_run_call("managed-run", "wrong").is_err());
        let lease = harness.begin_run_call("managed-run", &secret).unwrap();
        let finish_harness = harness.clone();
        let finishing = tokio::spawn(async move { finish_harness.finish_run("managed-run").await });
        tokio::task::yield_now().await;
        assert!(
            !finishing.is_finished(),
            "accepted MCP work drains before settlement"
        );
        assert!(harness.begin_run_call("managed-run", &secret).is_err());
        drop(lease);
        tokio::time::timeout(std::time::Duration::from_secs(1), finishing)
            .await
            .unwrap()
            .unwrap();
        assert!(harness.begin_run_call("managed-run", &secret).is_err());
        assert!(harness.run_secret("managed-run").is_none());
    }
}

/// Factory ticket 15: the memory tools of a `seqd brief` run follow the app's rules. A run writes into its own thread's
/// project and chat (never global, never another project's), and reads the global notes, its project's and its chat's.
#[cfg(test)]
mod memory_scope_tests {
    use super::*;
    use crate::Harness;
    use sequence_core::store::MemoryTags;

    fn harness() -> Arc<LocalHarness> {
        let approver: Approver = Arc::new(|_| Box::pin(async { Decision::Deny }));
        let spawner: Spawner = Arc::new(|_| Box::pin(async { Err("unused".into()) }));
        LocalHarness::new(
            sequence_core::Store::memory_db().unwrap(),
            approver,
            spawner,
            2,
        )
    }
    fn at(run: &str) -> Caller {
        Caller {
            run_id: run.into(),
            depth: 0,
        }
    }
    fn note(key: &str, project: Option<&str>) -> MemoryEntry {
        MemoryEntry {
            // Any flat scope keeps these tests on the project-note path; "workspace" is the shared
            // brain now (mem_entries), refused with no linked workspace.
            scope: "agent".into(),
            key: key.into(),
            body: format!("{key} notes"),
            project: project.map(str::to_string),
            aliases: None,
        }
    }
    async fn keys(h: &Arc<LocalHarness>, run: &str, q: &str) -> Vec<String> {
        let mut k: Vec<String> = h
            .memory_read(&at(run), q, 20)
            .await
            .unwrap()
            .into_iter()
            .map(|e| e.key)
            .collect();
        k.sort();
        k
    }

    /// A note a run in project A writes is A's: a run in project B never reads it. It was written as a global note, so
    /// every project's runs read it.
    #[tokio::test]
    async fn a_note_written_in_project_a_is_never_read_in_project_b() {
        let h = harness();
        let (a, b, a2) = {
            let s = h.store.lock().unwrap();
            let mk = |t: &str, p: &str| {
                s.create_thread_as(t, "claude", None, "chat", Some(p))
                    .unwrap()
            };
            (
                mk("A", "/w/alpha"),
                mk("B", "/w/beta"),
                mk("A again", "/w/alpha/"),
            )
        };
        for (run, t) in [("run-a", a), ("run-b", b), ("run-a2", a2)] {
            h.bind_run(run, t);
        }
        h.memory_write(&at("run-a"), note("deploy", None))
            .await
            .unwrap();
        assert_eq!(keys(&h, "run-a", "").await, ["deploy"]);
        assert_eq!(
            keys(&h, "run-a2", "").await,
            ["deploy"],
            "same project, another chat, another spelling"
        );
        assert_eq!(
            keys(&h, "run-b", "").await,
            Vec::<String>::new(),
            "project B never reads A's note"
        );
        assert_eq!(keys(&h, "run-b", "deploy").await, Vec::<String>::new());
        // The note is the project's layered entry: its key names the folder, its origin the chat it came from.
        let s = h.store.lock().unwrap();
        let stored = s
            .mem_owned(&sequence_core::memlayers::Who::Person("me".into()))
            .unwrap();
        assert_eq!(stored.len(), 1);
        let e = &stored[0];
        assert_eq!(e.layer.as_str(), "project");
        assert_eq!(e.key, "project:/w/alpha");
        assert_eq!(e.origin.reference, a.to_string());
    }

    /// A run files a note only in its own project: another project's is refused and nothing is written; its own
    /// project, in any spelling, or none, is its own thread's.
    #[tokio::test]
    async fn a_run_cannot_write_into_another_project_s_memory() {
        let h = harness();
        let (a, c) = {
            let s = h.store.lock().unwrap();
            (
                s.create_thread_as("A", "claude", None, "chat", Some("/w/alpha"))
                    .unwrap(),
                s.create_thread("No folder", "claude", None).unwrap(),
            )
        };
        h.bind_run("run-a", a);
        h.bind_run("run-c", c);
        for run in ["run-a", "run-c"] {
            let e = h
                .memory_write(&at(run), note("k", Some("/w/beta")))
                .await
                .expect_err("not this run's project")
                .to_string();
            assert!(e.contains("own project"), "{e}");
        }
        assert!(h
            .store
            .lock()
            .unwrap()
            .mem_owned(&sequence_core::memlayers::Who::Person("me".into()))
            .unwrap()
            .is_empty());
        h.memory_write(&at("run-a"), note("k", Some("/w/alpha/")))
            .await
            .unwrap();
        assert_eq!(
            h.store
                .lock()
                .unwrap()
                .mem_owned(&sequence_core::memlayers::Who::Person("me".into()))
                .unwrap()
                .len(),
            1
        );
    }

    /// The workspace scope is the team's shared brain (`mem_entries` workspace layer): a note one run
    /// writes is read by a run in another project of the same workspace, and a run whose project sits
    /// in no workspace is told plainly instead of filing a project note called "workspace".
    #[tokio::test]
    async fn a_workspace_note_reaches_every_project_in_the_workspace() {
        let h = harness();
        let (a, b, c) = {
            let s = h.store.lock().unwrap();
            let ws = s.create_workspace("W", "me").unwrap();
            s.workspace_link(
                &ws.id,
                "me",
                sequence_core::workspaces::LinkKind::Project,
                "/w/alpha",
            )
            .unwrap();
            s.workspace_link(
                &ws.id,
                "me",
                sequence_core::workspaces::LinkKind::Project,
                "/w/beta",
            )
            .unwrap();
            (
                s.create_thread_as("A", "claude", None, "chat", Some("/w/alpha"))
                    .unwrap(),
                s.create_thread_as("B", "claude", None, "chat", Some("/w/beta"))
                    .unwrap(),
                s.create_thread_as("C", "claude", None, "chat", Some("/w/outside"))
                    .unwrap(),
            )
        };
        for (run, t) in [("run-a", a), ("run-b", b), ("run-c", c)] {
            h.bind_run(run, t);
        }
        let entry = MemoryEntry {
            scope: "workspace".into(),
            key: "deploy".into(),
            body: "ship on Friday only".into(),
            project: None,
            aliases: None,
        };
        h.memory_write(&at("run-a"), entry).await.unwrap();
        // Another project's run in the same workspace reads it.
        let got = h
            .memory_read_scoped(&at("run-b"), "deploy", Some("workspace"), 10)
            .await
            .unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].key, "deploy");
        assert!(got[0].body.contains("ship on Friday only"));
        // "team" is the same shared brain, read and write alike.
        h.memory_write(
            &at("run-b"),
            MemoryEntry {
                scope: "team".into(),
                key: "review".into(),
                body: "two people approve".into(),
                project: None,
                aliases: None,
            },
        )
        .await
        .unwrap();
        let got = h
            .memory_read_scoped(&at("run-a"), "review", Some("team"), 10)
            .await
            .unwrap();
        assert_eq!(got.len(), 1);
        assert!(got[0].body.contains("two people approve"));
        // A run whose project is in no workspace is refused, read and write alike.
        let e = h
            .memory_read_scoped(&at("run-c"), "deploy", Some("workspace"), 10)
            .await
            .expect_err("no workspace")
            .to_string();
        assert!(e.contains("no workspace"), "{e}");
        let e = h
            .memory_write(
                &at("run-c"),
                MemoryEntry {
                    scope: "workspace".into(),
                    key: "x".into(),
                    body: "y".into(),
                    project: None,
                    aliases: None,
                },
            )
            .await
            .expect_err("no workspace")
            .to_string();
        assert!(e.contains("no workspace"), "{e}");
    }

    /// run_search and run_read see this chat's log only: another thread is refused, and a hit names the line.
    #[tokio::test]
    async fn a_run_searches_and_reads_its_own_run_log_only() {
        let _root = tempfile::Builder::new()
            .prefix("seq-runlog-tools-")
            .tempdir()
            .unwrap();
        let root = _root.path().to_path_buf();
        let store = sequence_core::Store::memory_db()
            .unwrap()
            .with_runlog(&root);
        let approver: Approver = Arc::new(|_| Box::pin(async { Decision::Deny }));
        let spawner: Spawner = Arc::new(|_| Box::pin(async { Err("unused".into()) }));
        let h = LocalHarness::new(store, approver, spawner, 2);
        let (mine, other) = {
            let s = h.store.lock().unwrap();
            (
                s.create_thread("Mine", "claude", None).unwrap(),
                s.create_thread("Other", "codex", None).unwrap(),
            )
        };
        h.bind_run("run-mine", mine);
        h.bind_run("run-other", other);
        {
            let s = h.store.lock().unwrap();
            let root = s.runlog_root().unwrap().to_path_buf();
            let log = sequence_core::runlog::RunLog::open(&root).unwrap();
            log.append(
                mine,
                sequence_core::runlog::user_record("claude", "fix the cache miss"),
            )
            .unwrap();
            log.append(
                other,
                sequence_core::runlog::user_record("codex", "fix the cache miss"),
            )
            .unwrap();
        }
        let hits = h
            .run_search(&at("run-mine"), "cache", None, &[], 8)
            .await
            .unwrap();
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(hits[0].thread_id, mine);
        assert!(hits[0].snippet.contains("cache miss"), "{hits:?}");
        // run_read answers a page ({records, next_from}) so one call stays bounded.
        let recs = h
            .run_read(&at("run-mine"), mine, 1, None)
            .await
            .unwrap()
            .records;
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].text, "fix the cache miss");
        let why = h
            .run_search(&at("run-mine"), "cache", Some(other), &[], 8)
            .await
            .expect_err("another chat")
            .to_string();
        assert!(why.contains("this chat only"), "{why}");
        let why = h
            .run_read(&at("run-mine"), other, 1, None)
            .await
            .expect_err("another chat")
            .to_string();
        assert!(why.contains("this chat only"), "{why}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// MEMORY-SYNC S4: a Pilot's run searches and reads every one of its own sessions (run_search with all_sessions),
    /// another Pilot's only when the person shares them; plain run_search stays this chat only; continuing a session
    /// is a header and spawns no run (no summary).
    #[tokio::test]
    async fn a_pilot_s_run_searches_and_reads_all_its_own_sessions() {
        let _root = tempfile::Builder::new()
            .prefix("seq-runlog-pilot-")
            .tempdir()
            .unwrap();
        let root = _root.path().to_path_buf();
        let spawned = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = spawned.clone();
        let approver: Approver = Arc::new(|_| Box::pin(async { Decision::Deny }));
        let spawner: Spawner = Arc::new(move |_| {
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Box::pin(async { Err("unused".into()) })
        });
        let store = sequence_core::Store::memory_db()
            .unwrap()
            .with_runlog(&root);
        let h = LocalHarness::new(store, approver, spawner, 2);
        let (a, b, c) = {
            let s = h.store.lock().unwrap();
            let t = |title: &str, pilot: &str| {
                let t = s.create_thread(title, "claude", None).unwrap();
                let marker = serde_json::json!({ "type": "teammate", "id": pilot });
                s.add_message(t, "agent", "teammate", &marker.to_string())
                    .unwrap();
                t
            };
            (
                t("pricing", "scout"),
                t("editor", "scout"),
                t("research", "atlas"),
            )
        };
        let log = sequence_core::runlog::RunLog::open(&root).unwrap();
        for (t, text) in [
            (a, "the free tier is capped at three seats"),
            (b, "the editor saves to the plans table"),
            (c, "competitor raised the team plan to fifteen"),
        ] {
            log.append(t, sequence_core::runlog::user_record("claude", text))
                .unwrap();
        }
        h.bind_run("run-b", b);
        let threads = |hits: Vec<sequence_core::runlog::Hit>| -> Vec<i64> {
            hits.into_iter().map(|x| x.thread_id).collect()
        };
        // run_search is this chat only, as before.
        assert!(h
            .run_search(&at("run-b"), "seats", None, &[], 20)
            .await
            .unwrap()
            .is_empty());
        // With all_sessions: every session of this Pilot.
        let own = h
            .session_search(&at("run-b"), "seats", None, &[], 20)
            .await
            .unwrap();
        assert_eq!(threads(own), [a]);
        assert_eq!(
            h.run_read(&at("run-b"), a, 1, None)
                .await
                .unwrap()
                .records
                .len(),
            1
        );
        // Another Pilot's: not found and not read, until the person shares sessions.
        assert!(h
            .session_search(&at("run-b"), "fifteen", None, &[], 20)
            .await
            .unwrap()
            .is_empty());
        assert!(h.run_read(&at("run-b"), c, 1, None).await.is_err());
        h.store.lock().unwrap().set_sessions_shared(true).unwrap();
        let shared = h
            .session_search(&at("run-b"), "fifteen", None, &[], 20)
            .await
            .unwrap();
        assert_eq!(threads(shared), [c]);
        assert!(h.run_read(&at("run-b"), c, 1, None).await.is_ok());
        // Continuing a session: a fixed header, and no run was spawned for any of this.
        let s = h.store.lock().unwrap();
        assert_eq!(
            s.session_continue("scout", a).unwrap(),
            s.session_continue("scout", a).unwrap()
        );
        drop(s);
        assert_eq!(spawned.load(std::sync::atomic::Ordering::SeqCst), 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// One run_read call is bounded however long the thread or large its blobs; paging reaches the end.
    #[tokio::test]
    async fn run_read_pages_a_long_thread_with_a_huge_blob() {
        let _root = tempfile::Builder::new()
            .prefix("seq-runlog-page-")
            .tempdir()
            .unwrap();
        let root = _root.path().to_path_buf();
        let store = sequence_core::Store::memory_db()
            .unwrap()
            .with_runlog(&root);
        let approver: Approver = Arc::new(|_| Box::pin(async { Decision::Deny }));
        let spawner: Spawner = Arc::new(|_| Box::pin(async { Err("unused".into()) }));
        let h = LocalHarness::new(store, approver, spawner, 2);
        let t = h
            .store
            .lock()
            .unwrap()
            .create_thread("Long", "claude", None)
            .unwrap();
        h.bind_run("run-long", t);
        let log = sequence_core::runlog::RunLog::open(&root).unwrap();
        for i in 1..=200 {
            let text = if i == 77 {
                "b".repeat(100 * 1024)
            } else {
                format!("note {i}")
            };
            log.append(t, sequence_core::runlog::user_record("claude", &text))
                .unwrap();
        }
        let (mut from, mut seen) = (1, 0);
        loop {
            let page = h.run_read(&at("run-long"), t, from, None).await.unwrap();
            let bytes: usize = page.records.iter().map(|r| r.text.len()).sum();
            assert!(page.records.len() <= 50 && bytes <= 16 * 1024 + 64);
            seen += page.records.len();
            let Some(next) = page.next_from else { break };
            from = next;
        }
        assert_eq!(seen, 200);
        let review = h
            .store
            .lock()
            .unwrap()
            .create_thread_as("Review", "claude", Some(t), "review", None)
            .unwrap();
        log.append(
            review,
            sequence_core::runlog::user_record("claude", "private patch"),
        )
        .unwrap();
        h.bind_run("reviewer", review);
        assert!(h.run_read(&at("reviewer"), review, 1, None).await.is_err());
        assert!(h
            .run_search(&at("reviewer"), "private", None, &[], 10)
            .await
            .is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A run reads its own chat's notes (and its side threads', as the chat) beside the global notes, never another
    /// chat's. Its search named only the project, so a chat's note was never found.
    #[tokio::test]
    async fn a_run_reads_its_own_chat_s_notes_and_never_another_chat_s() {
        let h = harness();
        let (c7, side, c8) = {
            let s = h.store.lock().unwrap();
            let c7 = s.create_thread("Chat 7", "claude", None).unwrap();
            let side = s.create_thread("Side of 7", "codex", Some(c7)).unwrap();
            let c8 = s.create_thread("Chat 8", "claude", None).unwrap();
            let chat = |c: i64| MemoryTags {
                chat: Some(c),
                thread: Some(c),
                ..Default::default()
            };
            s.remember_tagged("workspace", "launch", "launch notes", "t", &chat(c7))
                .unwrap();
            s.remember_tagged("workspace", "venue", "venue notes", "t", &chat(c8))
                .unwrap();
            s.remember("workspace", "everyone", "everyone notes", "person")
                .unwrap();
            // Flat notes land in `mem_entries` on open (the one-engine cutover); importing them here
            // is exactly that step.
            s.import_memory(false).unwrap();
            (c7, side, c8)
        };
        for (run, t) in [("run-7", c7), ("run-side", side), ("run-8", c8)] {
            h.bind_run(run, t);
        }
        assert_eq!(keys(&h, "run-7", "").await, ["everyone", "launch"]);
        assert_eq!(keys(&h, "run-7", "launch").await, ["launch"]);
        assert_eq!(
            keys(&h, "run-side", "").await,
            ["everyone", "launch"],
            "a side thread reads as its chat"
        );
        assert_eq!(keys(&h, "run-8", "").await, ["everyone", "venue"]);
        // And a chat's own write is found by that chat only.
        h.memory_write(&at("run-7"), note("plan", None))
            .await
            .unwrap();
        assert_eq!(keys(&h, "run-side", "plan").await, ["plan"]);
        assert!(keys(&h, "run-8", "plan").await.is_empty());
    }

    /// Nightly ticket 25: an agent's `memory_write` is redacted before it is stored, so a key it read or a line planted for
    /// it never comes back in a later turn's memory block. The fake values are obviously fake.
    #[tokio::test]
    async fn an_agent_s_memory_write_is_stored_redacted() {
        let h = harness();
        let t = h
            .store
            .lock()
            .unwrap()
            .create_thread("Chat", "claude", None)
            .unwrap();
        h.bind_run("run-r", t);
        let mut e = note("deploy", None);
        e.body =
            "deploy uses sk-FAKEFAKEFAKEFAKEFAKEFAKEFAKEFAKEFAKE0123 and DB_PASSWORD=hunter2fake"
                .into();
        h.memory_write(&at("run-r"), e).await.unwrap();
        // The layered entry's text is scrubbed before it is stored.
        let s = h.store.lock().unwrap();
        let stored = s
            .mem_owned(&sequence_core::memlayers::Who::Person("me".into()))
            .unwrap();
        let body = &stored[0].text;
        assert!(
            !body.contains("sk-FAKE") && !body.contains("hunter2fake"),
            "{body}"
        );
        assert!(body.starts_with("deploy uses [redacted]"), "{body}");
    }

    /// Ticket 60: an agent's `memory` write may carry aliases, other words someone might search the note with. A search
    /// by one finds the note (the same note without them is not found: the control), they are redacted like the body,
    /// and a read does not return them.
    #[tokio::test]
    async fn an_agent_s_memory_write_with_aliases_is_found_by_them_and_they_are_redacted() {
        let h = harness();
        let t = h
            .store
            .lock()
            .unwrap()
            .create_thread("Chat", "claude", None)
            .unwrap();
        h.bind_run("run-al", t);
        let mut e = note("deploy", None);
        e.body = "Production goes out through Vercel.".into();
        e.aliases = Some("ship publish sk-FAKEFAKEFAKEFAKEFAKEFAKEFAKEFAKEFAKE0123".into());
        h.memory_write(&at("run-al"), e).await.unwrap();
        let mut plain = note("lint", None);
        plain.body = "Run clippy before every commit.".into();
        h.memory_write(&at("run-al"), plain).await.unwrap();
        let found = h.memory_read(&at("run-al"), "publish", 10).await.unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].key, "deploy");
        assert_eq!(found[0].aliases, None, "a read does not return aliases");
        assert!(h
            .memory_read(&at("run-al"), "style", 10)
            .await
            .unwrap()
            .is_empty());
        let s = h.store.lock().unwrap();
        let stored = s
            .mem_owned(&sequence_core::memlayers::Who::Person("me".into()))
            .unwrap()
            .into_iter()
            .find(|e| e.topic == "deploy")
            .expect("the deploy note was stored")
            .aliases;
        assert_eq!(stored, "ship publish [redacted]");
    }
}
